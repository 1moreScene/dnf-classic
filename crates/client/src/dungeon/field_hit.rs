//! 51D914 由受击角色发出 13。按登记的完整身份查找 MAP、角色和 APC 对象表中的场地攻击。
use dnf_game::global::attack::AddHitObject;
use dnf_game::global::object::IsMyControlObject;
use super::*;
use super::actor_dispatch::Actor;
use dnf_game::{
    action::Kind,
    combat::{character_hit::receive_status_hit, hit_history::HitHistory},
    passive_object::{ObjectWorld, PassiveObject},
};
use dnf_protocol::peer::{HitPacket, MAP_OBJECT_NETWORK, ObjectMessage};

impl Actor {
    /// 物件表只是寄存位置。油迹清除投手后，投手本身同样可以成为受体。
    fn field_world<'a>(
        self,
        scene: &'a mut DungeonScene,
        local: &'a mut ActiveCharacter,
    ) -> &'a mut ObjectWorld {
        match self {
            Self::Local => &mut local.player.objects,
            Self::Peer(i) => &mut scene.others[i].active.player.objects,
            Self::Apc(i) => &mut scene.combat.battle.apcs[i].player.objects,
        }
    }
}

/// 51D914 已确认本机控制权的角色类目标。地刺和消化液池按受体计时，其余按物件记录受体身份。
pub(super) fn field_packet(
    o: &mut PassiveObject,
    player: &mut dnf_game::jobs::player::PlayerCharacter,
    contact: Option<&mut dnf_game::passive_object::breakable::FieldContact>,
    last: Option<i32>,
    stuck: &mut i32,
    now: i32,
) -> Result<Option<HitPacket>> {
    let r = &player.runtime;
    if !r.scene_allows_hit(){return Ok(None);}
    let group=r.pvp_group.unwrap_or(0);
    let key = HitHistory::party_target(r.network_identity.context("missing field target")?);
    let fairy = o.fairy().is_some();
    let timer = o.field_timer();
    if (!fairy && !o.attacks_field_target(group)) || (timer.is_none() && o.history.objects.contains(&key)) {
        return Ok(None);
    }
    let Some(bounds) = o.character_contact(r) else {
        return Ok(None);
    };
    if let Some(claim) = timer && !contact.is_some_and(|field| claim(field, now)) {
        return Ok(None);
    }
    o.prepare_native_contact(player.runtime.hp.value,player.runtime.queue.object_flags);
    let p = crate::actor_hit::checked_object_hit(None, player, o, bounds, last, stuck)?;
    if p.is_some() && timer.is_none() {
        AddHitObject(&mut o.history, key);
    }
    Ok(p)
}

impl DungeonScene {
    /// 51D914 普通副本同样扫描 MAP 怪物与 APC；受体控制席发送 13，原物件控制席负责后续创建。
    pub(super) fn attack_dungeon_fields(&mut self,local:&mut ActiveCharacter)->Result<()> {
        let mut sources=self.world.traps.as_mut().map(|t|std::mem::take(&mut t.world.instances)).unwrap_or_default();
        let result=self.hit_dungeon_fields(local,&mut sources);
        if let Some(t)=&mut self.world.traps{t.world.instances=sources;}
        result?;
        for owner in self.dispatch_actors() {
            self.with_field_objects(local, Some(owner), |scene, local, sources| {
                // APC 自己的普通攻击依旧由角色回调处理，只接入由受体控制的场地物件。
                let fields = sources.iter_mut().filter(|o| {
                    !matches!(owner, Actor::Apc(_)) || o.target_controlled_field()
                });
                scene.hit_dungeon_fields(local, fields)
            })?;
        }
        Ok(())
    }
    /// 怪物与角色类受体共用已验证的物件和控制端，不把地图攻击当作房主的武器攻击。
    fn hit_dungeon_fields<'a>(&mut self,local:&mut ActiveCharacter,sources: impl IntoIterator<Item=&'a mut PassiveObject>)->Result<()> {
        let now=local.player.runtime.resources.now_ms;
        for o in sources.into_iter().filter(|o|o.device_attack()) {
            self.combat.battle.attack_summons(o,&mut local.player,now)?;
            if o.target_controlled_field() && IsMyControlObject(&local.player.runtime) {
                // 只给按受体计时的 MAP 机关取计时表。无机关的房间也可能有独立地火。
                let field = self.world.traps.as_mut()
                    .filter(|_| o.field_timer().is_some())
                    .map(|t| t.egg_fields.entry(local.actor_id).or_default());
                if let Some(packet) = field_packet(
                    o, &mut local.player, field, self.last_object_hit,
                    &mut self.last_object_stuck, now,
                )? {
                    let hit = receive_status_hit(&packet, None, &mut local.player, &local.rules, o)?;
                    if hit.received {
                        self.impacts.pending.extend(hit.effect);
                        self.last_object_hit = Some(now);
                        if !self.others.is_empty() {
                            self.outgoing.push(ObjectMessage::Hit(packet).message()?);
                            if let Some(report) = hit.report {
                                self.outgoing.push(report.message());
                            }
                        }
                    }
                }
            }
            for a in &mut self.combat.battle.apcs {
                if !IsMyControlObject(&a.player.runtime) || a.acknowledged || a.unsummoning() {
                    continue;
                }
                if let Some(p) = field_packet(
                    o,
                    &mut a.player,
                    Some(&mut a.field),
                    a.last_hit,
                    &mut a.last_stuck,
                    now,
                )? {
                    let hit = receive_status_hit(&p, None, &mut a.player, &local.rules, o)?;
                    if hit.received {
                        a.last_hit = Some(now);
                        self.impacts.pending.extend(hit.effect);
                        self.outgoing.push(ObjectMessage::Hit(p).message()?);
                        if let Some(report) = hit.report {
                            self.outgoing.push(report.message());
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// 精灵和由房主生成的 MAP 子物件沿用房主席位。
    fn host_field_owner(&self, local: &ActiveCharacter) -> Option<Actor> {
        let host = self.combat.battle.host_actor();
        if local.actor_id == host {
            return Some(Actor::Local);
        }
        self.others.iter().position(|m| m.active.actor_id == host).map(Actor::Peer)
    }

    /// 暂时移出子实例，使目标和物件能同时获得可变引用。命中回调失败时也归还原表。
    fn with_field_objects<T>(
        &mut self,
        local: &mut ActiveCharacter,
        owner: Option<Actor>,
        f: impl FnOnce(&mut Self, &mut ActiveCharacter, &mut [PassiveObject]) -> Result<T>,
    ) -> Result<T> {
        let Some(owner) = owner else {
            return f(self, local, &mut []);
        };
        let mut objects = std::mem::take(&mut owner.field_world(self, local).instances);
        let result = f(self, local, &mut objects);
        owner.field_world(self, local).restore_hit_instances(objects);
        result
    }

    /// 629270 在公共判交后按受击角色查询地刺间隔。BDF010 先处理本机命中，再取网络队列。
    pub(super) fn attack_field(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        if self.pvp.as_ref().is_none_or(|p| p.finished) || self.world.traps.is_none() {
            return Ok(());
        }
        self.with_field_objects(local, self.host_field_owner(local), |scene, local, children| {
            let pvp = scene.pvp.as_mut().unwrap();
            let seat = scene.local_seat.context("missing PVP seat")?;
            let local_live = pvp.hittable(local.actor_id, now);
            let mut pickups = Vec::new();
            for o in scene
                .world
                .traps
                .as_mut()
                .unwrap()
                .world
                .instances
                .iter_mut()
                .chain(children.iter_mut())
            {
                let fairy = o.fairy();
                if o.device_attack() {
                    let battle = &mut scene.combat.battle;
                    battle.attack_summons(o, &mut local.player, now)?;
                    for a in &mut battle.apcs {
                        if !IsMyControlObject(&a.player.runtime)
                            || a.acknowledged
                            || a.unsummoning()
                        {
                            continue;
                        }
                        if let Some(packet) = field_packet(
                            o,
                            &mut a.player,
                            Some(&mut a.field),
                            a.last_hit,
                            &mut a.last_stuck,
                            now,
                        )? {
                            let hit =
                                receive_status_hit(&packet, None, &mut a.player, &local.rules, o)?;
                            if hit.received {
                                a.last_hit = Some(now);
                                scene.impacts.pending.extend(hit.effect);
                                battle.hits.push(packet);
                            }
                        }
                    }
                }
                if !local_live {
                    continue;
                }
                let Some(packet) = field_packet(
                    o,
                    &mut local.player,
                    Some(&mut pvp.field[usize::from(seat)]),
                    scene.last_object_hit,
                    &mut scene.last_object_stuck,
                    now,
                )?
                else {
                    continue;
                };
                let mut report = None;
                if fairy.is_some() {
                    if let Some((group, effect)) =
                        o.claim_fairy(Kind::Character(seat), &local.effects, now)?
                    {
                        pickups.push((packet.clone(), group, effect));
                    }
                } else {
                    let hit =
                        receive_status_hit(&packet, None, &mut local.player, &local.rules, o)?;
                    if !hit.received {
                        continue;
                    }
                    report = hit.report;
                    scene.impacts.pending.extend(hit.effect);
                    scene.last_object_hit = Some(now);
                    if !packet.stuck {
                        pvp.last_attacker = dnf_protocol::pvp::EMPTY;
                    }
                }
                scene.outgoing.push(ObjectMessage::Hit(packet).message()?);
                // 本帧数字绘制会消费角色的报告，和普通决斗命中一样在此按 13、14 顺序入队。
                if let Some(report) = report {
                    scene.outgoing.push(report.message());
                }
            }
            if !pickups.is_empty() {
                let traps = &mut scene.world.traps.as_mut().unwrap().world;
                for o in children.iter().filter(|o| o.dead && o.fairy().is_some()) {
                    traps.fairy_removed(o, now);
                }
            }
            for (packet, group, effect) in pickups {
                scene.grant_fairy(local, pvf, &packet, group, effect)?;
            }
            Ok(())
        })
    }

    /// 633420 和 62B0F0 在受击端 13h 交付后运行，须先把临时取走的物件表归还给控制席。
    pub(super) fn finish_device_contacts(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        let Some(traps) = &mut self.world.traps else { return Ok(()) };
        let now = local.player.runtime.resources.now_ms;
        if self.combat.battle.is_host() && traps.world.finish_device_contacts(
            pvf, self.local_seat.unwrap_or_default(), &mut local.player.objects, now,
        )? {
            if traps.world.gravity_changed() {
                let adjustment = traps.world.map_gravity().adjustment;
                local.player.runtime.set_map_gravity(adjustment)?;
                for member in &mut self.others {
                    member.active.player.runtime.set_map_gravity(adjustment)?;
                }
                self.combat.battle.set_map_gravity(adjustment)?;
            }
            // 13h 已入队。这里紧跟 05h 或 15h 和来源的 17h，避免跨帧后再查已移除的来源。
            self.collect_objects(local)?;
        }
        Ok(())
    }

    /// 只允许消息发送者报告自己接触的场地对象。旁观者回放 13，实际扣血等目标的 14。
    pub(super) fn receive_field_hit(
        &mut self,
        local: &mut ActiveCharacter,
        index: usize,
        p: &HitPacket,
        pvf: &dnf_pvf::Archive,
    ) -> Result<Option<bool>> {
        let map = p.attacker[0] == MAP_OBJECT_NETWORK;
        let field = |o: &PassiveObject| {
            o.network_identity() == Some(p.attacker) && o.target_controlled_field()
        };
        let owner = if map {
            let Some(traps) = &self.world.traps else { return Ok(None) };
            if self.pvp.is_none() && !traps.world.instances.iter().any(field)
                && !self.combat.battle.has_object(p.target)
            {
                return Ok(None);
            }
            None
        } else if self.pvp.is_none() && let Some((owner, _)) = self.dispatch_source(local, field) {
            // 同一席位控制的角色和 APC 共用网络域，按已登记的双标识选择实际对象表。
            Some(owner)
        } else if self.world.traps.is_some() && (self.pvp.is_some() || self.combat.battle.has_object(p.target)) {
            self.host_field_owner(local)
        } else {
            return Ok(None);
        };
        let now = local.player.runtime.resources.now_ms;
        let result = self.with_field_objects(local, owner, |scene, local, children| {
            let sources = if map {
                &mut scene.world.traps.as_mut().unwrap().world.instances[..]
            } else {
                &mut *children
            };
            let Some(o) = sources.iter_mut().find(|o| {
                o.local_identity() == p.attacker && (o.device_attack() || o.fairy().is_some())
            }) else {
                return Ok(None);
            };
            let member = &mut scene.others[index];
            let target = &mut member.active;
            if target.player.runtime.network_identity != Some(p.target) {
                // APC 与玩家共用 111 域，必须先按完整标识和控制角色定位。不能转交房主的普通攻击分支。
                let sender = target.actor_id;
                if o.fairy().is_some()
                    || !f32::from_bits(p.contact_x_bits).is_finite()
                    || p.contact_remaining[2..].iter().any(|v| *v < 0)
                {
                    return Ok(Some(false));
                }
                if let Some(a) = scene.combat.battle.remote_apc(sender, p.target) {
                    if a.player.runtime.hp.dead
                        || !o.attacks_field_target(a.team)
                        || (o.field_timer().is_none()
                            && !AddHitObject(&mut o.history, HitHistory::party_target(p.target)))
                    {
                        return Ok(Some(false));
                    }
                    let hit = receive_status_hit(p, None, &mut a.player, &local.rules, o)?;
                    scene.impacts.pending.extend(hit.effect);
                    if hit.received {
                        a.last_hit = Some(now);
                    }
                    return Ok(Some(hit.received));
                }
                return scene
                    .combat
                    .battle
                    .receive_summon_field_hit(sender, o, &mut local.player, p, now)
                    .map(Some);
            }
            if target.player.runtime.hp.dead
                || scene.pvp.as_ref().is_some_and(|p|!p.hittable(target.actor_id, now))
            {
                return Ok(Some(false));
            }
            if o.fairy().is_some() {
                let Some((group, effect)) =
                    o.claim_fairy(Kind::Character(member.seat), &target.effects, now)?
                else {
                    return Ok(Some(false));
                };
                let source = p.attacker;
                if let Some(child) = children.iter().find(|o| o.local_identity() == source) {
                    scene
                        .world
                        .traps
                        .as_mut()
                        .unwrap()
                        .world
                        .fairy_removed(child, now);
                }
                scene.grant_fairy(local, pvf, p, group, effect)?;
                return Ok(Some(true));
            }
            if o.target_controlled_field()
                && (!o.attacks_field_target(target.player.runtime.pvp_group.unwrap_or(0))
                    || !f32::from_bits(p.contact_x_bits).is_finite()
                    || p.contact_remaining[2..].iter().any(|v| *v < 0))
            {
                return Ok(Some(false));
            }
            if o.field_timer().is_none()
                && !AddHitObject(&mut o.history, HitHistory::party_target(p.target))
            {
                return Ok(Some(false));
            }
            let hit = receive_status_hit(p, None, &mut target.player, &local.rules, o)?;
            scene.impacts.pending.extend(hit.effect);
            if hit.received {
                member.last_hit = Some(now);
            }
            Ok(Some(hit.received))
        })?;
        if result == Some(true) && p.attacker[0] == MAP_OBJECT_NETWORK {
            self.finish_device_contacts(local, pvf)?;
        }
        Ok(result)
    }
}

#[cfg(test)]
include!("field_hit_test.rs");

#[cfg(test)]
#[path = "throw_oil_field_test.rs"]
mod throw_oil_field_test;
