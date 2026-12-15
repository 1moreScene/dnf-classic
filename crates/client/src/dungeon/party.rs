//! 首房角色对象按频道座次安装，对等通知只交给发送座位的角色。
use super::*;
use dnf_game::character::{
    StateRequest, movement::MovementDirection, player_skill_environment::PlayerSkillOutput,
    skill_use::SkillUseNotification, state::CharacterState,
};
use dnf_protocol::{nudp::PeerMessage, party::Party, peer::*, player::PlayerData};
use std::collections::BTreeMap;

pub(super) struct Member {
    pub active: ActiveCharacter,
    pub view: ActorView,
    seat: u8,
    name: String,
    motion: Option<MotionPacket>,
}

/// 本机与队友共用原首房的种子、角色足迹、三轴位置和动作时钟。
pub(super) fn spawn(room: &Room, active: &mut ActiveCharacter, now: i32) -> Result<[i32; 2]> {
    let actor = &mut active.player;
    let point = room.spawn(active.actor_id, actor.runtime.footprint)?;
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
    Ok(point)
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
    /// 退队或掉线同时撤销渲染、收包和脚步声，不能影响房间内其余角色。
    pub fn retain_members(&mut self, party: Option<Party>, audio: &mut crate::audio::SceneAudio) {
        self.others.retain(|m| {
            let actor = m.active.actor_id;
            let keep = party.is_some_and(|p| p.seat(actor).is_some());
            if !keep {
                audio.stop_actor_loops(actor.into());
            }
            keep
        });
    }
    /// 在公共本地接收入口排空请求之前，按 4EE9E0 和 4FD040 的原顺序复制发送正文。
    pub(super) fn collect_actions(&mut self, active: &ActiveCharacter) -> Result<()> {
        if self.others.is_empty() {
            return Ok(());
        }
        let player = &active.player;
        let [network_id, object_id] = player
            .runtime
            .network_identity
            .context("missing player identity")?;
        for output in &player.skill_environment.outputs {
            let (kind, opcode, body) = match output {
                PlayerSkillOutput::Used(n) => (
                    2,
                    USE_SKILL,
                    UseSkillPacket {
                        network_id,
                        object_id,
                        skill: n.skill,
                        level: n.level,
                        remaining_mp: n.remaining_mp,
                        run_skill_hooks: n.run_skill_hooks,
                    }
                    .encode_body(),
                ),
                PlayerSkillOutput::Mp(p) => (1, SET_MP, p.encode_body()),
                _ => continue,
            };
            self.outgoing.push(PeerMessage { kind, opcode, body });
        }
        if let Some(request) = player.runtime.pending_request() {
            self.outgoing.push(PeerMessage {
                kind: 2,
                opcode: SET_STATE,
                body: SetStatePacket {
                    network_id,
                    object_id,
                    state: request.state.native_code().try_into()?,
                    arguments: request.arguments.clone(),
                }
                .encode_body()?,
            });
        }
        Ok(())
    }
    /// 7A7E60 按控制者原席位确定对象网络号，状态通知先于其生成的对象。
    pub(super) fn collect_objects(&mut self, active: &mut ActiveCharacter) -> Result<()> {
        let Some(seat) = self.local_seat else {
            return Ok(());
        };
        for obj in &mut active.player.objects.instances {
            if let Some(packet) = obj.take_creation(0xf000 + u16::from(seat))
                && !self.others.is_empty()
            {
                self.outgoing.push(PeerMessage {
                    kind: 2,
                    opcode: CREATE_PASSIVE_OBJECT,
                    body: packet.encode_body()?,
                });
            }
        }
        Ok(())
    }
    /// 对等路由就绪时重新发送控制对象的基准，避免刚连通的队友从增量开始解码。
    pub fn refresh_peer_state(&mut self) {
        self.previous = None;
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
        self.outgoing.push(PeerMessage {
            kind: 1,
            opcode: SET_HP,
            body: HpPacket {
                identity,
                requested: player.runtime.hp.value,
                decrease: 0,
            }
            .encode_body(),
        });
        self.outgoing.push(PeerMessage {
            kind: 1,
            opcode: SET_MP,
            body: MpPacket {
                identity,
                value: player.usage.mp.value,
            }
            .encode_body(),
        });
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
        let (body, baseline_time) = match self.previous {
            Some((last, at)) if now.wrapping_sub(at) < 500 => {
                if motion == last {
                    return Ok(());
                }
                (motion.encode_after(&last), at)
            }
            _ => (motion.encode_body(), now),
        };
        self.outgoing.push(PeerMessage {
            kind: 1,
            opcode: MOTION,
            body,
        });
        self.previous = Some((motion, baseline_time));
        Ok(())
    }
    /// 942550 按对象分派。网络槽位、当前房间、控制者或角色不符时不允许写入任何对象。
    pub fn receive(&mut self, sender: u16, message: PeerMessage) -> Result<bool> {
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let player = &mut member.active.player;
        let identity = player
            .runtime
            .network_identity
            .context("missing remote identity")?;
        match (message.kind, message.opcode) {
            (1, MOTION) => {
                let p = MotionPacket::decode_after(&message.body, member.motion.as_ref())?;
                ensure!(
                    p.object == identity
                        && p.owner == identity
                        && self
                            .entry
                            .room()
                            .is_some_and(|r| r.start.position == p.room),
                    "motion ownership mismatch"
                );
                // 复用 4905E0 对地图中心的边界检查，接收端不允许外部坐标溢出屏幕换算。
                let point = dnf_game::world::CollisionFootprint {
                    position: p.position.map(dnf_game::physics::round_coordinate),
                    width: 0,
                    depth: 0,
                    team: 0,
                    bounded_by_map: true,
                };
                ensure!(
                    self.world.collision_map().can_place(&point) && point.position[2] >= 0,
                    "motion outside room"
                );
                member.motion = Some(p);
                for (i, a) in player.runtime.physics.axes.iter_mut().enumerate() {
                    a.position = p.position[i];
                    a.velocity = p.velocity[i];
                    a.acceleration = p.acceleration[i];
                    a.acceleration_remaining_ms = p.remaining[i];
                }
                player.runtime.resources.facing = if p.direction == 0 {
                    MovementDirection::Left
                } else {
                    MovementDirection::Right
                };
            }
            (2, SET_STATE) => {
                let p = SetStatePacket::decode_body(&message.body)?;
                ensure!(
                    [p.network_id, p.object_id] == identity,
                    "state ownership mismatch"
                );
                player.receive_state(&StateRequest {
                    state: CharacterState::from_native(p.state.into()),
                    arguments: p.arguments,
                    priority: 0,
                    sent: true,
                })?;
            }
            (2, CREATE_PASSIVE_OBJECT) => {
                let p = PassiveObjectPacket::decode_body(&message.body)?;
                ensure!(
                    p.owner == identity && p.identity[0] == 0xf000 + u16::from(member.seat),
                    "passive ownership mismatch"
                );
                let point = dnf_game::world::CollisionFootprint {
                    position: p.motion.position,
                    width: 0,
                    depth: 0,
                    team: 0,
                    bounded_by_map: true,
                };
                if point.position[2] < 0 || !self.world.collision_map().can_place(&point) {
                    return Ok(false);
                }
                player.receive_passive(p)?;
            }
            (2, USE_SKILL) => {
                let p = UseSkillPacket::decode_body(&message.body)?;
                ensure!(
                    [p.network_id, p.object_id] == identity,
                    "skill ownership mismatch"
                );
                player.receive_skill_use(&SkillUseNotification {
                    skill: p.skill,
                    level: p.level,
                    remaining_mp: p.remaining_mp,
                    run_skill_hooks: p.run_skill_hooks,
                })?;
                player.receive_mp(&MpPacket {
                    identity,
                    value: p.remaining_mp,
                })?;
            }
            (1, SET_HP | SET_MP) => return member.active.receive(message.opcode, &message.body),
            _ => return Ok(false),
        }
        Ok(true)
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
            serde_json::json!({"name":m.name,"actor":m.active.actor_id,"state":format!("{:?}",r.action.state),
            "z_cooling":r.skills.skills.get(&p.z_skill()).is_some_and(|v|v.is_in_cool_time(r.resources.now_ms)),
            "passive_objects":p.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
            "motion":r.resources.motions.current_path(),"position":r.position(),"facing":r.resources.facing,
            "velocity":r.physics.axes.map(|a|a.velocity),"mp":p.usage.mp.value,"hp":r.hp.value})
        }).collect()
    }
}
