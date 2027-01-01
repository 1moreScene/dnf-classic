//! 地图 APC 和队伍角色共用攻击帧、命中历史及目标控制端的 HP 结算。
use dnf_game::global::object::IsMyControlObject;
use super::*;
#[cfg(test)]
mod views_test;
#[cfg(test)]
mod ghost_test;
#[cfg(test)]
mod fighter_test;
#[cfg(test)]
mod firewitch_test;
#[cfg(test)]
mod enhanced_test;
#[cfg(test)]
#[path = "apc/network_audit_test.rs"]
mod network_audit;
#[cfg(test)]
mod gunner_test;
#[cfg(test)]
mod snowstorm_test;
use crate::actor_hit::{HitTiming, attempt_player_hit};
use dnf_game::combat::character_hit::QueuedHit;
use dnf_game::{
    collision::CollisionBox,
    combat::{character_hit::receive_attack_hit, damage::DamageRules},
    dungeon::battle::{Apc, Battle},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{HitPacket, passive_network};

impl ActorView {
    /// 普通地下城的 +594 决定是否画双槽，4E6D63 同时为双槽让出姓名位置。
    pub(super) fn draw_apc_status(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut crate::font::Font,
        apc: &Apc,
        [x, head]: [i32; 2],
    ) -> Result<()> {
        use crate::{appearance, game_ui::GaugeValue};
        let player = &apc.player;
        let r = &player.runtime;
        let prefix = format!("apc-{}", apc.identity()[1]);
        let show = apc.team == 0 || apc.ai.scripts.character.profile.overhead_gauge_type == Some(1);
        let anchor = if show {
            let gauges = [
                GaugeValue { current: r.hp.value, maximum: r.attributes.integer("[hp max]")? },
                GaugeValue { current: player.usage.mp.value, maximum: r.attributes.integer("[mp max]")? },
            ];
            appearance::draw_head_gauges(scene, assets, &prefix, [x, head], |i, width| {
                gauges[i].extent(width)
            })?
        } else {
            [x, head]
        };
        appearance::draw_player_name(
            scene, assets, font, &prefix, anchor,
            apc.identity()[1], &self.character, appearance::PlayerLabel::Apc(r.level.into()), false,
        ).map(|_| ())
    }
}

/// 51D914 的一般接触看攻击者，指定由目标提交的场地则由受体控制者扫描。
fn checks_contacts(source: &PlayerCharacter, target: &PlayerCharacter) -> bool {
    IsMyControlObject(&source.runtime)
        || IsMyControlObject(&target.runtime)
            && target.runtime.network_identity.is_some_and(|id| {
                source.smasher_target() == Some(id)
                    || source
                        .objects
                        .instances
                        .iter()
                        .any(|o| !o.dead && !o.triggered_contact() && o.target_controls_contact(id))
            })
}

/// 4FB700 在请求 13 及回放前按真实来源分别应用关系附加，保留同队 APC 的实际组号。
fn team_contacts(
    teams: [i32;2],
    mut score: Option<&mut dnf_game::dungeon::score::Score>,
    source: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    rules: &DamageRules,
    last: &mut Option<i32>,
    stuck: &mut i32,
    direct: Option<CollisionBox>,
    received: Option<&HitPacket>,
    mut queued: Option<QueuedHit>,
    mut delay: Option<&mut pvp::Practice>,
    now: i32,
    effects: &mut Vec<dnf_game::combat::hit_effect::HitEffect>,
) -> Result<Vec<HitPacket>> {
    let mut clock = source.runtime.damage.clock;
    let original = source.objects.instances.len();
    let mut objects = None;
    let result = (|| {
        let mut packets = vec![];
        // 本体 +268 必须看见已有炫纹，也不能把本次命中新产生的物件加入当前攻击遍历。
        for i in 0..=original {
            if i==1 {objects=Some(std::mem::take(&mut source.objects.instances));}
            let mut object=objects.as_mut().map(|list|&mut list[i-1]);
            if target.runtime.hp.dead {
                break;
            }
            // 63DFE0 按身份派发，第一次出队之前物件没有当前 ATK，也没有 ANI 攻击框。
            if received.is_none() && let Some(o) = object.as_deref_mut()
                && o.attack_enabled && o.dual_object() && IsMyControlObject(&source.runtime)
            {
                o.prepare_dual_character(source.runtime.position(), &target.runtime, now)?;
            }
            if object
                .as_ref()
                .is_some_and(|o| o.dead || (received.is_none() && !o.attack_enabled)
                    || (o.attack.is_none() && !received.is_some_and(|p| o.notified_attack(p.target).is_some()))
                    || o.device_attack() || o.fairy().is_some())
            {
                continue;
            }
            let mut native=false;
            let p = if let Some(hit) = &queued {
                // 已经判交的本地通知持有原来源，交付一次即可，不重新遍历场内物件。
                hit.packet.clone()
            } else if let Some(packet) = received {
                let id = object
                    .as_ref()
                    .map(|o| o.local_identity())
                    .or(source.runtime.network_identity);
                if Some(packet.attacker) != id {
                    continue;
                }
                // 先核对受体，再消费指定接触或持续攻击。接收时不依赖本席预警动画的结束位。
                if let Some(o) = object.as_deref_mut()
                    && (target.runtime.network_identity != Some(packet.target)
                        || !o.accept_character_notification(packet))
                {
                    continue;
                }
                // 6F21F5、6EFD24 仍检查 STUCK。绑定受体一次只消费一拳，物件保留独立的命中历史。
                if object.is_none() {
                    let checked=source.checked_direct_hit();
                    if source.smasher_throwing(packet.target) {
                        if !source.receive_smasher_direct(packet) {break;}
                    } else if (checked || source.home_run_confirmation(packet.target)
                        || source.grab_target().is_some() && !source.smasher_dashing()
                            && !source.held_knee_contact(packet.target)
                            && source.direct_hit_flags() != [true, false])
                        && (packet.stuck && !checked
                            || !crate::actor_hit::accept_direct_hit(source, target, packet)?) {
                        break;
                    }
                }
                packet.clone()
            } else {
                // 75DB6E 的虎袭只放行已确认受体的直击，旁边的角色与其他物件仍走原控制端。
                let thrown = object.is_none()
                    && direct.is_some()
                    && IsMyControlObject(&target.runtime)
                    && source
                        .smasher_target()
                        .is_some_and(|id| Some(id) == target.runtime.network_identity);
                if !IsMyControlObject(&source.runtime)
                    && !thrown
                    && !object.as_deref().is_some_and(|o| {
                        target
                            .runtime
                            .network_identity
                            .is_some_and(|id| o.target_controls_contact(id))
                    })
                {
                    continue;
                }
                native=object.as_deref().is_some_and(|o|o.native_contact_only());
                if native && target.runtime.network_identity.is_some_and(|id|
                    !object.as_deref().unwrap().accepts_native_contact(dnf_game::action::Key::Character(id))) {continue;}
                let contact=if object.is_none(){direct}else{None};
                let Some(p) = attempt_player_hit(
                    source,
                    target,
                    object.as_deref_mut(),
                    contact,
                    teams,
                    HitTiming {
                        last_hit: *last,
                        last_stuck: stuck,
                        clock: &mut clock,
                    },
                )?
                else {
                    if native && let Some(o)=object.as_deref_mut(){o.finish_native_contact_attempt()?;}
                    continue;
                };
                // 已登记碰撞历史、接触框、STUCK 和种子。排队后不在形成接触的这一帧执行六次回调。
                if let Some(q) = delay.as_deref_mut() {
                    if let Some(hit) = QueuedHit::capture(p, source, &target.runtime, object.as_deref_mut())? {
                        q.incoming.push(now as u32, hit);
                    } else if native && let Some(o) = object.as_deref_mut() {
                        o.finish_native_contact_attempt()?;
                    }
                    continue;
                }
                p
            };
            let hit = match queued.take() {
                Some(hit) => hit.deliver(source, target, rules, now)?,
                None => receive_attack_hit(&p, source, target, rules, object.as_deref_mut())?,
            };
            if native && let Some(o)=object.as_deref_mut(){o.finish_native_contact_attempt()?;}
            if hit.received {
                if let (Some(score), Some(id)) = (score.as_deref_mut(), source.runtime.network_identity) {
                    score.attack(id[1], now, hit.scoring_hit(), p.stuck);
                }
                *last = Some(now);
                target.runtime.damage.last_collision = Some(p.attacker);
                effects.extend(hit.effect);
                packets.push(p);
            }
            if received.is_some() {
                break;
            }
        }
        Ok(packets)
    })();
    if let Some(mut objects)=objects {
        objects.append(&mut source.objects.instances);
        source.objects.instances = objects;
    }
    if received.is_none() && let Ok(packets)=&result {
        for packet in packets.iter().filter(|p|!p.stuck && Some(p.attacker)!=source.runtime.network_identity) {
            source.objects.queue_bullet_impact(packet,now)?;
        }
    }
    result
}

/// 本帧按组合身份推进抓取，收到 13 时只回放该包，不再次消费直击。
pub(super) enum Exchange<'a> {
    Frame(&'a dnf_game::world::CNRDMap, Option<&'a mut Vec<dnf_protocol::nudp::PeerMessage>>),
    /// 调整练习场两名角色之间的 13h 到达时刻，抓取跟随和动作时钟仍逐帧更新。
    Practice(&'a dnf_game::world::CNRDMap, &'a mut pvp::Practice),
    /// 练习局已经判交的来源。不能用换招后待发的抓取直击再次验证原接触。
    Queued(QueuedHit),
    Received(&'a HitPacket),
    /// 发起席已经按受体及其控制者确认，物件仍属于实际的攻击者。
    Target(&'a HitPacket),
}

/// 与抓取、直接通知共用 APC 敌我规则。
pub(super) fn enemies(a: &Apc, actor: &PlayerCharacter) -> bool {
    if actor.runtime.regeneration_scene.pvp_elapsed_ms.is_some() {
        actor.runtime.pvp_hit_group().is_some_and(|group| a.team != group)
    } else { a.hostile() }
}

/// 只有角色控制端提交伤害。命中事件必须保留扣血前的数值。
pub(super) fn exchange(
    score: Option<&mut dnf_game::dungeon::score::Score>,
    a: &mut Apc,
    actor: &mut PlayerCharacter,
    rules: &DamageRules,
    last: &mut Option<i32>,
    stuck: &mut i32,
    exchange: Exchange<'_>,
    now: i32,
    effects: &mut Vec<dnf_game::combat::hit_effect::HitEffect>,
) -> Result<Vec<HitPacket>> {
    let hero_team=actor.runtime.pvp_group.unwrap_or(0);
    let enemy=enemies(a,actor);
    let attack_apc=actor.runtime.damage.enemy_relation(hero_team,a.team,enemy);
    let attack_actor=a.player.runtime.damage.enemy_relation(a.team,hero_team,enemy);
    if !attack_apc && !attack_actor || a.acknowledged || a.unsummoning() {
        return Ok(vec![]);
    }
    // 5C5110 的跟随和解除也要在非施放端执行。致死或施放者中断时先解除状态九。
    let mut delay = None;
    let mut queued = None;
    let queued_packet;
    let (to_apc, to_actor, received) = match exchange {
        Exchange::Queued(hit) => {
            queued_packet = hit.packet.clone();
            queued = Some(hit);
            (None, None, Some(&queued_packet))
        }
        Exchange::Practice(map, queue) => {
            delay = Some(queue);
            (a.sync_grab(actor, map, false)?, a.player.sync_apc_grab(actor, map, None)?, None)
        }
        Exchange::Frame(map, out) => {
            let to_apc = a.sync_grab(actor, map, out.is_some())?;
            let to_actor = a.player.sync_apc_grab(actor, map, out)?;
            (to_apc, to_actor, None)
        }
        Exchange::Received(packet) | Exchange::Target(packet) => (None, None, Some(packet)),
    };
    let delayed = queued.is_some();
    if a.player.runtime.hp.dead {
        return Ok(vec![]);
    }
    let mut hits = vec![];
    if attack_apc && received.map_or_else(|| checks_contacts(actor, &a.player), |p| p.target == a.identity()) {
        let previous = a.player.runtime.hp.value;
        hits = team_contacts([hero_team.into(),a.team.into()],
            score,
            actor,
            &mut a.player,
            rules,
            &mut a.last_hit,
            &mut a.last_stuck,
            to_apc,
            received,
            queued.take(),
            delay.as_deref_mut(),
            now,
            effects,
        )?;
        if hits.iter().any(|p| !p.stuck) {
            // 延迟交付已按原实例完成命中派生，不再按可能复用的编号查询一次。
            if !delayed {
                party_hit::projectile_contacts(
                    actor, &hits, a.master, IsMyControlObject(&a.player.runtime), now,
                )?;
            }
            a.killer = actor.runtime.network_identity.map(|id| id[1]);
            a.event(actor, previous, true, false, now)?;
        }
    }
    if attack_actor && !a.player.runtime.hp.dead
        && received.map_or_else(|| checks_contacts(&a.player, actor), |p| {
            Some(p.target) == actor.runtime.network_identity
        })
    {
        let previous = a.player.runtime.hp.value;
        let outgoing = team_contacts([a.team.into(),hero_team.into()],
            None,
            &mut a.player,
            actor,
            rules,
            last,
            stuck,
            to_actor,
            received,
            queued,
            delay,
            now,
            effects,
        )?;
        if outgoing.iter().any(|p| !p.stuck) {
            if !delayed {
                party_hit::projectile_contacts(
                    &mut a.player, &outgoing, actor.runtime.network_identity.map(|id| id[1]),
                    IsMyControlObject(&actor.runtime), now,
                )?;
            }
            a.event(actor, previous, false, true, now)?;
        }
        hits.extend(outgoing);
    }
    Ok(hits)
}

/// 4FB700 的异队角色对走相同的 13 回调。发起权、扣血权和击杀编号分属攻击控制者、目标控制者和攻击者。
pub(super) fn apc_contacts(
    source: &mut Apc,
    target: &mut Apc,
    rules: &DamageRules,
    exchange: Exchange<'_>,
    now: i32,
    effects: &mut Vec<dnf_game::combat::hit_effect::HitEffect>,
) -> Result<Vec<HitPacket>> {
    if !source.player.runtime.damage.enemy_relation(source.team,target.team,source.team!=target.team)
        || source.acknowledged || target.acknowledged
        || source.unsummoning() || target.unsummoning()
    {
        return Ok(Vec::new());
    }
    let (direct, received) = match exchange {
        Exchange::Frame(map, out) => {
            let direct = target.sync_grab(&mut source.player, map, out.is_some())?;
            if !checks_contacts(&source.player, &target.player) { return Ok(Vec::new()); }
            (direct, None)
        }
        Exchange::Practice(..) | Exchange::Queued(_) => anyhow::bail!("practice queue only connects the player and opponent"),
        Exchange::Received(_) if IsMyControlObject(&source.player.runtime) => return Ok(Vec::new()),
        Exchange::Target(packet) | Exchange::Received(packet) => (None, Some(packet)),
    };
    if source.player.runtime.hp.dead || target.player.runtime.hp.dead
    {
        return Ok(Vec::new());
    }
    let previous = target.player.runtime.hp.value;
    let own_hp = source.player.runtime.hp.value;
    let hits = team_contacts([source.team.into(),target.team.into()], None, &mut source.player, &mut target.player, rules,
        &mut target.last_hit, &mut target.last_stuck, direct, received, None, None, now, effects)?;
    if hits.iter().any(|p| !p.stuck) {
        party_hit::projectile_contacts(
            &mut source.player,
            &hits,
            target.master,
            IsMyControlObject(&target.player.runtime),
            now,
        )?;
        target.killer = Some(source.identity()[1]);
        target.event(&source.player, previous, true, false, now)?;
        source.event(&target.player, own_hp, false, true, now)?;
    }
    Ok(hits)
}

impl DungeonScene {
    /// 63D94A 在追击到期时量取受体的当前主体。普通命中、未到期和跟随受体的分支不加载图像。
    pub(super) fn measure_dual_targets(&mut self, assets: &mut Assets, local: &mut ActiveCharacter, now: i32) -> Result<()> {
        let ids = std::iter::once(&local.player)
            .chain(self.combat.battle.apcs.iter().map(|a| &a.player))
            .filter(|p| IsMyControlObject(&p.runtime) && !p.runtime.hp.dead)
            .flat_map(|p| &p.objects.instances)
            .filter_map(|o| o.dual_body_target(now))
            .collect::<Vec<_>>();
        if ids.is_empty() { return Ok(()); }
        let actors = std::iter::once((&self.view, &mut local.player))
            .chain(self.others.iter_mut().map(|m| (&m.view, &mut m.active.player)))
            .chain(self.combat.apc_views.iter().zip(&mut self.combat.battle.apcs)
                .filter(|(_, a)| !a.acknowledged).map(|(view, a)| (view, &mut a.player)));
        for (view, target) in actors {
            if !target.runtime.hp.dead && target.runtime.network_identity.is_some_and(|id| ids.contains(&id)) {
                view.measure_current_body(assets, target)?;
            }
        }
        Ok(())
    }

    /// 4FB700 的命中对应本次判交姿态。进入下一次角色更新前交付 13，避免下一动作、
    /// 6E09B6 的身体判定或 4ADA00 的末动作先到，导致接收端丢失直接来源。
    pub(super) fn collect_apc_contacts(&mut self, local: &mut ActiveCharacter, now: i32) -> Result<()> {
        let start = self.combat.battle.hits.len();
        self.attack_apcs(local, now)?;
        if !self.others.is_empty() {
            for hit in self.combat.battle.hits.drain(start..) {
                self.outgoing.push(dnf_protocol::peer::ObjectMessage::Hit(hit).message()?);
            }
        }
        Ok(())
    }

    /// 对每个目标单独维护 STUCK 时钟，副本角色只作为本机 APC 的碰撞目标。
    pub(super) fn attack_apcs(&mut self, local: &mut ActiveCharacter, now: i32) -> Result<()> {
        let mut practice = self.pvp.as_mut().and_then(|p| p.practice.as_mut());
        let Battle {
            apcs,
            hits,
            score,
            target_hit,
            effects,
            ..
        } = &mut self.combat.battle;
        let map = self.world.collision_map();
        let network = !self.others.is_empty();
        // 先交付旧消息，再采集当帧判交。缩短延迟或设为零后也不能让新接触越过旧消息。
        if let Some(queue) = practice.as_deref_mut()
            && let Some(a) = apcs.iter_mut().find(|a| a.is_practice_opponent())
        {
            while let Some(packet) = queue.incoming.pop_due(now as u32, queue.delay_ms) {
                if local.player.runtime.hp.dead || a.player.runtime.hp.dead { continue; }
                let previous = a.player.runtime.hp.value;
                let delivered = exchange(Some(score), a, &mut local.player, &local.rules,
                    &mut self.last_object_hit, &mut self.last_object_stuck,
                    Exchange::Queued(packet), now, effects)?;
                if delivered.iter().any(|p| p.target == a.identity() && !p.stuck) {
                    *target_hit = Some((a.identity(), previous));
                }
            }
        }
        for i in 0..apcs.len() {
            let (before, tail) = apcs.split_at_mut(i);
            let a = &mut tail[0];
            for b in before {
                if a.team == b.team && !a.player.runtime.damage.enemy_relation(a.team,b.team,false)
                    && !b.player.runtime.damage.enemy_relation(b.team,a.team,false) { continue; }
                let ab = apc_contacts(a, b, &local.rules, Exchange::Frame(map, network.then_some(&mut self.outgoing)), now, effects)?;
                let ba = apc_contacts(b, a, &local.rules, Exchange::Frame(map, network.then_some(&mut self.outgoing)), now, effects)?;
                if !self.others.is_empty() {
                    hits.extend(ab);
                    hits.extend(ba);
                }
            }
            let previous = a.player.runtime.hp.value;
            let delivery = if let Some(queue) = practice.as_deref_mut()
                && queue.delay_ms != 0 && a.is_practice_opponent()
            {
                Exchange::Practice(map, queue)
            } else {
                Exchange::Frame(map, network.then_some(&mut self.outgoing))
            };
            let packets = exchange(
                Some(score),
                a,
                &mut local.player,
                &local.rules,
                &mut self.last_object_hit,
                &mut self.last_object_stuck,
                delivery,
                now,
                effects,
            )?;
            // 4F9511 只允许本机角色及其攻击物件选中目标，排除同次交换中的反击。
            if packets.iter().any(|p| p.target == a.identity() && !p.stuck) {
                *target_hit = Some((a.identity(), previous));
            }
            if !self.others.is_empty() {
                hits.extend(packets);
            }
            for m in &mut self.others {
                hits.extend(exchange(
                    None,
                    a,
                    &mut m.active.player,
                    &local.rules,
                    &mut m.last_hit,
                    &mut m.last_stuck,
                    Exchange::Frame(map, network.then_some(&mut self.outgoing)),
                    now,
                    effects,
                )?);
            }
        }
        if network && let Some(seat)=self.local_seat {
            self.combat.battle.publish_smasher_apcs(&mut local.player,
                self.others.iter_mut().map(|m|&mut m.active.player),seat,now)?;
        }
        Ok(())
    }
    /// 13 核对发起席。75DB6E 的虎袭由受体控制席发起，普通攻击由角色控制席发起。
    pub(super) fn receive_apc_hit(
        &mut self,
        local: &mut ActiveCharacter,
        sender: u16,
        p: &HitPacket,
        now: i32,
    ) -> Result<Option<bool>> {
        let Battle {
            apcs,
            effects,
            monsters,
            ..
        } = &mut self.combat.battle;
        if let (Some(i), Some(j)) = (
            apcs.iter().position(|a| a.owns(p.attacker)),
            apcs.iter().position(|a| a.identity() == p.target),
        ) {
            let thrown=apcs[i].identity()==p.attacker && apcs[i].player.smasher_throwing(p.target);
            let author=if thrown{apcs[j].master}else{apcs[i].master};
            if i == j || author != Some(sender)
                || !self.others.iter().any(|m| m.active.actor_id == sender)
                || !f32::from_bits(p.contact_x_bits).is_finite()
                || p.contact_remaining[2..].iter().any(|&size| size < 0)
            {
                return Ok(Some(false));
            }
            let (left, right) = apcs.split_at_mut(i.max(j));
            let (source, target) = if i < j { (&mut left[i], &mut right[0]) }
                else { (&mut right[0], &mut left[j]) };
            let delivery=if thrown {Exchange::Target(p)}else{Exchange::Received(p)};
            let accepted = !apc_contacts(source, target, &local.rules, delivery, now, effects)?.is_empty();
            if accepted && !p.stuck && target.master == Some(local.actor_id)
                && let Some(seat) = self.local_seat
            {
                source.player.objects.send_contact_children(
                    local.actor_id, passive_network(seat), &mut local.player.objects,
                    now, &mut self.outgoing,
                )?;
            }
            return Ok(Some(accepted));
        }
        let Some(a) = apcs.iter_mut().find(|a| {
            a.identity() == p.target
                || a.identity() == p.attacker
                || a.player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.local_identity() == p.attacker)
        }) else {
            return Ok(None);
        };
        if (a.team == 0 || self.pvp.is_some()) && monsters.iter().any(|m| m.identity() == p.target) {
            return Ok(None);
        }
        if !f32::from_bits(p.contact_x_bits).is_finite()
            || p.contact_remaining[2..].iter().any(|&size| size < 0)
        {
            return Ok(Some(false));
        }
        let incoming = a.identity() == p.target;
        let thrown=if incoming {
            std::iter::once(&local.player).chain(self.others.iter().map(|m|&m.active.player))
                .any(|actor|actor.runtime.network_identity==Some(p.attacker)&&actor.smasher_throwing(p.target))
        }else{a.identity()==p.attacker&&a.player.smasher_throwing(p.target)};
        if !self.others.iter().any(|m| m.active.actor_id == sender)
            || thrown && (if incoming {a.master!=Some(sender)} else {p.target!=[0x111,sender]})
            || (!incoming && !thrown && a.master != Some(sender))
        {
            return Ok(Some(false));
        }
        let (actor, last, stuck) =
            if (!incoming && local.player.runtime.network_identity == Some(p.target))
                || (incoming && thrown && local.player.runtime.network_identity == Some(p.attacker)) {
                (
                    &mut local.player,
                    &mut self.last_object_hit,
                    &mut self.last_object_stuck,
                )
            } else if let Some(m) = self.others.iter_mut().find(|m| {
                if incoming && thrown {
                    m.active.player.runtime.network_identity == Some(p.attacker)
                } else if incoming {
                    m.active.actor_id == sender
                } else {
                    m.active.player.runtime.network_identity == Some(p.target)
                }
            }) {
                (&mut m.active.player, &mut m.last_hit, &mut m.last_stuck)
            } else {
                return Ok(Some(false));
            };
        let accepted = !exchange(
            None, a, actor, &local.rules, last, stuck, Exchange::Received(p), now, effects,
        )?.is_empty();
        if accepted && !incoming { a.remember_grab(p); }
        // APC 使用自身的组合身份承受伤害，代发 15h 的席位则是其 master。
        if accepted && !p.stuck && let Some(seat) = self.local_seat {
            let caster = if incoming && a.master == Some(local.actor_id) {
                self.others.iter_mut().find(|m| m.active.actor_id == sender)
                    .map(|m| &mut m.active.player)
            } else if !incoming && local.player.runtime.network_identity == Some(p.target) {
                Some(&mut a.player)
            } else {
                None
            };
            if let Some(caster) = caster {
                caster.objects.send_contact_children(
                    local.actor_id, passive_network(seat), &mut local.player.objects,
                    now, &mut self.outgoing,
                )?;
            }
        }
        Ok(Some(accepted))
    }
}

#[cfg(test)]
include!("apc_test.rs");
