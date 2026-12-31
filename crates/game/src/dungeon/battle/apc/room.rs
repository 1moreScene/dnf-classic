//! 550997..550A1B 按直接来源移交随行 APC，区分地图友军与装备召唤。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::character::{
    action_entry::ActionEntryRequest, equipment_effects::summon::Summons, state::CharacterState,
};
use dnf_protocol::peer::APC_NETWORK;

impl Battle {
    /// 5509B6 同时避开目标地图和已移交的角色。客户端和频道按席位、原编号确定相同顺序。
    pub fn apc_room_ids<const N: usize>(
        members: [Option<u16>; N],
        map_ids: impl Iterator<Item = u16>,
        owners: &BTreeMap<u16, u16>,
    ) -> Result<BTreeMap<u16, u16>> {
        let mut occupied: BTreeSet<_> = map_ids.chain(members.into_iter().flatten()).collect();
        let mut ids = BTreeMap::new();
        for member in members.into_iter().flatten() {
            for (&old, &owner) in owners {
                if owner != member {
                    continue;
                }
                let uid = (0..u32::from(u16::MAX))
                    .map(|delta| ((u32::from(old) + delta) % u32::from(u16::MAX)) as u16)
                    .find(|uid| occupied.insert(*uid))
                    .context("APC id space exhausted")?;
                ids.insert(old, uid);
            }
        }
        Ok(ids)
    }

    /// 51DAA0 → 51F090 移交原对象。保留创建时刻、控制权、血蓝、装备和物品冷却。
    pub fn transfer_apcs(
        &mut self,
        previous: &mut Battle,
        summons: &mut Summons,
        room: &Room,
        gate: &crate::dungeon::PathGate,
        living: &[[u16; 2]],
        now: i32,
    ) -> Result<BTreeMap<u16, u16>> {
        self.transfer_apcs_at(previous, summons, room, gate.area(), gate.entry_facing(), living, now)
    }

    /// 550E5F 的塔层与普通房共用角色过图，塔的来路由地图的左门记录给出。
    pub fn transfer_apcs_at(
        &mut self, previous: &mut Battle, summons: &mut Summons, room: &Room,
        area: [i32; 4], facing: crate::character::movement::MovementDirection,
        living: &[[u16; 2]], now: i32,
    ) -> Result<BTreeMap<u16, u16>> {
        let owners = previous
            .apcs
            .iter()
            .filter_map(|a| {
                let (packet, _) = a.summoned?;
                (packet.options.flags[0] != 0 && living.contains(&packet.source) && !a.acknowledged)
                    .then_some((a.identity()[1], packet.source[1]))
            })
            .collect();
        // [ai character] 的 [character] 阵营在任务迷宫中由频道分配唯一编号，过门不生成 2E。
        let companions: Vec<_> = previous
            .apcs
            .iter()
            .filter(|a| a.summoned.is_none() && a.team == 0 && !a.acknowledged)
            .map(|a| a.identity()[1])
            .collect();
        let mut ids = Self::apc_room_ids(
            self.roster.members,
            self.apcs
                .iter()
                .map(|a| a.identity()[1])
                .chain(self.hell_waves.apc_ids())
                .chain(companions.iter().copied()),
            &owners,
        )?;
        ids.extend(companions.into_iter().map(|uid| (uid, uid)));
        let mut positions = BTreeMap::new();
        for a in &previous.apcs {
            let old = a.identity()[1];
            if let Some(&uid) = ids.get(&old) {
                // 频道也已按目标地图避让编号。若死亡延迟或退场动画被过门截断，仍需注销该编号。
                if a.player.runtime.hp.dead
                    || a.player.runtime.hp.value <= 0
                    || a.unsummoning()
                    || a.expired(now)
                {
                    ids.remove(&old);
                    if a.summoned.is_some() && IsMyControlObject(&a.player.runtime) {
                        self.summons
                            .removed
                            .push(ObjectMessage::Destroy([APC_NETWORK, uid]).message()?);
                    }
                    continue;
                }
                positions.insert(
                    old,
                    room.spawn_at(uid, a.player.runtime.footprint, area)?,
                );
            }
        }
        for mut a in previous.apcs.drain(..) {
            let old = a.identity()[1];
            let Some(&uid) = ids.get(&old) else { continue };
            a.enter_room(uid, now)?;
            a.player.runtime.resources.facing = facing;
            a.player.place_in_room(room, now, positions[&old])?;
            a.player
                .runtime
                .resources
                .statuses
                .transfer_sources(&self.roster.members, &ids);
            self.target_registry.register(crate::action::Key::Character(a.identity()));
            self.apcs.push(a);
        }
        let linked = self.transfer_linked_monsters(previous,room,area,facing,living,&ids,now)?;
        // 召唤登记继续参与数量上限和销毁判定，不能再发布 16、2E 或保留旧房间的阵。
        summons.0.retain_mut(|s| {
            if let Some(&(id,position)) = s.network.as_ref().and_then(|old|linked.get(old)) {
                s.enter_room(id,position);
                return s.in_battle;
            }
            let Some([APC_NETWORK, old]) = s.network else {
                return false;
            };
            let Some(&uid) = ids.get(&old) else {
                return false;
            };
            let [x, y] = positions[&old];
            s.enter_room([APC_NETWORK, uid], [x,y,0]);
            s.in_battle
        });
        Ok(ids)
    }
}

impl Apc {
    /// 旧房目标、输入、被动对象和运动差分失效，保留当前 AIC 及独立计时器。
    pub(in crate::dungeon::battle) fn enter_room(&mut self, uid: u16, now: i32) -> Result<()> {
        self.info.monster_unique_id = uid;
        let id = self.identity();
        if let Some((packet, _)) = &mut self.summoned {
            packet.identity = id;
        }
        self.sent = None;
        self.received = None;
        self.outgoing.clear();
        self.last_attacker = None;
        self.last_hit = None;
        self.last_stuck = -1;
        self.devices = Default::default();
        // 550C45 迁移随行 APC 也经旧世界的 +168，旧池的足迹和 631820 受击计时失效。
        self.field = Default::default();
        self.reaction = Default::default();
        self.speech.target = None;
        self.ai_target=None;
        self.ai.release_input();
        self.ai.movement = None;
        self.ai.destination = None;
        self.party.items.change_master(false);
        self.party = PartyView {
            route: movement::Route::new(now),
            items: std::mem::take(&mut self.party.items),
            ..Default::default()
        };
        self.player.runtime.network_identity = Some(id);
        self.player.skill_environment.network_identity = Some(id);
        self.player.runtime.resources.now_ms = now;
        self.player.leave_room_objects(now)?;
        self.player.objects.install_creation_limits(crate::action::Key::Character(id),&self.ai.scripts.character.profile.limited_objects);
        let r = &mut self.player.runtime;
        r.resources.statuses.outgoing.clear();
        r.resources.statuses.outgoing_shakes.clear();
        r.enter_common_action(ActionEntryRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            reset_body_motion: true,
            reset_state_timer: true,
        })?;
        for axis in &mut r.physics.axes {
            axis.velocity = 0.;
            axis.acceleration = 0;
            axis.acceleration_remaining_ms = 0;
        }
        Ok(())
    }
}
