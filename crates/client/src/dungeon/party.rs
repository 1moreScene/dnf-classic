//! 首房角色对象按频道座次安装，对等通知只交给发送座位的角色。
use super::*;
use dnf_protocol::{nudp::PeerMessage, party::Party, peer::*, player::PlayerData};
use std::collections::BTreeMap;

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

impl Member {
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

    /// 不持有本机角色的双席回放仍经过频道的全部穿戴与重验入口。
    #[cfg(test)]
    pub(crate) fn member_equipment(
        &mut self,
        assets: &mut Assets,
        details: dnf_protocol::player::CharacterDetails,
    ) -> Result<bool> {
        self.member_equipment_in_scene(assets, details, None)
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
        if member.details.same_equipment(&details) {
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
        let growth = r.attributes.grow_type;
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
        let mut departed = Vec::new();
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
        if previous != self.others.len() && self.combat.battle.is_host() && !self.combat.cleared {
            self.resume_deaths();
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
    /// 双进程测试只预置同一落石父对象。其行为、销毁、子对象都走正式收发。
    #[cfg(test)]
    pub(crate) fn fixture_object(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        send: bool,
    ) -> Result<()> {
        let (actor, seat) = if send {
            (local, self.local_seat.context("missing seat")?)
        } else {
            let member = self.others.first_mut().context("missing member")?;
            (&mut member.active, member.seat)
        };
        let r = &actor.player.runtime;
        let [x, y, _] = r.position();
        actor.player.objects.create_stationary(
            dnf_game::passive_object::ObjectDefinition::load(pvf, 8854)?.into(),
            [x, y, 3],
            true,
            4,
            r.resources.now_ms,
            (passive_network(seat), Some(5)),
        )?;
        Ok(())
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
        for msg in &self.outgoing[first..]{
            if let Some(e)=Self::device_event(msg){self.device_events.insert(e);}
        }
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
        // 抓取相对坐标可在帧间短暂低于地面。04 只发送可独立落位的姿态，
        // 不把临时值写入增量基准，下一有效帧仍与接收端的上一包比较。
        if dnf_game::physics::round_coordinate(motion.position[2]) >= 0 {
            motion.collect(&mut self.previous, now, &mut self.outgoing);
        }
        Ok(())
    }
    /// 回放只记录真正提交和通过接收校验的 MAP 状态 3 与子对象，避免取样时短命对象已消失。
    #[cfg(test)]
    fn device_event(message: &PeerMessage) -> Option<(u16, u16)> {
        match message.opcode {
            SET_STATE => {
                let p = SetStatePacket::decode_body(&message.body).ok()?;
                (p.network_id == MAP_OBJECT_NETWORK && p.state == 3).then_some((p.object_id, 0))
            }
            CREATE_PASSIVE_OBJECT => {
                let p = PassiveObjectHeader::decode(&message.body).ok()?;
                let [MAP_OBJECT_NETWORK, row] = p.owner? else {
                    return None;
                };
                Some((row, p.index))
            }
            _ => None,
        }
    }
    /// 719D1F 的装弹与 775568 的祝福在同一批状态中立即交付，不能等下一帧再结算。
    pub(super) fn deliver_party_effects(&mut self, local: &mut ActiveCharacter, sender: u16) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        loop {
            let mut party = std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active));
            let Some(owner) = party.find(|m| m.actor_id == sender) else { return Ok(()) };
            // 自身受益不入队。收到 05 或 1A 就先更新远端上限，否则同批 0C 会被旧上限截掉。
            if !owner.player.runtime.controlling {
                owner.projection.sync_maximum_bonus(&mut owner.player)?;
            }
            let Some((id, apply)) = owner.player.take_party_delivery(now) else { return Ok(()) };
            let mut party = std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active));
            let Some(target) = party.find(|m| m.player.runtime.network_identity == Some(id))
                else {
                    // 75D182 按完整 111h 身份找到友方 APC，场景中已召回的对象不再承接。
                    if let Some(apc) = self.combat.battle.apcs.iter_mut().find(|a|
                        !a.acknowledged && !a.unsummoning() && a.identity() == id) {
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
        if accepted && let Some(e) = event {
            self.device_events.insert(e);
        }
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
        if !self.ready() {
            return Ok(false);
        }
        if let Some(p) = &self.pvp {
            // 46、47、124 走频道，可能先于死者最后一组 NUDP 到达。其余角色仍沿用结果期输入门。
            let allowed = if p.confirmed_dead(sender) {
                matches!(message.opcode, MOTION | SET_STATE | SET_HP | HP_DAMAGE)
            } else {
                !p.observes(sender) && (!p.finished || matches!(message.opcode, MOTION | SET_STATE))
            };
            // 频道确认角色死亡后，已有召唤物仍可能在途。只放行既有受体，逐对象复核控制者。
            let summon_message = !allowed && !p.finished && p.confirmed_dead(sender)
                && match (message.kind, message.opcode) {
                    (2, DESTROY_OBJECT) => self.combat.battle.has_object(DestroyObjectPacket::decode_body(&message.body)?.0),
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
            let map_message = !allowed && !p.finished && sender == self.combat.battle.host_actor()
                && match (message.kind, message.opcode) {
                    (2, SET_MASTER) => true,
                    (2, SET_STATE) => SetStatePacket::decode_body(&message.body)?.network_id == MAP_OBJECT_NETWORK,
                    (2, CREATE_PASSIVE_OBJECT) => PassiveObjectHeader::decode(&message.body)?
                        .owner.is_some_and(|v| v[0] == MAP_OBJECT_NETWORK),
                    (2, DESTROY_OBJECT) => {
                        let id = DestroyObjectPacket::decode_body(&message.body)?.0;
                        id[0] == MAP_OBJECT_NETWORK || self.others.iter().any(|m| m.active.actor_id == sender
                            && m.active.player.objects.instances.iter().any(|o| o.local_identity() == id
                                && (o.fairy().is_some() || matches!(o.definition.index,48012|48045))))
                    }
                    _ => false,
                };
            if !allowed && !map_message && !summon_message {
                return Ok(false);
            }
        }
        // 5D9BDB 取受体控制者；原施法者仍保存在 15 的 owner。
        if (message.kind, message.opcode) == (2, CREATE_PASSIVE_OBJECT)
            && let Ok(p) = StationaryObjectPacket::<25>::decode_body(&message.body)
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
        if (message.kind,message.opcode)==(2,SET_STATE) {
            let p=SetStatePacket::decode_body(&message.body)?;
            if let Some(result)=self.combat.battle.receive_native_state(sender,&p,&mut local.player,self.world.collision_map())? {return Ok(result)}
            for member in &mut self.others {
                if let Some(result)=self.combat.battle.receive_native_state(sender,&p,&mut member.active.player,self.world.collision_map())? {return Ok(result)}
            }
        }
        // 4A5DD0(1) 允许已经被这枚飞行物命中的格挡者发出销毁。普通 17 仍走原控制权检查。
        if (message.kind, message.opcode) == (2, DESTROY_OBJECT)
            && let Some(target) = self.others.iter().find(|m| m.active.actor_id == sender)
                .and_then(|m| m.active.player.runtime.network_identity)
        {
            let id = DestroyObjectPacket::decode_body(&message.body)?.0;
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
        if (message.kind,message.opcode)==(2,DESTROY_OBJECT) {
            let id=DestroyObjectPacket::decode_body(&message.body)?.0;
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
                    let p = SetStatePacket::decode_body(&message.body)?;
                    if p.network_id == MAP_OBJECT_NETWORK {
                        self.combat.battle.receive_map_state(&mut traps.world, &p, now)?;
                        traps.world.route_map_children(host.seat, &mut host.active.player.objects);
                        return Ok(true);
                    }
                }
                (2, DESTROY_OBJECT) => {
                    let id = DestroyObjectPacket::decode_body(&message.body)?.0;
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
            // 944736 先识别精灵的 +268。怪物创建的精灵也会被 has_object 命中。
            if self.pvp.is_none() && p.target[0] == 0x111
                && let Some(i) = self.others.iter().position(|m| m.active.actor_id == sender)
                && let Some(result) = self.receive_fairy_hit(local, i, &p, pvf)?
            {
                return Ok(result);
            }
            // 51D914 的受体控制席先于普通攻击者归属。MAP 身份须指向本房登记的对应派生实例。
            let field = if p.attacker[0] == MAP_OBJECT_NETWORK {
                self.world.traps.as_ref().is_some_and(|t| t.world.instances.iter().any(|o| {
                    o.local_identity() == p.attacker && o.target_controlled_field()
                }))
            } else {
                // 61FD66 的创建者是 MAP 物件，子 15h 的实际身份在房主席位的被动对象表。
                let host = self.combat.battle.host_actor();
                self.local_seat.map(|seat| (seat, &*local)).into_iter()
                    .chain(self.others.iter().map(|m| (m.seat, &m.active)))
                    .find(|(seat, a)| a.actor_id == host && p.attacker[0] == passive_network(*seat))
                    .is_some_and(|(_, a)| a.player.objects.instances.iter().any(|o| {
                        o.local_identity() == p.attacker && o.target_controlled_field()
                    }))
            };
            if (field || self.combat.battle.has_object(p.target))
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
                    let team=self.pvp.as_ref().map(|p|p.team(sender)).transpose()?.unwrap_or(0);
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
            // 4FA410 的 KEY 也可以直接声明职业同号的空附加区对象。必须匹配本人的脚本、等级和粒子路径。
            if !header.moving && header.secondary==[u16::MAX,0]
                && header.owner.is_some_and(|id|self.combat.battle.apcs.iter().any(|a|a.identity()==id
                    && a.ai.scripts.creates_object(header.index)))
                && let Ok(p)=StationaryObjectPacket::<0>::decode_body(&message.body)
                && self.combat.battle.receive_apc_object(pvf,sender,local.player.runtime.resources.now_ms,None,Some(&p))? {
                return Ok(true);
            }
            // 764543 的矛没有第二来源，必须保留完整 PTL。无效形态不能回落到普通 ACT 的直线物件。
            if header.index==24022 && (!header.moving || header.owner.is_none() || header.secondary != [u16::MAX,0]) {
                return Ok(false);
            }
            // 76620C、778749 的符咒和式神以施放者为父，预警、落雷和白虎球以各自场地对象为父。
            if !header.moving && matches!(header.index,24010|24011|24013|24019|24020)
                || header.index==48012 && StationaryObjectPacket::<24>::decode_body(&message.body)
                    .is_ok_and(|p|p.data[..2]==24013u16.to_le_bytes())
                || header.moving && header.index==24021 {
                let Some(m)=self.others.iter_mut().find(|m|m.active.actor_id==sender) else{return Ok(false)};
                let p=&mut m.active.player;
                // 预警结束前落雷符可先退场，子落雷仍按预警登记的父物件交付。
                if header.owner!=p.runtime.network_identity
                    && !p.objects.instances.iter().any(|o|o.network_identity()==header.owner)
                    && !header.owner.is_some_and(|id|header.index==24013&&p.objects.has_warning_owner(id)) {
                    return self.combat.battle.receive_apc_priest_field(sender,&message.body,now);
                }
                if header.moving {return p.receive_baekho(&message.body,m.seat,now);}
                return p.receive_priest_field(&message.body,m.seat,now);
            }
            if matches!(header.index,24014..=24018) {
                let Some(m)=self.others.iter_mut().find(|m|m.active.actor_id==sender) else{return Ok(false)};
                let now=local.player.runtime.resources.now_ms;
                if header.owner==m.active.player.runtime.network_identity {
                    return m.active.player.receive_exorcist_weapon(&message.body,m.seat,now);
                }
                let Some(owner)=header.owner else {return Ok(false)};
                let Some(a)=self.combat.battle.remote_apc(sender,owner) else{return Ok(false)};
                return Ok(!a.unsummoning()&&a.player.receive_exorcist_weapon(&message.body,m.seat,now)?);
            }
            // 70FC1D、683F56 和 717EEF 都保持原施法者身份。APC 的控制角色只提供发送席。
            if (header.moving && matches!(header.index, 22240 | 22241 | 22260 | 22261))
                || (header.index == 48012 && StationaryObjectPacket::<31>::decode_body(&message.body)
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
                    || header.index==48012 && StationaryObjectPacket::<41>::decode_body(&message.body)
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
                let Ok(packet)=StationaryObjectPacket::<4>::decode_body(&message.body) else{return Ok(false)};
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
                let p = StationaryObjectPacket::<10>::decode_body(&message.body)?;
                return self.combat.battle.receive_generator_circle(pvf, &traps.world, sender, &p, now);
            }
            if header.index == SUMMON_CIRCLE
                && self.combat.battle.monsters.iter().any(|m| Some(m.identity()) == header.owner)
            {
                if let Ok(p)=StationaryObjectPacket::<10>::decode_body(&message.body) {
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
            if !header.moving && matches!(header.index, 22247 | 22249..=22252)
                && let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender)
            {
                if header.owner != member.active.player.runtime.network_identity {
                    return self.combat.battle.receive_apc_gseries(sender, &message.body, now);
                }
                return member.active.player.receive_gseries_stationary(&message.body, member.seat, now);
            }
            if !header.moving && header.index==22225 {
                let Ok(p)=StationaryObjectPacket::<8>::decode_body(&message.body) else{return Ok(false)};
                return self.combat.battle.receive_tempester_missile(sender,&p,now);
            }
            if !header.moving && header.index==22226 {
                let Ok(p)=StationaryObjectPacket::<0>::decode_body(&message.body) else{return Ok(false)};
                return self.combat.battle.receive_air_explosion(sender,&p,&mut local.player.particles,now);
            }
            if !header.moving && matches!(header.index,22222|22227|22257) {
                let Ok(p)=StationaryObjectPacket::<4>::decode_body(&message.body) else{return Ok(false)};
                return self.combat.battle.receive_air_explosion(sender,&p,&mut local.player.particles,now);
            }
            if !header.moving && matches!(header.index,22223|22255)
                && let Some(member)=self.others.iter_mut().find(|m|m.active.actor_id==sender) {
                if header.owner != member.active.player.runtime.network_identity {
                    return self.combat.battle.receive_apc_air(sender,&message.body,now);
                }
                return member.active.player.receive_mechanic_air(&message.body,member.seat,now);
            }
            // 7D3B5B 的 23064 来源为 60042。附加区只有大小，不能按角色技能直接接收。
            if !header.moving && header.index==23064 {
                let Ok(p)=StationaryObjectPacket::<2>::decode_body(&message.body) else{return Ok(false)};
                return self.combat.battle.receive_lantern_explosion(sender,&p,&mut local.player.particles,now);
            }
            // 7CD21F 的来源是召唤的机器人自身。
            if !header.moving && matches!(header.index,22214..=22216)
                && let Ok(p) = StationaryObjectPacket::<4>::decode_body(&message.body)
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
                let Ok(packet)=StationaryObjectPacket::<25>::decode_body(&message.body) else{return Ok(false)};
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
                let p=StationaryObjectPacket::<0>::decode_body(&message.body)?;
                let Some(actor)=std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m|&mut m.active.player))
                    .chain(self.combat.battle.apcs.iter_mut().map(|a|&mut a.player))
                    .find(|a|a.runtime.network_identity==Some(owner)) else{return Ok(false)};
                return actor.objects.receive_body_contact(sender,&p,now);
            }
            // 69B030 的发送端是目标控制者，15 的归属仍可指向另一个队员。
            if !header.moving && let Ok(p) = StationaryObjectPacket::<4>::decode_body(&message.body)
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
                || dnf_game::jobs::player::PlayerCharacter::fighter_following(header.index, header.owner, header.secondary)
                || (header.secondary == [u16::MAX, 0]
                    // 764543 的 24022 含 PTL 多轴块与 11 字节参数，须保留到职业入口复核。
                    && (dnf_game::jobs::swordman::moving_mastery_object(header.index) || matches!(header.index,22248|24022) || dnf_game::jobs::player::PlayerCharacter::fighter_moving(header.index)
                        // 6FED30 的手雷含附加区，玩家和 APC 必须同样走完整运动包。
                        || dnf_game::jobs::player::PlayerCharacter::napalm_moving(header.index)
                        || dnf_game::jobs::player::PlayerCharacter::grenade_moving(header.index)
                        || header.owner.is_some_and(|id| id[0] == APC_NETWORK)
                            && dnf_game::jobs::mage::moving_spell_object(header.index)
                        || PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?
                            .data.is_empty()))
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
        // 6A7F7F、760BA2。本次击杀由怪物控制者确认，1A 目标是符咒施放者，也可能是其他席的 APC。
        if (message.kind,message.opcode)==(2,CHANGE_SKILL_EFFECT)
            && let Ok(p)=SkillEffectPacket::<0>::decode_body(&message.body)
            && p.skill==38 && self.others.iter().any(|m|m.active.actor_id==sender)
            && let Some(actor)=std::iter::once(&mut local.player)
                .chain(self.others.iter_mut().map(|m|&mut m.active.player))
                .chain(self.combat.battle.apcs.iter_mut().map(|a|&mut a.player))
                .find(|p0|p0.runtime.network_identity==Some(p.identity)&&p0.skill_environment.job==4)
        {
            if !self.combat.battle.monsters.iter_mut().any(|m|m.accept_nirvana_kill(sender,p.identity)){
                return Ok(false);
            }
            return Ok(actor.nirvana_kill()?.is_some());
        }
        // 75FE62 按转移通知中的攻击所有者查找落雷坐标，避免借用受体或施法者坐标。
        let shared_target = if (message.kind,message.opcode) == (2,CHANGE_SKILL_EFFECT)
            && let Ok(p) = SkillEffectPacket::<21>::decode_body(&message.body) && p.skill == 20 {
            let id = [u16::from_le_bytes([p.data[12],p.data[13]]),u16::from_le_bytes([p.data[14],p.data[15]])];
            self.others.iter().find(|m|m.active.player.runtime.network_identity==Some(id)).map(|m|m.active.player.runtime.position())
                .or_else(||self.combat.battle.monsters.iter().find(|m|m.identity()==id).map(|m|m.position()))
                .or_else(||self.combat.battle.apcs.iter().find(|m|m.identity()==id).map(|m|m.player.runtime.position()))
        } else {None};
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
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
                if matches!(message.body.get(4),Some(1|5|41|49|66|88)) {
                    let source=[u16::from_le_bytes([message.body[0],message.body[1]]),
                        u16::from_le_bytes([message.body[2],message.body[3]])];
                    if source==identity && player.skill_environment.job==4 {
                        return player.receive_exorcist_effect(&message.body);
                    }
                    if source!=identity && let Some(a)=self.combat.battle.remote_apc(sender,source)
                        && !a.unsummoning() && a.player.skill_environment.job==4 {
                        return a.player.receive_exorcist_effect(&message.body);
                    }
                }
                if matches!(message.body.get(4),Some(20|22))
                    && let Some(receiver)=dnf_game::jobs::player::PlayerCharacter::protection_recipient(&message.body) {
                    let target = if receiver == identity {Some(&mut *player)} else {
                        self.combat.battle.remote_apc(sender,receiver)
                            .filter(|a|!a.unsummoning()).map(|a|&mut a.player)
                    };
                    if let Some(target) = target
                        && let Some(result)=target.receive_protection_event(&mut local.player,&message.body,|_|shared_target)? {
                        return Ok(result);
                    }
                }
                // 945CFC 用双标识查施法者，职业 4 才按祝福名单或 26 分段解读。
                if matches!(message.body.get(4),Some(24|25|26|45)) {
                    let source=[u16::from_le_bytes([message.body[0],message.body[1]]),
                        u16::from_le_bytes([message.body[2],message.body[3]])];
                    if source==identity && player.skill_environment.job==4 {
                        return player.receive_priest_blessing(&message.body);
                    }
                    if source!=identity && let Some(a)=self.combat.battle.remote_apc(sender,source)
                        && !a.unsummoning() && a.player.skill_environment.job==4 {
                        return a.player.receive_priest_blessing(&message.body);
                    }
                }
                // 7CF8E2…7CF905 只有空战机械的 1Ah 才以首字节传俯仰档，其他来源继续走各自的分派。
                if let Ok(p) = SkillEffectPacket::<0>::decode_body(&message.body)
                    && p.identity != identity && p.skill < 7
                    && self.combat.battle.receive_tempester_angle(sender, p)? {
                    return Ok(true);
                }
                // 708CAE 的七字节锁定通知只交给同一席位的施法者，不能转发到受体或 22269。
                if let Ok(p) = SkillEffectPacket::<7>::decode_body(&message.body) && p.skill == 96 {
                    if p.identity == identity {
                        return Ok(player.receive_g0_mark(p));
                    }
                    let Some(apc) = self.combat.battle.remote_apc(sender, p.identity) else {
                        return Ok(false);
                    };
                    return Ok(!apc.unsummoning() && apc.player.receive_g0_mark(p));
                }
                // 708B02 只允许真实的施放角色改变本轮射击序号，APC 仍须归属发送席位。
                if message.body.get(4) == Some(&69)
                    && let Ok((header, shots)) = SkillEffectPacket::<0>::decode_shot_numbers(&message.body)
                {
                    if header.identity == identity && player.skill_environment.job == 2 {
                        return Ok(player.receive_advanced_bullet(shots));
                    }
                    if let Some(apc) = self.combat.battle.remote_apc(sender, header.identity)
                        && apc.player.skill_environment.job == 2
                    {
                        return Ok(!apc.unsummoning() && apc.player.receive_advanced_bullet(shots));
                    }
                }
                // 717A25、718018 与其它职业重号。只在角色类型与附加区都符合时分派。
                if matches!(message.body.get(4),Some(43|50)) {
                    let decoded=if message.body[4]==50 {
                        SkillTargetPacket::decode_detonation(&message.body).map(|(p,at)|(p,Some(at)))
                    }else{SkillTargetPacket::decode_body(&message.body).map(|p|(p,None))};
                    if let Ok((p,point))=decoded {
                        if p.identity==identity {
                            if matches!(player.skill_environment.job, 2 | 5) {return Ok(player.receive_robot_command(p,point));}
                        }else if let Some(apc)=self.combat.battle.remote_apc(sender,p.identity)
                            && matches!(apc.player.skill_environment.job, 2 | 5) {
                            return Ok(!apc.unsummoning() && apc.player.receive_robot_command(p,point));
                        }
                    }
                }
                // 708C36 的 WORD 与法师空目标表同长，先解析真正施法者，法师仍由下方 4EA520 读取。
                if message.body.get(4)==Some(&28)
                    && let Ok(p)=SkillEffectPacket::<2>::decode_body(&message.body) {
                    if p.identity==identity {
                        if matches!(player.skill_environment.job, 2 | 5) {return player.receive_ez8_charge(p);}
                    } else if let Some(apc)=self.combat.battle.remote_apc(sender,p.identity)
                        && matches!(apc.player.skill_environment.job, 2 | 5) {
                        return Ok(!apc.unsummoning() && apc.player.receive_ez8_charge(p)?);
                    }
                }
                if let Ok(p) = SkillEffectPacket::<0>::decode_body(&message.body) && p.skill <= 3
                    && p.identity[0] == passive_network(member.seat) {
                    // 66FFD8 的 1A 来自子件本身。22270 使用同一长度和编号，要先分辨对象身份。
                    if p.skill == 2 {
                        if player.receive_gseries_charge(p.clone(), member.seat, now)? {
                            return Ok(true);
                        }
                        let battle = &mut self.combat.battle;
                        if let Some(owner) = battle.apcs.iter().find(|a| a.owns(p.identity)).map(|a| a.identity())
                            && let Some(apc) = battle.remote_apc(sender, owner)
                            && !apc.unsummoning()
                            && apc.player.receive_gseries_charge(p.clone(), member.seat, now)?
                        {
                            return Ok(true);
                        }
                    }
                    if player.objects.instances.iter().any(|o| !o.dead && o.definition.index == 22270
                        && o.network_identity() == Some(p.identity)) {
                        return player.receive_ancient_effect(p);
                    }
                    if self.combat.battle.receive_apc_ancient_effect(sender, p)? { return Ok(true); }
                }
                // 68898C 在 23050 创建前由 23047 发出空附加区，不能交给角色的同号通知。
                if let Ok(p)=SkillEffectPacket::<0>::decode_body(&message.body) && p.skill==0 {
                    if player.objects.instances.iter().any(|o|o.gravity_direct() && o.network_identity()==Some(p.identity)){
                        return player.receive_device_effect(&message.body);
                    }
                    if self.combat.battle.receive_apc_device_effect(sender,p.identity,&message.body)?{return Ok(true);}
                }
                // 6AF400 分派给式神自身。先按实际控制席的物件域查找对应角色和 APC。
                if let Ok(p) = SkillEffectPacket::<1>::decode_body(&message.body)
                    && p.skill <= 1 && p.identity[0] == passive_network(member.seat)
                {
                    let now = local.player.runtime.resources.now_ms;
                    if player.objects.receive_shikigami(p, now)?
                        || self.combat.battle.receive_apc_shikigami(sender, p, now)? { return Ok(true); }
                }
                // 694548、698F1A 由工厂或冰霜装置发送一个连按百分比，先匹配对象再解释单字节。
                if let Ok(p)=SkillEffectPacket::<1>::decode_body(&message.body) && p.skill==0 {
                    if player.objects.instances.iter().any(|o|matches!(o.definition.index,23063|23065)&&o.network_identity()==Some(p.identity)){
                        return player.receive_device_effect(&message.body);
                    }
                    if self.combat.battle.receive_apc_device_effect(sender,p.identity,&message.body)?{return Ok(true);}
                }
                // 693A61 的通知以电圈为来源，用 WORD 计数，与 692730 的 BYTE 计数区分。
                if message.body.get(4)==Some(&0) && let Ok(p)=dnf_protocol::peer::SkillTargetPacket::decode_body(&message.body) {
                    if player.objects.instances.iter().any(|o|o.fluore_circle() && o.network_identity()==Some(p.identity)){
                        return player.receive_device_effect(&message.body);
                    }
                    if self.combat.battle.receive_apc_device_effect(sender,p.identity,&message.body)?{return Ok(true);}
                }
                // 690CD1、690DD0 的 0/1 指向碰撞机。其他职业共用该编号，仅在物件身份相符时消费。
                if matches!(message.body.get(4),Some(0|1)) && let Ok(p)=dnf_protocol::peer::SkillTargetPacket::decode_byte_count(&message.body){
                    if player.objects.instances.iter().any(|o|o.definition.index==23054 && o.network_identity()==Some(p.identity)){
                        return player.receive_device_effect(&message.body);
                    }
                    if self.combat.battle.receive_apc_device_effect(sender,p.identity,&message.body)?{return Ok(true);}
                }
                // 742C78、73EA0A、73EA26 既可通知角色，也可通知该角色登记的炉体。
                if matches!(message.body.get(4),Some(104..=106)){
                    let id=[u16::from_le_bytes([message.body[0],message.body[1]]),u16::from_le_bytes([message.body[2],message.body[3]])];
                    if id==identity || player.objects.instances.iter().any(|o|o.definition.index==23056&&o.network_identity()==Some(id)) {
                        return player.receive_device_effect(&message.body);
                    }
                    return self.combat.battle.receive_apc_device_effect(sender,id,&message.body);
                }
                if message.body.get(4)==Some(&74) && let Ok(p)=SkillEffectPacket::<8>::decode_body(&message.body) {
                    if p.identity==identity {return Ok(player.receive_contrition(p));}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_contrition(p));
                }
                if message.body.get(4)==Some(&73) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body) {
                    if p.identity==identity {return Ok(player.receive_cannon_release(p));}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_cannon_release(p));
                }
                if message.body.get(4)==Some(&43) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body) {
                    return Ok(self.combat.battle.receive_doll_recall(sender,p));
                }
                if message.body.get(4)==Some(&0) && let Ok(p)=SkillEffectPacket::<8>::decode_body(&message.body) {
                    if let Some(o)=player.objects.instances.iter_mut().find(|o|o.definition.index==24022 && o.network_identity()==Some(p.identity)){
                        return Ok(o.receive_spear_target(p));
                    }
                    if self.combat.battle.receive_apc_spear(sender,p) {return Ok(true);}
                }
                if message.body.get(4)==Some(&0) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body) {
                    if let Some(o)=player.objects.instances.iter_mut().find(|o|o.definition.index==22237 && o.network_identity()==Some(p.identity)){
                        return Ok(o.receive_extruder_target(p));
                    }
                    if self.combat.battle.receive_apc_extruder(sender,p) {return Ok(true);}
                }
                if message.body.get(4)==Some(&2) && let Ok(p)=SkillEffectPacket::<5>::decode_body(&message.body)
                    && let Some(o)=player.objects.instances.iter_mut().find(|o|o.definition.index==21017 && o.network_identity()==Some(p.identity)){
                    return Ok(o.receive_typhoon(p));
                }
                if matches!(message.body.get(4),Some(18|88)) && let Ok(p)=SkillEffectPacket::<5>::decode_body(&message.body){
                    if p.identity==identity {return Ok(player.receive_fighter_grab(p));}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_fighter_grab(p));
                }
                if message.body.get(4)==Some(&78) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body){
                    if p.identity==identity {return player.receive_machine_jab(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_machine_jab(p)?);
                }
                if message.body.get(4)==Some(&92) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body){
                    if p.identity==identity {return player.receive_mantle(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_mantle(p)?);
                }
                if message.body.get(4)==Some(&53) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body){
                    if p.identity==identity {return player.receive_napalm_release(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_napalm_release(p)?);
                }
                if message.body.get(4)==Some(&64) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body){
                    if p.identity==identity {return player.receive_desperado_speed(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_desperado_speed(p)?);
                }
                if message.body.get(4)==Some(&82) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body){
                    if p.identity==identity {return player.receive_random_kick(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_random_kick(p)?);
                }
                if message.body.get(4)==Some(&83) && let Ok(p)=SkillEffectPacket::<4>::decode_body(&message.body) {
                    if p.identity==identity {return player.receive_bellatrix_swing(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_bellatrix_swing(p)?);
                }
                if message.body.get(4)==Some(&3) && let Ok(p)=SkillEffectPacket::<2>::decode_body(&message.body){
                    return Ok(self.combat.battle.receive_drake_points(sender,&p));
                }
                if message.body.get(4)==Some(&4) && let Ok(p)=SkillEffectPacket::<36>::decode_body(&message.body){
                    return Ok(self.combat.battle.receive_drake_points(sender,&p));
                }
                if matches!(message.body.get(4),Some(28|30|44)) {
                    let packet=SkillTargetPacket::decode_body(&message.body)?;
                    if packet.identity==identity {return player.receive_skill_targets(packet);}
                    let Some(a)=self.combat.battle.remote_apc(sender,packet.identity) else{return Ok(false)};
                    if a.unsummoning() {return Ok(false);}
                    return a.player.receive_skill_targets(packet);
                }
                if message.body.get(4)==Some(&74) {
                    let packet=WaveSpinEffect::decode_body(&message.body)?;
                    if packet.identity==identity {return player.receive_wave_spin_effect(packet);}
                    let Some(a)=self.combat.battle.remote_apc(sender,packet.identity) else{return Ok(false)};
                    return a.player.receive_wave_spin_effect(packet);
                }
                if let Ok(p)=SkillEffectPacket::<10>::decode_body(&message.body){
                    if p.skill==10 {
                        if p.identity==identity {return player.receive_chaser_effect(p);}
                        let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                        if a.unsummoning(){return Ok(false);}
                        return a.player.receive_chaser_effect(p);
                    }
                    if p.skill==81 {
                        if p.identity==identity {return Ok(player.receive_neck(p));}
                        let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                        return Ok(!a.unsummoning() && a.player.receive_neck(p));
                    }
                    return Ok(p.identity==identity && player.receive_frenzy_heal(p));
                }
                if let Ok(p) = SkillEffectPacket::<6>::decode_body(&message.body) {
                    if p.identity == identity {
                        return Ok(player.receive_absorption(p));
                    }
                    let Some(a) = self.combat.battle.remote_apc(sender, p.identity) else {
                        return Ok(false);
                    };
                    return Ok(!a.unsummoning() && a.player.receive_absorption(p));
                }
                if let Ok(p)=SkillEffectPacket::<0>::decode_body(&message.body) && p.skill==15 {
                    if p.identity==identity{return Ok(player.receive_walk_shoot(p));}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_walk_shoot(p));
                }
                if let Ok(p)=SkillEffectPacket::<0>::decode_body(&message.body) && p.skill==67 {
                    if p.identity==identity{return Ok(player.receive_nen_blast(p));}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_nen_blast(p));
                }
                if let Ok(p)=SkillEffectPacket::<0>::decode_body(&message.body) && p.skill==64 {
                    if p.identity==identity{return player.receive_poison_mist(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning()&&a.player.receive_poison_mist(p)?);
                }
                if let Ok(p)=SkillEffectPacket::<0>::decode_body(&message.body) && p.skill==77{
                    if p.identity==identity{return player.receive_c4_effect(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_c4_effect(p)?);
                }
                if let Ok(p) = SkillEffectPacket::<0>::decode_body(&message.body) && p.skill == 89 {
                    if p.identity == identity { return Ok(player.receive_fighting_aura(p)); }
                    let Some(a) = self.combat.battle.remote_apc(sender, p.identity) else { return Ok(false) };
                    return Ok(!a.unsummoning() && a.player.receive_fighting_aura(p));
                }
                if let Ok(p)=SkillEffectPacket::<0>::decode_body(&message.body) && p.skill==78 {
                    if p.identity==identity{return player.receive_nen_effect(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_nen_effect(p)?);
                }
                if let Ok(p)=SkillEffectPacket::<1>::decode_body(&message.body) {
                    if p.identity==identity {return player.receive_skill_effect(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    if a.unsummoning() {return Ok(false);}
                    return a.player.receive_skill_effect(p);
                }
                if let Ok(p)=SkillEffectPacket::<2>::decode_body(&message.body) {
                    if p.skill == 77 {
                        if p.identity==identity{return player.receive_junk_speed(p);}
                        let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                        return Ok(!a.unsummoning()&&a.player.receive_junk_speed(p)?);
                    }
                    if p.skill == 71 {
                        if p.identity == identity { return player.receive_strongest_speed(p); }
                        let Some(a) = self.combat.battle.remote_apc(sender, p.identity) else { return Ok(false) };
                        return Ok(!a.unsummoning() && a.player.receive_strongest_speed(p)?);
                    }
                    if p.identity==identity{return player.receive_mage_effect(p);}
                    let Some(a)=self.combat.battle.remote_apc(sender,p.identity) else{return Ok(false)};
                    if a.unsummoning(){return Ok(false);}
                    return a.player.receive_mage_effect(p);
                }
                // 945CFC 的空附加区已经按来源分派。无主、错席或重发不能再按双刀的 13、15、30 字节读取。
                if SkillEffectPacket::<0>::decode_body(&message.body).is_ok() {
                    return Ok(false);
                }
                let packet = DualSwordHitPacket::decode_body(&message.body)?;
                if packet.identity[0] != passive_network(member.seat) {
                    return Ok(false);
                }
                if self.combat.battle.has_object(packet.identity) {
                    return Ok(self.combat.battle.receive_apc_dual(sender, packet));
                }
                return Ok(player.receive_dual_hit(packet));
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
                if (packet.hp == 0 && player.revival_protected(now))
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
                ensure!(
                    p.identity[0] == passive_network(member.seat),
                    "particle ownership mismatch"
                );
                if let Some(m)=self.combat.battle.monsters.iter_mut().find(|m|m.objects.instances.iter().any(|o|o.local_identity()==p.identity)){
                    return m.objects.receive_monster_particle(&p,self.world.collision_map(),now);
                }
                if let Some(a)=self.combat.battle.apcs.iter_mut().find(|a|a.master==Some(sender)
                    && a.player.objects.instances.iter().any(|o|o.local_identity()==p.identity)) {
                    return a.player.objects.receive_monster_particle(&p,self.world.collision_map(),now);
                }
                return player.objects.receive_particle_change(&p, now);
            }
            (2, DESTROY_OBJECT)
                if self.summons.remove_circle(
                    identity,
                    DestroyObjectPacket::decode_body(&message.body)?.0,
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
                    && p.data.is_empty() && self.combat.battle.receive_apc_object(pvf,sender,now,Some(&p),None)?{
                    return Ok(true);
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
                    && let Ok(p)=StationaryObjectPacket::<0>::decode_body(&message.body) {
                    if p.identity[0]!=passive_network(member.seat) || p.identity[1]==u16::MAX || !p.direction.horizontal(){return Ok(false);}
                    player.registered_object(pvf,p.index,p.parameter,p.position.map(i32::from),p.direction.initial_right(),now,Some((p.identity[0],Some(p.identity[1]))))?;
                    return Ok(true);
                }
                if matches!(header.index, 42004 | 42006)
                    && let Ok((p, data)) = StationaryObjectPacket::<0>::decode_stationary_data(&message.body)
                    && matches!((p.index, data.len()), (42004, 51) | (42006, 42))
                {
                    let network = passive_network(member.seat);
                    if let Some(ok) = player.objects.receive_reinforcement(&p, data, network, now)? { return Ok(ok); }
                    for a in self.combat.battle.apcs.iter_mut().filter(|a| a.master == Some(sender) && !a.acknowledged) {
                        if let Some(ok) = a.player.objects.receive_reinforcement(&p, data, network, now)? { return Ok(ok); }
                    }
                }
                // 684E50、684FD0 两种旋转刀刃有不同附加区，定点子弹无附加区。
                if matches!(header.index, 22273..=22277) {
                    macro_rules! twin_body {
                        ($len:literal) => {{
                            let Ok(p) = StationaryObjectPacket::<$len>::decode_body(&message.body) else { return Ok(false) };
                            if p.owner == Some(identity) { return player.receive_skill_object(p, member.seat, now); }
                            return self.combat.battle.receive_apc_skill_object(sender, now, p);
                        }};
                    }
                    match header.index {
                        22273 => twin_body!(6),
                        22274 => twin_body!(7),
                        _ => twin_body!(0),
                    }
                }
                // 701259 → 4FA49B 的两份归属都是女枪，附加区由 603B60 消费。
                if matches!(header.index, 22263..=22268) {
                    let Some(owner) = header.owner else { return Ok(false) };
                    let Ok(p) = StationaryObjectPacket::<14>::decode_with_secondary(&message.body, owner) else { return Ok(false) };
                    if owner == identity {
                        return player.receive_skill_object(p, member.seat, now);
                    }
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                // 67B3D8 按发射角色选择反坦克炮的爆炸，接收端再与源弹持有的 OBJ 比对。
                if header.index==22239 {
                    let p=StationaryObjectPacket::<4>::decode_body(&message.body)?;
                    if p.owner==Some(identity) {return player.receive_cannon_explosion(p,member.seat,now);}
                    let Some(a)=p.owner.and_then(|owner|self.combat.battle.remote_apc(sender,owner)) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_cannon_explosion(p,member.seat,now)?);
                }
                if matches!(header.index, 22218 | 22262) {
                    let Some(owner) = header.owner else { return Ok(false) };
                    let p = StationaryObjectPacket::<36>::decode_body(&message.body)?;
                    if owner == identity {
                        return player.receive_steyr_explosion(p, member.seat, now);
                    }
                    let Some(a) = self.combat.battle.remote_apc(sender, owner) else { return Ok(false) };
                    return Ok(!a.unsummoning() && a.player.receive_steyr_explosion(p, member.seat, now)?);
                }
                if header.index == 22213 {
                    let network = passive_network(member.seat);
                    // 676EBF、676F26 对地形、普通受体、强化受体分别发 2、4、30 字节。
                    macro_rules! receive_explosion {
                        ($n:literal) => {
                            if let Ok(p) = StationaryObjectPacket::<$n>::decode_body(&message.body) {
                                if let Some(ok) = player.objects.receive_flame(&p,network,now)? {return Ok(ok);}
                                for a in self.combat.battle.apcs.iter_mut().filter(|a| a.master == Some(sender) && !a.acknowledged) {
                                    if let Some(ok) = a.player.objects.receive_flame(&p,network,now)? {return Ok(ok);}
                                }
                            }
                        }
                    }
                    receive_explosion!(2);
                    receive_explosion!(4);
                    receive_explosion!(30);
                    // 22213 的三种附加区已逐一核对，缺少所属枪弹时不能继续按状态直击包读取。
                    return Ok(false);
                }
                if matches!(header.index,42003|42006) && let Ok(p)=StationaryObjectPacket::<21>::decode_body(&message.body) {
                    let network=passive_network(member.seat);
                    if let Some(ok)=player.objects.receive_bullet_contact(&p,network,now)? {return Ok(ok);}
                    for a in self.combat.battle.apcs.iter_mut().filter(|a|a.master==Some(sender) && !a.acknowledged) {
                        if let Some(ok)=a.player.objects.receive_bullet_contact(&p,network,now)? {return Ok(ok);}
                    }
                }
                if let Ok(p)=StationaryObjectPacket::<0>::decode_body(&message.body)
                    && let Some(ok)=self.combat.battle.receive_device_creation(sender,
                        self.world.traps.as_mut().map(|t|&mut t.world),&mut player.objects,&p,now)? {return Ok(ok);}
                if let Ok(p)=StationaryObjectPacket::<2>::decode_body(&message.body) {
                    if let Some(ok)=self.combat.battle.receive_device_creation(sender,
                        self.world.traps.as_mut().map(|t|&mut t.world),&mut player.objects,&p,now)? {return Ok(ok);}
                    if let Some(ok)=player.receive_source_child(&p,member.seat,now)? {return Ok(ok);}
                    if let Some(ok)=self.combat.battle.receive_apc_source_child(sender,&p,now)? {return Ok(ok);}
                }
                if let Ok(p)=StationaryObjectPacket::<4>::decode_body(&message.body) {
                    if let Some(ok)=player.receive_source_child(&p,member.seat,now)? {return Ok(ok);}
                    if let Some(ok)=self.combat.battle.receive_apc_source_child(sender,&p,now)? {return Ok(ok);}
                }
                // 原怪物也会创建无附加数据的 21031 和 21032，只有玩家的九字节分支在此消费。
                if matches!(header.index, 21031 | 21032)
                    && let Ok(p) = StationaryObjectPacket::<9>::decode_body(&message.body)
                {
                    if header.owner == Some(identity) {
                        return player.receive_earth_break(p, member.seat);
                    }
                    return self.combat.battle.receive_apc_earth_break(sender, p);
                }
                if matches!(header.index,22229..=22233|22253) {
                    if header.owner==Some(identity) {return player.receive_spitfire_stationary(&message.body,member.seat,now);}
                    let Some(owner)=header.owner else{return Ok(false)};
                    let Some(a)=self.combat.battle.remote_apc(sender,owner) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_spitfire_stationary(&message.body,member.seat,now)?);
                }
                if matches!(header.index, 22278..=22281) {
                    if player.receive_emp_storm(&message.body, member.seat, now)? { return Ok(true); }
                    for a in self.combat.battle.apcs.iter_mut().filter(|a| a.master == Some(sender) && !a.unsummoning()) {
                        if a.player.receive_emp_storm(&message.body, member.seat, now)? { return Ok(true); }
                    }
                    return Ok(false);
                }
                if header.index == 22237 {
                    let p=StationaryObjectPacket::<12>::decode_body(&message.body)?;
                    if header.owner==Some(identity){return player.receive_extruder(p,member.seat);}
                    let Some(owner)=header.owner else{return Ok(false)};
                    let Some(a)=self.combat.battle.remote_apc(sender,owner) else{return Ok(false)};
                    return Ok(!a.unsummoning() && a.player.receive_extruder(p,member.seat)?);
                }
                if header.index == 22270 {
                    if header.owner == Some(identity) { return player.receive_ancient_trigger(&message.body, member.seat); }
                    return self.combat.battle.receive_apc_ancient_trigger(sender, &message.body);
                }
                if header.index == 22211 && header.owner == Some(identity) {
                    return player.receive_satellite(&message.body, member.seat);
                }
                // 7106EA、944FEC → 521B70。聚焦喷火器的第二标识必须是施放者，APC 仍经控制席校验。
                if header.index == 22204 {
                    let Some(owner) = header.owner else { return Ok(false) };
                    let Ok(p) = StationaryObjectPacket::<0>::decode_with_secondary(&message.body, owner)
                        else { return Ok(false) };
                    if owner == identity { return player.receive_gunner_stationary(p, member.seat); }
                    return self.combat.battle.receive_apc_object(pvf, sender, now, None, Some(&p));
                }
                if matches!(header.index, 22017 | 22201 | 22207) && header.owner == Some(identity) {
                    let p = StationaryObjectPacket::<0>::decode_body(&message.body)?;
                    return player.receive_gunner_stationary(p, member.seat);
                }
                if matches!(header.index,21018|21019|21028) {
                    if header.owner==Some(identity){return player.receive_venom_object(&message.body,member.seat);}
                    let Some(owner)=header.owner else{return Ok(false)};
                    let Some(a)=self.combat.battle.remote_apc(sender,owner)else{return Ok(false)};
                    return Ok(!a.unsummoning()&&a.player.receive_venom_object(&message.body,member.seat)?);
                }
                if matches!(header.index,21005|21006|21041..=21043) {
                    if header.owner==Some(identity) || player.objects.instances.iter().any(|o|o.definition.index==21041 && Some(o.local_identity())==header.owner) {
                        return player.receive_nen_object(&message.body,member.seat);
                    }
                    return self.combat.battle.receive_apc_nen(sender,&message.body);
                }
                if header.index==46004 && header.owner==Some(identity) && header.secondary==[u16::MAX,0] {
                    let p=StationaryObjectPacket::<2>::decode_body(&message.body)?;
                    return self.combat.battle.receive_illusion_explosion(player,member.seat,p,now);
                }
                if dnf_game::jobs::player::PlayerCharacter::fighter_stationary(header.index)
                    && header.owner==Some(identity) && header.secondary==[u16::MAX,0] {
                    return player.receive_fighter_stationary(StationaryObjectPacket::<0>::decode_body(&message.body)?,member.seat);
                }
                if header.index==48012 && header.secondary==[u16::MAX,0]
                    && let Ok(p)=StationaryObjectPacket::<41>::decode_body(&message.body) && p.data[..2]==24012u16.to_le_bytes() {
                    if p.owner==Some(identity) {return player.receive_revenge_warning(p,member.seat);}
                    return self.combat.battle.receive_apc_revenge_warning(sender, p);
                }
                if header.index==48012 && let Ok(p)=StationaryObjectPacket::<129>::decode_body(&message.body) {
                    if p.owner==Some(identity) {return player.receive_mage_warning(p,member.seat,now);}
                    return self.combat.battle.receive_apc_mage_warning(sender,p,now);
                }
                if matches!(header.index,23008|23016)
                    && let Some(ok)=self.combat.battle.receive_statue_jol(sender,&message.body,now)? {return Ok(ok);}
                if matches!(header.index,23022|23057..=23061|23038|23039|23041|23042|23044|23045|23046) {
                    if header.owner==Some(identity) || player.objects.instances.iter().any(|o|o.network_identity()==header.owner) {
                        return player.receive_mage_stationary_body(&message.body,member.seat,now);
                    }
                    return self.combat.battle.receive_apc_mage_stationary(sender,&message.body,now);
                }
                if matches!(header.index,23028|23031|23032)
                    || matches!(header.index,23001|23002..=23006|23008|23011|23015|23025|23016|23021|23023|23024|23026|23027|23030|23037|23040|23043|23047..=23067)
                    || matches!(header.index,30550|30551)
                    || header.index==48011 && StationaryObjectPacket::<25>::decode_body(&message.body).is_ok()
                    || header.index==48012 && header.parameter==1 && StationaryObjectPacket::<41>::decode_body(&message.body).is_ok_and(|p|p.data[..2]==23019u16.to_le_bytes())
                    || header.index==48012 && header.parameter==2 && (StationaryObjectPacket::<24>::decode_body(&message.body).is_ok_and(|p|p.data[..2]==23020u16.to_le_bytes())
                        || StationaryObjectPacket::<34>::decode_body(&message.body).is_ok_and(|p|p.data[..2]==23020u16.to_le_bytes())) {
                    if header.owner==Some(identity) {return player.receive_mage_stationary_body(&message.body,member.seat,now);}
                    return self.combat.battle.receive_apc_mage_stationary(sender,&message.body,now);
                }
                if let Ok(p)=StationaryObjectPacket::<0>::decode_body(&message.body) {
                    if self.combat.battle.receive_native_child(pvf,sender,&p,now)?{return Ok(true);}
                }
                if header.index==40008 && header.owner.is_none() {
                    let p=StationaryObjectPacket::<0>::decode_body(&message.body)?;
                    return player.receive_fire_bomb(&p,member.seat,now);
                }
                if header.index==30310 {
                    let p=StationaryObjectPacket::<28>::decode_body(&message.body)?;
                    return self.combat.battle.receive_knight_ice(sender,&p,now);
                }
                if header.index==30311 {
                    let p=StationaryObjectPacket::<0>::decode_body(&message.body)?;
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
                    let Ok(p)=StationaryObjectPacket::<20>::decode_body(&message.body) else {return Ok(false)};
                    if p.owner==Some(identity){return player.receive_skill_object(p,member.seat,now);}
                    return self.combat.battle.receive_apc_skill_object(sender,now,p);
                }
                if header.index==48028 {
                    macro_rules! fighter_body {
                        ($n:literal) => {
                            if let Ok(p)=StationaryObjectPacket::<$n>::decode_body(&message.body){
                                if p.owner==Some(identity){return player.receive_skill_object(p,member.seat,now);}
                                return self.combat.battle.receive_apc_skill_object(sender,now,p);
                            }
                        };
                    }
                    fighter_body!(4);
                    fighter_body!(31);
                    fighter_body!(32);
                    let p=StationaryObjectPacket::<23>::decode_body(&message.body)?;
                    return self.combat.battle.receive_body_hit(player,member.seat,&p,self.world.collision_map(),now);
                }
                if header.owner == Some(identity) && (header.index == 30250 ||
                    header.index == 48012 && StationaryObjectPacket::<0>::decode_body(&message.body).is_ok()) {
                    if let Some(handled) = self.combat.battle.receive_thrown(player, member.seat, &message.body, self.world.collision_map(), now)? {
                        return Ok(handled);
                    }
                }
                // 63F1DA 的控制者可能是 APC。先以阵的完整网络号反查，再交给同一职业读取器。
                if header.index==48012 && let Some(source)=header.owner
                    && let Some(a)=self.combat.battle.apcs.iter_mut().find(|a|a.master==Some(sender)
                        && !a.acknowledged && !a.unsummoning() && !a.player.runtime.controlling
                        && a.player.objects.instances.iter().any(|o|!o.dead&&o.definition.index==20040&&o.network_identity()==Some(source))){
                    return a.player.receive_mastery_object(&message.body,member.seat,now);
                }
                // 63F1DA 预警归属罗刹阵。角色层还要核对预警内容中的两个双标识。
                if header.index == 48012 && player.objects.instances.iter().any(|o|
                    !o.dead && o.definition.index == 20040 && Some(o.local_identity()) == header.owner)
                {
                    return player.receive_mastery_object(&message.body,member.seat,now);
                }
                if header.index==22244{
                    let Ok(p)=StationaryObjectPacket::<10>::decode_with_secondary(&message.body,header.secondary) else{return Ok(false)};
                    if p.owner==Some(identity){return player.receive_skill_object(p,member.seat,now);}
                    return self.combat.battle.receive_apc_skill_object(sender,now,p);
                }
                if matches!(header.index,22242 | 22243 | 22245 | 22246) {
                    // 71844A、66881D 的创建者均为枪手，载荷按两个构造类分别解码。
                    macro_rules! tactical_packet {
                        ($n:literal) => {{
                            let p=StationaryObjectPacket::<$n>::decode_body(&message.body)?;
                            if p.owner==Some(identity){return player.receive_skill_object(p,member.seat,now);}
                            return self.combat.battle.receive_apc_skill_object(sender,now,p);
                        }};
                    }
                    match header.index{
                        22242=>tactical_packet!(18),
                        22245|22246=>tactical_packet!(10),
                        _=>tactical_packet!(4),
                    }
                }
                // 727056、66B584、66C048 由根角色创建，弹体尾部仅在锁定成功时带目标组合号。
                if matches!(header.index, 22269 | 22271 | 22272) {
                    macro_rules! g0_object {
                        ($n:literal) => {{
                            let p = StationaryObjectPacket::<$n>::decode_body(&message.body)?;
                            if p.owner != Some(identity) { return Ok(false); }
                            return player.receive_skill_object(p, member.seat, now);
                        }};
                    }
                    if header.index == 22269 { g0_object!(17); }
                    if StationaryObjectPacket::<9>::decode_body(&message.body).is_ok() { g0_object!(9); }
                    g0_object!(5);
                }
                // 71EE15…71EE4A 两个 WORD 和一个 BYTE 的 CNGaebolgPunch 创建数据。
                if header.index == 22228 {
                    let p = StationaryObjectPacket::<5>::decode_body(&message.body)?;
                    if p.owner == Some(identity) { return player.receive_skill_object(p, member.seat, now); }
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                if header.index == 21013 {
                    let p = StationaryObjectPacket::<12>::decode_body(&message.body)?;
                    if p.owner == Some(identity) {return player.receive_skill_object(p, member.seat, now);}
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                // 6E89A6 受体已消失时仅发送无直击的火焰爆炸前缀。
                if header.index == 21014 {
                    if let Ok(p) = StationaryObjectPacket::<37>::decode_body(&message.body) {
                        if p.owner == Some(identity) {return player.receive_skill_object(p, member.seat, now);}
                        return self.combat.battle.receive_apc_skill_object(sender, now, p);
                    }
                    let p = StationaryObjectPacket::<18>::decode_body(&message.body)?;
                    if p.owner == Some(identity) {return player.receive_skill_object(p, member.seat, now);}
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                if header.index == 21011 {
                    let p = StationaryObjectPacket::<35>::decode_body(&message.body)?;
                    if p.owner == Some(identity) {return player.receive_skill_object(p, member.seat, now);}
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                if header.index == 21021 {
                    let p = StationaryObjectPacket::<3>::decode_body(&message.body)?;
                    if p.owner == Some(identity) {return player.receive_skill_object(p, member.seat, now);}
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                // 655A60 读完排除列表之后，摔技强化还携带一个缩放 WORD。
                if header.index==21008 {
                    let (p,data)=StationaryObjectPacket::<0>::decode_stationary_data(&message.body)?;
                    if p.owner==Some(identity){return player.receive_spire(&p,data,member.seat);}
                    return self.combat.battle.receive_apc_spire(sender,&p,data);
                }
                if matches!(header.index,21001|21003|21012|21016|21017|21033|21034|21038|21039|21040) {
                    macro_rules! suplex_packet {
                        ($n:literal) => {
                            if let Ok(p) = StationaryObjectPacket::<$n>::decode_body(&message.body) {
                                if p.owner == Some(identity) {
                                    return player.receive_skill_object(p, member.seat, now);
                                }
                                return self.combat.battle.receive_apc_skill_object(sender, now, p);
                            }
                        };
                    }
                    suplex_packet!(2);
                    suplex_packet!(4);
                    suplex_packet!(6);
                    suplex_packet!(8);
                    suplex_packet!(10);
                    suplex_packet!(12);
                    suplex_packet!(16);
                    suplex_packet!(21);
                }
                // 766022、76AA36、767A9A、778428。按创建者登记，同一控制席的 APC 拥有独立的技能状态。
                if matches!(header.index, 24009 | 24030 | 24033 | 24034) {
                    if header.owner == Some(identity) {
                        return player.receive_exorcist_magic(&message.body, member.seat, now);
                    }
                    let Some(owner) = header.owner else { return Ok(false) };
                    let Some(a) = self.combat.battle.remote_apc(sender, owner) else { return Ok(false) };
                    return Ok(!a.unsummoning() && a.player.receive_exorcist_magic(&message.body, member.seat, now)?);
                }
                // 75BB55、7649E1 均以方向 4 发射无附加数据的定点物件，按原所有者分流。
                if matches!(header.index,24006|24024) {
                    let p=StationaryObjectPacket::<0>::decode_body(&message.body)?;
                    if p.owner==Some(identity) {return player.receive_skill_object(p,member.seat,now);}
                    return self.combat.battle.receive_apc_skill_object(sender,now,p);
                }
                // 7627CB 由落凤锤控制端创建，5F81D4 只读取一个 WORD。
                if header.index == 24001 {
                    let p = StationaryObjectPacket::<2>::decode_body(&message.body)?;
                    if p.owner == Some(identity) {
                        return player.receive_skill_object(p, member.seat, now);
                    }
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                // 7642FF、777F49、7645EF、7782E3 的静止物件附加字节数。
                if matches!(header.index, 24003 | 24004 | 24005 | 24023 | 24026 | 24027 | 24028 | 24032) {
                    macro_rules! priest_attack {
                        ($size:literal) => {{
                            let p = StationaryObjectPacket::<$size>::decode_body(&message.body)?;
                            if p.owner == Some(identity) {
                                return player.receive_skill_object(p, member.seat, now);
                            }
                            return self.combat.battle.receive_apc_skill_object(sender, now, p);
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
                    let p = StationaryObjectPacket::<26>::decode_body(&message.body)?;
                    if p.owner == Some(identity) { return player.receive_skill_object(p, member.seat, now); }
                    return self.combat.battle.receive_apc_skill_object(sender, now, p);
                }
                // 5E0C2F、75F19F、76340E。幻影和追击沿技能实际次数读取，飓风共用同一归属校验。
                if matches!(header.index, 24007 | 24008 | 24025) {
                    if header.owner == Some(identity) {
                        return player.receive_monk_object(&message.body, member.seat, now);
                    }
                    return self.combat.battle.receive_apc_monk_object(sender, &message.body, now);
                }
                if matches!(header.index, 21024..=21027 | 24002) {
                    let p = StationaryObjectPacket::<6>::decode_body(&message.body)?;
                    if p.owner==Some(identity) {
                        return player.receive_skill_object(p,member.seat,now);
                    }
                    return self.combat.battle.receive_apc_skill_object(sender,now,p);
                }
                // 944CEE 按归属将同一批静止技能物件分给玩家和 APC。怪物墓碑仍交给战斗场景。
                if matches!(header.index,
                    20001..=20007 | 20009..=20018 | 20020..=20027 | 20029..=20036 |
                    20038..=20041 | 20043 | 20044 | 20047..=20059)
                {
                    if header.owner != Some(identity) {
                        if self.combat.battle.receive_apc_mastery(sender, &message.body, now)? {
                            return Ok(true);
                        }
                        // 普通无附加数据的 KEY 对象还需经过后面的脚本、来源及参数校验。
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
                        if player.receive_skill_circle(pvf,&mut self.summons,&p,data,
                            self.pvp.as_ref().map(|p|p.team(sender)).transpose()?.unwrap_or(0),now)? {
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
                            self.pvp.as_ref().map(|p| p.team(sender)).transpose()?.unwrap_or(0),
                            local.player.runtime.resources.now_ms,
                        );
                    }
                    return self.summons.receive_circle(identity, &p, data);
                }
                // 46DD32、46DDA2 先核对装备声明，再安装预警。
                if let Ok(p) = StationaryObjectPacket::<52>::decode_body(&message.body) {
                    return player.objects.receive_attack_warning(
                        pvf,
                        &member.active.attack_instances,
                        identity,
                        passive_network(member.seat),
                        &p,
                        local.player.runtime.resources.now_ms,
                    );
                }
                if let Ok(p) = StationaryObjectPacket::<127>::decode_body(&message.body) {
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
                if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&message.body) {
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
                if let Ok(p) = StationaryObjectPacket::<18>::decode_body(&message.body) {
                    if let Some(result)=self.combat.battle.receive_native_temporary(sender,&p,now)? {return Ok(result);}
                }
                if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&message.body) {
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
                    if let Some(result) = player.receive_revival_blast(pvf, &p, member.seat, now)? {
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
                    if matches!(p.index,30024|30044|30045|30078|30304|30361|30371|30391|40002) && self.combat.battle.receive_followup(sender,&p,now)? {
                        return Ok(true);
                    }
                    // 由战斗层核对模板、原槽、位置和控制席，客户端不再维护另一份怪物编号表。
                    if self.combat.battle.receive_laser(sender, &p, self.world.collision_map(), now)? {
                        return Ok(true);
                    }
                    if p.identity[0]==passive_network(member.seat) && p.identity[1]!=u16::MAX
                        && p.owner.is_some_and(|id|id[0]==p.identity[0]) && !self.combat.battle.has_object(p.identity) {
                        for m in &mut self.combat.battle.monsters {
                            if let Some(ok)=m.objects.receive_registered_child(pvf,&p,now)? {return Ok(ok);}
                        }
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
                        let mob_source = self
                            .combat
                            .battle
                            .monsters
                            .iter()
                            .any(|m| m.master() == Some(sender) && m.permits_burn(&p));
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
                        for s in &burning.instances {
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
                                        a.team == 0,
                                    )?
                            } else {
                                mob_target.map_or(!filter_team, |m| {
                                    m.burn_target(
                                        identity,
                                        player.runtime.position(),
                                        0,
                                        filter_team,
                                    )
                                })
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
                if moving.index == 24022 {
                    if moving.owner==identity {
                        return player.receive_spear_of_victory(moving, member.seat);
                    }
                    return self.combat.battle.receive_apc_object(pvf,sender,now,Some(&moving),None);
                }
                if moving.owner == identity && dnf_game::jobs::mage::moving_spell_object(moving.index) {
                    return player.receive_mage_moving(moving, member.seat, now);
                }
                if moving.owner == identity && dnf_game::jobs::player::PlayerCharacter::fighter_moving(moving.index) {
                    return player.receive_fighter_moving(moving, member.seat);
                }
                if moving.owner == identity && moving.index == 22203 {
                    return player.receive_steyr_projectile(moving, member.seat);
                }
                if moving.owner == identity && moving.index==22248 {
                    return player.receive_gseries_moving(moving,member.seat,now);
                }
                if moving.owner==identity && dnf_game::jobs::player::PlayerCharacter::napalm_moving(moving.index) {return player.receive_napalm(moving,member.seat,now);}
                if moving.owner == identity && dnf_game::jobs::player::PlayerCharacter::grenade_moving(moving.index) {
                    return player.receive_grenade_moving(moving, member.seat, now);
                }
                if self.combat.battle.apcs.iter().any(|a|a.identity()==moving.owner){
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
                let Some(packet) =
                    ObjectMessage::decode(&message, self.combat.position, owner, |id| {
                        if id == owner {
                            member.motion
                        } else {
                            battle.motion(id).or_else(||player.objects.native_motion(id))
                        }
                    })?
                else {
                    return Ok(false);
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
                        let applied = battle.receive_object_at(sender, p, map, Some(local.player.runtime.resources.now_ms))?;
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
                        if (player.runtime.hp.dead && (player.runtime.action.state == Dead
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
                    p => battle.receive_object(sender, p, map),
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
        if let Some(index) = expected["controlled_monster"].as_u64()
            && !self.combat.battle.monsters.iter().any(|m| {
                u64::from(m.info.monster_index) == index
                    && m.master() == Some(self.combat.battle.local_actor())
            })
        {
            return false;
        }
        #[cfg(test)]
        if let Some(count) = expected["device_rows"].as_u64()
            && self
                .device_events
                .iter()
                .map(|e| e.0)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                < count as usize
        {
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
