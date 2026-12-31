//! 51D914 由受击角色发出 13。MAP 物件和经房主席位创建的子物件分别按实际身份查找。
use dnf_game::global::attack::AddHitObject;
use dnf_game::global::object::IsMyControlObject;
use super::*;
use dnf_game::{
    action::Kind,
    combat::{character_hit::receive_status_hit, hit_history::HitHistory},
    passive_object::PassiveObject,
};
use dnf_protocol::peer::{HitPacket, MAP_OBJECT_NETWORK, ObjectMessage};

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
    if r.regeneration_scene.pvp_elapsed_ms.is_some() &&r.pvp_group.is_none(){return Ok(None);}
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
        let mut sources=std::mem::take(&mut local.player.objects.instances);
        let result=self.hit_dungeon_fields(local,&mut sources);local.player.objects.instances=sources;result?;
        for i in 0..self.others.len(){
            let mut sources=std::mem::take(&mut self.others[i].active.player.objects.instances);
            let result=self.hit_dungeon_fields(local,&mut sources);self.others[i].active.player.objects.instances=sources;result?;
        }
        Ok(())
    }
    /// 怪物与角色类受体共用已验证的物件和控制端，不把地图攻击当作房主的武器攻击。
    fn hit_dungeon_fields(&mut self,local:&mut ActiveCharacter,sources:&mut [PassiveObject])->Result<()> {
        let now=local.player.runtime.resources.now_ms;
        for o in sources.iter_mut().filter(|o|o.device_attack()) {
            self.combat.battle.attack_summons(o,&mut local.player,now)?;
            if o.target_controlled_field() && IsMyControlObject(&local.player.runtime) {
                let field = self.world.traps.as_mut().context("missing MAP field")?
                    .egg_fields.entry(local.actor_id).or_default();
                if let Some(packet) = field_packet(
                    o, &mut local.player, Some(field), self.last_object_hit,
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
    /// 离屏测试只替换召唤入口，使用实际 16 工厂和场内地刺坐标，控制、碰撞、回放都走正式路径。
    #[cfg(test)]
    pub(crate) fn fixture_pvp_summon(
        &mut self,
        pvf: &dnf_pvf::Archive,
        a: &mut ActiveCharacter,
    ) -> Result<()> {
        use dnf_protocol::{nudp::PeerMessage, peer::SummonPacket};
        let r = &a.player.runtime;
        let id = r.network_identity.context("missing player")?;
        let now = r.resources.now_ms;
        let bytes: Vec<u8> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/summon.json"
        )))?;
        let mut p = SummonPacket::decode_body(&PeerMessage::decode(&bytes)?.body)?;
        p.team = r.pvp_group.context("missing PVP group")?;
        p.source = id;
        let row = &mut p.monsters[0];
        row.index = 1000;
        row.level = 50;
        row.identity[1] = u16::MAX;
        row.action = 0;
        row.data.clear();
        let [x, y, _] = r.position();
        let pos = self
            .world
            .traps
            .as_ref()
            .context("missing map objects")?
            .world
            .instances
            .iter()
            .filter(|o| o.definition.index == 1014)
            .map(|o| o.position())
            .min_by_key(|[a, b, _]| (x - a).pow(2) + (y - b).pow(2))
            .context("missing floor needle")?;
        row.position = pos.map(|v| v as i16);
        self.combat
            .battle
            .summon(pvf, self.world.collision_map(), &mut a.player, p, now)?;
        Ok(())
    }

    /// 房主本人也可以踩机关和拾取。暂时移出子实例，使目标和物件能同时获得可变引用。
    fn with_field_objects<T>(
        &mut self,
        local: &mut ActiveCharacter,
        f: impl FnOnce(&mut Self, &mut ActiveCharacter, &mut [PassiveObject]) -> Result<T>,
    ) -> Result<T> {
        let host = self.combat.battle.host_actor();
        let seat = self.others.iter().position(|m| m.active.actor_id == host);
        let mut objects = if let Some(i) = seat {
            std::mem::take(&mut self.others[i].active.player.objects.instances)
        } else if local.actor_id == host {
            std::mem::take(&mut local.player.objects.instances)
        } else {
            Vec::new()
        };
        let result = f(self, local, &mut objects);
        if let Some(i) = seat {
            self.others[i].active.player.objects.instances = objects;
        } else if local.actor_id == host {
            local.player.objects.instances = objects;
        }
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
        self.with_field_objects(local, |scene, local, children| {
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
        if self.world.traps.is_none() {
            return Ok(None);
        }
        let now = local.player.runtime.resources.now_ms;
        let result = self.with_field_objects(local, |scene, local, children| {
            let sources = if p.attacker[0] == MAP_OBJECT_NETWORK {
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
