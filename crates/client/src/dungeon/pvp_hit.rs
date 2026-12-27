//! 51D8C0 的角色碰撞、944608 的命中回调与受击端结算。对等消息保持原 05、13、14。
use super::*;
use crate::actor_hit::{HitTiming, attempt_player_hit};
use dnf_game::{
    character::equipment_effects::{EquipmentEvent, EventContext},
    combat::{character_hit::{receive_attack_hit, receive_party_hit}, hit_receive::hit_contact},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{HitPacket, ObjectMessage, SetStatePacket, passive_network};

/// 状态参数中的身份是 +48 返回的组合整数，不能拿命中历史下标或席位替代。
fn key(id: [u16; 2]) -> u32 {
    u32::from(id[0]) << 16 | u32::from(id[1])
}

/// 由受击控制端计算时保留装备事件的前后 HP，结束角色借用后再执行装备效果。
struct Defense {
    before: i32,
    after: i32,
    context: EventContext,
}

impl pvp::Battle {
    /// 79740A、796170、76DB6F 从已知房间查找目标。扯技的接触可能发生在前一个动作。
    pub(super) fn prepare_grab(
        &mut self,
        source: &mut ActiveCharacter,
        local: &ActiveCharacter,
        packet: &SetStatePacket,
        target: [u16; 2],
    ) -> bool {
        let sender = source.actor_id;
        let id = target[1];
        if target[0] != packet.network_id
            || !self.info.enemies(sender, id)
            || !self.live(sender)
            || !self.hittable(id, local.player.runtime.resources.now_ms)
        {
            return false;
        }
        // 本机是受击者时，必须亲自发过本体成功命中。旁观端两条独立链路可能反序到达。
        if id == local.actor_id && !self.contacts.contains(&(sender, id)) {
            return false;
        }
        if !source.player.bind_peer_grab(target, packet.state) {
            return false;
        }
        self.contacts.remove(&(sender, id));
        true
    }
}

impl DungeonScene {
    /// 51D914 只遍历指向本机控制者的普通碰撞。抓取附加对象由双方各按自己的动作时钟推进。
    pub(super) fn pvp_collisions(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        let p = self.pvp.as_mut().context("missing PVP scene")?;
        let now = local.player.runtime.resources.now_ms;
        let map = self.world.collision_map();
        let local_id = local
            .player
            .runtime
            .network_identity
            .context("missing PVP identity")?;
        let mut defense = Vec::new();
        let mut attacks = Vec::new();
        let mut clock = local.player.runtime.damage.clock;
        for member in &mut self.others {
            let remote = &mut member.active;
            let id = remote.actor_id;
            let peer = remote
                .player
                .runtime
                .network_identity
                .context("missing PVP peer")?;
            let enemy = p.info.enemies(id, local.actor_id);
            let teams = [i32::from(p.team(id)?), i32::from(p.team(local.actor_id)?)];
            let mut direct = None;
            if enemy {
                let outgoing =
                    local
                        .player
                        .sync_target_with(&mut remote.player, key(peer), map, None)?;
                direct = remote.player.sync_target_with(
                    &mut local.player,
                    key(local_id),
                    map,
                    Some(&mut self.outgoing),
                )?;
                // 7978CD、7893B5、78ACB6 由施放端指定接触点，不能再对全场扫一次攻击框。
                if let Some(bounds) = outgoing
                    && p.live(local.actor_id)
                    && !local.player.runtime.hp.dead
                    && !remote.player.runtime.hp.dead
                    && p.hittable(id, now)
                    && let Some(packet) = attempt_player_hit(
                        &mut local.player,
                        &mut remote.player,
                        None,
                        Some(bounds),
                        [teams[1], teams[0]],
                        HitTiming {
                            last_hit: member.last_hit,
                            last_stuck: &mut member.last_stuck,
                            clock: &mut clock,
                        },
                    )?
                {
                    let hit = receive_attack_hit(
                        &packet,
                        &mut local.player,
                        &mut remote.player,
                        &local.rules,
                        None,
                    )?;
                    if hit.received {
                        self.outgoing.push(ObjectMessage::Hit(packet).message()?);
                        self.impacts.pending.extend(hit.effect);
                        member.last_hit = Some(now);
                        attacks.push((id, hit.counter_attack, hit.back_attack));
                    }
                }
            }
            if !p.live(id) || !p.hittable(local.actor_id, now) || local.player.runtime.hp.dead {
                continue;
            }
            let mut objects = std::mem::take(&mut remote.player.objects.instances);
            let mut projectiles = Vec::new();
            let result = (|| -> Result<()> {
                for mut object in std::iter::once(None).chain(objects.iter_mut().map(Some)) {
                    if local.player.runtime.hp.dead {
                        break;
                    }
                    let contact = if let Some(o) = object.as_deref() {
                        if o.dead
                            || !o.attack_enabled
                            // 69B030 的爆炸仍属于施法者，但 51E7F0 从受击控制席分配身份。
                            || (o.local_identity()[0] != passive_network(member.seat)
                                && !(o.is_contact_explosion_of(peer)
                                    && o.network_identity().is_some_and(|[net, _]| {
                                        p.info.seats.changes.iter().enumerate().any(|(i, s)| {
                                            passive_network(i as u8) == net
                                                && s.actor != dnf_protocol::pvp::EMPTY
                                                && !p.observes(s.actor)
                                        })
                                    })))
                            || !o.can_attack_team(teams[0], teams[1])
                        {
                            continue;
                        }
                        None
                    } else {
                        direct
                    };
                    let Some(packet) = attempt_player_hit(
                        &mut remote.player,
                        &mut local.player,
                        object.as_deref_mut(),
                        contact,
                        teams,
                        HitTiming {
                            last_hit: self.last_object_hit,
                            last_stuck: &mut self.last_object_stuck,
                            clock: &mut clock,
                        },
                    )?
                    else {
                        continue;
                    };
                    let attack = object
                        .as_deref()
                        .and_then(|o| o.attack.as_ref())
                        .unwrap_or(&remote.player.runtime.resources.motions.attack);
                    let mut context = equipment::attack_context(remote, attack);
                    if object.is_none() {
                        context.record_character(
                            remote.player.skill_environment.job,
                            remote.player.runtime.action.current_attack_skill,
                        );
                    }
                    let before = local.player.runtime.hp.value;
                    let receive = if enemy {
                        receive_attack_hit
                    } else {
                        receive_party_hit
                    };
                    let hit = receive(
                        &packet,
                        &mut remote.player,
                        &mut local.player,
                        &local.rules,
                        object.as_deref_mut(),
                    )?;
                    if !hit.received {
                        continue;
                    }
                    self.outgoing
                        .push(ObjectMessage::Hit(packet.clone()).message()?);
                    self.impacts.pending.extend(hit.effect);
                    self.last_object_hit = Some(now);
                    local.player.runtime.damage.last_collision = Some(packet.attacker);
                    if packet.attacker == peer && contact.is_none() && enemy {
                        if packet.stuck {
                            p.contacts.remove(&(id, local.actor_id));
                        } else {
                            p.contacts.insert((id, local.actor_id));
                        }
                    }
                    if packet.stuck {
                        continue;
                    }
                    if let Some(o) = object && o.definition.index == 23008 {
                        projectiles.push((o.id, hit_contact(&packet)));
                    }
                    p.last_attacker = if enemy { id } else { dnf_protocol::pvp::EMPTY };
                    context.counter = hit.counter_attack;
                    context.back_attack = hit.back_attack;
                    if let Some(report) = hit.report {
                        context.critical = report.critical;
                        context.damage = report.damage;
                        self.outgoing.push(report.message());
                    }
                    defense.push(Defense {
                        before,
                        after: local.player.runtime.hp.value,
                        context,
                    });
                }
                Ok(())
            })();
            remote.player.objects.instances = objects;
            result?;
            // 恢复实例集合后才允许追加子物件，先发命中 13h，再发子物件 15h。
            if !projectiles.is_empty() {
                for (projectile, contact) in projectiles {
                    remote.player.objects.mage_projectile_contact(
                        projectile, contact, local.actor_id, true, now,
                    )?;
                }
                if let Some(seat) = self.local_seat {
                    remote.player.objects.send_contact_children(
                        local.actor_id, passive_network(seat), &mut local.player.objects,
                        now, &mut self.outgoing,
                    )?;
                }
            }
        }
        let maximum = local.player.runtime.attributes.integer("[hp max]")?;
        for d in defense {
            for (event, ctx) in d.context.hit_events(d.before, d.after, maximum) {
                self.event(local, pvf, event, ctx, now)?;
            }
        }
        for (id, counter, back) in attacks {
            self.body_attack_events(local, pvf, id, counter, back)?;
        }
        Ok(())
    }

    /// 9446F9 通过碰撞源而非发包者定位攻击方。13 没有技能号，按到达时的真实动作分派 +268。
    pub(super) fn pvp_hit_reply(
        &mut self,
        index: usize,
        local: &mut ActiveCharacter,
        packet: &HitPacket,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        let p = self.pvp.as_ref().context("missing PVP scene")?;
        let now = local.player.runtime.resources.now_ms;
        let (before, rest) = self.others.split_at_mut(index);
        let (member, after) = rest.split_first_mut().context("missing PVP target")?;
        let target = &mut member.active;
        let id = target.actor_id;
        if !p.hittable(id, now) || target.player.runtime.hp.dead
            || packet.contact_remaining[2..].iter().any(|&size| size < 0)
        {
            return Ok(false);
        }
        let owns = |a: &PlayerCharacter| {
            a.runtime.network_identity == Some(packet.attacker)
                || a.objects
                    .instances
                    .iter()
                    .any(|o| !o.dead && o.local_identity() == packet.attacker)
        };
        let source = if owns(&local.player) {
            &mut *local
        } else if let Some(m) = before
            .iter_mut()
            .chain(after)
            .find(|m| owns(&m.active.player))
        {
            &mut m.active
        } else {
            return Ok(false);
        };
        if !p.live(source.actor_id) {
            return Ok(false);
        }
        let enemy = p.info.enemies(source.actor_id, id);
        let actor = &mut source.player;
        let body = actor.runtime.network_identity == Some(packet.attacker);
        #[cfg(debug_assertions)]
        let trace = (body && actor.runtime.controlling)
            .then(|| crate::characters::pvp_delay::contact(actor, packet))
            .flatten();
        let mut objects = std::mem::take(&mut actor.objects.instances);
        let object = objects
            .iter_mut()
            .find(|o| o.local_identity() == packet.attacker);
        let attack = object
            .as_deref()
            .and_then(|o| o.attack.as_ref())
            .unwrap_or(&actor.runtime.resources.motions.attack);
        let result = if enemy || attack.attack_friend {
            let receive = if enemy {
                receive_attack_hit
            } else {
                receive_party_hit
            };
            Some(receive(
                packet,
                actor,
                &mut target.player,
                &source.rules,
                object,
            ))
        } else {
            None
        };
        actor.objects.instances = objects;
        let Some(hit) = result.transpose()? else {
            return Ok(false);
        };
        if !hit.received {
            return Ok(false);
        }
        // 攻击席和旁观席只登记已经受理的交集，等待目标控制者创建爆炸。
        party_hit::projectile_contacts(actor, std::slice::from_ref(packet), Some(id), false, now)?;
        self.impacts.pending.extend(hit.effect);
        member.last_hit = Some(now);
        #[cfg(debug_assertions)]
        if let Some(trace) = trace {
            trace.report(actor, packet);
        }
        if body && actor.runtime.controlling && !packet.stuck {
            self.body_attack_events(local, pvf, id, hit.counter_attack, hit.back_attack)?;
        }
        Ok(true)
    }

    /// 只有本体控制者触发装备攻击成功事件，受击端及旁观者不复算。
    fn body_attack_events(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        id: u16,
        counter: bool,
        back: bool,
    ) -> Result<()> {
        let target = &self
            .others
            .iter()
            .find(|m| m.active.actor_id == id)
            .context("missing PVP target")?
            .active;
        let r = &local.player.runtime;
        let mut ctx = equipment::attack_context(target, &r.resources.motions.attack);
        ctx.record_character(
            local.player.skill_environment.job,
            r.action.current_attack_skill,
        );
        ctx.counter = counter;
        ctx.back_attack = back;
        let now = r.resources.now_ms;
        self.event(
            local,
            pvf,
            EquipmentEvent::EventAttackSuccess,
            ctx.clone(),
            now,
        )?;
        self.event(local, pvf, EquipmentEvent::AttackSuccess, ctx, now)
    }
}
