//! 51D8C0 的角色碰撞、944608 的命中回调与受击端结算。对等消息保持原 05、13、14。
use super::*;
use crate::actor_hit::{HitTiming, attempt_player_hit};
use dnf_game::{
    character::equipment_effects::{EquipmentEvent, EventContext},
    combat::{character_hit::{CharacterHitResult, receive_attack_hit, receive_party_hit}, hit_receive::hit_contact},
    jobs::player::PlayerCharacter,
    passive_object::PassiveObject,
};
use dnf_protocol::peer::{HitPacket, ObjectMessage, SetStatePacket, passive_network};

/// 678454、67B7DA 和 6769F1 由物件控制席针对已绑定的受体提交 13。
/// 创建出的银弹附加攻击仍在本次遍历内完成，命中失败也结束对应的单发物件。
fn direct_projectiles(
    actor: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    rules: &dnf_game::combat::damage::DamageRules,
    teams: [i32;2],
    indices: impl Iterator<Item = usize>,
    last_hit: &mut Option<i32>,
    last_stuck: &mut i32,
    outgoing: &mut Vec<dnf_protocol::nudp::PeerMessage>,
    impacts: &mut crate::actor_hit::Impacts,
) -> Result<()> {
    let Some(id) = target.runtime.network_identity else {return Ok(())};
    let now = actor.runtime.resources.now_ms;
    let mut clock = actor.runtime.damage.clock;
    for index in indices {
        if index >= actor.objects.instances.len() { break; }
        let queued = actor.objects.instances[index].pending_character_contact(id);
        if !queued && !actor.objects.instances[index].pending_gravity_contact(target.runtime.position()){continue;}
        let mut objects = std::mem::take(&mut actor.objects.instances);
        let o = &mut objects[index];
        let result = (|| -> Result<bool> {
            let Some(contact) = attempt_player_hit(actor,target,Some(o),None,teams,
                HitTiming {last_hit:*last_hit,last_stuck,clock:&mut clock})? else {return Ok(false)};
            let hit = receive_attack_hit(&contact,actor,target,rules,Some(o))?;
            if !hit.received {return Ok(false);}
            let stuck = contact.stuck;
            outgoing.push(ObjectMessage::Hit(contact).message()?);
            impacts.pending.extend(hit.effect);
            *last_hit = Some(now);
            Ok(!stuck && o.gunner_contact_pending())
        })();
        let finish = if queued {o.finish_native_contact_attempt()}else{Ok(())};
        actor.objects.instances = objects;
        let silver = result?;
        finish?;
        if silver {
            actor.objects.shoot_gunner_contact(index,id,now,outgoing)?;
        }
    }
    Ok(())
}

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

impl Defense {
    /// 普通判交和受体回调都从本次实际攻击表建立装备上下文，保留扣血前的生命值。
    fn receive(
        remote: &mut ActiveCharacter,
        local: &mut ActiveCharacter,
        packet: &HitPacket,
        object: Option<&mut PassiveObject>,
        enemy: bool,
    ) -> Result<(CharacterHitResult, Self)> {
        let attack = object.as_deref().and_then(|o| o.attack.as_ref())
            .unwrap_or(&remote.player.runtime.resources.motions.attack);
        let mut context = equipment::attack_context(remote, attack);
        if object.is_none() {
            context.record_character(
                remote.player.skill_environment.job,
                remote.player.runtime.action.current_attack_skill,
            );
        }
        let before = local.player.runtime.hp.value;
        let receive = if enemy { receive_attack_hit } else { receive_party_hit };
        let hit = receive(packet, &mut remote.player, &mut local.player, &local.rules, object)?;
        context.counter = hit.counter_attack;
        context.back_attack = hit.back_attack;
        if let Some(report) = hit.report {
            context.critical = report.critical;
            context.damage = report.damage;
        }
        Ok((hit, Self { before, after: local.player.runtime.hp.value, context }))
    }
}

impl pvp::Battle {
    /// 688CA0、6B636D 的身体物件由施术者维护。两席按相同的敌我关系取当帧受体。
    pub(super) fn gravity_enemies<'a>(&self,actor:u16,others:impl Iterator<Item=&'a ActiveCharacter>)->Vec<&'a PlayerCharacter>{
        others.filter(|t|self.info.enemies(actor,t.actor_id)).map(|t|&t.player).collect()
    }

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
        if id == local.actor_id {
            source.player.bind_peer_grab_pose(&local.player.runtime);
        }
        self.contacts.remove(&(sender, id));
        true
    }
}

impl DungeonScene {
    /// 防御装备的受击事件在归还施放者的物件表后执行。
    fn defense_events(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        defense: impl IntoIterator<Item = Defense>,
        now: i32,
    ) -> Result<()> {
        let maximum = local.player.runtime.attributes.integer("[hp max]")?;
        for d in defense {
            for (event, ctx) in d.context.hit_events(d.before, d.after, maximum) {
                self.event(local, pvf, event, ctx, now)?;
            }
        }
        Ok(())
    }

    /// 本机是受击控制席，13 由外层派发。命中通知仍用真实的远端角色和碰撞源。
    pub(super) fn receive_pvp_direct(
        &mut self,
        local: &mut ActiveCharacter,
        member: usize,
        index: usize,
        packet: &HitPacket,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        let p = self.pvp.as_mut().context("missing PVP scene")?;
        let now = local.player.runtime.resources.now_ms;
        let remote = &mut self.others[member].active;
        let mut objects = std::mem::take(&mut remote.player.objects.instances);
        let result = Defense::receive(remote, local, packet, objects.get_mut(index), true);
        objects.append(&mut remote.player.objects.instances);
        remote.player.objects.instances = objects;
        let (hit, defense) = result?;
        if !hit.received { return Ok(false); }
        self.impacts.pending.extend(hit.effect);
        self.last_object_hit = Some(now);
        local.player.runtime.damage.last_collision = Some(packet.attacker);
        if !packet.stuck {
            p.last_attacker = remote.actor_id;
            self.defense_events(local, pvf, [defense], now)?;
        }
        Ok(true)
    }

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
        if local.player.has_gravity_hits() {
            let actors=p.gravity_enemies(local.actor_id,self.others.iter().map(|m|&m.active));
            self.combat.battle.sync_gravity_hits(&mut local.player,&actors,now)?;
        }
        for i in 0..self.others.len() {
            if !self.others[i].active.player.has_gravity_hits(){continue;}
            let (before,rest)=self.others.split_at_mut(i);
            let (owner,after)=rest.split_first_mut().unwrap();
            let actors=p.gravity_enemies(owner.active.actor_id,std::iter::once(&*local)
                .chain(before.iter().chain(after.iter()).map(|m|&m.active)));
            self.combat.battle.sync_gravity_hits(&mut owner.active.player,&actors,now)?;
            if let Some(seat)=self.local_seat{
                owner.active.player.publish_gravity_landings(&mut local.player.objects,seat,&mut self.outgoing)?;
            }
        }
        // 7079C0 和 672BE1 已决定 4FAF50 的调用次序，不能用房间席位重排同一轮 13。
        // 单目标临时物件仍由下方接触分派，空队列不分配缓冲，子物件只追加到原实例表末尾。
        if p.live(local.actor_id) && !local.player.runtime.hp.dead {
            let queue = local.player.objects.instances.iter().enumerate()
                .flat_map(|(index, o)| o.native_contact_targets().filter_map(move |key| match key {
                    dnf_game::action::Key::Character(id) if o.pending_character_contact(id) => Some((index, id)),
                    _ => None,
                })).collect::<Vec<_>>();
            for (index, peer) in queue {
                let Some(member) = self.others.iter_mut().find(|m| {
                    let t = &m.active;
                    t.player.runtime.network_identity == Some(peer) && !t.player.runtime.hp.dead
                        && p.info.enemies(t.actor_id, local.actor_id) && p.hittable(t.actor_id, now)
                }) else {
                    // 选敌与分派之间受体已离场时跳过本次，最后一位受体也必须完成回收。
                    let o = &mut local.player.objects.instances[index];
                    o.take_native_contact_for(dnf_game::action::Key::Character(peer));
                    o.finish_native_contact_attempt()?;
                    continue;
                };
                let teams = [i32::from(p.team(local.actor_id)?), i32::from(p.team(member.active.actor_id)?)];
                direct_projectiles(&mut local.player, &mut member.active.player, &local.rules, teams,
                    std::iter::once(index), &mut member.last_hit, &mut member.last_stuck,
                    &mut self.outgoing, &mut self.impacts)?;
            }
        }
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
            let mut wall=None;
            if enemy {
                local.player.sync_palm_body(&mut remote.player)?;
                wall=remote.player.sync_palm_body(&mut local.player)?;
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
                if p.live(local.actor_id) && !local.player.runtime.hp.dead && !remote.player.runtime.hp.dead
                    && p.hittable(id,now) && let Some(first)=local.player.objects.instances.iter()
                        .position(|o|o.pending_character_contact(peer)||o.pending_gravity_contact(remote.player.runtime.position())) {
                    direct_projectiles(&mut local.player,&mut remote.player,&local.rules,[teams[1],teams[0]],first..,
                        &mut member.last_hit,&mut member.last_stuck,&mut self.outgoing,&mut self.impacts)?;
                }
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
                        self.outgoing.push(ObjectMessage::Hit(packet.clone()).message()?);
                        self.impacts.pending.extend(hit.effect);
                        member.last_hit = Some(now);
                        if !packet.stuck {attacks.push((id, hit.counter_attack, hit.back_attack, packet));}
                    }
                }
            }
            if !p.live(id) || !p.hittable(local.actor_id, now) || local.player.runtime.hp.dead {
                continue;
            }
            if enemy && !local.player.objects.instances.is_empty() {
                let mut packets=Vec::new();
                self.combat.battle.attack_duel_guards(&mut remote.player,&mut local.player,&mut packets)?;
                for packet in packets {
                    self.outgoing.push(ObjectMessage::Hit(packet).message()?);
                }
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
                            || o.gravity_direct()
                            // 69B030 的爆炸仍属于施法者，但 51E7F0 从受击控制席分配身份。
                            || (o.local_identity()[0] != passive_network(member.seat)
                                && !(o.created_on_target_of(peer)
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
                        wall.filter(|(identity,_)|Some(*identity)==o.network_identity()).map(|(_,point)|point)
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
                    let (hit, taken) = Defense::receive(remote, local, &packet, object.as_deref_mut(), enemy)?;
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
                    if let Some(report) = hit.report {
                        self.outgoing.push(report.message());
                    }
                    defense.push(taken);
                }
                Ok(())
            })();
            remote.player.objects.instances = objects;
            result?;
            if enemy && let Some(seat)=self.local_seat {
                remote.player.publish_palm_body(&mut local.player,passive_network(seat),now,&mut self.outgoing)?;
                remote.player.objects.send_contact_children(local.actor_id,passive_network(seat),
                    &mut local.player.objects,now,&mut self.outgoing)?;
            }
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
        self.defense_events(local, pvf, defense, now)?;
        for (id, counter, back, packet) in attacks {
            self.body_attack_events(local, pvf, id, counter, back, &packet)?;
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
        if target.player.owns_guard(packet.target) {
            if !enemy {return Ok(false)}
            return self.combat.battle.receive_duel_guard_hit(actor,&mut target.player,packet);
        }
        let body = actor.runtime.network_identity == Some(packet.attacker);
        let wall=enemy && !body && actor.receive_palm_wall(packet,&target.player);
        #[cfg(debug_assertions)]
        let trace = (body && actor.runtime.controlling)
            .then(|| crate::characters::pvp_delay::contact(actor, packet))
            .flatten();
        // 本体 +268 会查询待机炫纹并创建新物件。只在物件本身接触时移出持有表。
        let mut objects = if body {Vec::new()} else {std::mem::take(&mut actor.objects.instances)};
        let mut object = objects
            .iter_mut()
            .find(|o| o.local_identity() == packet.attacker);
        // 5D77B7 的发起权在受体，不能用普通的受击席通知伪造一次未曾挂接的命中。
        if let Some(o)=object.as_deref_mut().filter(|o|o.target_controls_contact(packet.target))
            && (!enemy || !actor_dispatch::accept_area_hit(o,&target.player,packet)) {
            actor.objects.instances=objects;
            return Ok(false);
        }
        // 施放端指定的 13 不能再从受击方反向提交。
        if !wall && object.as_deref().is_some_and(|o|o.native_contact_only()||o.gravity_direct()) {
            actor.objects.instances = objects;
            return Ok(false);
        }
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
        if !body {actor.objects.instances = objects;}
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
        // 6769F1 由弹体控制席创建光属性临时命中。目标席只回放随后携带真实接触点的 13。
        if enemy && actor.runtime.controlling && !packet.stuck && !body
            && let Some(parent)=actor.objects.instances.iter().position(|o|o.local_identity()==packet.attacker && o.gunner_contact_pending())
            && let Some(child)=actor.objects.shoot_gunner_contact(parent,packet.target,now,&mut self.outgoing)? {
            let teams=[i32::from(p.team(source.actor_id)?),i32::from(p.team(id)?)];
            direct_projectiles(actor,&mut target.player,&source.rules,teams,child..,
                &mut member.last_hit,&mut member.last_stuck,&mut self.outgoing,&mut self.impacts)?;
        }
        #[cfg(debug_assertions)]
        if let Some(trace) = trace {
            trace.report(actor, packet);
        }
        if enemy && body && actor.runtime.controlling && !packet.stuck {
            self.body_attack_events(local, pvf, id, hit.counter_attack, hit.back_attack, packet)?;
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
        packet: &HitPacket,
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
        let [y,z,w,d,h]=packet.contact_remaining;
        ctx.contact=Some([f32::from_bits(packet.contact_x_bits) as i16,y,z,w,d,h]);
        let attack=&r.resources.motions.attack;
        let wait=local.effects.requires_damage_report
            && (attack.weapon_damage_apply || attack.damage>0. || attack.absolute_damage>0);
        let now = r.resources.now_ms;
        self.event(
            local,
            pvf,
            EquipmentEvent::EventAttackSuccess,
            ctx.clone(),
            now,
        )?;
        if wait {
            self.combat.pending_damage.push(ctx);
            return Ok(());
        }
        self.event(local, pvf, EquipmentEvent::AttackSuccess, ctx, now)
    }
}
