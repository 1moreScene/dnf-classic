//! 首房角色对象按频道座次安装，对等通知只交给发送座位的角色。
use super::*;
use dnf_protocol::{nudp::PeerMessage, party::Party, peer::*, player::PlayerData};
use std::collections::BTreeMap;

pub(super) struct Member {
    pub active: ActiveCharacter,
    pub view: ActorView,
    pub(super) seat: u8,
    pub(super) name: String,
    pub(super) motion: Option<MotionPacket>,
}

/// 本机与队友共用原首房的种子、角色足迹、三轴位置和动作时钟。
pub(super) fn spawn(room: &Room, active: &mut ActiveCharacter, now: i32) -> Result<[i32; 2]> {
    let actor = &mut active.player;
    let point = room.spawn(active.actor_id, actor.runtime.footprint)?;
    place(active, now, point)?;
    Ok(point)
}

/// 过图与首房共用实际角色的物理坐标和动作时钟。
pub(super) fn place(active: &mut ActiveCharacter, now: i32, point: [i32; 2]) -> Result<()> {
    let actor = &mut active.player;
    for (axis, coordinate) in actor
        .runtime
        .physics
        .axes
        .iter_mut()
        .zip([point[0], point[1], 0])
    {
        axis.position = coordinate as f32;
    }
    actor.runtime.resources.motions.advance(now)?;
    Ok(())
}

impl DungeonScene {
    /// A46F6A 的副本队员必须有活动角色。与收包和场景移除按同一个 ActorId 查找。
    pub(crate) fn member_status(&self, actor: u16) -> Option<crate::game_ui::PlayerStatus<'_>> {
        self.others
            .iter()
            .find(|m| m.active.actor_id == actor)
            .map(|m| m.active.status())
    }

    /// 通知 28/29 后依次装入非控制角色。基础资料与详细资料必须属于同一个 ActorId。
    pub fn install_party(
        &mut self,
        assets: &mut Assets,
        party: Option<Party>,
        local: u16,
        characters: &BTreeMap<u16, Character>,
        data: &PlayerData,
        now: i32,
    ) -> Result<()> {
        let Some(party) = party else { return Ok(()) };
        let room = self.entry.room().context("missing room")?;
        self.local_seat = party.seat(local);
        self.combat.battle.install_control(local, Some(party), now);
        for id in party.actors().filter(|id| *id != local) {
            let mut character = characters
                .get(&id)
                .context("missing USERINFO0 for party member")?
                .clone();
            character.slot = id;
            crate::town::presence::town_appearance(&mut character)?;
            let details = data
                .details
                .iter()
                .find(|v| v.actor_id == id)
                .context("missing USERINFO1 for party member")?;
            let mut active =
                ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &character, details, now)?;
            active.player.runtime.controlling = false;
            active.player.runtime.physics.locally_controlled = false;
            active.player.skill_environment.controlling = false;
            spawn(room, &mut active, now)?;
            let name = character.name.clone();
            let view = ActorView::prepare(assets, &mut active.player, character)?;
            self.others.push(Member {
                seat: party.seat(id).context("missing party seat")?,
                active,
                view,
                name,
                motion: None,
            });
        }
        Ok(())
    }
    /// 944006…9440EA 先更新对应的非控制角色，再发出等级提示。此处不修改本机资料。
    pub(crate) fn member_level(&mut self, assets: &Assets, change: LevelPacket) -> Result<bool> {
        let Some(member) = self
            .others
            .iter_mut()
            .find(|m| m.active.player.runtime.network_identity == Some(change.identity))
        else {
            return Ok(false);
        };
        let r = &member.active.player.runtime;
        if r.level != change.previous as i8
            || change.level <= change.previous
            || change.level > dnf_game::character::experience::CHARACTER_LEVEL_LIMIT
        {
            return Ok(false);
        }
        let growth = r.attributes.grow_type;
        member
            .active
            .sync_level(&assets.pvf, change.level, growth)?;
        Ok(true)
    }

    /// 退队或掉线同时撤销渲染、收包和脚步声，不能影响房间内其余角色。
    pub fn retain_members(&mut self, party: Option<Party>, audio: &mut crate::audio::SceneAudio) {
        let previous = self.others.len();
        if self.combat.battle.retain_control(party) {
            self.refresh_peer_state();
            if self.combat.battle.is_host() && self.combat.cleared && self.combat.reward.is_none() {
                self.commands
                    .push((dnf_protocol::dungeon::SET_PLAY_RESULT, self.report.body()));
            }
        }
        self.others.retain(|m| {
            let actor = m.active.actor_id;
            let keep = party.is_some_and(|p| p.seat(actor).is_some());
            if !keep {
                audio.stop_actor_loops(actor.into());
            }
            keep
        });
        if previous != self.others.len() && self.combat.battle.is_host() && !self.combat.cleared {
            self.resume_deaths();
        }
    }
    /// 对等路由就绪时重新发送控制对象的基准，避免刚连通的队友从增量开始解码。
    pub fn refresh_peer_state(&mut self) {
        self.previous = None;
        self.combat.battle.reset_peer();
    }
    /// 首次进入和路由重建时用原 0C、0D 正文发送当前值，成长期间的 HP 钳制不能被远端初始化回满覆盖。
    pub fn collect_status(&mut self, active: &ActiveCharacter) -> Result<()> {
        if self.previous.is_some() || self.others.is_empty() {
            return Ok(());
        }
        let player = &active.player;
        let identity = player
            .runtime
            .network_identity
            .context("missing player identity")?;
        self.outgoing.push(
            ObjectMessage::Hp(HpPacket {
                identity,
                requested: player.runtime.hp.value,
                decrease: 0,
            })
            .message()?,
        );
        self.outgoing.push(
            ObjectMessage::Mp(MpPacket {
                identity,
                value: player.usage.mp.value,
            })
            .message()?,
        );
        Ok(())
    }
    /// 5228A0 共享运动前缀。保留周期完整校正，其间按 521CA0 的逐轴标记编码。
    pub(super) fn collect_motion(&mut self, active: &ActiveCharacter, now: i32) -> Result<()> {
        if self.others.is_empty() {
            return Ok(());
        }
        let r = &active.player.runtime;
        let object = r.network_identity.context("missing player identity")?;
        let axes = r.physics.axes;
        let motion = MotionPacket {
            object,
            owner: object,
            room: self.entry.room().context("missing room")?.start.position,
            position: axes.map(|a| a.position),
            velocity: axes.map(|a| a.velocity),
            acceleration: axes.map(|a| a.acceleration),
            remaining: axes.map(|a| a.acceleration_remaining_ms),
            direction: r.resources.facing as u8,
        };
        motion.collect(&mut self.previous, now, &mut self.outgoing);
        Ok(())
    }
    /// 942550 按对象分派。网络槽位、当前房间、控制者或角色不符时不允许写入任何对象。
    pub fn receive(
        &mut self,
        pvf: &dnf_pvf::Archive,
        sender: u16,
        message: PeerMessage,
    ) -> Result<bool> {
        if (message.kind, message.opcode) == (2, DUNGEON_SCORE) {
            let delta = ScorePacket::parse(&message.body)?;
            return Ok(!self.combat.cleared && self.combat.battle.receive_score(sender, delta));
        }
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let player = &mut member.active.player;
        let owner = player
            .runtime
            .network_identity
            .context("missing remote identity")?;
        let battle = &mut self.combat.battle;
        if (message.kind, message.opcode) == (2, SUMMON_MONSTER) {
            if self.combat.cleared {
                return Ok(false);
            }
            return battle.receive_summon(
                pvf,
                self.world.collision_map(),
                player,
                SummonPacket::decode_body(&message.body)?,
                player.runtime.resources.now_ms,
            );
        }
        let Some(packet) = ObjectMessage::decode(&message, self.combat.position, owner, |id| {
            if id == owner {
                member.motion
            } else {
                battle.motion(id)
            }
        })?
        else {
            return Ok(false);
        };
        let map = self.world.collision_map();
        match packet {
            ObjectMessage::Hit(hit) => battle.receive_hit(player, hit),
            p @ ObjectMessage::SetMaster { .. } => battle.receive_object(sender, p, map),
            ObjectMessage::Create(p)
                if battle.has_object(p.identity)
                    || player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.local_identity() == p.identity) =>
            {
                Ok(false)
            }
            p if battle.has_object(p.identity()) => battle.receive_object(sender, p, map),
            p if p.identity() == owner || p.identity()[0] == passive_network(member.seat) => {
                player.receive_object(p, member.seat, map, &mut member.motion)
            }
            p => battle.receive_object(sender, p, map),
        }
    }
    /// 各角色的声音事件按 ActorId 定位并在本帧清空。
    pub fn member_audio(&mut self, audio: &mut crate::audio::SceneAudio) {
        for m in &mut self.others {
            audio.actor(m.active.actor_id.into(), &mut m.active.player);
        }
    }
    /// 离屏回放只观察已创建的远端执行器，同一成员必须同时满足动作、高度和技能条件。
    pub fn matches_members(&self, expected: &serde_json::Value) -> bool {
        self.others
            .iter()
            .filter(|m| {
                let p = &m.active.player;
                let r = &p.runtime;
                expected["member_object"].as_u64().is_none_or(|index| {
                    p.objects
                        .instances
                        .iter()
                        .any(|o| !o.dead && u64::from(o.definition.index) == index)
                }) && expected["member_state"]
                    .as_str()
                    .is_none_or(|v| v == format!("{:?}", r.action.state))
                    && expected["member_skill"].as_bool().is_none_or(|v| {
                        v == r
                            .skills
                            .skills
                            .get(&p.z_skill())
                            .is_some_and(|s| s.is_in_cool_time(r.resources.now_ms))
                    })
                    && expected["member_airborne"]
                        .as_bool()
                        .is_none_or(|v| v == (r.position()[2] > 0))
                    && expected["member_moving"]
                        .as_bool()
                        .is_none_or(|v| v != r.action.waiting)
            })
            .count() as u64
            >= expected["members"].as_u64().unwrap_or(1)
    }
    /// 自动化等待和截图都读取实际收包角色，避免用本机请求代替远端结果。
    pub fn member_states(&self) -> Vec<serde_json::Value> {
        self.others.iter().map(|m|{
            let p=&m.active.player;
            let r=&p.runtime;
            serde_json::json!({"level":r.level,"max_hp":r.attributes.integer("[hp max]").ok(),"name":m.name,"actor":m.active.actor_id,"state":format!("{:?}",r.action.state),
            "z_cooling":r.skills.skills.get(&p.z_skill()).is_some_and(|v|v.is_in_cool_time(r.resources.now_ms)),
            "received_removals":p.objects.received_removals,"passive_objects":p.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
            "motion":r.resources.motions.current_path(),"position":r.position(),"facing":r.resources.facing,
            "velocity":r.physics.axes.map(|a|a.velocity),"mp":p.usage.mp.value,"hp":r.hp.value})
        }).collect()
    }
}
