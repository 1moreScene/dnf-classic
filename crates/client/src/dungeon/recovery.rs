//! 主背包使用结果与 18h。远端只允许本人角色身份，APC 另走控制席位和镜像库存检查。
use dnf_game::character::state::CastingStyle;
use dnf_game::global::object::{GetDirection, IsMyControlObject};
use super::*;
use dnf_game::character::{
    equipment_effects::object_in_range, movement::MovementDirection, runtime::CharacterRuntime,
};
use dnf_game::character::{item_cool_time::StackableCoolTimes, recovery::cure};
use dnf_protocol::peer::UseItemPacket;
use dnf_protocol::peer::{
    DestroyObjectPacket, HitPacket, ObjectMessage, StationaryObjectPacket, passive_network,
};
use dnf_pvf::{Archive, equipment::WeaponPotion};

impl DungeonScene {
    /// 已确认的 47 号回复恰好结算一次。背包冷却用会话时钟，效果用角色所在场景的时钟。
    pub(crate) fn used_stackable(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &Archive,
        item: u32,
        session_now: i32,
        times: &mut StackableCoolTimes,
    ) -> Result<()> {
        let stk = local
            .catalog
            .1
            .stackables
            .get(&item)
            .context("missing stackable")?;
        let identity = local
            .player
            .runtime
            .network_identity
            .context("missing item user")?;
        if stk.projectile.as_ref().is_none_or(|p| CastingStyle::from_native(p.style) == CastingStyle::Normal) {
            times.start(item, stk.cool_time, session_now, true, false);
        }
        let packet = UseItemPacket {
            identity,
            item,
            time: session_now as u32,
        };
        let before = self.outgoing.len();
        let projectile = stk.projectile.is_some();
        let cursor = local.player.objects.creation_message_cursor();
        self.apply_item(local, pvf, packet, None)?;
        if !self.others.is_empty() {
            self.outgoing.insert(before, packet.message());
            // 4E2382…4E2407 一次使用对应自己的 15 和可选 11，不让同帧下一条 18 覆盖接收许可。
            if projectile {
                local.player.objects.append_creation_messages(cursor, &mut self.outgoing);
            }
        }
        Ok(())
    }

    /// 945A97 按来源定位角色，验证身份和单调时钟。拒绝过期结果时不写入冷却或状态。
    pub(super) fn peer_stackable(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &Archive,
        packet: UseItemPacket,
        sender: u16,
    ) -> Result<bool> {
        let Some(index) = self.others.iter().position(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let source = &mut self.others[index];
        let r = &source.active.player.runtime;
        let Some(stk) = local.catalog.1.stackables.get(&packet.item) else {
            return Ok(false);
        };
        let repeat = stk.projectile.as_deref().is_some_and(|item| source.active.player.double_throw_active(item));
        if r.network_identity != Some(packet.identity)
            || r.hp.dead
            || source
                .last_item
                .is_some_and(|last| packet.time.wrapping_sub(last) as i32 <= 0)
            || !source
                .item_times
                .accepts_use(packet.item, stk.cool_time, packet.time as i32, repeat)
        {
            return Ok(false);
        }
        let tower = self.entry.tower_floor().and_then(|_| self.entry.script().tower_consumables_only());
        let seconds = dnf_game::inventory::unix_seconds();
        if !stk.usable_in_room(packet.item, r.level.into(), seconds, tower) {
            // 890298 不经过背包 +45C。其余 18h 仍须通过原有塔内 STK 资格检查。
            if tower != Some(true) || !stk.usable_in_dungeon(packet.item, r.level.into(), seconds) {
                return Ok(false);
            }
            let Some(pet) = self.creatures.get_mut(&sender) else { return Ok(false) };
            if !pet.accept_snack(&local.catalog, pvf, packet.item)? {
                return Ok(false);
            }
        }
        source.last_item = Some(packet.time);
        source.item_times.confirm_use(packet.item, stk.cool_time, packet.time as i32, repeat);
        self.apply_item(local, pvf, packet, Some(index))?;
        Ok(true)
    }

    /// 47F815 以使用者为起点，队伍解除作用于同队活动角色，每名角色只访问一次。
    fn apply_item(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &Archive,
        packet: UseItemPacket,
        remote: Option<usize>,
    ) -> Result<()> {
        let stk = &local.catalog.1.stackables[&packet.item];
        let rule = stk.recovery.as_deref().copied();
        let coin = stk.consumable.as_ref().and_then(|c| c.coin);
        let dispel_all = stk.consumable.as_ref().is_some_and(|c| c.dispel_all);
        let holy_blessing = stk.consumable.as_ref().and_then(|c| c.holy_blessing_ms);
        let projectile = stk.projectile.clone();
        let summon = stk.consumable.as_ref().and_then(|c| c.summon);
        let npc = stk.consumable.as_ref().and_then(|c| c.npc);
        let duration = stk.cool_time.duration_ms;
        let stats = stk.consumable.as_ref().and_then(|c| c.stats.clone());
        let enchant = stk.consumable.as_ref().and_then(|c| c.enchant);
        let sound = stk.use_wav.clone();
        let seat = remote
            .map(|i| self.others[i].seat)
            .or(self.local_seat)
            .unwrap_or_default();
        let now = local.player.runtime.resources.now_ms;
        let source = match remote {
            Some(index) => &mut self.others[index].active,
            None => &mut *local,
        };
        if let Some(sound) = &sound {
            source.player.runtime.resources.play(sound);
        }
        if dispel_all {
            dnf_game::character::recovery::dispel_all(&mut source.player)?;
        }
        if let Some(duration) = holy_blessing {
            // 5AAC69 只有本机使用者入栏。观察席只为复活币选择保留来源的期限。
            source.effects.start_holy_blessing(now, duration);
        }
        if let Some(coin) = coin {
            return source.effects.start_fortune_coin(&mut source.player, pvf, coin, packet.time, now);
        }
        if let Some(projectile) = &projectile {
            source
                .player
                .use_throw(pvf, projectile, seat, now, remote.is_some())?;
            return Ok(());
        }
        let group = party::effect_team(self.pvp.as_ref(), &source.player.runtime)?;
        if let Some(s) = summon {
            self.summons.from_item(
                pvf,
                &mut source.player.runtime,
                s,
                packet.identity,
                packet.identity,
                seat,
                group.into(),
                now,
            )?;
        }
        if let Some(index) = npc {
            if let Some(i) = remote {
                self.others[i].expected_npc = Some((index, duration));
            } else {
                let packet = npc::make_packet(local, index, now)?;
                self.place_npc(pvf, packet, duration, now)?;
                if !self.others.is_empty() {
                    self.outgoing.push(packet.message());
                }
            }
            return Ok(());
        }
        if let Some(rule) = rule {
            source
                .effects
                .use_recovery(&mut source.player, rule,
                    if self.entry.is_arena() { None } else { self.entry.script().basis_level }, pvf, now)?;
        }
        if let Some(WeaponPotion::Direct {
            element,
            duration_ms,
            category,
        }) = enchant
        {
            let room = self
                .entry
                .room()
                .context("missing potion room")?
                .start
                .position;
            let r = &mut source.player.runtime;
            let element = element.unwrap_or_else(|| {
                // 594012..59405B 用显式种子，不推进房间概率序号。
                let [x, y, _] = r.position();
                let seed = x
                    .wrapping_add(packet.identity[1].into())
                    .wrapping_add(room[0].into())
                    .wrapping_mul(y.wrapping_add(room[1].into())) as u32;
                (dnf_game::random::SeededRandom { seed }.next_value() % 4) as i32
            });
            r.enchant_weapon_category(element, duration_ms, now, category);
        }
        if let Some(WeaponPotion::Circle { index, data }) = enchant {
            let (_, doc) = PassiveObjectDocument::load(pvf, index.into())?;
            ensure!(doc.basic_motion.is_none(), "unexpected circle animation");
            if let Some(i) = remote {
                self.others[i].permit_circle(packet, group, index, data);
            } else {
                let mut circle = Circle::new(packet, seat, group, index, data);
                let r = &mut local.player.runtime;
                let id = [passive_network(seat), local.player.objects.allocate_id()?];
                circle.packet.identity = id;
                circle.packet.position = r.position().map(|n| n as i16);
                circle.packet.direction =
                    (GetDirection(&r.resources) == MovementDirection::Right).into();
                self.cast_circle(local, circle, now)?;
            }
            return Ok(());
        }
        if let Some(stats) = stats {
            let stats =
                dnf_game::character::recovery::select_stats(&mut source.player.runtime, stats)?;
            for m in
                std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active))
            {
                let r = &mut m.player.runtime;
                if r.hp.dead
                    || (r.network_identity != Some(packet.identity)
                        && (!stats.party || party::effect_team(self.pvp.as_ref(), r)? != group))
                {
                    continue;
                }
                if m.projection
                    .use_stats(&mut r.attributes, packet.item, &stats, now)?
                {
                    m.player.on_attributes_changed(true, false)?;
                }
                if let Some((key, duration)) = &stats.buff {
                    m.effects.buffs.apply(key, now, *duration);
                    m.effects.buffs.sync(&mut m.player, pvf, now)?;
                }
            }
            if stats.party {
                for apc in &mut self.combat.battle.apcs {
                    apc.receive_party_stats(group, packet.item, &stats, now)?;
                }
            }
        }
        if let Some(status) = rule.and_then(|r| r.cure).filter(|s| s.party) {
            // 这里只扩散标为 party 的解除。使用者自身由 use_recovery 处理一次。
            let war_group = self.war.as_ref().map(|_| group);
            let ally = |r: &CharacterRuntime| war_group.is_none() || r.pvp_group == war_group;
            if remote.is_some() && ally(&local.player.runtime) {
                cure(&mut local.player, status, pvf, now)?;
            }
            for (i, m) in self.others.iter_mut().enumerate() {
                if Some(i) != remote && ally(&m.active.player.runtime) {
                    cure(&mut m.active.player, status, pvf, now)?;
                }
            }
            for apc in &mut self.combat.battle.apcs {
                if apc.team == war_group.unwrap_or_default() {
                    cure(&mut apc.player, status, pvf, now)?;
                }
            }
        }
        Ok(())
    }
}

/// 60F690 的一次性范围对象。18h 只给创建许可，15h 绑定实体后才能接收 13h。
pub(super) struct Circle {
    data: [i32; 3],
    packet: StationaryObjectPacket<12>,
    group: u16,
    hit: Vec<[u16; 2]>,
}

impl super::party::Member {
    /// 同一发送席可以同时控制玩家和多名 APC。每个实际使用者只保留本次 18h 的许可。
    pub(super) fn permit_circle(&mut self, user: UseItemPacket, team: u16, index: u16, data: [i32; 3]) {
        self.circles.retain(|c| c.owner() != Some(user.identity));
        self.circles.push(Circle::new(user, self.seat, team, index, data));
    }
}

impl Circle {
    /// 15h 的所有者是使用者双标识，不能只按控制席位和物件号选择。
    pub(super) fn owner(&self) -> Option<[u16; 2]> {
        self.packet.owner
    }

    /// 595050 从物品记录取编号，追加区按 595904 和 595978 的三项整数传输。
    fn new(user: UseItemPacket, seat: u8, group: u16, index: u16, data: [i32; 3]) -> Self {
        Self {
            data,
            group,
            hit: Vec::new(),
            packet: StationaryObjectPacket {
                owner: Some(user.identity),
                identity: [passive_network(seat), u16::MAX],
                index,
                parameter: user.item as i32,
                direction: true.into(),
                position: [0; 3],
                data: data
                    .map(i32::to_le_bytes)
                    .as_flattened()
                    .try_into()
                    .unwrap(),
            },
        }
    }

    /// 对象类型随许可取自工厂，拦截该类型的错误长度，防止误入其他 15h 分支。
    pub(super) fn index(&self) -> u16 {
        self.packet.index
    }

    /// 未收到创建的许可没有可供命中或销毁的实例号。
    pub(super) fn identity(&self) -> Option<[u16; 2]> {
        (self.packet.identity[1] != u16::MAX).then_some(self.packet.identity)
    }

    /// 附加参数由本地工厂给出。不能通过同一张许可改动元素、持续时间或挂接编号。
    pub(super) fn create(&mut self, body: &[u8]) -> bool {
        let Ok(p) = StationaryObjectPacket::<12>::decode_body(body) else {
            return false;
        };
        if self.identity().is_some()
            || p.identity[0] != self.packet.identity[0]
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || p.owner != self.packet.owner
            || p.index != self.packet.index
            || p.parameter != self.packet.parameter
            || p.data != self.packet.data
        {
            return false;
        }
        self.packet = p;
        true
    }

    /// 60F5D0 用 +98 提供直径，6B6E00 取其一半，调用 408580 比较修正纵轴后的平面距离。
    fn apply(&mut self, actor: &mut CharacterRuntime, group: u16, now: i32) -> bool {
        let Some(target) = actor.network_identity else {
            return false;
        };
        let pos = self.packet.position.map(i32::from);
        if actor.hp.dead
            || group != self.group
            || self.hit.contains(&target)
            || pos[0] == 0
            || !object_in_range(pos, actor.position(), pos[0] / 2)
        {
            return false;
        }
        self.hit.push(target);
        let [duration, element, category] = self.data;
        actor.enchant_weapon_category(element, duration, now, category);
        true
    }
}

impl DungeonScene {
    /// 595066 由控制席创建，18h 已在本帧收集。与玩家共用实例号、半径、队伍和三种后续消息。
    pub(super) fn cast_apc_circles(&mut self, local: &mut ActiveCharacter, now: i32) -> Result<()> {
        let seat = self.local_seat.unwrap_or_default();
        for i in 0..self.combat.battle.apcs.len() {
            let a = &mut self.combat.battle.apcs[i];
            let Some((user, index, data)) = a.take_item_circle() else { continue };
            let r = &a.player.runtime;
            if !IsMyControlObject(r) || a.acknowledged || a.unsummoning() || r.hp.dead {
                continue;
            }
            let mut circle = Circle::new(user, seat, a.team, index, data);
            circle.packet.identity = [passive_network(seat), local.player.objects.allocate_id()?];
            circle.packet.position = r.position().map(|n| n as i16);
            circle.packet.direction =
                (GetDirection(&r.resources) == MovementDirection::Right).into();
            self.cast_circle(local, circle, now)?;
        }
        Ok(())
    }

    /// 6B6F60 创建后只扫描一次。按创建、各目标命中、销毁的顺序提交给同房间成员。
    fn cast_circle(
        &mut self,
        local: &mut ActiveCharacter,
        mut circle: Circle,
        now: i32,
    ) -> Result<()> {
        let online = !self.others.is_empty();
        let attacker = circle.packet.identity;
        for member in
            std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active))
        {
            let team = party::effect_team(self.pvp.as_ref(), &member.player.runtime)?;
            circle.apply(&mut member.player.runtime, team, now);
        }
        for apc in &mut self.combat.battle.apcs {
            if !apc.acknowledged && !apc.unsummoning() {
                circle.apply(&mut apc.player.runtime, apc.team, now);
            }
        }
        if online {
            self.outgoing.push(circle.packet.message());
            for target in circle.hit {
                let hit = HitPacket {
                    attacker,
                    target,
                    contact_x_bits: 0,
                    contact_remaining: [0; 5],
                    stuck: false,
                    random_seed: 0,
                };
                self.outgoing.push(ObjectMessage::Hit(hit).message()?);
            }
            self.outgoing.push(DestroyObjectPacket(attacker).message());
        }
        Ok(())
    }

    /// 6B6BE0 仅处理指定受体，已命中的目标不可重放。旁观端不再次广播。
    pub(super) fn receive_circle_hit(
        &mut self,
        local: &mut ActiveCharacter,
        sender: usize,
        hit: HitPacket,
        now: i32,
    ) -> Result<bool> {
        if hit.stuck || hit.contact_x_bits != 0 || hit.contact_remaining != [0; 5] {
            return Ok(false);
        }
        let circles = &mut self.others[sender].circles;
        let i = circles.iter().position(|c| c.identity() == Some(hit.attacker))
            .context("missing circle")?;
        let mut circle = circles.swap_remove(i);
        let applied = if let Some(m) = std::iter::once(local)
            .chain(self.others.iter_mut().map(|m| &mut m.active))
            .find(|m| m.player.runtime.network_identity == Some(hit.target))
        {
            let team = party::effect_team(self.pvp.as_ref(), &m.player.runtime)?;
            circle.apply(&mut m.player.runtime, team, now)
        } else if let Some(apc) = self
            .combat
            .battle
            .apcs
            .iter_mut()
            .find(|a| a.identity() == hit.target && !a.acknowledged && !a.unsummoning())
        {
            circle.apply(&mut apc.player.runtime, apc.team, now)
        } else {
            false
        };
        self.others[sender].circles.push(circle);
        Ok(applied)
    }
}
