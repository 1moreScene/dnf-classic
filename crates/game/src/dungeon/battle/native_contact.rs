//! 原生物件使用普通 13 回放六回调；控制席取样接触，受体控制席结算生命。
use crate::global::attack::AddHitObject;
use crate::global::object::{GetDirection, GetState, GetXPos, GetZPos, IsMyControlObject};
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::action::{Key, Kind};
use crate::passive_object::NativeTarget;

use crate::global::network::GetObjectId;

/// 旁观一次 13h 或本机普通接触。保留 ATK 的伤害开关，区分零伤、回避和成功扣血。
#[cfg(test)]
#[derive(serde::Serialize)]
pub(super) struct ObjectStrike {
    pub(super) obj: u32,
    instance: u32,
    time: i32,
    pub(super) stuck: bool,
    has_damage: bool,
    pub(super) loss: i32,
}

#[cfg(test)]
impl ObjectStrike {
    /// 在单个物件的 strike_packet 返回后立刻取差值，不含随后的反馈、其他接触或持续异常。
    pub(super) fn sample(o: &crate::passive_object::PassiveObject, time: i32, stuck: bool,
                         before: i32, after: i32) -> Self {
        Self {
            obj: o.definition.index,
            instance: o.id,
            time,
            stuck,
            has_damage: o.attack.as_ref().is_some_and(|a| a.has_damage()),
            loss: before.saturating_sub(after),
        }
    }
}

impl Monster {
    /// 4FAF50 的 STUCK 在攻击控制端读取目标防御，13 保留本次抽样和公共随机种子。
    pub(super) fn native_character_contacts(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &mut [Apc],
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
    ) -> Result<()> {
        let mut manual = self.objects.take_native_hits();
        for o in &mut self.objects.instances {
            o.take_monster_append_hits(&mut manual);
        }
        let penalty = self.attack_stuck_penalty();
        let attacker = self.attack_values();
        let mut contacts = Vec::new();
        for (i, o) in self.objects.instances.iter().enumerate() {
            // 6CDAD0 的手动接触和 51D914 的普通动画框都要核对受体控制席。
            let blue = o.definition.index == 51325;
            let reported = o.target_reports_contact();
            let append = !manual.is_empty() && o.monster_appends_hit();
            if o.dead || !o.attack_enabled
                || (!reported && !append && (!o.has_native_contact() || (!blue && !o.native_controls()))) {
                continue;
            }
            let Some(attack) = &o.attack else { continue };
            for (actor, team) in std::iter::once((&*player, player.runtime.combat_team()))
                .chain(
                    party
                        .others
                        .iter()
                        .filter(|_| !reported)
                        .map(|p| (*p, p.runtime.combat_team())),
                )
                .chain(
                    apcs.iter()
                        .filter(|a| !a.acknowledged && !a.unsummoning())
                        .map(|a| (&a.player, a.team)),
                )
            {
                let r = &actor.runtime;
                let Some(id) = r.network_identity else {
                    continue;
                };
                // 51D914 检查受体控制席。后面的 4FB700 及 ATK 许可已区分同队和异队。
                if reported && (!IsMyControlObject(r) || !r.scene_allows_hit()) {
                    continue;
                }
                let mut requests = manual.iter().filter(|(source, h)| {
                    *source == o.local_identity() && h.target == Key::Character(id)
                });
                let forced = requests.next();
                if append && forced.is_none() {
                    continue;
                }
                if blue && (!IsMyControlObject(r) || forced.is_none()) {
                    continue;
                }
                if forced.is_none()
                    && (!o.can_attack_with_source(self.team(), team, &self.reaction.runtime, false)
                        || !r.can_receive_checked_hit())
                {
                    continue;
                }
                if forced.is_none() && o.history.objects.contains(&GetObjectId(id)) {
                    continue;
                }
                let bounds = if let Some((_, hit)) = forced {
                    if hit.flags[0] != 0 && !r.can_receive_checked_hit() {
                        continue;
                    }
                    hit.contact
                } else {
                    let Some(f) = r.resources.motions.current_frame() else {
                        continue;
                    };
                    let Some(bounds) = intersect_animation_boxes(
                        o.attack_box_slice(),
                        o.position(),
                        o.motion.right,
                        &f.damage_boxes,
                        r.position(),
                        GetDirection(&r.resources) == MovementDirection::Right,
                    ) else {
                        continue;
                    };
                    bounds
                };
                let back = HitDirectionContext::back_attack(
                    attack,
                    o.direction(GetXPos(r)),
                    GetDirection(&r.resources),
                );
                let chance = if forced.is_some_and(|(_, h)| h.flags[1] == 0) {
                    0.
                } else {
                    StuckAttackValues::from(attack).chance(
                        o.history.objects.len() as i32 + 1,
                        // 4FB05A 与 4FE5EC 均取 +2B8，和受体记录的所属怪物一致。
                        r.damage.last_hit.recent_other(now, self.identity()),
                        back,
                        self.attack_stuck_penalty(),
                        r.stuck_defense(back)?,
                        None,
                    )
                };
                let candidate = native_scene::character(actor, Kind::Character(0), team)
                    .unwrap()
                    .candidate;
                let target = NativeTarget {
                    candidate,
                    state: GetState(&r.action).native_code(),
                    height: r.height,
                    sleeping: IsValidActiveStatus(
                        r,
                        crate::character::active_status::ActiveStatus::Sleep,
                    ),
                    grabbable: crate::character::grab::Grab::eligible(r),
                };
                contacts.push((i, id, bounds, chance, reported, append, target));
                if append {
                    // 跨过多个 ACT 帧时，同一受体的每条 APPEND HIT 都是独立的 4FAF50。
                    contacts.extend(requests.map(|(_, h)| (i, id, h.contact, chance, reported, append, target)));
                }
            }
        }
        let mut feedback = Vec::new();
        let mut reported_contact = false;
        let root = self.identity();
        let owner = self.position();
        for (i, id, bounds, chance, reported, append, target) in contacts {
            // 零贯穿弹可能在同帧第一次判交后已经销毁。
            if self.objects.instances[i].dead { continue; }
            if reported {
                use crate::combat::character_hit::HitCharacter;
                let o = &mut self.objects.instances[i];
                let victim = if player.runtime.network_identity == Some(id) {
                    &mut *player
                } else if let Some(a) = apcs.iter_mut().find(|a| a.identity() == id) {
                    &mut a.player
                } else {
                    continue;
                };
                if !AddHitObject(&mut o.history, GetObjectId(id))
                    || victim.runtime.can_calculate_hit_damage() && victim.intercept_projectile(o, bounds)? {
                    continue;
                }
            }
            let stuck = StuckAttackValues::roll(chance, || player.runtime.damage.random_value());
            let source = self.objects.instances[i].local_identity();
            let packet =
                crate::global::network::SendHitObjectPacket(player, source, id, bounds, stuck);
            let o = &mut self.objects.instances[i];
            if o.definition.index == 30004 && let Some(zombie) = &mut self.zombie {
                if player.runtime.network_identity == Some(id) {
                    zombie.eye_contact(o, stuck, id[1], Some(player))?;
                } else if let Some(a) = apcs.iter_mut().find(|a| a.identity() == id) {
                    let controller = a.master.unwrap_or(id[1]);
                    let local = player.runtime.network_identity.is_some_and(|p| p[1] == controller);
                    zombie.eye_contact(o, stuck, controller, local.then_some(&mut a.player))?;
                } else {
                    zombie.eye_contact(o, stuck, id[1], None)?;
                }
            }
            o.jol_hit(stuck,bounds);
            if reported || append {
                if append {
                    // AEF913 不经过 4FEF15 的普通碰撞去重。历史仍可供后续普通攻击读取。
                    AddHitObject(&mut o.history, GetObjectId(id));
                }
                o.target_reported_hit(&packet, now, || player.runtime.damage.random_value())?;
                reported_contact = true;
            } else {
                o.native_notified_hit(&packet, now)?;
                o.native_contact_target(target, stuck, now)?;
                AddHitObject(&mut o.history, GetObjectId(id));
            }
            let attack = o.attack.clone().context("missing native contact ATK")?;
            let stats = attacker.monster_projectile(o);
            let contact = Contact {
                bounds,
                direction: o.direction(target.candidate.position[0]),
                facing: facing(o.motion.right),
                custom: o.hit_effect,
            };
            if player.runtime.network_identity == Some(id) {
                let before = player.runtime.hp.value;
                Self::strike_packet(
                    (&self.data, o.object_flags(), penalty),
                    &stats,
                    (source, root),
                    super::StrikeOrigin {object:o.position(),owner},
                    party.equipment_hits,
                    player,
                    rules,
                    &attack,
                    o.history.objects.len(),
                    contact,
                    effects,
                    Some(&packet),
                    None,
                )?;
                #[cfg(test)]
                if let Some(hits) = &mut self.audit_object_hits {
                    hits.push(ObjectStrike::sample(o, now, stuck, before, player.runtime.hp.value));
                }
                if (reported || append) && player.runtime.hp.value < before && attack.is_hit_number_increasing
                    && !player.charging_stand_alone() {
                    party.score.add(id[1], 6, -1);
                }
                if !stuck
                    && !o.temporary_hit()
                    && IsMyControlObject(&player.runtime)
                    && let Some(order) = &mut self.summoner_support
                {
                    order.record_mark_contact(id, bounds);
                }
                feedback.push((id, before, stuck));
            } else if let Some(a) = apcs.iter_mut().find(|a| a.identity() == id) {
                let before = a.player.runtime.hp.value;
                Self::strike_packet(
                    (&self.data, o.object_flags(), 0.),
                    &stats,
                    (source, root),
                    super::StrikeOrigin {object:o.position(),owner},
                    party.equipment_hits,
                    &mut a.player,
                    rules,
                    &attack,
                    o.history.objects.len(),
                    contact,
                    effects,
                    Some(&packet),
                    None,
                )?;
                feedback.push((id, before, stuck));
            }
            o.finish_temporary_contact();
            if o.definition.index == 30004 {
                o.resolve_piercing(0, || player.runtime.damage.random_value())?;
            }
            if !party.others.is_empty() {
                party.hits.push(packet);
            }
        }
        for o in &mut self.objects.instances {
            reported_contact |= o.finish_monster_append_hits()?;
        }
        if reported_contact {
            // AE5820 的 33h 先于行为产生的 15h。预警在本帧稍后由 resolve_monster_summons 建立。
            self.objects.resolve_directed(now)?;
            self.objects.collect_outputs();
        }
        if self.zombie.is_some() {
            self.publish_eye_explosion(player, party, now)?;
        }
        for (id, before, stuck) in feedback {
            if player.runtime.network_identity == Some(id) {
                if party.controller {
                    self.actor_ai_event(player, ai::Event::Attack(stuck), now)?;
                }
            } else if let Some(a) = apcs.iter_mut().find(|a| a.identity() == id) {
                if !stuck {
                    a.monster_event(self, before, true, now)?;
                }
                if party.controller {
                    self.actor_ai_event(&a.player, ai::Event::Attack(stuck), now)?;
                }
            }
        }
        for (source, h) in manual {
            if let Key::Monster(target) = h.target {
                let chance = if h.flags[1] == 0 {
                    0.
                } else {
                    party
                        .before
                        .iter()
                        .chain(party.after)
                        .find(|m| m.identity() == target)
                        .and_then(|m| {
                            self.objects
                                .instances
                                .iter()
                                .find(|o| o.local_identity() == source)
                                .and_then(|o| {
                                    o.attack.as_ref().map(|a| {
                                        m.stuck_chance(
                                            a,
                                            o.direction(m.position()[0]),
                                            1,
                                            self.identity(),
                                            false,
                                            0.,
                                            now,
                                        )
                                    })
                                })
                        })
                        .unwrap_or_default()
                };
                let stuck =
                    StuckAttackValues::roll(chance, || player.runtime.damage.random_value());
                party.summons.native_manual_monsters.push(
                    crate::global::network::SendHitObjectPacket(
                        player, source, target, h.contact, stuck,
                    ));
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 手动 4FAF50 绕过 ANI 判交历史，仍交给相同怪物命中及受体控制端消费者。
    pub(super) fn resolve_native_monster_contacts(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
        online: bool,
    ) -> Result<()> {
        for p in std::mem::take(&mut self.summons.native_manual_monsters) {
            if self.monster_hit_at(player, self.local_actor(), &p, now, None)? && online {
                self.hits.push(p);
            }
        }
        Ok(())
    }

    /// 接收不重做几何和 STUCK；可靠传输的重复序号由 NUDP 处理，不能拿 16 位种子当永久唯一号。
    pub fn receive_native_contact(
        &mut self,
        sender: u16,
        p: &HitPacket,
        actor: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(Some(false));
        };
        let apc = self
            .apcs
            .iter()
            .position(|a| a.identity() == p.target && !a.acknowledged);
        if actor.runtime.network_identity != Some(p.target) && apc.is_none() {
            return Ok(None);
        }
        // 51D914 查受体控制权。异席的 +268 在 13h 到达时执行，+274 已由受体处理。
        if let Some(source) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.attacker && (m.dragon_body_callback() || m.spirit_body_callback() || m.rune_ghost_attack() || m.huntress_trying())
        }) {
            let (target, owner, team) = if let Some(i) = apc {
                let a = &mut self.apcs[i];
                (&mut a.player, a.master, a.team)
            } else {
                let owner = actor.runtime.network_identity.filter(|id| id[0] == 0x111).map(|id| id[1]);
                let team = actor.runtime.combat_team();
                (actor, owner, team)
            };
            if sender == self.roster.local || owner != Some(sender) || source.master() == Some(sender)
                || source.acknowledged || source.hp <= 0 || !source.enemy_of_character(target, team)
                || !f32::from_bits(p.contact_x_bits).is_finite()
                || p.contact_remaining[2..].iter().any(|&v| v < 0)
            {
                return Ok(Some(false));
            }
            if source.huntress_trying() {
                if p.stuck || source.master()!=Some(self.roster.local) || source.consumed || apc.is_some(){
                    return Ok(Some(false));
                }
                source.huntress_hit(target,now)?;
                source.consumed=true;
                return Ok(Some(true));
            }
            if source.rune_ghost_attack() {
                return Ok(Some(source.rune_contact(p.target, target.runtime.attributes.integer("[hp max]")?, p.stuck, now)?));
            }
            if source.spirit_body_callback() {
                let r=&mut target.runtime;
                return Ok(Some(source.spirit_contact(p.target,r.position(),r.height,p.stuck,
                    source.master()==Some(self.roster.local),||r.damage.random_value())));
            }
            if !source.note_dragon_body_contact(p){return Ok(Some(false));}
            source.sius_contact(target)?;
            if source.master() == Some(self.roster.local) && !p.stuck {
                source.report_remote_heart(p, target.runtime.hp.value, target.runtime.position(), &mut self.summons);
                source.wing_impact(now)?;
            }
            return Ok(Some(true));
        }
        // 7F32D0 的常驻攻击槽在待机或行走时同样参与 13。接收者不再次申请附着。
        if let Some(m) = self.monsters.iter_mut().find(|m| m.identity()==p.attacker && (m.huntress.is_some() && m.state==State::Custom(0) || m.attaches_on_contact() || m.hold_slot().is_some() || m.direct_bite_actor() || m.tree_grab_slot().is_some() || m.ice_tiger_slot().is_some() || (m.tree.is_some() || m.tiger_bound() || m.bantu_bound()) && m.biting(p.target))) {
            let bite=m.accepts_bite_hit(p);
            if sender == self.roster.local || m.master()!=Some(sender) || m.acknowledged || m.hp <= 0
                || actor.runtime.network_identity != Some(p.target) || (m.consumed && !bite)
                || !(bite || m.ice_tiger_slot().is_some() || m.tree_grab_slot().is_some() || m.pounce_contact() || m.hold_slot().is_some() || m.attaches_on_contact() && matches!(m.state, State::Waiting | State::Moving))
                || !crate::combat::hit_receive::hit_contact(p).origin[0].is_finite() {
                return Ok(Some(false));
            }
            m.apply_body_hit(p, actor, &mut self.equipment_hits, &self.rules, &mut self.effects)?;
            if bite {
                if m.huntress.is_some(){m.native.sounds.push("WRAITH_KISS");}
                m.record_bite_hit(p);
                m.king_bite_status(actor)?;
            }
            m.consumed=true;
            return Ok(Some(true));
        }
        // 877CF5 的受体由当前角色身份核对。原槽 7 的延迟命中可晚于主体结束。
        if let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==p.attacker && m.rush_contact(p)) {
            if sender==self.roster.local || m.master()!=Some(sender) || !m.accept_rush_hit(p,now) {
                return Ok(Some(false));
            }
            if let Some(a)=apc {
                let victim=&mut self.apcs[a];
                let before=victim.player.runtime.hp.value;
                m.apply_body_hit(p,&mut victim.player,&mut Vec::new(),&self.rules,&mut self.effects)?;
                victim.monster_event(m,before,true,now)?;
            } else {
                m.apply_body_hit(p,actor,&mut self.equipment_hits,&self.rules,&mut self.effects)?;
            }
            return Ok(Some(true));
        }
        // 7E21F0 手动接触使用固定尺寸。普通 ANI 交集继续走原 13 分派。
        if let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.attacker && m.ground_contact(p))
        {
            if sender == self.roster.local
                || m.master() != Some(sender)
                || !m.accepts_ground_contact(p)
            {
                return Ok(Some(false));
            }
            if let Some(a) = apc {
                let victim = &mut self.apcs[a];
                let before = victim.player.runtime.hp.value;
                m.apply_body_hit(
                    p,
                    &mut victim.player,
                    &mut Vec::new(),
                    &self.rules,
                    &mut self.effects,
                )?;
                victim.monster_event(m, before, true, now)?;
            } else {
                m.apply_body_hit(
                    p,
                    actor,
                    &mut self.equipment_hits,
                    &self.rules,
                    &mut self.effects,
                )?;
            }
            m.reinforcement
                .as_mut()
                .unwrap()
                .quake_targets
                .push(p.target);
            return Ok(Some(true));
        }
        // 944736 → 7AB650 → 4F9350。受体已在发包席扣血，此处仅向攻击者交付本体接触。
        if let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.attacker && m.act_movement.as_ref().is_some_and(|e| e.contacts.is_some())
        }) {
            let (target, owner, team) = if let Some(i) = apc {
                let a = &self.apcs[i];
                (&a.player, a.master, a.team)
            } else {
                (&*actor, (p.target[0] == 0x111).then_some(p.target[1]), actor.runtime.combat_team())
            };
            if sender == self.roster.local || owner != Some(sender)
                || m.master() != Some(self.roster.local) || m.acknowledged || m.hp <= 0
                || !m.enemy_of_character(target, team)
            {
                return Ok(Some(false));
            }
            let Some(frame) = m.act_movement.as_mut().and_then(|e| e.contacts.as_mut())
                .and_then(|contacts| contacts.accept(&m.animation.clip, p)) else {
                return Ok(Some(false));
            };
            m.actor_event(target, ai::Event::Attack(p.stuck), now)?;
            m.contact_frame(frame);
            return Ok(Some(true));
        }
        // 944736 的物件 +268 独立于受体 +274。发送席已计算伤害，此处不再用副本角色重算。
        if let Some((m, i)) = self.monsters.iter_mut().find_map(|m| {
            m.objects.instances.iter()
                .position(|o| o.peer_id == Some(p.attacker) && o.target_reports_contact())
                .map(|i| (m, i))
        }) {
            let (victim, owner, team) = if let Some(i) = apc {
                let a = &mut self.apcs[i];
                (&mut a.player, a.master, a.team)
            } else {
                let team = actor.runtime.combat_team();
                (actor, (p.target[0] == 0x111).then_some(p.target[1]), team)
            };
            let source_team = m.team();
            let o = &mut m.objects.instances[i];
            if sender == self.roster.local || owner != Some(sender)
                || o.dead || !o.attack_enabled
                || !f32::from_bits(p.contact_x_bits).is_finite()
                || p.contact_remaining[2..].iter().any(|&v| v < 0)
                || !o.can_attack_with_source(source_team, team, &m.reaction.runtime, false)
                || !AddHitObject(&mut o.history, GetObjectId(p.target))
            {
                return Ok(Some(false));
            }
            o.target_reported_hit(p, now, || victim.runtime.damage.random_value())?;
            m.objects.resolve_directed(now)?;
            m.objects.collect_outputs();
            if m.master() == Some(self.roster.local) {
                m.actor_ai_event(victim, ai::Event::Attack(p.stuck), now)?;
            }
            return Ok(Some(true));
        }
        let Some((m, i)) = self.monsters.iter_mut().find_map(|m| {
            m.objects
                .instances
                .iter()
                .position(|o| o.peer_id == Some(p.attacker) && (o.has_native_contact() || o.monster_appends_hit()))
                .map(|i| (m, i))
        }) else {
            return Ok(None);
        };
        let o = &m.objects.instances[i];
        let accepts_source = if o.definition.index == 51325 {
            apc.map_or_else(|| p.target == [0x111, sender], |j| self.apcs[j].master == Some(sender))
        } else {
            p.attacker[0] == dnf_protocol::peer::passive_network(seat as u8) && !o.native_controls()
        };
        if sender == self.roster.local || !accepts_source
            || m.objects.instances[i].dead
            || !m.objects.instances[i].accepts_temporary_hit(p)
        {
            return Ok(Some(false));
        }
        let stats = m.attack_values();
        let controller = apc.and_then(|i| self.apcs[i].master).unwrap_or(p.target[1]);
        let victim = if actor.runtime.network_identity == Some(p.target) {
            &mut *actor
        } else {
            &mut self.apcs[apc.unwrap()].player
        };
        let before = victim.runtime.hp.value;
        let root = m.identity();
        let owner = m.position();
        let o = &mut m.objects.instances[i];
        let Some(target) = native_scene::character(
            victim,
            Kind::Character(0),
            victim.runtime.combat_team(),
        ) else {
            return Ok(Some(false));
        };
        if o.monster_appends_hit() {
            // AEF812 的控制权属于行为源。远端只消费 33 登记的受体和接触点，不能凭 13 补造行为。
            if !o.accept_append_hit(p) {
                return Ok(Some(false));
            }
            // 远端不执行 AE5820。用已通过核对的 13 保存受体，供后续 LAST ATTACKSUCCESS 的 33 校验。
            o.record_hit(p.target);
            AddHitObject(&mut o.history, GetObjectId(p.target));
        }
        if matches!(o.definition.index, 30004 | 30005) {
            if !o.attack_enabled || !AddHitObject(&mut o.history, GetObjectId(p.target)) {
                return Ok(Some(false));
            }
            if o.definition.index == 30004 && let Some(zombie) = &mut m.zombie {
                zombie.eye_contact(o, p.stuck, controller, (controller == self.roster.local).then_some(&mut *victim))?;
                o.attack_enabled = false;
            }
        }
        o.native_notified_hit(p, now)?;
        o.native_contact_target(target, p.stuck, now)?;
        let Some(attack) = o.attack.clone() else {
            return Ok(Some(false));
        };
        let contact = Contact {
            bounds: crate::combat::hit_receive::hit_contact(p),
            direction: o.direction(GetXPos(&victim.runtime)),
            facing: facing(o.motion.right),
            custom: o.hit_effect,
        };
        Monster::strike_packet(
            (&m.data, o.object_flags(), 0.),
            &stats.monster_projectile(o),
            (p.attacker, root),
            super::StrikeOrigin {object:o.position(),owner},
            &mut self.equipment_hits,
            victim,
            &self.rules,
            &attack,
            1,
            contact,
            &mut self.effects,
            Some(p),
            None,
        )?;
        if !p.stuck
            && !o.temporary_hit()
            && IsMyControlObject(&victim.runtime)
            && let Some(order) = &mut m.summoner_support
        {
            order.record_mark_contact(p.target, crate::combat::hit_receive::hit_contact(p));
        }
        o.finish_temporary_contact();
        if m.master() == Some(self.roster.local) {
            m.actor_ai_event(victim, ai::Event::Attack(p.stuck), now)?;
        }
        if let Some(a) = apc
            && !p.stuck
        {
            self.apcs[a].monster_event(m, before, true, now)?;
        }
        self.resolve_native_target_commands(actor, map, now)?;
        Ok(Some(true))
    }
}

impl Monster {
    /// 7E21F0 固定手动接触框，与普通近战 ANI 判交分别登记。
    pub(super) fn ground_contact(&self, p: &HitPacket) -> bool {
        self.info.monster_index == 50091 && p.contact_remaining[2..] == [100; 3]
    }
    /// 远端按控制者发包时的高度校验，按动作和完整受体身份去重。
    pub(super) fn accepts_ground_contact(&self, p: &HitPacket) -> bool {
        !self.acknowledged
            && !p.stuck
            && p.contact_remaining[1] < 1
            && crate::combat::hit_receive::hit_contact(p).origin[0].is_finite()
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==0)
            && self
                .reinforcement
                .as_ref()
                .is_some_and(|r| !r.quake_targets.contains(&p.target))
    }
    /// 7E21F0 到 7E24E8 的 4FAF50 使用本体攻击、受体位置和三个 100，不重新检测近战范围。
    pub(super) fn apply_body_hit(
        &self,
        p: &dnf_protocol::peer::HitPacket,
        victim: &mut PlayerCharacter,
        equipment: &mut Vec<(EquipmentEvent, EventContext)>,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
    ) -> Result<()> {
        let attack = if let Some(attack) = self.huntress_contact(p.target) {
            attack
        } else {
            let i = match self.state {
                _ if self.rush_contact(p) => self.data.attack_slot(7).context("missing RatSummon")?,
                State::Attack(i) => i,
                State::Waiting | State::Moving if self.attaches_on_contact() =>
                    self.data.attack_slot(0).context("missing contact ATK")?,
                _ => return Ok(()),
            };
            let Some(attack) = self.contact_attack(i) else {return Ok(())};
            attack
        };
        let enchant=self.enchanted_attack(attack);
        let attack=enchant.as_ref().unwrap_or(attack);
        let direction = HitDirectionContext {
            hit_direction: attack.hit_direction,
            attacker_flags: MONSTER,
            attacker_x: self.position()[0],
            target_x: GetXPos(&victim.runtime),
            attacker_facing: facing(self.right),
            attacker_horizontal_motion: 0,
        }
        .direction();
        Monster::strike_packet(
            (&self.data, MONSTER, self.attack_stuck_penalty()),
            &self.attack_values(),
            (self.identity(), self.identity()),
            self.position(),
            equipment,
            victim,
            rules,
            attack,
            1,
            Contact {
                bounds: crate::combat::hit_receive::hit_contact(p),
                direction,
                facing: facing(self.right),
                custom: None,
            },
            effects,
            Some(p),
            None,
        )?;
        Ok(())
    }
}
impl Battle {
    /// 原 7E1FC0 遍历角色和来源为角色的召唤怪物。控制端发起 13，接收端只按原包执行。
    pub(super) fn ground_attack(
        &mut self,
        source: usize,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        let m = &self.monsters[source];
        let attacker = m.identity();
        let mut targets = Vec::new();
        for (actor, team) in std::iter::once((&*player, player.runtime.combat_team()))
            .chain(
                others
                    .iter()
                    .map(|p| (*p, p.runtime.combat_team())),
            )
            .chain(
                self.apcs
                    .iter()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| (&a.player, a.team)),
            )
        {
            let r = &actor.runtime;
            if let Some(id) = r.network_identity
                && GetZPos(r) < 1
                && r.can_receive_checked_hit()
                && m.enemy_of_character(actor, team)
            {
                targets.push((id, r.position()));
            }
        }
        targets.extend(
            self.monsters
                .iter()
                .filter(|t| {
                    t.source().is_some_and(|id| id[0] == 0x111)
                        && !t.acknowledged
                        && t.hp > 0
                        && t.position()[2] < 1
                        && m.opposes(t)
                })
                .map(|t| (t.identity(), t.position())),
        );
        for (id, [x, y, z]) in targets {
            let p = crate::global::network::SendHitObjectPacket(
                player,
                attacker,
                id,
                CollisionBox::from_bounds([x, y, z, 100, 100, 100]),
                false,
            );
            let m = &self.monsters[source];
            if id[0] == 0x111 {m.champion_actor_hit(player,&mut self.apcs,others,&mut self.summons,id)?;}
            if player.runtime.network_identity == Some(id) {
                m.apply_body_hit(
                    &p,
                    player,
                    &mut self.equipment_hits,
                    &self.rules,
                    &mut self.effects,
                )?;
            } else if let Some(a) = self.apcs.iter_mut().find(|a| a.identity() == id) {
                let before = a.player.runtime.hp.value;
                m.apply_body_hit(
                    &p,
                    &mut a.player,
                    &mut Vec::new(),
                    &self.rules,
                    &mut self.effects,
                )?;
                a.monster_event(m, before, true, now)?;
            } else if id[0] != 0x111 {
                if !self.monster_hit(player, self.roster.local, &p, now)? {
                    continue;
                }
            }
            if !others.is_empty() {
                self.hits.push(p);
            }
        }
        Ok(())
    }
}
