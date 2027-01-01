//! 首房角色对象按频道座次安装，对等通知只交给发送座位的角色。
use dnf_game::global::object::{GetState, GetZPos, IsMyControlObject, getGrowType};
use dnf_game::global::skill::GetSkill;
use super::*;
use dnf_protocol::{nudp::PeerMessage, party::Party, peer::*, player::PlayerData};
use std::collections::BTreeMap;

/// 57B31C 登记的战场组号供技能、装备和道具共用。决斗读取当前房间名册，普通副本仍沿用 4954EE 的零组。
pub(super) fn effect_team(
    duel: Option<&pvp::Battle>,
    actor: &dnf_game::character::runtime::CharacterRuntime,
) -> Result<u16> {
    if let Some(duel) = duel {
        return duel.team(actor.network_identity.context("missing effect owner")?[1]);
    }
    Ok(actor.pvp_group.unwrap_or_default())
}

pub(super) struct Member {
    pub active: ActiveCharacter,
    pub(super) last_hit: Option<i32>,
    pub(super) last_item: Option<u32>,
    pub(super) circles: Vec<recovery::Circle>,
    pub(super) expected_npc: Option<(u32,i32)>,
    pub(super) item_times: dnf_game::character::item_cool_time::StackableCoolTimes,
    damage_report: Option<HpDamagePacket>,
    pub(super) expected_damage: Vec<([u16; 2], u16, i32)>,
    pub(super) pending_attack: Option<StatusObjectPacket>,
    pub(super) mark_contacts: BTreeMap<[u16; 2], Option<dnf_game::jobs::mage::MarkContact>>,
    pub(super) pending_native_right: bool,
    pub(super) equipment_objects: Vec<dnf_pvf::equipment::PassiveObjectEffect>,
    pub(super) last_status_object: Option<u16>,
    pub(super) last_stuck: i32,
    pub view: ActorView,
    pub(super) details: dnf_protocol::player::CharacterDetails,
    pub(super) seat: u8,
    pub(super) name: String,
    pub(super) motion: Option<MotionPacket>,
}

/// 15h 命中后继先交给玩家，再按登记顺序交给同席仍有物件的 APC。认领后的拒绝立即终止。
fn receive_contact_child(
    player: &mut dnf_game::passive_object::ObjectWorld,
    battle: &mut dnf_game::dungeon::battle::Battle,
    sender: u16,
    mut receive: impl FnMut(&mut dnf_game::passive_object::ObjectWorld) -> Result<Option<bool>>,
) -> Result<Option<bool>> {
    if let Some(accepted) = receive(player)? {
        return Ok(Some(accepted));
    }
    for a in battle.apcs.iter_mut().filter(|a| a.master == Some(sender) && !a.acknowledged) {
        if let Some(accepted) = receive(&mut a.player.objects)? {
            return Ok(Some(accepted));
        }
    }
    Ok(None)
}

impl Member {
    /// 944CEE 定长载荷只解码一次。发送成员和 APC 共享职业消费，后者额外验证实际控制席、存活及 AIC。
    fn receive_skill_object<const N:usize>(&mut self, battle:&mut dnf_game::dungeon::battle::Battle,
        p:StationaryObjectPacket<N>,now:i32)->Result<bool> {
        if p.owner==self.active.player.runtime.network_identity {
            return self.active.player.receive_skill_object(p,self.seat,now);
        }
        battle.receive_apc_skill_object(self.active.actor_id,now,p)
    }

    /// 已登记的攻击按施放者查找，原入口只排除已解散的 APC，不额外施加 KEY 的许可表。
    fn attack_owner<'a>(&'a mut self,battle:&'a mut dnf_game::dungeon::battle::Battle,owner:Option<[u16;2]>)
        ->Option<(&'a mut dnf_game::jobs::player::PlayerCharacter,u8)> {
        if owner==self.active.player.runtime.network_identity {
            return Some((&mut self.active.player,self.seat));
        }
        let a=battle.remote_apc(self.active.actor_id,owner?)?;
        (!a.unsummoning()).then_some((&mut a.player,self.seat))
    }

    /// 过图后网络槽位可以重用，前一房间的命中时钟、声明和差分运动不能继续匹配。
    pub(super) fn reset_room(&mut self) {
        self.motion = None;
        self.damage_report = None;
        self.expected_damage.clear();
        self.circles.clear();
        self.expected_npc = None;
        self.pending_attack = None;
        self.mark_contacts.clear();
        self.equipment_objects.clear();
        self.last_status_object = None;
        self.last_hit = None;
        self.last_stuck = -1;
    }
}

/// 本机与队友共用原首房的种子、角色足迹、三轴位置和动作时钟。
pub(super) fn spawn(room: &Room, active: &mut ActiveCharacter, now: i32) -> Result<[i32; 2]> {
    active.player.runtime.damage.labels = Default::default();
    let point = room.spawn(active.actor_id, active.player.runtime.footprint)?;
    active.enter_equipment(room.start.map_random_seed, now)?;
    place(room, active, now, point)?;
    Ok(point)
}

/// 过图与首房共用实际角色的物理坐标和动作时钟。
pub(super) fn place(
    room: &Room,
    active: &mut ActiveCharacter,
    now: i32,
    point: [i32; 2],
) -> Result<()> {
    active.player.place_in_room(room, now, point)
}

impl DungeonScene {
    /// 51F313 → +10 → 4E5CFB → 4BDB60。首房接管时以各自的 +80 时钟为基准，不改当前 HP/MP。
    pub(crate) fn start_actor_clocks(&mut self, local: &mut ActiveCharacter, now: i32) -> Result<()> {
        for actor in std::iter::once(local).chain(self.others.iter_mut().map(|m| &mut m.active)) {
            let runtime = &mut actor.player.runtime;
            let elapsed = runtime.regeneration_clock.advance(now)?;
            runtime.regeneration.reset(elapsed);
            // 首帧的物理积分也不能使用停留在城镇及插图期间的时间差。
            runtime.resources.now_ms = now;
        }
        Ok(())
    }

    /// 按 ActorId 更新已入场的队友或对手。穿戴回执晚于 15h 时再次核实本房的编号和席位。
    pub(crate) fn member_equipment_in_scene(
        &mut self,
        assets: &mut Assets,
        details: dnf_protocol::player::CharacterDetails,
        local: Option<&ActiveCharacter>,
    ) -> Result<bool> {
        let Some(index) = self.others.iter().position(|m| m.active.actor_id == details.actor_id)
        else {
            return Ok(false);
        };
        let member = &self.others[index];
        let alive = assets.title_overrides.creature_alive(&details);
        if member.details.same_equipment(&details) && member.active.creature_alive == alive {
            if member.details.guild_skill_levels() != details.guild_skill_levels() {
                let member = &mut self.others[index];
                member.active.install_member_skills(&assets.pvf, &member.view.character, &details)?;
                member.details = details;
                return Ok(true);
            }
            return Ok(false);
        }
        let reserved = member
            .active
            .player
            .pending_equipment_creations()
            .collect::<Vec<_>>();
        for (kind, id) in reserved {
            let member = &self.others[index];
            let retry = member.active.player.runtime.network_identity
                .map(|owner| (details.actor_id, owner, kind));
            if !self.ready()
                || id[0] != passive_network(member.seat)
                || self.summons.occupied(id)
                || self.combat.battle.has_object(id)
                || self.character_identity_reserved(local.unwrap_or(&member.active), id, retry)
            {
                self.others[index]
                    .active
                    .player
                    .cancel_equipment_identity(id);
            }
        }
        let member = &mut self.others[index];
        let mut character = member.view.character.clone();
        crate::characters::apply_equipment(&mut character, &details)?;
        member.active.creature_alive = alive;
        member.active.install_details(&assets.pvf, &character, &details, true)?;
        member.view.refresh_appearance(assets, &mut member.active.player, &character)?;
        member.details = details;
        Ok(true)
    }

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
        self.local_seat = party.seat(local);
        self.combat.battle.install_control(local, Some(party), now);
        for id in party.actors().filter(|id| *id != local) {
            self.install_remote(assets,id,party.seat(id).context("missing party seat")?,characters,data,now)?;
        }
        Ok(())
    }
    /// 四人队伍与八席决斗场按 ActorId 配对身份、详情和实际网络位置。
    pub(super) fn install_remote(&mut self,assets:&mut Assets,id:u16,seat:u8,
        characters:&BTreeMap<u16,Character>,data:&PlayerData,now:i32)->Result<()>{
            let room = self.entry.room().context("missing room")?;
            let identity = characters
                .get(&id)
                .context("missing USERINFO0 for party member")?;
            let details = data
                .details
                .iter()
                .find(|v| v.actor_id == id)
                .context("missing USERINFO1 for party member")?;
            let character = crate::characters::equipped_character(identity, details)?;
            let mut active = ActiveCharacter::from_assets(assets, &character, details, false, now)?;
            active.player.runtime.controlling = false;
            active.player.runtime.physics.locally_controlled = false;
            active.player.skill_environment.controlling = false;
            if let Some(p)=&self.pvp{
                active.install_pvp(&assets.pvf, &character, details, false)?;
                p.prepare(assets,&mut active,room,&self.world.map,now)?;
            } else {
                if self.entry.tower_floor().is_some() {
                    active.player.install_tower_skills(&assets.pvf,
                &dnf_pvf::parameter::TowerEqualization::load(&assets.pvf, self.entry.script())?,
                &active.bonuses.common.skills)?;
                } else if !self.entry.is_arena() && let Some(table) = &self.entry.script().revision_table {
                    active.player.install_dungeon_revision(table)?;
                }
                spawn(room, &mut active, now)?;
                active.projection.enter_dungeon(&mut active.player, &self.entry)?;
            }
            let name = character.name.clone();
            let view = ActorView::prepare(assets, &mut active.player, character)?;
            self.others.push(Member {
                details: details.clone(),
                damage_report: None,
                expected_damage: vec![],
                pending_attack: None,
                mark_contacts: BTreeMap::new(),
                pending_native_right: true,
                equipment_objects: Vec::new(),
                last_status_object: None,
                last_hit: None,
                last_item: None,
                circles: Vec::new(),
                expected_npc: None,
                item_times: Default::default(),
                last_stuck: -1,
                seat,
                active,
                view,
                name,
                motion: None,
            });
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
        let growth = getGrowType(&r.attributes);
        // 耐久归零会重新安装 USERINFO1，保留原体力并同步用于重算的基础属性。
        let (_, document) =
            dnf_pvf::character::Document::for_job(&assets.pvf, member.view.character.job)?;
        let record = dnf_game::character::attribute_record::AttributeRecord::for_level(
            &document,
            change.level.try_into()?,
            growth,
        )?;
        let stamina = *member.details.stats.raw.last().context("missing stamina")?;
        let stats = dnf_protocol::player::CharacterStats::new(record.wire(stamina))?;
        member
            .active
            .sync_level(&assets.pvf, change.level, growth)?;
        member.view.character.level = change.level;
        member.details.stats = stats;
        Ok(true)
    }

    /// 退队或掉线同时撤销渲染、收包和脚步声，不能影响房间内其余角色。
    pub fn retain_members(
        &mut self,
        party: Option<Party>,
        audio: &mut crate::audio::SceneAudio,
        local: Option<&mut ActiveCharacter>,
    ) {
        if self.combat.battle.retain_control(party) {
            self.refresh_peer_state();
            if self.combat.battle.is_host() && self.combat.cleared && self.combat.reward.is_none() {
                self.commands
                    .push((dnf_protocol::dungeon::SET_PLAY_RESULT, self.report.body()));
            }
        }
        self.retain_scene_members(audio, local, |actor| party.is_some_and(|p| p.seat(actor).is_some()));
    }

    /// 普通队伍和战场均按离开的身份回收循环音效、物件状态来源和复活记录。
    pub(super) fn retain_scene_members(
        &mut self, audio: &mut crate::audio::SceneAudio, local: Option<&mut ActiveCharacter>,
        present: impl Fn(u16) -> bool,
    ) {
        let mut departed = Vec::new();
        let previous = self.others.len();
        self.others.retain(|m| {
            let actor = m.active.actor_id;
            let keep = present(actor);
            if !keep {
                audio.stop_actor_loops(actor.into());
                departed.extend(m.active.player.runtime.network_identity);
                departed.extend(
                    m.active
                        .player
                        .objects
                        .instances
                        .iter()
                        .map(|o| o.local_identity()),
                );
            }
            keep
        });
        if previous != self.others.len() {
            self.refresh_revival();
        }
        if self.war.is_none() && previous != self.others.len() && self.combat.battle.is_host() && !self.combat.cleared {
            self.resume_deaths();
        }
        if previous != self.others.len() && let Some(window) = &mut self.combat.window {
            window.retain_seats(|seat| self.others.iter().any(|m| m.seat == seat));
        }
        for actor in &mut self.combat.battle.apcs {
            for &id in &departed {
                actor.player.runtime.resources.statuses.forget(id);
            }
        }
        for active in local
            .into_iter()
            .chain(self.others.iter_mut().map(|m| &mut m.active))
        {
            for &id in &departed {
                active.player.runtime.resources.statuses.forget(id);
            }
        }
    }
    /// 7A7E60 按控制者原席位确定对象网络号，状态通知先于其生成的对象。
    pub(super) fn collect_objects(&mut self, active: &mut ActiveCharacter) -> Result<()> {
        #[cfg(test)]
        let first=self.outgoing.len();
        if let Some(traps) = &mut self.world.traps {
            let messages = traps.world.take_messages();
            if self.combat.battle.is_host() && !self.others.is_empty() {
                for message in messages {
                    if message.opcode==DESTROY_OBJECT {let id=DestroyObjectPacket::decode_body(&message.body)?.0;self.combat.battle.publish_map_creations_before_removal(id,&mut self.outgoing)?;}
                    self.outgoing.push(message);
                }
            }
        }
        let world = &mut active.player.objects;
        if let Some(seat) = self.local_seat
            && !self.others.is_empty()
        {
            world.publish_creations(seat, &mut self.outgoing)?;
            for member in &mut self.others {
                member.active.player.objects.publish_controlled_children(
                    seat, world, active.player.runtime.resources.now_ms, &mut self.outgoing)?;
            }
            if let Some(owner)=active.player.runtime.network_identity {
                world.collect_native_motion(owner,self.combat.position,seat,active.player.runtime.resources.now_ms,&mut self.outgoing);
            }
            self.outgoing.extend(world.take_messages());
        } else {
            world.take_messages();
        }
        #[cfg(test)]
        self.record_outgoing_devices(first);
        Ok(())
    }
    /// 对等路由就绪时重新发送控制对象的基准，避免刚连通的队友从增量开始解码。
    pub fn refresh_peer_state(&mut self) {
        self.previous = None;
        self.combat.battle.reset_peer();
    }
    /// 首次进入和路由重建时用原 0C、0D 正文发送当前值，成长期间的 HP 钳制不能被远端初始化回满覆盖。
    pub fn collect_status(&mut self, active: &mut ActiveCharacter) -> Result<()> {
        if self.previous.is_some() || self.others.is_empty() {
            return Ok(());
        }
        self.publish_timed_equipment(active, active.player.runtime.resources.now_ms)?;
        self.publish_quick_slots(active)?;
        let player = &mut active.player;
        let identity = player
            .runtime
            .network_identity
            .context("missing player identity")?;
        // 帧末先排角色请求，后排房间消息。基准也写入角色的同一队列，避免旧值越过本帧的致死请求。
        player
            .runtime
            .hp_outputs
            .push(dnf_game::character::hp::HpOutput::Synchronize(HpPacket {
                identity,
                requested: player.runtime.hp.value,
                decrease: 0,
            }));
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
        if self.others.is_empty() || self.pvp.as_ref().is_some_and(|p|p.observes(active.actor_id)) {
            return Ok(());
        }
        let motion = active.motion_packet(self.entry.room().context("missing room")?.start.position)?;
        // 抓取和动作插值可短暂低于地面或超出地图。只让接收端可用的 04 更新增量基准，
        // 05 的动作、13 的命中和本地瞬时坐标照常推进。
        if self.world.collision_map().accepts_peer_position(motion.position.map(dnf_game::physics::round_coordinate)) {
            motion.collect(&mut self.previous, now, &mut self.outgoing);
        }
        Ok(())
    }
    /// 719D1F 的装弹与 775568 的祝福在同一批状态中立即交付，不能等下一帧再结算。
    pub(super) fn deliver_party_effects(&mut self, local: &mut ActiveCharacter, sender: u16) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        loop {
            let mut party = std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active));
            let Some(owner) = party.find(|m| m.actor_id == sender) else { return Ok(()) };
            // 自身受益不入队。收到 05 或 1A 就先更新远端上限，否则同批 0C 会被旧上限截掉。
            if !IsMyControlObject(&owner.player.runtime) {
                owner.projection.sync_maximum_bonus(&mut owner.player)?;
            }
            let Some((id, apply)) = owner.player.take_party_delivery(now) else { return Ok(()) };
            let group = owner.player.runtime.pvp_group;
            let mut party = std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active));
            let Some(target) = party.find(|m| m.player.runtime.network_identity == Some(id))
                else {
                    // 75D182 按完整 111h 身份找到友方 APC，场景中已召回的对象不再承接。
                    if let Some(apc) = self.combat.battle.apcs.iter_mut().find(|a|
                        !a.acknowledged && !a.unsummoning() && a.identity() == id
                            && (self.war.is_none() || group == Some(a.team))) {
                        apply(&mut apc.player)?;
                        apc.sync_maximum_bonus()?;
                    }
                    continue;
                };
            if let Some(pvp) = &self.pvp
                && (pvp.observes(sender) || pvp.observes(target.actor_id)
                    || pvp.confirmed_dead(target.actor_id)
                    || !matches!((pvp.team(sender), pvp.team(target.actor_id)), (Ok(a), Ok(b)) if a == b)) {
                continue;
            }
            if self.war.is_some() && group != target.player.runtime.pvp_group {
                continue;
            }
            apply(&mut target.player)?;
            target.projection.sync_maximum_bonus(&mut target.player)?;
        }
    }

    /// 将收包观察点放在全部身份、来源及运动块校验之后。
    pub fn receive(
        &mut self,
        sender: u16,
        message: PeerMessage,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        #[cfg(test)]
        let event = Self::device_event(&message);
        let hp = self.pvp.is_some() && matches!(message.opcode, SET_HP | HP_DAMAGE);
        let state = message.kind == 2 && matches!(message.opcode,SET_STATE | CHANGE_SKILL_EFFECT);
        let hit = (self.combat.application.active && (message.kind, message.opcode) == (2, HIT))
            .then(|| HitPacket::decode_body(&message.body)).transpose()?;
        let first = self.outgoing.len();
        let accepted = self.receive_inner(sender, message, local, pvf)?;
        if accepted && let Some(hit) = hit {
            self.after_remote_hit(local, hit, first)?;
        }
        if state && accepted {
            self.deliver_party_effects(local, sender)?;
        }
        if hp && accepted {
            // 943C5D 按实际收包顺序处理同帧多人死亡，不能以席位大小决定最后一人。
            self.collect_pvp_strike(local);
        }
        #[cfg(test)]
        self.record_received_device(accepted, event);
        Ok(accepted)
    }
    /// 7A7E60、51E7F0 按席位分配空闲编号。受击者创建的后继可寄存在其他角色的物件表。
    pub(super) fn character_uses_identity(&self, local: &ActiveCharacter, id: [u16; 2]) -> bool {
        self.character_identity_reserved(local, id, None)
    }

    /// 只有同一控制席、完整归属和物件类型能重验同一发 15h。真实角色和已在场物件始终优先。
    fn character_identity_reserved(
        &self,
        local: &ActiveCharacter,
        id: [u16; 2],
        retry: Option<(u16, [u16; 2], u16)>,
    ) -> bool {
        let occupied = |actor: &ActiveCharacter| {
            actor.player.runtime.network_identity == Some(id)
                || actor.player.objects.instances.iter().any(|o| o.network_identity() == Some(id))
        };
        occupied(local)
            || self.others.iter().any(|m| {
                occupied(&m.active)
                    || m.circles.iter().any(|c| c.identity() == Some(id))
                    || m.pending_attack.as_ref().is_some_and(|p| p.identity == id)
                    || m.active
                        .player
                        .pending_equipment_creations()
                        .any(|(kind, pending)| {
                            pending == id
                                && !retry.is_some_and(|(sender, owner, index)| {
                                    kind == index
                                        && m.active.actor_id == sender
                                        && m.active.player.runtime.network_identity == Some(owner)
                                })
                        })
                    || m.mark_contacts.get(&id).is_some_and(Option::is_some)
            })
    }

    /// 942550 按对象分派。网络槽位、当前房间、控制者或角色不符时不允许写入任何对象。
    fn receive_inner(
        &mut self,
        sender: u16,
        message: PeerMessage,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        if !self.ready() || self.war.as_ref().is_some_and(|w| !w.live() && !(w.truce() && message.opcode == MOTION)) {
            return Ok(false);
        }
        // 46、47、124 走频道，可能先于死者最后一组 NUDP 到达。其余角色仍沿用结果期输入门。
        let allowed = self.pvp.as_ref().is_none_or(|p| {
            if p.confirmed_dead(sender) {
                matches!(message.opcode, MOTION | SET_STATE | SET_HP | HP_DAMAGE)
            } else {
                !p.observes(sender) && (!p.finished || matches!(message.opcode, MOTION | SET_STATE))
            }
        });
        let pending = self.pvp.as_ref().filter(|p| !allowed && !p.finished);
        let check_summon = pending.is_some_and(|p| p.confirmed_dead(sender));
        let check_map = pending.is_some() && sender == self.combat.battle.host_actor();
        // 05h、17h 只在决斗资格允许的路径解码。原生物件、地图和普通对象共用已核对的正文。
        let state = ((allowed || check_map) && (message.kind, message.opcode) == (2, SET_STATE))
            .then(|| SetStatePacket::decode_body(&message.body)).transpose()?;
        let removal = ((allowed || check_summon || check_map) && (message.kind, message.opcode) == (2, DESTROY_OBJECT))
            .then(|| DestroyObjectPacket::decode_body(&message.body).map(|p| p.0)).transpose()?;
        if !allowed {
            // 频道确认角色死亡后，已有召唤物仍可能在途。只放行既有受体，逐对象复核控制者。
            let summon_message = check_summon
                && match (message.kind, message.opcode) {
                    (2, DESTROY_OBJECT) => self.combat.battle.has_object(removal.context("missing destroy packet")?),
                    (1, SET_ACTIVE_STATUS) => self.combat.battle.has_object(ActiveStatusPacket::decode_body(&message.body)?.target),
                    (2, HIT) => {
                        let hit = HitPacket::decode_body(&message.body)?;
                        if self.combat.battle.has_object(hit.target)
                            && let Some(i) = self.others.iter().position(|m| m.active.actor_id == sender)
                        {
                            return Ok(self.receive_field_hit(local, i, &hit, pvf)?.unwrap_or(false));
                        }
                        false
                    }
                    _ => false,
                };
            // 死亡或擂台换人只撤销角色控制权。MAP 和 06 仍由当前房主发送。
            let map_message = check_map
                && match (message.kind, message.opcode) {
                    (2, SET_MASTER) => true,
                    (2, SET_STATE) => state.as_ref().context("missing state packet")?.network_id == MAP_OBJECT_NETWORK,
                    (2, CREATE_PASSIVE_OBJECT) => PassiveObjectHeader::decode(&message.body)?
                        .owner.is_some_and(|v| v[0] == MAP_OBJECT_NETWORK),
                    (2, DESTROY_OBJECT) => {
                        let id = removal.context("missing destroy packet")?;
                        id[0] == MAP_OBJECT_NETWORK || self.others.iter().any(|m| m.active.actor_id == sender
                            && m.active.player.objects.instances.iter().any(|o| o.local_identity() == id
                                && (o.fairy().is_some() || matches!(o.definition.index,48012|48045))))
                    }
                    _ => false,
                };
            if !map_message && !summon_message {
                return Ok(false);
            }
        }
        // 51F090 登记在独立网络域的宠物不经过角色职业状态表，也不接受其他席位代发。
        if let Some(p) = &state && p.network_id == CREATURE_NETWORK {
            if self.pvp.is_some() || !self.others.iter().any(|m| m.active.actor_id == sender
                && m.active.player.runtime.hp.value > 0
                && p.creature_owner(sender, m.active.player.runtime.network_identity)) {
                return Ok(false);
            }
            let now = local.player.runtime.resources.now_ms;
            return self.receive_creature_skill(pvf, local, sender, p, now);
        }
        // 944CEE 先查不同归属、职业和物件，再决定哪个接收器消费。单条消息内只读一次默认第二归属的定长正文。
        // 变长对象和指定第二归属的创建仍须按各自的入口核对。
        let stationary = std::cell::LazyCell::new(|| {
            StationaryObjectPacket::decode_fixed_data(&message.body, [u16::MAX, 0])
        });
        let fixed_data = || stationary.as_ref().map_err(|e| anyhow::anyhow!("{e}"));
        macro_rules! stationary {
            ($n:expr) => { fixed_data().and_then(|(head, data)| head.fixed::<$n>(data)) };
        }
        // 5D9BDB 取受体控制者；原施法者仍保存在 15 的 owner。
        if (message.kind, message.opcode) == (2, CREATE_PASSIVE_OBJECT)
            && let Ok(p) = stationary!(25)
            && p.index == 48011 && p.owner != Some([0x111, sender])
        {
            return self.receive_mark_creation(local, sender, p);
        }
        // 93B820 使用同一个角色作创建者与第二归属。全批都通过房间查重后才分配第一个物件。
        if (message.kind,message.opcode)==(2,CREATE_PASSIVE_OBJECT)
            && (PassiveObjectHeader::count(&message.body)?>1
                || PassiveObjectHeader::decode(&message.body)?.index==21020) {
            let batch=PassiveObjectPacket::<ParticleMovement>::decode_burst(&message.body)?;
            if batch.iter().any(|p|self.summons.occupied(p.identity)
                || self.combat.battle.has_object(p.identity) || self.character_uses_identity(local,p.identity)){
                return Ok(false);
            }
            let Some(member)=self.others.iter_mut().find(|m|m.active.actor_id==sender)else{return Ok(false)};
            let owner = batch[0].owner;
            if owner != [0x111, sender] {
                let Some(a) = self.combat.battle.remote_apc(sender, owner) else { return Ok(false) };
                return Ok(!a.unsummoning() && a.player.receive_fighter_burst(batch, member.seat)?);
            }
            return member.active.player.receive_fighter_burst(batch,member.seat);
        }
        if let Some(p) = &state
            && let Some(result) = self.combat.battle.receive_native_state_for(
                sender,
                p,
                std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m| &mut m.active.player)),
                self.world.collision_map(),
            )?
        {
            return Ok(result);
        }
        // 4A5DD0(1) 允许已经被这枚飞行物命中的格挡者发出销毁。普通 17 仍走原控制权检查。
        if let Some(id) = removal
            && let Some(target) = self.others.iter().find(|m| m.active.actor_id == sender)
                .and_then(|m| m.active.player.runtime.network_identity)
        {
            if self.others.iter().any(|m| m.active.actor_id == sender && passive_network(m.seat) == id[0]) {
                for owner in std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m| &mut m.active.player)) {
                    if let Some(source) = owner.runtime.network_identity
                        && owner.objects.instances.iter().any(|o| o.network_identity()==Some(id) && o.created_by_peer_for(source))
                    {
                        return owner.objects.consume_registered_object(id);
                    }
                }
            }
            if self.combat.battle.receive_eraser_removal(
                sender, id,
                std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m| &mut m.active.player)),
                self.world.traps.as_mut().map(|t| &mut t.world),
            )? {
                return Ok(true);
            }
            if self.combat.battle.remove_monster_circle(sender, id) {
                return Ok(true);
            }
            if let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender)
                && let Some(i) = m.circles.iter().position(|c| c.identity() == Some(id)) {
                m.circles.swap_remove(i);
                return Ok(true);
            }
            for target in self.combat.battle.interception_targets(sender,target) {
                if self.combat.battle.receive_native_interception(id,target)? {return Ok(true);}
                for owner in std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m| &mut m.active.player)) {
                    if owner.objects.receive_interception(id, target)? {
                        self.combat.battle.confirm_interception(id, target);
                        return Ok(true);
                    }
                }
            }
        }
        // 4ADA00的末动作也用21h，先按真实APC所属表分流，再进入地图机关表。
        if let Some(id) = removal {
            if let Some(accepted)=self.combat.battle.receive_apc_pooled_destroy(sender,id)? {return Ok(accepted);}
            if let Some(accepted) = self.combat.battle.receive_apc_projectile_end(sender,id,local.player.runtime.resources.now_ms)? {
                return Ok(accepted);
            }
        }
        if matches!(message.kind,1|2) && message.opcode==DO_BEHAVIOR {
            let p=BehaviorPacket::decode_body(&message.body)?;
            if p.source[0]==MAP_OBJECT_NETWORK
                && let Some(accepted)=self.combat.battle.receive_apc_behavior(sender,&p,local.player.runtime.resources.now_ms)? {return Ok(accepted);}
        }
        // 地图没有成员席位，先按原网络域分流，再核对本房间当前房主。
        if let Some(traps) = &mut self.world.traps
            && sender == self.combat.battle.host_actor()
            && let Some(host) = self.others.iter_mut().find(|m| m.active.actor_id == sender)
        {
            let now = local.player.runtime.resources.now_ms;
            match (message.kind, message.opcode) {
                (1 | 2, DO_BEHAVIOR) => {
                    let p = BehaviorPacket::decode_body(&message.body)?;
                    if p.source[0] == MAP_OBJECT_NETWORK {
                        ensure!(
                            (p.trigger == u16::MAX) == (message.kind == 2),
                            "invalid MAP ACT delivery"
                        );
                        if !self.combat.battle.receive_map_behavior(&mut traps.world, &p, now)? {
                            return Ok(false);
                        }
                        traps.world.route_map_children(host.seat, &mut host.active.player.objects);
                        self.apply_object_actions(local, pvf, now)?;
                        return Ok(true);
                    }
                }
                (2, SET_PARTICLE) => {
                    let p = SetParticlePacket::decode_body(&message.body)?;
                    if p.identity[0] == MAP_OBJECT_NETWORK {
                        return traps.world.receive_map_particle(&p, &self.world.collision_map, now);
                    }
                }
                (2, SET_STATE) => {
                    let p = state.as_ref().context("missing state packet")?;
                    if p.network_id == MAP_OBJECT_NETWORK {
                        self.combat.battle.receive_map_state(&mut traps.world, p, now)?;
                        traps.world.route_map_children(host.seat, &mut host.active.player.objects);
                        return Ok(true);
                    }
                }
                (2, DESTROY_OBJECT) => {
                    let id = removal.context("missing destroy packet")?;
                    if id[0] == MAP_OBJECT_NETWORK {
                        traps.world.receive_destroy(id)?;
                        traps.world.route_map_children(host.seat, &mut host.active.player.objects);
                        return Ok(true);
                    }
                }
                _ => {}
            }
        }
        let now=local.player.runtime.resources.now_ms;
        if (message.kind,message.opcode)==(2,dnf_protocol::peer::MONSTER_MESSAGE) {
            let p=dnf_protocol::peer::MonsterMessagePacket::decode_body(&message.body)?;
            let others = self.others.iter().map(|m| &m.active.player).collect::<Vec<_>>();
            return self.combat.battle.receive_monster_message_with_party(
                sender, &p, self.world.collision_map(), &mut local.player, &others, now);
        }
        if (message.kind, message.opcode) == (2, dnf_protocol::peer::MONSTER_AI_CONDITION) {
            let rows = dnf_protocol::peer::MonsterAICondition::decode_body(&message.body)?;
            return Ok(self.combat.battle.receive_monster_ai_condition(sender,&rows));
        }
        if (message.kind, message.opcode) == (2, dnf_protocol::peer::MONSTER_ARMOR) {
            let packet = dnf_protocol::peer::MonsterArmorPacket::decode_body(&message.body)?;
            return Ok(self.combat.battle.receive_monster_armor(sender, packet, now));
        }
        if (message.kind, message.opcode) == (2, dnf_protocol::peer::MONSTER_TARGET) {
            let packet = dnf_protocol::peer::MonsterTargetPacket::decode_body(&message.body)?;
            let characters = std::iter::once(&local.player)
                .chain(self.others.iter().map(|m| &m.active.player)).collect::<Vec<_>>();
            return Ok(self.combat.battle.receive_monster_target(sender, packet, &characters, now));
        }
        if (message.kind, message.opcode) == (2, SUMMON_NPC) {
            let packet = SummonNpcPacket::decode(&message.body)?;
            let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
                return Ok(false);
            };
            let Some((id, duration)) = m.expected_npc else {
                return Ok(false);
            };
            if id != u32::from(packet.index)
                || self.npcs.iter().any(|n| !n.from_map && n.uid == packet.uid)
            {
                return Ok(false);
            }
            m.expected_npc = None;
            self.place_npc(pvf, packet, duration, now)?;
            return Ok(true);
        }
        if (message.kind, message.opcode) == (2, dnf_protocol::peer::THROW_MASTERY) {
            let p=dnf_protocol::peer::ThrowMasteryPacket::decode_body(&message.body)?;
            if let Some(member)=self.others.iter_mut().find(|m|m.active.actor_id==sender)
                && member.active.player.receive_throw_bonus(p)? {return Ok(true);}
            return self.combat.battle.receive_throw_mastery(sender,p);
        }
        if (message.kind, message.opcode) == (2, dnf_protocol::peer::USE_ITEM) {
            let packet = dnf_protocol::peer::UseItemPacket::decode_body(&message.body)?;
            let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
                return Ok(false);
            };
            if member.active.player.runtime.network_identity == Some(packet.identity) {
                return self.peer_stackable(local, pvf, packet, sender);
            }
            if !self.combat.battle.receive_apc_item(sender, packet, now)? {
                return Ok(false);
            }
            if let Some(a) = self.combat.battle.apcs.iter_mut().find(|a| a.identity() == packet.identity) {
                a.install_item_summon(pvf, &mut self.summons, member.seat, now)?;
                if let Some((user, index, data)) = a.take_item_circle() {
                    member.permit_circle(user, a.team, index, data);
                }
            }
            return Ok(true);
        }
        if (message.kind, message.opcode) == (2, HP_DAMAGE) {
            let p = HpDamagePacket::decode_body(&message.body)?;
            let position=std::iter::once(&local.player).chain(self.others.iter().map(|m|&m.active.player))
                .find(|a|a.runtime.network_identity==Some(p.target)).map(|a|a.runtime.position())
                .or_else(||self.combat.battle.apcs.iter().find(|a|a.identity()==p.target).map(|a|a.player.runtime.position()))
                .or_else(||self.combat.battle.monsters.iter().find(|m|m.identity()==p.target).map(|m|m.position()));
            let mut native=self.combat.battle.receive_native_damage(sender,&p,&mut local.player,self.world.collision_map())?;
            if native.is_none() {
                for member in &mut self.others {
                    native=self.combat.battle.receive_native_damage(sender,&p,&mut member.active.player,self.world.collision_map())?;
                    if native.is_some() {break;}
                }
            }
            if let Some(accepted)=native {
                if accepted && let Some(position)=position {
                    let own=self.combat.battle.damage_owner(p.attacker,&local.player);
                    let r=&mut local.player.runtime;
                    self.impacts.numbers.hit(p,position,own,r.network_identity,&mut r.damage,&self.world,now);
                }
                return Ok(accepted);
            }
            ensure!(
                f32::from_bits(p.contact_x_bits).is_finite(),
                "invalid damage coordinate"
            );
            if !self.others.iter().any(|m| m.active.actor_id == sender) {
                return Ok(false);
            }
            if let Some(a)=self.combat.battle.apcs.iter().find(|a|a.identity()==p.target){
                let position=a.player.runtime.position();
                let (before, height) = (a.player.runtime.hp.value, a.player.runtime.height);
                if !self.combat.battle.receive_damage(sender,p,self.world.collision_map())?{return Ok(false);}
                local.player.receive_priest_damage(&p, position)?;
                if before > 0 && p.hp == 0 && p.applied > 0 {
                    local.player.object_kill(p.attacker, position, height);
                }
                let own=self.combat.battle.damage_owner(p.attacker,&local.player);
                let r=&mut local.player.runtime;
                self.impacts.numbers.hit(p,position,own,r.network_identity,&mut r.damage,&self.world,now);
                return Ok(true);
            }
            if let Some(m) = self
                .combat
                .battle
                .monsters
                .iter()
                .find(|m| m.identity() == p.target)
            {
                let position = m.position();
                let (before_hit, maximum, height) = (m.hp, m.max_hp(), m.hit_height());
                let now = local.player.runtime.resources.now_ms;
                let players = std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m| &mut m.active.player));
                if !self.combat.battle.receive_monster_damage(
                    sender, p, self.world.collision_map(), players, now,
                )? {
                    return Ok(false);
                }
                if before_hit > 0 && p.hp == 0 && p.applied > 0 {
                    local.player.object_kill(p.attacker, position, height);
                }
                let own = self.combat.battle.damage_owner(p.attacker, &local.player);
                let r = &mut local.player.runtime;
                self.impacts.numbers.hit(
                    p,
                    position,
                    own,
                    r.network_identity,
                    &mut r.damage,
                    &self.world,
                    now,
                );
                self.complete_equipment_hit(local, pvf, &p, before_hit, maximum)?;
                return Ok(true);
            }
        }
        if (message.kind, message.opcode) == (2, HIT) {
            let p = HitPacket::decode_body(&message.body)?;
            if p.attacker[0] == CREATURE_NETWORK {
                return self.receive_creature_hit(sender, &p, now);
            }
            if let Some(index) = self.others.iter().position(|m| m.active.actor_id == sender
                && m.mark_contacts.get(&p.attacker).is_some_and(Option::is_some))
            {
                return self.receive_mark_hit(local, index, p, pvf);
            }
            if let Some(result)=self.combat.battle.receive_native_contact(sender,&p,&mut local.player,self.world.collision_map(),now)? {return Ok(result)}
            for member in &mut self.others {
                if let Some(result)=self.combat.battle.receive_native_contact(sender,&p,&mut member.active.player,self.world.collision_map(),now)? {return Ok(result)}
            }
            if let Some(i) = self.others.iter().position(|m| m.active.actor_id == sender
                && m.circles.iter().any(|c| c.identity() == Some(p.attacker))) {
                return self.receive_circle_hit(local, i, p, now);
            }
            if self.pvp.is_none()
                && !matches!(p.attacker[0], 0x111 | 0x211)
                && let Some(traps) = &mut self.world.traps
                && let Some(accepted) = self.combat.battle.receive_map_device_hit(
                    sender,
                    &mut local.player,
                    self.others.iter_mut().map(|m| &mut m.active.player.objects),
                    &mut traps.world,
                    &p,
                )?
            {
                if accepted && p.target[0] == MAP_OBJECT_NETWORK
                    && let Some(host) = self.others.iter_mut().find(|m| m.active.actor_id == sender)
                {
                    traps.world.route_map_children(host.seat, &mut host.active.player.objects);
                }
                return Ok(accepted);
            }
            if p.target[0] == MAP_OBJECT_NETWORK {
                let Some(traps) = &mut self.world.traps else {
                    return Ok(false);
                };
                let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender)
                else {
                    return Ok(false);
                };
                if p.attacker[0]==0x211 {
                    return self.combat.battle.receive_room_trap_hit(sender,&mut traps.world,&p,now);
                }
                let accepted = self.combat.battle.receive_map_hit(
                    &mut member.active.player,
                    &mut traps.world,
                    &p,
                )?;
                // 受击与投射物创建可能连续到达。生成者属于房主席位，与击中机关的成员无关。
                if accepted && let Some(host) = self.others.iter_mut()
                    .find(|m| m.active.actor_id == self.combat.battle.host_actor())
                {
                    traps.world.route_map_children(host.seat, &mut host.active.player.objects);
                }
                return Ok(accepted);
            }
            // 6B83A0 的油迹是非活动受体。先按发起席验证攻击，再由油迹所在的角色表负责点燃。
            if !matches!(p.target[0], 0x111 | 0x211)
                && let Some(i) = self.others.iter().position(|m| m.active.actor_id == sender)
            {
                let (before, rest) = self.others.split_at_mut(i);
                let (member, after) = rest.split_first_mut().unwrap();
                let owner = before.iter_mut().chain(after)
                    .find(|m| passive_network(m.seat) == p.target[0])
                    .map_or(&mut local.player, |m| &mut m.active.player);
                if let Some(accepted) = self.combat.battle.receive_oil_hit(
                    sender, &p, &mut member.active.player, Some(owner),
                ) {
                    return Ok(accepted);
                }
            }
            // 944736 先识别精灵的 +268。怪物创建的精灵也会被 has_object 命中。
            if self.pvp.is_none() && p.target[0] == 0x111
                && let Some(i) = self.others.iter().position(|m| m.active.actor_id == sender)
                && let Some(result) = self.receive_fairy_hit(local, i, &p, pvf)?
            {
                return Ok(result);
            }
            // 51D914 的受体控制席先于攻击者归属。场地攻击可能登记在 MAP、玩家或 APC 表中。
            if !matches!(p.attacker[0], 0x111 | 0x211)
                && let Some(i) = self.others.iter().position(|m| m.active.actor_id == sender)
                && let Some(result) = self.receive_field_hit(local, i, &p, pvf)?
            {
                return Ok(result);
            }
            // has_object 同时包含 APC。先按角色组合身份查找受体，避免由怪物分支拒收。
            if let Some(accepted) = self.receive_actor_area(local, sender, &p, now)? {
                return Ok(accepted);
            }
            // 75DB6E、75DD1C 的 13 取怪物控制席而非施放席。非本次抛出的目标仍由原入口处理。
            if self.pvp.is_none() && p.attacker[0]==0x111 && p.target[0]!=0x111
                && let Some(actor)=std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m|&mut m.active.player))
                    .find(|a|a.runtime.network_identity==Some(p.attacker)&&a.smasher_throwing(p.target))
            {
                return self.combat.battle.receive_smasher_hit(actor,sender,&p);
            }
            // 6408DE 由怪物控制者发起的场地攻击，独立物件可能属于本机或另一席位。
            if self.combat.battle.has_object(p.target)
                && let Some(owner) = std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m| &mut m.active.player))
                    .find(|owner| owner.objects.instances.iter().any(|o| {
                        o.local_identity() == p.attacker && o.target_controls_contact(p.target)
                    }))
            {
                let accepted = self.combat.battle.receive_area_hit(sender, owner, &p)?;
                if accepted {
                    self.dispatch_equipment_hits(local, pvf, self.outgoing.len())?;
                }
                return Ok(accepted);
            }
            // 即时物件只绑定下一次 13，先消费 15 的身份，再走普通 APC 的空间碰撞。
            if self
                .combat
                .battle
                .apcs
                .iter()
                .any(|a| a.identity() == p.target)
                && self.others.iter().any(|m| {
                    m.active.actor_id == sender
                        && m.pending_attack
                            .as_ref()
                            .is_some_and(|o| o.identity == p.attacker)
                })
            {
                return self.receive_hit(sender, &message.body, local, pvf);
            }
            if let Some(result)=self.receive_apc_hit(local,sender,&p,now)?{return Ok(result);}
            if self.combat.battle.has_object(p.attacker) || self.combat.battle.has_object(p.target)
            {
                let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
                    return Ok(false);
                };
                if m.pending_attack
                    .as_ref()
                    .is_some_and(|o| o.identity == p.attacker)
                {
                    let o = m.pending_attack.take().unwrap();
                    if o.target != p.target {
                        return Ok(false);
                    }
                    let Some((o, p)) =
                        self.combat
                            .battle
                            .immediate_hit(pvf, &mut m.active.player, o, Some(p), Some(&local.player))?
                    else {
                        return Ok(false);
                    };
                    if !p.stuck {
                        self.impacts.numbers.remember(&o);
                    }
                    return Ok(true);
                }
                let accepted = self.combat.battle.receive_hit(&mut m.active.player, p)?;
                if accepted && let Some(seat) = self.local_seat {
                    self.combat.battle.send_palm_hits(&mut m.active.player,&mut local.player.objects,passive_network(seat),now,&mut self.outgoing)?;
                    m.active.player.objects.send_contact_children(local.actor_id, passive_network(seat),
                        &mut local.player.objects, now, &mut self.outgoing)?;
                }
                return Ok(accepted);
            }
            return self.receive_hit(sender, &message.body, local, pvf);
        }
        if (message.kind, message.opcode) == (2, EQUIPMENT_STATUS) {
            return self.receive_equipment_status(
                sender,
                EquipmentStatusPacket::decode_body(&message.body)?,
                local,
            );
        }
        if (message.kind, message.opcode) == (2, EQUIPMENT_EFFECT) {
            return self.receive_equipment(
                sender,
                EquipmentEffectPacket::decode_body(&message.body)?,
                local,
                pvf,
            );
        }
        if message.kind == 2 && matches!(message.opcode, CREATE_MONSTER | CREATE_APC | SEND_MESSAGE)
        {
            let Some(member_index) = self.others.iter().position(|m| m.active.actor_id == sender) else {
                return Ok(false);
            };
            let member=&self.others[member_index];
            let owner = member
                .active
                .player
                .runtime
                .network_identity
                .context("missing summon owner")?;
            let now = local.player.runtime.resources.now_ms;
            if message.opcode == SEND_MESSAGE {
                let p = SummonCommandPacket::decode(&message.body)?;
                if matches!(p.command, dnf_protocol::peer::SummonCommand::Etc { .. })
                    || matches!(p.command,dnf_protocol::peer::SummonCommand::Attack(_)) && self.combat.battle.monsters.iter().any(|m|m.identity()==p.target) {
                    return Ok(self.combat.battle.receive_ai_command(sender, p, now));
                }
                return self.summons.receive_command(pvf, owner, p, now);
            }
            if message.opcode == CREATE_APC && message.body.len() == MAP_APC_BODY {
                let p = MapApcPacket::decode(&message.body)?;
                if self.combat.cleared || self.summons.occupied([APC_NETWORK, p.uid]) {
                    return Ok(false);
                }
                let Some(traps) = &self.world.traps else {return Ok(false)};
                return self.combat.battle.receive_map_apc(
                    sender, &traps.world, &self.world.collision_map, p, now,
                );
            }
            if message.opcode == SUMMON_MONSTER {
                let batch = SummonPacket::decode_body(&message.body)?;
                if batch.monsters.iter().any(|m| {
                    self.summons.occupied(m.identity) || self.character_uses_identity(local, m.identity)
                }) {
                    return Ok(false);
                }
                // 72C7D0 空中变异不经过 48024。用同次 13 的登记检查状态、档位、落点和跳出参数。
                if (batch.source == owner || self.combat.battle.remote_apc(sender, batch.source).is_some())
                    && batch.monsters.iter().any(|m|dnf_game::jobs::player::PlayerCharacter::transformed_team(m.index,0).is_some() && m.action==1
                    && m.parameters.is_some_and(|v|v.skill_level!=0)){
                    if self.combat.cleared||batch.monsters.iter().any(|m|self.combat.battle.has_object(m.identity)){return Ok(false);}
                    let p=SummonActorPacket::decode(message.opcode,&message.body)?;
                    let team = effect_team(self.pvp.as_ref(), &member.active.player.runtime)?;
                    let member=&mut self.others[member_index];
                    if let Some(a) = self.combat.battle.remote_apc(sender, batch.source) {
                        if a.unsummoning() || !a.player.receive_transform_jump(
                            pvf, &mut self.summons, p, member.seat, a.team, now)? {
                            return Ok(false);
                        }
                        self.summons.0.last_mut().context("missing APC transformation")?.owner = owner;
                    } else if !member.active.player.receive_transform_jump(
                        pvf, &mut self.summons, p, member.seat, team, now)? {
                        return Ok(false);
                    }
                    self.update_auras(local,pvf,now)?;
                    return Ok(true);
                }
                // 0x16 既可来自装备/ACT 的已登记召唤，也可由房间战斗控制者建立普通召唤。
                if batch.monsters.iter().any(|m|m.parameters.is_none())
                    || !self.summons.expects_creation(owner, batch.source)
                    || batch.monsters.iter().any(|m|m.index==60010 && m.factory_argument==3) {
                    if self.combat.cleared {
                        return Ok(false);
                    }
                    if let Some(accepted)=self.combat.battle.receive_apc_summon(pvf,&self.world.collision_map,&member.active.player,&batch,now)? {return Ok(accepted);}
                    if batch.source[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK {
                        let Some(traps) = &mut self.world.traps else { return Ok(false); };
                        return self.combat.battle.receive_map_summon(
                            pvf, &self.world.collision_map, &member.active.player,
                            &mut traps.world, batch, now,
                        );
                    }
                    return self.combat.battle.receive_summon(
                        pvf,
                        self.world.collision_map(),
                        &member.active.player,
                        batch,
                        now,
                    );
                }
            }
            let p = SummonActorPacket::decode(message.opcode, &message.body)?;
            if self.combat.battle.has_object(p.identity) {
                return Ok(false);
            }
            let net = if message.opcode == CREATE_APC {
                APC_NETWORK
            } else {
                passive_network(member.seat)
            };
            ensure!(p.identity[0] == net, "summon network mismatch");
            if self.character_uses_identity(local, p.identity) {
                return Ok(false);
            }
            if message.opcode == CREATE_APC && p.source[0] == MAP_OBJECT_NETWORK {
                use dnf_game::character::equipment_effects::summon::SummonRequest;
                if sender != self.combat.battle.host_actor() || !self.combat.battle.accepts_map_apc(&p)
                    || self.summons.occupied(p.identity)
                    || !dnf_game::passive_object::ObjectDefinition::declares_map_apc(
                        pvf, &self.world.map, self.entry.room().context("missing MAP APC room")?.gates.len(), &p,
                    )?
                {
                    return Ok(false);
                }
                let req = SummonRequest {
                    owner, target: p.position.map(i32::from), right: p.right, kind: dnf_pvf::summon::Kind::Apc,
                    index: p.index.into(), level: p.level.into(), limit: 0, duration: p.options.duration,
                };
                if !self.summons.create_at(pvf, req, now, p.team.into(), false)? {
                    return Ok(false);
                }
                let s = self.summons.0.last_mut().context("missing MAP APC")?;
                s.map_source = true;
                s.bind_summon(passive_network(member.seat), true, p.source, p.options, [0; 2], None)?;
            }
            if let Some(a) = self.combat.battle.remote_apc(sender, p.source) {
                a.player.refresh_skill_delivery(&mut self.summons)?;
            } else {
                member.active.player.refresh_skill_delivery(&mut self.summons)?;
            }
            if !self.summons.receive_creation(pvf, owner, p, now)? {
                return Ok(false);
            }
            // 下一条 0x33 可以在同一轮收包中引用刚生成的对象。
            self.update_auras(local, pvf, now)?;
            return Ok(true);
        }
        let special_creation = if (message.kind, message.opcode) == (2, CREATE_PASSIVE_OBJECT) {
            let header = PassiveObjectHeader::decode(&message.body)?;
            // 944CEC → 610710 → 51F090 在同一场景登记。先查全房，避免消耗施法或创建许可后才发现重号。
            let retry = header.owner.filter(|_| matches!((header.moving, header.index), (true, 24014) | (false, 24033)))
                .map(|owner| (sender, owner, header.index));
            if self.summons.occupied(header.identity)
                || self.combat.battle.has_object(header.identity)
                || self.character_identity_reserved(local, header.identity, retry)
            {
                return Ok(false);
            }
            // 宠物的 15h 沿用创建角色的席位。通过全房查重后才允许消耗已登记的技能创建请求。
            // 886349、886470 从主人创建，仍需先核对 05h 授予的本次创建数。
            if self.pvp.is_none() && matches!(header.index,60020|60022|60023|60026) && !header.moving {
                return self.receive_creature_object(pvf,sender,&message,now);
            }
            if let Some([CREATURE_NETWORK, owner]) = header.owner {
                if self.pvp.is_some() || owner != sender || !self.others.iter().any(|m|
                    m.active.actor_id == sender && passive_network(m.seat) == header.identity[0]) {
                    return Ok(false);
                }
                return self.receive_creature_object(pvf, sender, &message, now);
            }
            // 4FA3A0 的空附加区可与职业物件同号。先核对本席域、父物件和已经登记的创建声明，
            // 避免把 8332 的 ACT 派生物交给 600580 的角色蓄力参数读取器。
            if !header.moving && header.secondary == [u16::MAX, 0]
                && header.identity[1] != u16::MAX
                && header.owner.is_some_and(|id| id != header.identity && id[0] == header.identity[0])
                && self.others.iter().any(|m| m.active.actor_id == sender && passive_network(m.seat) == header.identity[0])
                && let Ok(p) = stationary!(0)
            {
                for m in &mut self.combat.battle.monsters {
                    if let Some(ok) = m.objects.receive_registered_child(pvf, &p, now)? {
                        return Ok(ok);
                    }
                }
            }
            // 4FA410 的 KEY 也可以直接声明职业同号的空附加区对象。必须匹配本人的脚本、等级和粒子路径。
            if !header.moving && header.secondary==[u16::MAX,0]
                && header.owner.is_some_and(|id|self.combat.battle.apcs.iter().any(|a|a.identity()==id
                    && a.ai.scripts.creates_object(header.index)))
                && let Ok(p)=stationary!(0)
            {
                return self.combat.battle.receive_apc_object(pvf,sender,local.player.runtime.resources.now_ms,None,Some(&p));
            }
            // 764543 的矛没有第二来源，必须保留完整 PTL。无效形态不能回落到普通 ACT 的直线物件。
            if header.index==dnf_game::jobs::player::SPEAR_OF_VICTORY && (!header.moving || header.owner.is_none() || header.secondary != [u16::MAX,0]) {
                return Ok(false);
            }
            // 76620C、778749 的符咒和式神以施放者为父，预警、落雷和白虎球以各自场地对象为父。
            if dnf_game::passive_object::priest_field_object(&header,&message.body) {
                let Some(m)=self.others.iter_mut().find(|m|m.active.actor_id==sender) else{return Ok(false)};
                let p=&mut m.active.player;
                if header.owner!=p.runtime.network_identity && !p.objects.owns_field_parent(&header) {
                    return self.combat.battle.receive_apc_priest_field(sender,&message.body,now);
                }
                if header.moving {return p.receive_baekho(&message.body,m.seat,now);}
                return p.receive_priest_field(&message.body,m.seat,now);
            }
            if matches!(header.index,24014..=24018) {
                let Some(m)=self.others.iter_mut().find(|m|m.active.actor_id==sender) else{return Ok(false)};
                let now=local.player.runtime.resources.now_ms;
                let Some((owner,seat))=m.attack_owner(&mut self.combat.battle,header.owner) else{return Ok(false)};
                return owner.receive_exorcist_weapon(&message.body,seat,now);
            }
            // 70FC1D、683F56 和 717EEF 都保持原施法者身份。APC 的控制角色只提供发送席。
            if (header.moving && matches!(header.index, 22240 | 22241 | 22260 | 22261))
                || (header.index == 48012 && stationary!(31)
                    .is_ok_and(|p| p.data[..2] == 22206u16.to_le_bytes()))
            {
                let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else { return Ok(false) };
                if header.owner != m.active.player.runtime.network_identity {
                    return self.combat.battle.receive_apc_launcher_bomb(sender, &message.body);
                }
                return m.active.player.receive_launcher_bomb(&message.body, m.seat);
            }
            // 829224 等由下级精灵控制席发送，法师仍是 15 的第一归属。48012 的落雷延续相同控制席。
            if let Some(source @ [0x111, actor]) = header.owner
                && actor != sender
                && (matches!(header.index,30550..=30552|23019)
                    || header.index==48012 && stationary!(41)
                        .is_ok_and(|p| p.data[..2] == 23019u16.to_le_bytes()))
                && self.others.iter().any(|m|m.active.actor_id==sender && passive_network(m.seat)==header.identity[0])
                && let Some(owner) = std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m| &mut m.active.player))
                    .find(|p|p.runtime.network_identity==Some(source))
            {
                if header.index == 23019 {
                    let Ok(p) = WarningChild::decode(&message.body) else {return Ok(false)};
                    return owner.receive_source_warning_child(&p,now);
                }
                return self.combat.battle.receive_sacrifice_creation(sender, owner, &message.body);
            }
            // 05 和 15 可能在同一轮收包，校验附加区前重读实际召唤者的当前技能等级与装备。
            if matches!(header.index,30553|30555|48012) && let Some(owner)=header.owner
                && let Some(m)=self.combat.battle.monsters.iter_mut().find(|m|m.identity()==owner) {
                m.refresh_contract_attack(std::iter::once(&local.player).chain(self.others.iter().map(|m|&m.active.player)));
            }
            // 7F41E9 的四个字节是 30555 的附加区，直接来源为精灵王。
            if header.index==30555 {
                let Ok(packet)=stationary!(4) else{return Ok(false)};
                return self.combat.battle.receive_king_laser(sender,&packet,now);
            }
            // 6CBE6D、6CBEB9 的子包带有比例尾部，先完整解码，避免普通 PTL 或反射分支拒绝该尾部。
            if let Ok(packet) = WarningChild::decode(&message.body) {
                let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
                    return Ok(false);
                };
                let player = &mut member.active.player;
                if header.identity[0] != passive_network(member.seat)
                    || header.secondary != [u16::MAX, 0]
                {
                    return Ok(false);
                }
                if let Some(owner) = header.owner {
                    if self.combat.battle.apcs.iter().any(|a|a.identity()==owner || a.player.objects.has_warning_owner(owner)) {
                        return self.combat.battle.receive_apc_source_warning_child(sender, &packet, now);
                    }
                    if self.combat.battle.monsters.iter().any(|m| {
                        m.identity() == owner || m.objects.has_warning_owner(owner)
                    }) {
                        return self.combat.battle.receive_monster_warning_child(sender, &packet, now);
                    }
                }
                return player.receive_source_warning_child(&packet, now);
            }
            // 82823C 的 15h 有固定伤害比例，先按创建者和本房登记过的 PTL 核对，不能当成施法者本人的职业物件。
            if header.moving && let Some(owner) = header.owner
                && let Some(result) = self.combat.battle.receive_wisp_light(sender, owner, &message.body, now,
                    std::iter::once(&local.player).chain(self.others.iter().map(|m| &m.active.player)),
                    self.world.traps.as_ref().map(|t| &t.world))? {
                return Ok(result);
            }
            if header.moving && header.owner.is_some_and(|owner| self.combat.battle.expects_reflection(owner))
                && self.combat.battle.receive_reflection(sender, &message.body, now)? {
                return Ok(true);
            }
            if header.index == SUMMON_CIRCLE
                && header.owner.is_some_and(|id| id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK)
            {
                let Some(traps) = &self.world.traps else { return Ok(false); };
                let p = stationary!(10)?;
                return self.combat.battle.receive_generator_circle(pvf, &traps.world, sender, &p, now);
            }
            if header.index == SUMMON_CIRCLE
                && self.combat.battle.monsters.iter().any(|m| Some(m.identity()) == header.owner)
            {
                if let Ok(p)=stationary!(10) {
                    return self.combat.battle.receive_native_monster_circle(pvf,sender,&p,now);
                }
                let (p, data) = SummonCircleData::decode(&message.body)?;
                return self.combat.battle.receive_monster_circle(pvf, sender, &p, data, now);
            }
            if let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender)
                && let Some(circle) = m.circles.iter_mut().find(|c|
                    header.index == c.index() && header.owner == c.owner()) {
                return Ok(circle.create(&message.body));
            }
            if let Some(member)=self.others.iter_mut().find(|m|m.active.actor_id==sender)
                && member.active.player.receive_throw(pvf,&message.body,member.seat,now)? {return Ok(true);}
            if !header.moving && dnf_game::jobs::gunner::gseries_stationary_object(header.index)
                && let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender)
            {
                if header.owner != member.active.player.runtime.network_identity {
                    return self.combat.battle.receive_apc_gseries(sender, &message.body, now);
                }
                return member.active.player.receive_gseries_stationary(&message.body, member.seat, now);
            }
            if !header.moving && header.index==22225 {
                let Ok(p)=stationary!(8) else{return Ok(false)};
                return self.combat.battle.receive_tempester_missile(sender,&p,now);
            }
            if !header.moving && header.index==22226 {
                let Ok(p)=stationary!(0) else{return Ok(false)};
                return self.combat.battle.receive_air_explosion(sender,&p,&mut local.player.particles,now);
            }
            if !header.moving && matches!(header.index,22222|22227|22257) {
                let Ok(p)=stationary!(4) else{return Ok(false)};
                return self.combat.battle.receive_air_explosion(sender,&p,&mut local.player.particles,now);
            }
            if !header.moving && dnf_game::jobs::gunner::mechanic_air_object(header.index)
                && let Some(member)=self.others.iter_mut().find(|m|m.active.actor_id==sender) {
                if header.owner != member.active.player.runtime.network_identity {
                    return self.combat.battle.receive_apc_air(sender,&message.body,now);
                }
                return member.active.player.receive_mechanic_air(&message.body,member.seat,now);
            }
            // 7D3B5B 的 23064 来源为 60042。附加区只有大小，不能按角色技能直接接收。
            if !header.moving && header.index==23064 {
                let Ok(p)=stationary!(2) else{return Ok(false)};
                return self.combat.battle.receive_lantern_explosion(sender,&p,&mut local.player.particles,now);
            }
            // 7CD21F 的来源是召唤的机器人自身。
            if !header.moving && matches!(header.index,22214..=22216)
                && let Ok(p) = stationary!(4)
                && self.combat.battle.receive_rx78_explosion(sender,&p,&mut local.player.particles,now)?
            {
                return Ok(true);
            }
            // 6885C5 由施术者发送，5D50A9 则由被抛对象的控制席发送。两者归属同一施术者。
            if !header.moving && matches!(header.index,23048|23049) {
                let Some(seat)=self.others.iter().find(|m|m.active.actor_id==sender).map(|m|m.seat) else{return Ok(false)};
                let Some([0x111,caster])=header.owner else{return Ok(false)};
                if caster==local.actor_id {
                    let actors=self.pvp.as_ref().map_or_else(Vec::new,|pvp|
                        pvp.gravity_enemies(caster,self.others.iter().map(|m|&m.active)));
                    return self.combat.battle.receive_gravity_targets(&mut local.player,&actors,seat,&message.body,now);
                }
                let Some(i)=self.others.iter().position(|m|m.active.actor_id==caster) else{return Ok(false)};
                let (before,rest)=self.others.split_at_mut(i);
                let (owner,after)=rest.split_first_mut().unwrap();
                let actors=self.pvp.as_ref().map_or_else(Vec::new,|pvp|pvp.gravity_enemies(caster,
                    std::iter::once(&*local).chain(before.iter().chain(after.iter()).map(|m|&m.active))));
                return self.combat.battle.receive_gravity_targets(&mut owner.active.player,&actors,seat,&message.body,now);
            }
            // 75DE33 的 24031 固定 25 字节，受体按自己席位取号，施放者为原 05 的职业状态所有者。
            if !header.moving && header.index==24031 {
                let Ok(packet)=stationary!(25) else{return Ok(false)};
                let Some(i)=self.others.iter().position(|m|m.active.actor_id==sender&&passive_network(m.seat)==header.identity[0]) else{return Ok(false)};
                let Some(owner)=header.owner else{return Ok(false)};
                let seat=self.others[i].seat;
                if (packet.parameter as u32>>16)==0x111 {
                    let players=std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m|&mut m.active.player));
                    return self.combat.battle.receive_smasher_character(players,seat,packet,now);
                }
                let Some(source)=std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m|&mut m.active.player))
                    .find(|p|p.runtime.network_identity==Some(owner))else{return Ok(false)};
                return self.combat.battle.receive_smasher_body(source,seat,packet,now);
            }
            // 736B01 由被击飞者发送 15，归属和攻击表仍取已确认此次 13 的攻击角色。
            if !header.moving && header.index==23029 && self.pvp.is_some() {
                let Some(i)=self.others.iter().position(|m|m.active.actor_id==sender && passive_network(m.seat)==header.identity[0]) else{return Ok(false)};
                let (before,rest)=self.others.split_at_mut(i);
                let (victim,after)=rest.split_first_mut().unwrap();
                let Some(owner)=header.owner else{return Ok(false)};
                let Some(source)=std::iter::once(&mut local.player).chain(before.iter_mut().chain(after).map(|m|&mut m.active.player))
                    .find(|p|p.runtime.network_identity==Some(owner)) else{return Ok(false)};
                return source.receive_palm_body(&victim.active.player,header.identity[0],&message.body,now);
            }
            if !header.moving && header.index==23029 {
                let Some(seat)=self.others.iter().find(|m|m.active.actor_id==sender).map(|m|m.seat) else{return Ok(false)};
                let Some(owner)=header.owner else{return Ok(false)};
                let Some(source)=std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m|&mut m.active.player))
                    .find(|p|p.runtime.network_identity==Some(owner)) else{return Ok(false)};
                return self.combat.battle.receive_palm_hit(source,seat,&message.body,now);
            }
            // 6E0675 与 69B030 共用受体席分配和 13h 登记。角色直击的 15h 没有附加字节。
            if !header.moving && header.index==21009 {
                let Some(owner)=header.owner else{return Ok(false)};
                if !self.others.iter().any(|m|m.active.actor_id==sender && passive_network(m.seat)==header.identity[0]){
                    return Ok(false);
                }
                let p=stationary!(0)?;
                let Some(actor)=std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m|&mut m.active.player))
                    .chain(self.combat.battle.apcs.iter_mut().map(|a|&mut a.player))
                    .find(|a|a.runtime.network_identity==Some(owner)) else{return Ok(false)};
                return actor.objects.receive_body_contact(sender,&p,now);
            }
            // 69B030 的发送端是目标控制者，15 的归属仍可指向另一个队员。
            if !header.moving && let Ok(p) = stationary!(4)
                && let Some(owner) = p.owner
                && self.others.iter().any(|m| m.active.actor_id == sender && passive_network(m.seat) == p.identity[0])
                && let Some(a) = std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m| &mut m.active.player))
                    .chain(self.combat.battle.apcs.iter_mut().map(|a| &mut a.player))
                    .find(|a| a.runtime.network_identity == Some(owner))
                && a.objects.receive_contact_child(sender, &p, now)?
            {
                return Ok(true);
            }
            // 4FA610 的职业物件允许附加参数。光电鳗的蓄力 WORD 和人偶的创建参数
            // 应交由原施法者按技能表复核，不能落到只读直线运动的 ObjectMessage::Create。
            matches!(header.index,22234..=22236) ||
            !header.moving
                || dnf_game::jobs::player::PlayerCharacter::accepts_moving_payload(&header, &message.body)?
        } else {
            false
        };
        // APC 与玩家共享 111 域，先解析目标的控制席位，不能用异常来源替代发送者。
        if let Some((identity, effect)) = match (message.kind, message.opcode) {
            (2, INPUT_SHAKE) => {
                Some((InputShakePacket::decode_body(&message.body)?.identity, None))
            }
            (1, ADD_ATTACK_ACTIVE_STATUS) => {
                let packet = AddAttackActiveStatusPacket::decode_body(&message.body)?;
                Some((packet.identity, Some(packet)))
            }
            _ => None,
        } && identity != [0x111, sender]
        {
            let Some(a) = self.combat.battle.remote_apc(sender, identity) else {
                return Ok(false);
            };
            let res = &mut a.player.runtime.resources;
            if let Some(packet) = effect {
                return Ok(res.motions.attack.add_active_status(packet));
            }
            res.statuses.shake();
            return Ok(true);
        }
        let status = if (message.kind, message.opcode) == (1, SET_ACTIVE_STATUS) {
            let packet = ActiveStatusPacket::decode_body(&message.body)?;
            if let Some(applied)=self.combat.battle.receive_void_status(sender,&packet,
                std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m|&mut m.active.player)))? {
                return Ok(applied);
            }
            if let Some(applied) = self.combat.battle.receive_champion_status(sender, &packet,
                std::iter::once(&mut local.player).chain(self.others.iter_mut().map(|m|&mut m.active.player)))? {
                return Ok(applied);
            }
            if packet.target != [0x111, sender] {
                if packet.target[0] == 0x111 {
                    let source = self.status_source(local, &packet)?;
                    let Some(a) = self.combat.battle.remote_apc(sender, packet.target) else {
                        return Ok(false);
                    };
                    return a.player.runtime.receive_active_status(&packet, source);
                }
                let source = self.status_source(local, &packet)?;
                return self.combat.battle.receive_monster_status(
                    pvf,
                    sender,
                    &packet,
                    source,
                    local.player.runtime.resources.now_ms,
                );
            }
            let source = self.status_source(local, &packet)?;
            Some((packet, source))
        } else {
            None
        };
        if (message.kind, message.opcode) == (2, DUNGEON_SCORE) {
            let delta = ScorePacket::parse(&message.body)?;
            return Ok(!self.combat.cleared && self.combat.battle.receive_score(sender, delta));
        }
        let Some(member_index) = self.others.iter().position(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        // 6A7F7F、760BA2。怪物控制者确认击杀，受体也可能是其他席的 APC。
        let effect = ((message.kind, message.opcode) == (2, CHANGE_SKILL_EFFECT))
            .then(|| message.body.read_skill_effect()).transpose()?;
        if let Some(p) = effect.and_then(|e| e.fixed::<0>())
            && p.skill == dnf_game::jobs::player::PlayerCharacter::NIRVANA_KILL
            && let Some(actor)=std::iter::once(&mut local.player)
                .chain(self.others.iter_mut().map(|m|&mut m.active.player))
                .chain(self.combat.battle.apcs.iter_mut().map(|a|&mut a.player))
                .find(|p0|p0.runtime.network_identity==Some(p.identity)&&p0.is_priest())
        {
            if !self.combat.battle.monsters.iter_mut().any(|m|m.accept_nirvana_kill(sender,p.identity)){
                return Ok(false);
            }
            return Ok(actor.nirvana_kill()?.is_some());
        }
        // 75FE62 按转移通知里的攻击所有者取落雷坐标，不能借用受体或施法者坐标。
        let shared_target = effect.and_then(dnf_game::jobs::player::PlayerCharacter::protection_attack_owner)
            .and_then(|id| {
                self.others.iter().find(|m|m.active.player.runtime.network_identity==Some(id)).map(|m|m.active.player.runtime.position())
                    .or_else(||self.combat.battle.monsters.iter().find(|m|m.identity()==id).map(|m|m.position()))
                    .or_else(||self.combat.battle.apcs.iter().find(|m|m.identity()==id).map(|m|m.player.runtime.position()))
            });
        let reported_dead = self.confirmed_death(self.others[member_index].seat);
        let member = &mut self.others[member_index];
        let player = &mut member.active.player;
        let identity = player
            .runtime
            .network_identity
            .context("missing remote identity")?;
        let owner = identity;
        match (message.kind, message.opcode) {
            (2, PAUSE_OBJECT) => {
                let packet = PauseObjectPacket::decode_body(&message.body)?;
                let now = local.player.runtime.resources.now_ms;
                return self.combat.battle.receive_pause(sender, player, &packet, now);
            }
            (2, CHANGE_SKILL_EFFECT) => {
                return self.combat.battle.receive_remote_skill_effect(
                    sender, member.seat, player, &mut local.player, effect.context("missing skill effect")?, shared_target, now,
                );
            }
            (2, INPUT_SHAKE) => {
                let packet = InputShakePacket::decode_body(&message.body)?;
                ensure!(packet.identity == identity, "shake ownership mismatch");
                player.runtime.resources.statuses.shake();
                return Ok(true);
            }
            (1, SET_ACTIVE_STATUS) => {
                let (packet, source) = status.context("missing active status")?;
                return player.runtime.receive_active_status(&packet, source);
            }
            (1, ADD_ATTACK_ACTIVE_STATUS) => {
                let packet = AddAttackActiveStatusPacket::decode_body(&message.body)?;
                ensure!(
                    packet.identity == identity,
                    "attack status ownership mismatch"
                );
                return Ok(player
                    .runtime
                    .resources
                    .motions
                    .attack
                    .add_active_status(packet));
            }
            (2, HP_DAMAGE) => {
                let packet = HpDamagePacket::decode_body(&message.body)?;
                let maximum = player.runtime.attributes.integer("[hp max]")?;
                ensure!(
                    packet.target == identity
                        && packet.hp >= 0
                        && packet.hp <= maximum,
                    "invalid damage target or HP"
                );
                if (reported_dead && packet.hp > 0)
                    || (packet.hp == 0 && player.revival_protected(now))
                    || self.pvp.as_ref().is_some_and(|p| (player.runtime.hp.dead && packet.hp > 0)
                        || (packet.hp == 0 && p.reviving(sender, now)))
                {
                    return Ok(false);
                }
                if player.runtime.hp.value > 0 && packet.hp == 0 && packet.applied > 0 {
                    local.player.object_kill(packet.attacker, player.runtime.position(), player.runtime.height);
                }
                player.runtime.assign_hp(packet.hp, true);
                player.runtime.damage.labels.received_damage(now, &packet, maximum);
                member.damage_report = Some(packet);
                player.runtime.record_damage_report(packet)?;
                if self.pvp.is_some() {
                    if Some(packet.attacker) == local.player.runtime.network_identity {
                        local.player.receive_priest_damage(&packet, player.runtime.position())?;
                    }
                    self.complete_equipment_hit(
                        local, pvf, &packet, packet.hp.saturating_add(packet.applied), maximum,
                    )?;
                }
            }
            (2, DECREASE_DURABILITY) => {
                let packet = DurabilityPacket::decode_body(&message.body)?;
                ensure!(packet.identity == identity, "wear ownership mismatch");
                if member
                    .details
                    .decrease_durability(packet.slot)
                    .context("invalid remote durability")?
                {
                    member.active.install_details(
                        pvf,
                        &member.view.character,
                        &member.details,
                        true,
                    )?;
                }
            }
            (1 | 2, DO_BEHAVIOR) => {
                let p = BehaviorPacket::decode_body(&message.body)?;
                ensure!(
                    (p.trigger == u16::MAX) == (message.kind == 2),
                    "invalid ACT delivery type"
                );
                if p.source[0] == 0x211 {
                    if self.combat.battle.receive_monster_behavior_in_room(sender, &p, local.player.runtime.resources.now_ms, &local.player.objects)? {
                        return Ok(true);
                    }
                    return Ok(self.combat.battle.receive_wind(sender, &p, &local.player, local.player.runtime.resources.now_ms));
                }
                if self.combat.battle.receive_monster_behavior_in_room(sender, &p, local.player.runtime.resources.now_ms, &local.player.objects)? {
                    return Ok(true);
                }
                if let Some(accepted)=self.combat.battle.receive_apc_behavior(sender,&p,local.player.runtime.resources.now_ms)? {return Ok(accepted);}
                ensure!(
                    p.source[0] == passive_network(member.seat),
                    "ACT ownership mismatch"
                );
                // 普通 33 不保证早于 17 交付，已回收的席位物件不能再执行行为。
                if message.kind == 1 && !player.objects.instances.iter()
                    .any(|o| !o.dead && o.local_identity() == p.source)
                {
                    return Ok(false);
                }
                player
                    .objects
                    .receive_behavior(&p, local.player.runtime.resources.now_ms)?;
                // 顺序交付指令。后续的召唤阵、召唤消息或攻击通知必须能找到本次声明。
                if player.objects.directed.iter().any(|(_, _, c)| {
                    matches!(
                        c,
                        dnf_game::action::Command::SpawnSummon(_)
                            | dnf_game::action::Command::Message(_)
                    )
                }) {
                    self.apply_object_actions(local, pvf, local.player.runtime.resources.now_ms)?;
                }
            }
            (2, SET_PARTICLE) => {
                let p = SetParticlePacket::decode_body(&message.body)?;
                // 6BB93C 重新取怪物当前控制者。滚动 09h 仍引用发射时登记的双标识。
                if let Some(valid) = self.combat.battle.monster_projectile_sender(sender, p.identity) {
                    if !valid { return Ok(false); }
                } else {
                    ensure!(
                        p.identity[0] == passive_network(member.seat),
                        "particle ownership mismatch"
                    );
                }
                if let Some(m)=self.combat.battle.monsters.iter_mut().find(|m|m.objects.instances.iter().any(|o|o.local_identity()==p.identity)){
                    return m.objects.receive_monster_particle(&p,self.world.collision_map(),now);
                }
                if let Some(a)=self.combat.battle.apcs.iter_mut().find(|a|a.master==Some(sender)
                    && a.player.objects.instances.iter().any(|o|o.local_identity()==p.identity)) {
                    return a.player.objects.receive_monster_particle(&p,self.world.collision_map(),now);
                }
                // 6CB5A0 玩家物品投出的爆弹撞墙也要按场景核对停弹的 09h。
                return player.objects.receive_player_particle(&p, self.world.collision_map(), now);
            }
            (2, DESTROY_OBJECT)
                if self.summons.remove_circle(
                    identity,
                    removal.context("missing destroy packet")?,
                ) =>
            {
                return Ok(true);
            }
            // 带 PTL 的职业对象不会进入定点对象分支，须在通用对象解析之前检查附加参数。
            (2, CREATE_PASSIVE_OBJECT) if PassiveObjectHeader::decode(&message.body)
                .is_ok_and(|h| h.moving && dnf_game::jobs::swordman::moving_mastery_object(h.index)) => {
                let h=PassiveObjectHeader::decode(&message.body)?;
                // 5442A2 的原 KEY 也能发出同号 PTL，先按 APC 已登记的原粒子和空附加区核对。
                if h.owner!=Some(identity) && let Ok(p)=PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)
                    && p.data.is_empty() && self.combat.battle.apcs.iter().any(|a|a.identity()==p.owner && a.ai.scripts.creates_object(p.index)) {
                    return self.combat.battle.receive_apc_object(pvf,sender,now,Some(&p),None);
                }
                if h.owner==Some(identity) {
                    return player.receive_mastery_object(&message.body,member.seat,now);
                }
                return self.combat.battle.receive_apc_mastery(sender,&message.body,now);
            }
            (2, CREATE_PASSIVE_OBJECT) if StatusObjectPacket::stationary(&message.body) => {
                let header = PassiveObjectHeader::decode(&message.body)?;
                // 58ECC0 的装备鬼神与职业施放共用 OBJ，但由装备登记指定等级。
                if header.owner==Some(identity) && member.active.attack_instances.allows(
                    dnf_game::character::equipment_effects::attack::Activation::Object(header.index,header.parameter))
                    && let Ok(p)=stationary!(0) {
                    if p.identity[0]!=passive_network(member.seat) || p.identity[1]==u16::MAX || !p.direction.horizontal(){return Ok(false);}
                    player.registered_object(pvf,p.index,p.parameter,p.position.map(i32::from),p.direction.initial_right(),now,Some((p.identity[0],Some(p.identity[1]))))?;
                    return Ok(true);
                }
                if matches!(header.index, 42004 | 42006)
                    && let Ok((p, data)) = StationaryObjectPacket::<0>::decode_stationary_data(&message.body)
                    && matches!((p.index, data.len()), (42004, 51) | (42006, 42))
                {
                    let network = passive_network(member.seat);
                    if let Some(ok) = receive_contact_child(&mut player.objects, &mut self.combat.battle,
                        sender, |objects| objects.receive_reinforcement(&p, data, network, now))? {
                        return Ok(ok);
                    }
                }
                // 684E50、684FD0 两种旋转刀刃有不同附加区，定点子弹无附加区。
                use dnf_game::passive_object::{TWIN_BLADE, TWIN_TRACE, TWIN_JUMP_GUN};
                if matches!(u32::from(header.index), TWIN_BLADE..=TWIN_JUMP_GUN) {
                    macro_rules! twin_body {
                        ($len:literal) => {{
                            let Ok(p) = stationary!($len) else { return Ok(false) };
                            return member.receive_skill_object(&mut self.combat.battle,p,now);
                        }};
                    }
                    match u32::from(header.index) {
                        TWIN_BLADE => twin_body!(6),
                        TWIN_TRACE => twin_body!(7),
                        _ => twin_body!(0),
                    }
                }
                // 701259 → 4FA49B 的两份归属都是女枪，附加区由 603B60 消费。
                if matches!(header.index, 22263..=22268) {
                    let Some(owner) = header.owner else { return Ok(false) };
                    let Ok(p) = StationaryObjectPacket::<14>::decode_with_secondary(&message.body, owner) else { return Ok(false) };
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                // 67B3D8 按发射角色选择反坦克炮的爆炸，接收端再与源弹持有的 OBJ 比对。
                if header.index==22239 {
                    let Ok(p) = stationary!(4) else { return Ok(false) };
                    let Some((source, seat)) = member.attack_owner(&mut self.combat.battle, p.owner) else {
                        return Ok(false);
                    };
                    return source.receive_cannon_explosion(p, seat, now);
                }
                if matches!(header.index, 22218 | 22262) {
                    let Some(owner) = header.owner else { return Ok(false) };
                    let p = stationary!(36)?;
                    let Some((source, seat)) = member.attack_owner(&mut self.combat.battle, Some(owner)) else {
                        return Ok(false);
                    };
                    return source.receive_steyr_explosion(p, seat, now);
                }
                if header.index == 22213 {
                    let network = passive_network(member.seat);
                    // 676EBF、676F26 对地形、普通受体、强化受体分别发 2、4、30 字节。
                    let Ok((head, data)) = fixed_data() else {
                        return Ok(false);
                    };
                    macro_rules! receive_explosion {
                        ($n:literal) => {{
                            let p = head.fixed::<$n>(data)?;
                            receive_contact_child(&mut player.objects, &mut self.combat.battle,
                                sender, |objects| objects.receive_flame(&p, network, now))?
                        }};
                    }
                    if let Some(ok) = match data.len() {
                        2 => receive_explosion!(2),
                        4 => receive_explosion!(4),
                        30 => receive_explosion!(30),
                        _ => None,
                    } {
                        return Ok(ok);
                    }
                    // 22213 的三种附加区已逐一核对，缺少所属枪弹时不能继续按状态直击包读取。
                    return Ok(false);
                }
                if matches!(header.index,42003|42006) && let Ok(p)=stationary!(21) {
                    let network=passive_network(member.seat);
                    if let Some(ok) = receive_contact_child(&mut player.objects, &mut self.combat.battle,
                        sender, |objects| objects.receive_bullet_contact(&p,network,now))? {
                        return Ok(ok);
                    }
                }
                if let Ok(p)=stationary!(0)
                    && let Some(ok)=self.combat.battle.receive_device_creation(sender,
                        self.world.traps.as_mut().map(|t|&mut t.world),&mut player.objects,&p,now)? {return Ok(ok);}
                if let Ok(p)=stationary!(2) {
                    if let Some(ok)=self.combat.battle.receive_device_creation(sender,
                        self.world.traps.as_mut().map(|t|&mut t.world),&mut player.objects,&p,now)? {return Ok(ok);}
                    if let Some(ok)=player.receive_source_child(&p,member.seat,now)? {return Ok(ok);}
                    if let Some(ok)=self.combat.battle.receive_apc_source_child(sender,&p,now)? {return Ok(ok);}
                }
                if let Ok(p)=stationary!(4) {
                    if let Some(ok)=player.receive_source_child(&p,member.seat,now)? {return Ok(ok);}
                    if let Some(ok)=self.combat.battle.receive_apc_source_child(sender,&p,now)? {return Ok(ok);}
                }
                // 原怪物也会创建无附加数据的 21031 和 21032，只有玩家的九字节分支在此消费。
                if matches!(header.index, 21031 | 21032)
                    && let Ok(p) = stationary!(9)
                {
                    if header.owner == Some(identity) {
                        return player.receive_earth_break(p, member.seat);
                    }
                    return self.combat.battle.receive_apc_earth_break(sender, p);
                }
                if matches!(header.index,22229..=22233|22253) {
                    let Some((source, seat)) = member.attack_owner(&mut self.combat.battle, header.owner) else {
                        return Ok(false);
                    };
                    return source.receive_spitfire_stationary(&message.body, seat, now);
                }
                if matches!(header.index, 22278..=22281) {
                    if player.receive_emp_storm(&message.body, member.seat, now)? { return Ok(true); }
                    for a in self.combat.battle.apcs.iter_mut().filter(|a| a.master == Some(sender) && !a.unsummoning()) {
                        if a.player.receive_emp_storm(&message.body, member.seat, now)? { return Ok(true); }
                    }
                    return Ok(false);
                }
                if header.index == 22237 {
                    let p=stationary!(12)?;
                    let Some((source, seat)) = member.attack_owner(&mut self.combat.battle, header.owner) else {
                        return Ok(false);
                    };
                    return source.receive_extruder(p, seat);
                }
                if header.index == 22270 {
                    if header.owner == Some(identity) { return player.receive_ancient_trigger(&message.body, member.seat); }
                    return self.combat.battle.receive_apc_ancient_trigger(sender, &message.body);
                }
                if header.index == 22211 && header.owner == Some(identity) {
                    return player.receive_satellite(&message.body, member.seat);
                }
                // 7106EA、944FEC → 521B70。聚焦喷火器的第二标识必须是施放者，APC 仍经控制席校验。
                if header.index == dnf_game::jobs::gunner::BOOST_OBJECT {
                    let Some(owner) = header.owner else { return Ok(false) };
                    let Ok(p) = StationaryObjectPacket::<0>::decode_with_secondary(&message.body, owner)
                        else { return Ok(false) };
                    if owner == identity { return Ok(player.receive_stationary_attack(&p,member.seat)?.unwrap_or(false)); }
                    return self.combat.battle.receive_apc_object(pvf, sender, now, None, Some(&p));
                }
                if dnf_game::jobs::gunner::gunner_stationary_object(header.index) && header.owner == Some(identity) {
                    let p = stationary!(0)?;
                    return Ok(player.receive_stationary_attack(&p,member.seat)?.unwrap_or(false));
                }
                if matches!(header.index,21018|21019|21028) {
                    let Some((owner,seat))=member.attack_owner(&mut self.combat.battle,header.owner) else{return Ok(false)};
                    return owner.receive_venom_object(&message.body,seat);
                }
                if dnf_game::jobs::fighter::nen_object(header.index) {
                    if header.owner==Some(identity) || player.objects.owns_dragon_head(header.owner,false) {
                        return player.receive_nen_object(&message.body,member.seat);
                    }
                    return self.combat.battle.receive_apc_nen(sender,&message.body);
                }
                if header.index==46004 && header.owner==Some(identity) && header.secondary==[u16::MAX,0] {
                    let p=stationary!(2)?;
                    return self.combat.battle.receive_illusion_explosion(player,member.seat,p,now);
                }
                if dnf_game::jobs::player::PlayerCharacter::fighter_stationary(header.index)
                    && header.owner==Some(identity) && header.secondary==[u16::MAX,0] {
                    let p=stationary!(0)?;
                    return Ok(player.receive_stationary_attack(&p,member.seat)?.unwrap_or(false));
                }
                if header.index==48012 && header.secondary==[u16::MAX,0]
                    && let Ok(p)=stationary!(41) && p.data[..2]==24012u16.to_le_bytes() {
                    if p.owner==Some(identity) {return player.receive_revenge_warning(p,member.seat);}
                    return self.combat.battle.receive_apc_revenge_warning(sender, p);
                }
                if header.index==48012 && let Ok(p)=stationary!(129) {
                    if p.owner==Some(identity) {return player.receive_mage_warning(p,member.seat,now);}
                    return self.combat.battle.receive_apc_mage_warning(sender,p,now);
                }
                if matches!(header.index,23008|23016)
                    && let Some(ok)=self.combat.battle.receive_statue_jol(sender,&message.body,now)? {return Ok(ok);}
                if dnf_game::jobs::mage::stationary_spell_object(&header,&message.body) {
                    if header.owner==Some(identity) || dnf_game::jobs::mage::can_have_object_parent(header.index)
                        && player.objects.instances.iter().any(|o|o.network_identity()==header.owner) {
                        return player.receive_mage_stationary_body(&message.body,member.seat,now);
                    }
                    return self.combat.battle.receive_apc_mage_stationary(sender,&message.body,now);
                }
                if let Ok(p)=stationary!(0) {
                    if self.combat.battle.receive_native_child(pvf,sender,&p,now)?{return Ok(true);}
                }
                if header.index==40008 && header.owner.is_none() {
                    let p=stationary!(0)?;
                    return player.receive_fire_bomb(&p,member.seat,now);
                }
                if header.index==30310 {
                    let p=stationary!(28)?;
                    return self.combat.battle.receive_knight_ice(sender,&p,now);
                }
                if header.index==30311 {
                    let p=stationary!(0)?;
                    return self.combat.battle.receive_knight_thunder(sender,&p,now);
                }
                // 4FAA40 上位精灵的附加区在 24 字节预警头之后，接收席按当前原始攻击槽验算。
                if header.index == 48012
                    && header.owner.is_some_and(|owner| self.combat.battle.monsters.iter().any(|m| m.identity() == owner))
                    && self.combat.battle.receive_spirit_warning(pvf, sender, &message.body, self.world.collision_map(), now)?
                {
                    return Ok(true);
                }
                if header.index==22254 {
                    let Ok(p)=stationary!(20) else {return Ok(false)};
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                if header.index==dnf_game::jobs::fighter::BODY_OBJECT {
                    macro_rules! fighter_body {
                        ($n:literal) => {
                            if let Ok(p)=stationary!($n){
                                return member.receive_skill_object(&mut self.combat.battle,p,now);
                            }
                        };
                    }
                    fighter_body!(4);
                    fighter_body!(31);
                    fighter_body!(32);
                    let p=stationary!(23)?;
                    return self.combat.battle.receive_body_hit(player,member.seat,&p,self.world.collision_map(),now);
                }
                if header.owner == Some(identity) && (header.index == dnf_game::dungeon::battle::THROWN_BODY ||
                    u32::from(header.index) == dnf_game::passive_object::MAGIC_TARGET_WARNING && stationary!(0).is_ok()) {
                    if let Some(handled) = self.combat.battle.receive_thrown(player, member.seat, &message.body, self.world.collision_map(), now)? {
                        return Ok(handled);
                    }
                }
                // 63F1DA 的控制者可能是 APC。先以阵的完整网络号反查，再交给同一职业读取器。
                if header.index==48012 && let Some(source)=header.owner
                    && let Some(a)=self.combat.battle.apcs.iter_mut().find(|a|a.master==Some(sender)
                        && !a.acknowledged && !a.unsummoning() && !IsMyControlObject(&a.player.runtime)
                        && a.player.objects.instances.iter().any(|o|!o.dead&&o.definition.index==20040&&o.network_identity()==Some(source))){
                    return a.player.receive_mastery_object(&message.body,member.seat,now);
                }
                // 63F1DA 预警归属罗刹阵。角色层还要核对预警内容中的两个双标识。
                if header.index == 48012 && player.objects.instances.iter().any(|o|
                    !o.dead && o.definition.index == 20040 && Some(o.local_identity()) == header.owner)
                {
                    return player.receive_mastery_object(&message.body,member.seat,now);
                }
                use dnf_protocol::peer::SpitfireObject;
                if let Some(kind) = SpitfireObject::from_native(header.index) {
                    // 71844A、66881D 的载荷长度由创建模板决定，C4 还须核对 70AA53 的第二归属。
                    macro_rules! tactical_packet {
                        ($packet:expr) => {{
                            let p = $packet;
                            return member.receive_skill_object(&mut self.combat.battle,p,now);
                        }};
                    }
                    match kind {
                        SpitfireObject::C4Remote => {
                            let Ok(p) = StationaryObjectPacket::<{ dnf_protocol::peer::C4_DATA_SIZE }>::decode_with_secondary(
                                &message.body, header.secondary,
                            ) else { return Ok(false) };
                            tactical_packet!(p);
                        }
                        SpitfireObject::FlashMine => tactical_packet!(stationary!(18)?),
                        SpitfireObject::FlashExplosion => tactical_packet!(stationary!(4)?),
                        SpitfireObject::NielScope | SpitfireObject::NielHit =>
                            tactical_packet!(stationary!(10)?),
                    }
                }
                // 727056、66B584、66C048 由根角色创建，弹体尾部仅在锁定成功时带目标组合号。
                if matches!(header.index, G0_BODY | G0_MISSILE | G0_LASER) {
                    let (head, data) = fixed_data()?;
                    if head.owner != Some(identity) { return Ok(false); }
                    return match (head.index, data.len()) {
                        (G0_BODY, _) => player.receive_skill_object(head.fixed::<17>(data)?, member.seat, now),
                        (_, 9) => player.receive_skill_object(head.fixed::<9>(data)?, member.seat, now),
                        _ => player.receive_skill_object(head.fixed::<5>(data)?, member.seat, now),
                    };
                }
                // 71EE15…71EE4A 两个 WORD 和一个 BYTE 的 CNGaebolgPunch 创建数据。
                if header.index == dnf_protocol::peer::GAEBOLG_PUNCH {
                    let p = stationary!({ dnf_protocol::peer::GAEBOLG_DATA_SIZE })?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                if header.index == 21013 {
                    let p = stationary!(12)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                // 6E89A6 受体已消失时仅发送无直击的火焰爆炸前缀。
                if header.index == 21014 {
                    if let Ok(p) = stationary!(37) {
                        return member.receive_skill_object(&mut self.combat.battle,p,now);
                    }
                    let p = stationary!(18)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                if header.index == 21011 {
                    let p = stationary!(35)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                if header.index == 21021 {
                    let p = stationary!(3)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                // 655A60 读完排除列表之后，摔技强化还携带一个缩放 WORD。
                if header.index==21008 {
                    let (p,data)=StationaryObjectPacket::<0>::decode_stationary_data(&message.body)?;
                    if p.owner==Some(identity){return player.receive_spire(&p,data,member.seat);}
                    return self.combat.battle.receive_apc_spire(sender,&p,data);
                }
                if matches!(header.index,21001|21003|21012|21016|21017|21033|21034|21038|21039|21040) {
                    if let Ok((head, data)) = fixed_data() {
                        macro_rules! suplex_packet {
                            ($($n:literal),+) => {
                                match data.len() {
                                    $($n => return member.receive_skill_object(&mut self.combat.battle, head.fixed::<$n>(data)?, now),)+
                                    _ => {}
                                }
                            };
                        }
                        suplex_packet!(2, 4, 6, 8, 10, 12, 16, 21);
                    }
                }
                // 766022、76AA36、767A9A、778428。按创建者登记，同一控制席的 APC 拥有独立的技能状态。
                if matches!(header.index, 24009 | 24030 | 24033 | 24034) {
                    let Some((owner,seat))=member.attack_owner(&mut self.combat.battle,header.owner) else{return Ok(false)};
                    return owner.receive_exorcist_magic(&message.body,seat,now);
                }
                // 75BB55、7649E1 均以方向 4 发射无附加数据的定点物件，按原所有者分流。
                if matches!(header.index,24006|24024) {
                    let p=stationary!(0)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                // 7627CB 由落凤锤控制端创建，5F81D4 只读取一个 WORD。
                if header.index == 24001 {
                    let p = stationary!(2)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                // 7642FF、777F49、7645EF、7782E3 的静止物件附加字节数。
                if matches!(header.index, 24003 | 24004 | 24005 | 24023 | 24026 | 24027 | 24028 | 24032) {
                    macro_rules! priest_attack {
                        ($size:literal) => {{
                            let p = stationary!($size)?;
                            return member.receive_skill_object(&mut self.combat.battle,p,now);
                        }};
                    }
                    match header.index {
                        // 777DA4、778725 的定点物件没有 PTL，附加区为 16、10 字节。
                        24003 => priest_attack!(16),
                        24032 => priest_attack!(10),
                        24027 => priest_attack!(14),
                        24028 => priest_attack!(6),
                        24004 => priest_attack!(18),
                        24005 => priest_attack!(24),
                        24023 => priest_attack!(0),
                        _ => priest_attack!(14),
                    }
                }
                // 77478D 天启之珠固定 11 个 WORD 和 1 个 DWORD。控制席和 APC 各自核对归属。
                if header.index == 24029 {
                    let p = stationary!(26)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                // 5E0C2F、75F19F、76340E。幻影和追击沿技能实际次数读取，飓风共用同一归属校验。
                if matches!(header.index, 24007 | 24008 | 24025) {
                    if header.owner == Some(identity) {
                        return player.receive_monk_object(&message.body, member.seat, now);
                    }
                    return self.combat.battle.receive_apc_monk_object(sender, &message.body, now);
                }
                if matches!(header.index, 21024..=21027 | 24002) {
                    let p = stationary!(6)?;
                    return member.receive_skill_object(&mut self.combat.battle,p,now);
                }
                // 944CEE 按归属将同一批静止技能物件分给玩家和 APC。怪物墓碑仍交给战斗场景。
                if matches!(header.index,
                    20001..=20007 | 20009..=20018 | 20020..=20027 | 20029..=20036 |
                    20038..=20041 | 20043 | 20044 | 20047..=20059)
                {
                    if header.owner != Some(identity) {
                        if header.owner.is_some_and(|id|self.combat.battle.apcs.iter().any(|a|a.identity()==id)) {
                            return self.combat.battle.receive_apc_mastery(sender,&message.body,now);
                        }
                        // 怪物等来源未认领，继续按场景处理。
                    } else {
                        return player.receive_mastery_object(&message.body, member.seat, now);
                    }
                }
                if let Ok((p, data)) = SummonCircleData::decode(&message.body) {
                    ensure!(
                        p.identity[0] == passive_network(member.seat),
                        "circle ownership mismatch"
                    );
                    if data.options.flags[2] != 0 {
                        if p.owner != Some(identity) {
                            return self.combat.battle.receive_apc_skill_circle(
                                pvf, sender, &mut self.summons, &p, data, now);
                        }
                        if p.identity == identity
                            || self.summons.occupied(p.identity)
                            || !p.direction.horizontal()
                        {
                            return Ok(false);
                        }
                        // 7416FC 的技能施法声明先于 48024 到达，不能把已学技能等级当作装备触发。
                        let team = effect_team(self.pvp.as_ref(), &player.runtime)?;
                        if player.receive_skill_circle(pvf,&mut self.summons,&p,data,team,now)? {
                            return Ok(true);
                        }
                        if p.data[0]!=0 {return Ok(false);}
                        let Some((req, options)) =
                            member
                                .active
                                .attack_instances
                                .extra_summon(player, None, Some(data))
                        else {
                            return Ok(false);
                        };
                        let stats = player.runtime.attributes.primary_stats()?;
                        return self.summons.receive_skill_circle(
                            pvf, req, options, [stats[0], stats[1]], &p, data,
                            team,
                            local.player.runtime.resources.now_ms,
                        );
                    }
                    return self.summons.receive_circle(identity, &p, data);
                }
                // 46DD32、46DDA2 先核对装备声明，再安装预警。
                if let Ok(p) = stationary!(52) {
                    return player.objects.receive_attack_warning(
                        pvf,
                        &member.active.attack_instances,
                        identity,
                        passive_network(member.seat),
                        &p,
                        local.player.runtime.resources.now_ms,
                    );
                }
                if let Ok(p) = stationary!(127) {
                    if self.combat.battle.receive_monster_act_warning(pvf, sender, &p, now)? {
                        return Ok(true);
                    }
                    if let Some(owner)=p.owner && self.combat.battle.monsters.iter().any(|m|m.identity()==owner){
                        return self.combat.battle.receive_monster_creation(sender, owner, p.identity, &message, now, &local.player.objects);
                    }
                    return receive_warning(
                        &mut player.objects,
                        &mut member.equipment_objects,
                        identity,
                        member.seat,
                        pvf,
                        &p,
                        local.player.runtime.resources.now_ms,
                    );
                }
                if let Ok(p) = stationary!(24) {
                    if self.combat.battle.receive_monster_act_warning(pvf, sender, &p, now)? {
                        return Ok(true);
                    }
                    // 4FAA40 未携带 PTL 的怪物 ACT 预警只有 24 字节。按 33h 和本地声明核对后再分流原生预警。
                    if let Some(owner) = p.owner
                        && self.combat.battle.monsters.iter().any(|m| m.identity() == owner)
                        && self.combat.battle.receive_monster_creation(
                            sender, owner, p.identity, &message, now, &local.player.objects,
                        )?
                    {
                        return Ok(true);
                    }
                    if p.owner.is_some_and(|id| id[0] == MAP_OBJECT_NETWORK) {
                        if sender != self.combat.battle.host_actor() || p.identity[0] != passive_network(member.seat) {
                            return Ok(false);
                        }
                        let Some(traps) = &self.world.traps else {return Ok(false)};
                        // 地图 ACT 由 33h 预先登记创建请求。原生落雪管理者另从 MAP 行校验。
                        if player.objects.receive_act_warning(pvf, &p, now)? {
                            return Ok(true);
                        }
                        return traps.world.receive_snow_warning(pvf, &p, &mut player.objects, now);
                    }
                    if self.combat.battle.monsters.iter().any(|m|Some(m.identity())==p.owner ||m.objects.instances.iter().any(|o|Some(o.local_identity())==p.owner)){
                        return self.combat.battle.receive_monster_warning(pvf,sender,&p,self.world.collision_map(),now);
                    }
                    if p.parameter == 1
                        && player.objects.receive_attack_warning(
                            pvf,
                            &member.active.attack_instances,
                            identity,
                            passive_network(member.seat),
                            &p,
                            local.player.runtime.resources.now_ms,
                        )?
                    {
                        return Ok(true);
                    }
                    return receive_warning(
                        &mut player.objects,
                        &mut member.equipment_objects,
                        identity,
                        member.seat,
                        pvf,
                        &p,
                        local.player.runtime.resources.now_ms,
                    );
                }
                if let Ok(p) = stationary!(18) {
                    if let Some(result)=self.combat.battle.receive_native_temporary(sender,&p,now)? {return Ok(result);}
                }
                if let Ok(p) = stationary!(0) {
                    if let Some(result) = self.combat.battle.receive_azuriness(sender, &p, now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_ador_explosion(sender,&p,now)? {return Ok(result);}
                    if let Some(result) = self.combat.battle.receive_darksteel_object(sender,&p,now)? {return Ok(result);}
                    if let Some(result) = self.combat.battle.receive_vapor_object(sender, &p, now)? { return Ok(result); }
                    if matches!(p.index,51324..=51327) {
                        return self.combat.battle.receive_rune(sender, player, &p, now);
                    }
                    if p.index==30396{return self.combat.battle.receive_drake_slow(sender,player,&p,now);}
                    if let Some(result) = self.combat.battle.receive_drake_object(sender,&p,now)? {return Ok(result);}
                    if let Some(result) = self.combat.battle.receive_jungle_object(sender,&p,now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_overgrowth_object(sender, &p, now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_flower_gas(sender, &p, now)? { return Ok(result); }
                    // 角色与光之城主分身共用 48001 模式一。先按发送席的角色身份分流。
                    if let Some(blast) = &self.revival.blast
                        && let Some(result) = player.receive_revival_blast(blast, &p, member.seat, now)?
                    {
                        return Ok(result);
                    }
                    if let Some(result) = self.combat.battle.receive_lord_blast(sender, &p, now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_resurrection(sender, &p, now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_get_up(sender, &p, now)? { return Ok(result); }
                    if let Some(result)=self.combat.battle.receive_naias(sender,&p,now)? {return Ok(result);}
                    if let Some(result)=self.combat.battle.receive_fallen_sleep(sender,&p,now)? {return Ok(result);}
                    if matches!(p.index,20014|20015) && self.combat.battle.has_object(p.owner.unwrap_or([u16::MAX;2])){
                        return self.combat.battle.receive_tombstone(sender,&p,now);
                    }
                    // 6CB520 等从实际弹体取派生模板。战斗层逐个核验仍在场的父对象和创建席。
                    if self.combat.battle.receive_followup(sender, &p, now)? {
                        return Ok(true);
                    }
                    // 由战斗层核对模板、原槽、位置和控制席，客户端不再维护另一份怪物编号表。
                    if self.combat.battle.receive_laser(sender, &p, self.world.collision_map(), now)? {
                        return Ok(true);
                    }
                    if let Some(result)=self.combat.battle.receive_last_child(pvf,sender,&p,now)?{return Ok(result);}
                    if let Some(result)=self.combat.battle.receive_impact(sender,&p,now)?{return Ok(result);}
                    if let Some(owner) = p.owner
                        && self.combat.battle.monsters.iter().any(|m| m.identity() == owner)
                    {
                        return self.combat.battle.receive_monster_creation(sender, owner, p.identity, &message, now, &local.player.objects);
                    }
                    // ACT 允许继承 APC 创建者。先交给已经登记 CREATE 的来源，不能误当作另一次 KEY。
                    if self.combat.battle.apcs.iter().any(|a|a.player.objects.awaits_child(&p))
                        && let Some(ok)=self.combat.battle.receive_apc_child(pvf,sender,&p,now)? {return Ok(ok);}
                    if self.combat.battle.apcs.iter().any(|a|Some(a.identity())==p.owner){
                        return self.combat.battle.receive_apc_object(pvf,sender,now,None,Some(&p));
                    }
                    if let Some(accepted)=self.combat.battle.receive_apc_child(pvf,sender,&p,now)? {return Ok(accepted);}
                    if p.owner.is_some_and(|id|id[0]==MAP_OBJECT_NETWORK)
                        && p.identity[0]==passive_network(member.seat) && sender==self.combat.battle.host_actor()
                        && let Some(traps)=&mut self.world.traps{
                        if let Some(accepted) = traps.world.receive_factory_child(pvf, &p, &mut player.objects, now)? {
                            return Ok(accepted);
                        }
                        traps.world.expect_device_child(&p,member.seat,&mut player.objects)?;
                    }
                    if p.owner != Some(identity) || player.objects.awaits_child(&p) {
                        ensure!(
                            p.identity[0] == passive_network(member.seat),
                            "child ownership mismatch"
                        );
                        return player.objects.receive_child(
                            pvf,
                            &p,
                            local.player.runtime.resources.now_ms,
                        );
                    }
                    ensure!(
                        p.owner == Some(identity)
                            && p.direction.horizontal()
                            && p.identity[0] == passive_network(member.seat),
                        "equipment object ownership mismatch"
                    );
                    let Some(n) = member.equipment_objects.iter().position(|e| {
                        e.mode == 0
                            && e.particle.is_empty()
                            && e.index == u32::from(p.index)
                            && e.level == p.parameter
                    }) else {
                        return Ok(false);
                    };
                    let effect = member.equipment_objects.remove(n);
                    let position = p.position.map(i32::from);
                    let d = dnf_game::passive_object::ObjectDefinition::load(pvf, effect.index)?;
                    player.objects.create_equipment_stationary(
                        d.into(),
                        position,
                        p.direction.initial_right(),
                        effect.level,
                        local.player.runtime.resources.now_ms,
                        Some((p.identity[0], Some(p.identity[1]))),
                    )?;
                    return Ok(true);
                }
                let (p, direction) = StatusObjectPacket::decode_directed(&message.body)?;
                if p.identity[0] == passive_network(member.seat)
                    && self.combat.battle.eye_death_contact(&p, direction.initial_right())
                {
                    return Ok(true);
                }
                ensure!(direction.initial_right() || self.combat.battle.timed_fire_contact(&p), "invalid status direction");
                use dnf_game::character::active_status::StatusAttack;
                // 2D 反伤、追加与原生元素对象都不得跨席指定观察者或队友。
                if p.target[0]==0x111 && p.owner==Some(identity) && p.target!=identity
                    && let Some(duel)=&self.pvp
                    && (StatusAttack::equipment(p.index)
                        || member.active.attack_instances.allows(dnf_game::character::equipment_effects::attack::Activation::Element(p.index,p.parameter)))
                    && (!duel.info.enemies(sender,p.target[1]) || !duel.hittable(p.target[1],now)) {
                    return Ok(false);
                }
                // 58E0B0 使用相同的 6BE920 包体。登记表、来源、网络号及接触坐标都必须一致。
                if p.owner==Some(identity) && member.active.attack_instances.allows(
                    dnf_game::character::equipment_effects::attack::Activation::Element(p.index,p.parameter)) {
                    if p.identity[0]!=passive_network(member.seat) || p.identity[1]==u16::MAX
                        || member.pending_attack.is_some() || p.target==identity || !p.keep_damage_reaction
                        || p.position!=p.contact[..3] {return Ok(false);}
                    member.pending_attack=Some(p);
                    return Ok(true);
                }
                // 527FDF 的 48011 仍由受体控制席报告，继续检查席位、反应位及目标身份。
                if StatusAttack::native(p.index) && !StatusAttack::stone_expiration(&p) {
                    if p.identity[0]!=passive_network(member.seat) || self.combat.battle.native_contact_source(sender,&p).is_none(){return Ok(false);}
                    member.pending_native_right=direction.initial_right();
                    member.pending_attack=Some(p);
                    return Ok(true);
                }
                ensure!(
                    p.identity[0] == passive_network(member.seat)
                        && p.parameter >= 0
                        && p.keep_damage_reaction == StatusAttack::keep_damage_reaction(p.index),
                    "invalid status object parameters"
                );
                match p.index {
                    StatusAttack::REVENGE=>{
                        if member.pending_attack.is_some() || !self.combat.battle.accept_revenge(sender,player,&p){return Ok(false)}
                    }
                    id if StatusAttack::equipment(id) => {
                        let Some(index) = member
                            .expected_damage
                            .iter()
                            .position(|&e| e == (p.target, p.index, p.parameter))
                        else {
                            return Ok(false);
                        };
                        if p.owner != Some(identity) || member.pending_attack.is_some()
                            || (if id == StatusAttack::ABSOLUTE {
                                p.position != [0; 3]
                            } else {
                                p.position != p.contact[..3] || p.contact[3..] != [0; 3]
                            })
                        {
                            return Ok(false);
                        }
                        member.expected_damage.remove(index);
                    }
                    StatusAttack::STONE | StatusAttack::LIGHTNING
                        if self.combat.battle.has_object(p.target) =>
                    {
                        if self.combat.battle.remote_apc(sender, p.target).is_none()
                            && !self
                                .combat
                                .battle
                                .monsters
                                .iter()
                                .any(|m| m.identity() == p.target && m.master() == Some(sender))
                        {
                            return Ok(false);
                        }
                    }
                    StatusAttack::STONE | StatusAttack::LIGHTNING => {
                        ensure!(p.target == identity, "status object target mismatch")
                    }
                    StatusAttack::BURN => {
                        let burning = player
                            .runtime
                            .resources
                            .statuses
                            .get(dnf_game::character::active_status::ActiveStatus::Burn);
                        let mob_source = self.combat.battle.permits_monster_burn(sender, &p);
                        let mob_target = self
                            .combat
                            .battle
                            .monsters
                            .iter()
                            .find(|m| m.identity() == p.target);
                        let apc_target = self
                            .combat
                            .battle
                            .apcs
                            .iter()
                            .find(|a| a.identity() == p.target);
                        let mut permitted = self.combat.battle.permits_apc_burn(sender, &p);
                        let team = self.combat.battle.burn_player_team(sender);
                        for s in &burning.instances {
                            let Some(team) = team else { break };
                            if s.parameters[1] != p.parameter || p.target == identity {
                                continue;
                            }
                            let filter_team = s.parameters[2] != 0;
                            permitted |= if let Some(a) = apc_target {
                                !a.acknowledged
                                    && StatusAttack::Burn {
                                        damage: p.parameter,
                                        filter_team,
                                    }
                                    .affects(
                                        &player.runtime,
                                        &a.player.runtime,
                                        a.team == team,
                                    )?
                            } else if let Some(m) = mob_target {
                                m.burn_target(identity, player.runtime.position(), team, filter_team)
                            } else if self.war.is_some() {
                                p.target[0] == 0x111 && self.combat.battle.burn_player_team(p.target[1])
                                    .is_some_and(|target| !filter_team || target != team)
                            } else {
                                !filter_team
                            };
                        }
                        ensure!(mob_source || permitted, "unauthorized burn damage");
                    }
                    _ => return Ok(false),
                }
                // 6BE9D0 在创建时直接请求一次 13，单次绑定不能被下一次命中复用。
                member.pending_attack = Some(p);
            }
            (2, CREATE_PASSIVE_OBJECT) if special_creation => {
                let moving =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?;
                ensure!(
                    moving.identity[0] == passive_network(member.seat),
                    "particle ownership mismatch"
                );
                let now = local.player.runtime.resources.now_ms;
                if matches!(moving.index, 22234..=22236) {
                    // 661191 归属是队员，APC 也由同一发送席的实际来源对象表消费。
                    if let Some(a) = self.combat.battle.apcs.iter_mut().find(|a|
                        a.master == Some(sender) && !a.unsummoning()
                        && a.player.objects.instances.iter().any(|o| o.network_identity() == Some(moving.owner))) {
                        return a.player.receive_rose_projectile(moving, member.seat, now);
                    }
                    return player.receive_rose_projectile(moving, member.seat, now);
                }
                if moving.owner==identity && let Some(accepted)=player.receive_moving_skill(&moving,member.seat,now)? {
                    return Ok(accepted);
                }
                if moving.index==dnf_game::jobs::player::SPEAR_OF_VICTORY
                    || self.combat.battle.apcs.iter().any(|a|a.identity()==moving.owner) {
                    return self.combat.battle.receive_apc_object(pvf,sender,now,Some(&moving),None);
                }
                if self.combat.battle.monsters.iter().any(|m|m.identity()==moving.owner){
                    if let Some(result) = self.combat.battle.receive_flower_bug(sender,&moving,now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_braze_fireball(sender,&moving,now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_darksteel_moving(sender,&moving,now)? {return Ok(result);}
                    if let Some(result) = self.combat.battle.receive_vapor_bubble(sender,&moving,now)? { return Ok(result); }
                    if let Some(result) = self.combat.battle.receive_drake_chain(sender,&moving,now)? {return Ok(result);}
                    if let Some(result) = self.combat.battle.receive_tree_seed(sender,&moving,now)? { return Ok(result); }
                    if matches!(moving.index,22224|22256) {return self.combat.battle.receive_air_gun(sender,&moving,now);}
                    if moving.index==22016 {return self.combat.battle.receive_viper(sender,&moving,now);}
                    if let Some(result) = self.combat.battle.receive_huntress_moving(sender,&moving,now)? {return Ok(result);}
                    if let Some(result) = self.combat.battle.receive_overgrowth_moving(sender,&moving,now)? { return Ok(result); }
                    if self.combat.battle.receive_monster_creation(sender, moving.owner, moving.identity, &message, now, &local.player.objects)? {
                        return Ok(true);
                    }
                    return self.combat.battle.receive_native_throw(sender,&moving,self.world.collision_map(),now);
                }
                if moving.owner[0]==MAP_OBJECT_NETWORK && sender==self.combat.battle.host_actor()
                    && let Some(traps)=&mut self.world.traps
                    && traps.world.receive_device_motion(pvf,&moving,&mut player.objects,now)?{
                    return Ok(true);
                }
                if self.combat.battle.receive_monster_moving_child(pvf, sender, &moving, now)?
                    || player.objects.receive_moving_child(pvf, &moving, now)? {
                    return Ok(true);
                }
                if moving.data.is_empty() {
                    if moving.owner == identity {
                        for (i, effect) in member.equipment_objects.iter().enumerate() {
                            if player
                                .objects
                                .receive_equipment_particle(pvf, &moving, effect, now)?
                            {
                                member.equipment_objects.remove(i);
                                return Ok(true);
                            }
                        }
                    }
                    return Ok(false);
                }
                return Ok(false);
            }
            _ => {
                let battle = &mut self.combat.battle;
                let packet = if let Some(p) = state {
                    ObjectMessage::State(p)
                } else if let Some(id) = removal {
                    ObjectMessage::Destroy(id)
                } else {
                    let Some(packet) = ObjectMessage::decode(&message, self.combat.position, owner, |id| {
                        if id == owner {
                            member.motion
                        } else {
                            battle.motion(id).or_else(||player.objects.native_motion(id))
                                .or_else(|| self.war.as_ref()?.pending.motion(id))
                        }
                    })? else {return Ok(false)};
                    packet
                };
                // 91 已下发而本地尚未生成的怪物，只接收当前控制端的初始状态。
                let packet = if let Some(w) = &mut self.war
                    && w.live() && sender == battle.host_actor() && !battle.is_host()
                {
                    let Some(packet) = w.pending.defer(packet) else { return Ok(true) };
                    packet
                } else {
                    packet
                };
                let map = self.world.collision_map();
                return match packet {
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
                    p if battle.has_object(p.identity()) => {
                        // 5C5110 在同批后续直击前提交本机受抓姿态。先让 APC 校验发送方和试探身份。
                        let source = if let ObjectMessage::State(state) = &p {
                            battle.apcs.iter().position(|a| a.identity() == p.identity()
                                && a.player.peer_grab_request(state.state, &state.arguments)
                                    .is_some_and(|id| Some(id) == local.player.runtime.network_identity))
                        } else { None };
                        let applied = battle.receive_scene_object(sender, p, map, Some(local.player.runtime.resources.now_ms))?;
                        if applied && let Some(i) = source {
                            battle.apcs[i].player.sync_apc_grab(&mut local.player, map, Some(&mut self.outgoing))?;
                        }
                        Ok(applied)
                    }
                    // 频道 32 可能先于上一轮 0C 和死亡动作抵达，保护期内只屏蔽滞后的死亡同步。
                    ObjectMessage::State(p) if [p.network_id, p.object_id] == owner
                        && player.revival_protected(now)
                        && dnf_game::character::state::CharacterState::from_native(p.state.into())
                            == dnf_game::character::state::CharacterState::Dead => Ok(false),
                    ObjectMessage::Hp(p) if p.identity == owner && p.requested <= 0
                        && player.revival_protected(now) => Ok(false),
                    ObjectMessage::State(p) if [p.network_id, p.object_id] == owner && self.pvp.is_some() => {
                        use dnf_game::character::state::CharacterState::{self, Damage, Dead};
                        let state = CharacterState::from_native(p.state.into());
                        let duel = self.pvp.as_ref().unwrap();
                        if (player.runtime.hp.dead
                            && (GetState(&player.runtime.action) == Dead
                                || !matches!(state, Damage | Dead)))
                            || (duel.reviving(sender, now) && matches!(state, Damage | Dead))
                        {
                            return Ok(false);
                        }
                        let target = player.peer_grab_request(p.state, &p.arguments);
                        if let (Some(id), Some(duel)) = (target, &mut self.pvp)
                            && !duel.prepare_grab(&mut member.active, local, &p, id)
                        {
                            return Ok(false);
                        }
                        let source = &mut member.active.player;
                        let applied = source.receive_object(ObjectMessage::State(p), member.seat, map, &mut member.motion)?;
                        // 5C5110 立即安装状态九。同一聚合中后续的直击会读取这个受击姿态。
                        if applied && let Some(id) = target && Some(id) == local.player.runtime.network_identity {
                            let key = (u32::from(id[0]) << 16) | u32::from(id[1]);
                            source.sync_target_with(&mut local.player, key, map, Some(&mut self.outgoing))?;
                        }
                        Ok(applied)
                    }
                    ObjectMessage::Hp(p) if p.identity == owner && self.pvp.as_ref().is_some_and(|duel| {
                        (player.runtime.hp.dead && p.requested > 0)
                            || (p.requested <= 0 && duel.reviving(sender, now))
                    }) => Ok(false),
                    p if p.identity() == owner
                        || p.identity()[0] == passive_network(member.seat) =>
                    {
                        // 只接管物件表确认的投射物。定点对象的 17h 仍由原来的注销入口消费。
                        if self.combat.application.active
                            && let ObjectMessage::Destroy(id) = &p
                            && let Some(accepted) = player.objects.receive_projectile_removal(member.seat, *id) {
                            return Ok(accepted);
                        }
                        let applied = player.receive_object(p, member.seat, map, &mut member.motion)?;
                        if applied && !player.effects.skill_cutscenes.is_empty() {
                            self.skill_cutscene.collect(player);
                        }
                        Ok(applied)
                    }
                    p => battle.receive_scene_object(sender, p, map, None),
                };
            }
        }
        Ok(true)
    }
    /// 各角色的声音事件按 ActorId 定位并在本帧清空。
    pub fn member_audio(&mut self, audio: &mut crate::audio::SceneAudio) {
        for m in &mut self.others {
            audio.actor(m.active.actor_id.into(), &mut m.active.player);
        }
        for apc in self.combat.battle.apcs.iter_mut().filter(|a| !a.acknowledged) {
            // 494FAF → 7A2940 与普通玩家共用角色工厂，除脚步外还要消费角色和物件的技能声音。
            audio.actor(crate::audio::SceneAudio::apc_owner(apc.identity()), &mut apc.player);
        }
    }
    /// 离屏回放只观察已创建的远端执行器，同一成员必须同时满足动作、高度和技能条件。
    pub fn matches_members(&self, expected: &serde_json::Value) -> bool {
        #[cfg(test)]
        if !self.matches_fixture(expected) {
            return false;
        }
        if let Some(name) = expected["apc_status"].as_str()
            && !self.combat.battle.apcs.iter().any(|a| {
                a.player
                    .runtime
                    .resources
                    .statuses
                    .active()
                    .any(|(k, _)| k.name() == name)
                    == expected["present"].as_bool().unwrap_or(true)
            })
        {
            return false;
        }
        self.others
            .iter()
            .filter(|m| {
                let p = &m.active.player;
                let r = &p.runtime;
                expected["member_status_object"]
                    .as_u64()
                    .is_none_or(|v| m.last_status_object.map(u64::from) == Some(v))
                    && expected["member_damage"]
                        .as_bool()
                        .is_none_or(|v| v == m.damage_report.is_some())
                    && expected["member_status"].as_str().is_none_or(|name| {
                        r.resources.statuses.active().any(|(k, _)| k.name() == name)
                    })
                    && expected["member_hp"]
                        .as_i64()
                        .is_none_or(|hp| i64::from(r.hp.value) == hp)
                    && expected["member_durability"].as_u64().is_none_or(|value| {
                        m.details
                            .equipment
                            .iter()
                            .any(|i| i.slot == 9 && u64::from(i.durability) == value)
                    })
                    && expected["member_summon"].as_u64().is_none_or(|index| {
                        self.summons.0.iter().any(|s| {
                            Some(s.owner) == p.runtime.network_identity
                                && s.in_battle
                                && s.network.is_some()
                                && s.waiting.is_some()
                                && u64::from(s.index) == index
                        })
                    })
                    && expected["member_object"].as_u64().is_none_or(|index| {
                        p.objects
                            .instances
                            .iter()
                            .any(|o| !o.dead && u64::from(o.definition.index) == index)
                    })
                    && expected["member_state"]
                        .as_str()
                        .is_none_or(|v| v == format!("{:?}", GetState(&r.action)))
                    && expected["member_skill"].as_bool().is_none_or(|v| {
                        v == GetSkill(&r.skills, p.z_skill())
                            .is_some_and(|s| s.isInCoolTime(r.resources.now_ms))
                    })
                    && expected["member_airborne"]
                        .as_bool()
                        .is_none_or(|v| v == (GetZPos(r) > 0))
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
            "z_cooling":r.skills.skills.get(&p.z_skill()).is_some_and(|v|v.isInCoolTime(r.resources.now_ms)),
            "received_twin_objects":p.received_twin_objects().collect::<Vec<_>>(),
            "passive_object_states": Self::passive_object_states(p),
            "loaded_bullets":p.loaded_bullets(),
            "elemental_bullets": Self::elemental_bullets(p),
            "received_removals":p.objects.received_removals,"passive_objects":p.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
            "motion":r.resources.motions.current_path(),"position":r.position(),"facing":r.resources.facing,
            "worn":m.view.inspect_equipment(p),
            "statuses":r.resources.statuses.active().map(|(k,s)|(k.name(),&s.instances)).collect::<BTreeMap<_,_>>(),
            "status_layers":r.resources.statuses.layers().map(|layer|layer.path.as_str()).collect::<Vec<_>>(),
            "status_object":m.last_status_object,"damage_report":m.damage_report,"equipment":m.details.equipment,"velocity":r.physics.axes.map(|a|a.velocity),"mp":p.usage.mp.value,"hp":r.hp.value})
        }).collect()
    }
}

/// 48012 使用同一份登记表，只有通过完整头部和运动模板检查后才移除一条声明。
fn receive_warning<const N: usize>(
    world: &mut dnf_game::passive_object::ObjectWorld,
    pending: &mut Vec<dnf_pvf::equipment::PassiveObjectEffect>,
    identity: [u16; 2],
    seat: u8,
    pvf: &dnf_pvf::Archive,
    p: &StationaryObjectPacket<N>,
    now: i32,
) -> Result<bool> {
    ensure!(
        p.identity[0] == passive_network(seat),
        "warning ownership mismatch"
    );
    if world.receive_act_warning(pvf, p, now)? {
        return Ok(true);
    }
    ensure!(p.owner == Some(identity), "unregistered warning owner");
    let data = WarningData::header(&p.data)?;
    let mode = if N == 127 { 1 } else { 2 };
    let Some(n) = pending
        .iter()
        .position(|e| e.mode == mode && e.index == u32::from(data.index) && e.level == data.level)
    else {
        return Ok(false);
    };
    world.receive_equipment_warning(pvf, p, &pending[n], now)?;
    pending.remove(n);
    Ok(true)
}

#[cfg(test)]
include!("party_test.rs");
