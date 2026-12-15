//! 944433 对本机和队友使用同一 0x13 接收路径。碰撞源、角色属性所有者与目标控制者分开处理。
use super::*;
use crate::combat::{
    character_hit::{HitCharacter, passive_attacker_hit},
    hit_receive::{HitCallback, HitReceiveEnvironment, hit_contact, receive_hit},
};

struct Collision<'a> {
    player: &'a mut PlayerCharacter,
    monster: &'a mut Monster,
    object: Option<usize>,
    seed: u32,
    controller: bool,
    stop: bool,
    rules: &'a DamageRules,
    effects: &'a mut Vec<HitEffect>,
    scoring: Option<(&'a mut crate::dungeon::score::Score, i32)>,
}

impl Monster {
    /// 4FEC00 仅在攻击者本次攻击的历史中登记目标。接收时拒绝未知、已销毁和未同步的独立对象。
    pub(super) fn receive_attack(
        &mut self,
        player: &mut PlayerCharacter,
        packet: &HitPacket,
        controller: bool,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        scoring: Option<(&mut crate::dungeon::score::Score, i32)>,
    ) -> Result<bool> {
        let r = &mut player.runtime;
        let bounds = hit_contact(packet);
        if r.hp.dead
            || packet.target != self.identity()
            || !bounds.origin[0].is_finite()
            || bounds.size.iter().any(|v| *v < 0.)
        {
            return Ok(false);
        }
        let key = self.hit_key();
        let object = if Some(packet.attacker) == r.network_identity {
            if !r.resources.motions.attack.attack_enemy
                || !r.resources.motions.hit_history.objects.insert(key)
            {
                return Ok(false);
            }
            None
        } else {
            let Some((i, o)) = player
                .objects
                .instances
                .iter_mut()
                .enumerate()
                .find(|(_, o)| {
                    !o.dead
                        && o.attack_enabled
                        && (o.peer_id == Some(packet.attacker)
                            || (r.controlling && o.local_identity() == packet.attacker))
                })
            else {
                return Ok(false);
            };
            if !o.attack.as_ref().is_some_and(|a| a.attack_enemy) || !o.history.objects.insert(key)
            {
                return Ok(false);
            }
            Some(i)
        };
        let mut pair = Collision {
            player,
            monster: self,
            object,
            seed: 0,
            controller,
            stop: false,
            rules,
            effects,
            scoring,
        };
        let received = receive_hit(packet, &mut pair)?;
        if received && let Some(i) = object {
            pair.player.objects.instances[i].complete_hit(packet.stuck, pair.stop)?;
        }
        Ok(received)
    }
}

impl Collision<'_> {
    /// 以实际碰撞源取攻击资料。投射物飞行时，发射者可切换到另一套动作与 ATK。
    fn source(&self, bounds: CollisionBox) -> Result<(AttackInfo, Contact)> {
        let x = self.monster.position()[0];
        let r = &self.player.runtime;
        Ok(if let Some(i) = self.object {
            let o = &self.player.objects.instances[i];
            (
                o.attack.clone().context("missing passive attack")?,
                Contact {
                    bounds,
                    direction: o.direction(x),
                    facing: facing(o.motion.right),
                    custom: o.hit_effect,
                },
            )
        } else {
            (
                r.resources.motions.attack.clone(),
                Contact {
                    bounds,
                    direction: r.hit_direction_at(x),
                    facing: r.resources.facing,
                    custom: None,
                },
            )
        })
    }
}

impl HitReceiveEnvironment for Collision<'_> {
    /// 944648 恢复接收模块使用的命中种子。
    fn set_hit_seed(&mut self, seed: i32) {
        self.seed = seed as u32;
    }
    /// 51CC50 同时核对网络域和对象号，不能用模板索引替代实例号。
    fn find_collision_object(&mut self, id: [u16; 2]) -> Result<Option<u32>> {
        let source = self
            .object
            .map(|i| self.player.objects.instances[i].local_identity())
            .or(self.player.runtime.network_identity);
        Ok(if Some(id) == source {
            Some(1)
        } else if id == self.monster.identity() {
            Some(2)
        } else {
            None
        })
    }
    /// 当前主体和独立对象均以自身为碰撞归属。
    fn collision_owner(&mut self, id: u32) -> Result<u32> {
        Ok(id)
    }
    /// 9446F9…944787 的六次通知。成功发射后，只有发射者决定贯穿，只有目标控制者写入生命。
    fn hit_callback(
        &mut self,
        callback: HitCallback,
        receiver: u32,
        _other: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        if receiver == 1 && self.object.is_none() {
            self.player.hit_notification(callback, stuck)?;
        }
        match callback {
            HitCallback::Attacker => {
                let (attack, hit) = self.source(*contact)?;
                if let Some(i) = self.object {
                    self.stop = passive_attacker_hit(
                        &mut self.player.runtime,
                        &self.player.objects.instances[i],
                        stuck,
                        || Ok(self.monster.data.piercing_resistance),
                    )?;
                } else {
                    self.player.runtime.pause_for_hit(attack.hit_integer)?;
                }
                if !stuck
                    && (attack.weapon_damage_apply
                        || attack.damage > 0.
                        || attack.absolute_damage > 0)
                    && let Some((score, now)) = &mut self.scoring
                {
                    let actor = self
                        .player
                        .runtime
                        .network_identity
                        .context("missing attack owner")?[1];
                    score.contact(
                        actor,
                        *now,
                        HitDirectionContext::back_attack(
                            &attack,
                            hit.direction,
                            facing(self.monster.right),
                        ),
                        matches!(self.monster.state, State::Attack(_)),
                    );
                }
            }
            HitCallback::Target if !stuck => {
                let (attack, hit) = self.source(*contact)?;
                let now = self.player.runtime.resources.now_ms;
                self.monster.apply_hit(
                    self.player,
                    self.rules,
                    MonsterHit {
                        attack,
                        hit,
                        controller: self.controller,
                        now,
                        seed: self.seed,
                    },
                    self.effects,
                )?;
            }
            _ => {}
        }
        Ok(())
    }
    /// +2C 以实际怪物对象的活动标志分派后置效果。
    fn target_is_active(&mut self, target: u32) -> Result<bool> {
        Ok(target == 2 && MONSTER & 0x11 == 0x11)
    }
    /// +2B8 将本体和放出的独立对象都指回对应的发射角色。
    fn attacker_character(&mut self, _attacker: u32) -> Result<Option<u32>> {
        Ok(self
            .player
            .runtime
            .network_identity
            .map(|id| u32::from(id[1])))
    }
}

impl Monster {
    /// 友方召唤物可被敌方 MOB 选中，双方共用相同的队伍和存活判定。
    pub(super) fn opposes(&self, other: &Monster) -> bool {
        other.active()
            && !other.acknowledged
            && other.hp > 0
            && self.team() != other.team()
            && (self.summon.is_some() || other.summon.is_some())
    }

    /// 发射者控制自己的 15，即使召唤物已换主。飞行途中只读取投射物现有的攻击框和命中历史。
    pub(super) fn projectile_contact(
        &self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
    ) -> Option<HitPacket> {
        for o in &self.objects.instances {
            let Some(id) = o.peer_id else { continue };
            if !self.objects.published.contains(&id)
                || o.dead
                || !o.attack_enabled
                || !o.attack.as_ref().is_some_and(|a| a.attack_enemy)
            {
                continue;
            }
            for m in party
                .before
                .iter()
                .chain(party.after)
                .filter(|m| self.opposes(m))
            {
                let Some(f) = m.animation.current_frame() else {
                    continue;
                };
                if !matches!(f.damage_type, None | Some(0 | 1))
                    || o.history.objects.contains(&m.hit_key())
                {
                    continue;
                }
                if let Some(bounds) = intersect_animation_boxes(
                    &o.attack_boxes(),
                    o.position(),
                    o.motion.right,
                    &f.damage_boxes,
                    m.position(),
                    m.right,
                ) {
                    return Some(contact_packet(player, id, m.identity(), bounds));
                }
            }
        }
        None
    }

    /// 4FAF50 用实际 MOB 身份发送 13。跨帧时依次检查经过的原攻击框，不能改写成玩家普攻。
    pub(super) fn contact_monster(
        &self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        skill: &Skill,
        entered: &[usize],
    ) -> Option<HitPacket> {
        let attack = skill.attack.as_ref()?;
        if !attack.attack_enemy {
            return None;
        }
        for m in party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| self.opposes(m))
        {
            let Some(frame) = m.animation.current_frame() else {
                continue;
            };
            if !matches!(frame.damage_type, None | Some(0 | 1)) {
                continue;
            }
            let Some(bounds) = entered
                .iter()
                .copied()
                .chain(self.animation.frame)
                .find_map(|f| {
                    intersect_animation_boxes(
                        &skill.motion.clip.frames[f].attack_boxes,
                        self.position(),
                        self.right,
                        &frame.damage_boxes,
                        m.position(),
                        m.right,
                    )
                })
            else {
                continue;
            };
            return Some(contact_packet(
                player,
                self.identity(),
                m.identity(),
                bounds,
            ));
        }
        None
    }
}

/// 13 正文始终使用引发碰撞的对象标识，角色归属在目标控制端根据对象链计算。
fn contact_packet(
    player: &mut PlayerCharacter,
    attacker: [u16; 2],
    target: [u16; 2],
    bounds: CollisionBox,
) -> HitPacket {
    let (contact_x_bits, contact_remaining) = quantize_hit_contact(bounds);
    let damage = &mut player.runtime.damage;
    HitPacket {
        attacker,
        target,
        contact_x_bits,
        contact_remaining,
        stuck: false,
        random_seed: next_time_random(None, &mut damage.random.borrow_mut(), &mut damage.clock)
            as u16,
    }
}

impl Battle {
    /// 944433 发送者只需控制攻击对象，目标在自己的控制端扣血。+2BC 只决定角色归属。
    pub(super) fn monster_hit(
        &mut self,
        player: &mut PlayerCharacter,
        sender: u16,
        p: &HitPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        let projectile = self.monsters.iter().enumerate().find_map(|(a, m)| {
            m.objects
                .instances
                .iter()
                .position(|o| o.peer_id == Some(p.attacker))
                .map(|i| (a, i))
        });
        let a =
            if let Some((a, _)) = projectile {
                if p.attacker[0] != dnf_protocol::peer::passive_network(seat as u8) {
                    return Ok(false);
                }
                a
            } else if let Some(a) = self.monsters.iter().position(|m| {
                m.identity() == p.attacker && m.master() == Some(sender) && !m.consumed
            }) {
                a
            } else {
                return Ok(false);
            };
        let source = &self.monsters[a];
        if source.hp <= 0 {
            return Ok(false);
        }
        let Some(t) = self
            .monsters
            .iter()
            .position(|m| m.identity() == p.target && source.opposes(m))
        else {
            return Ok(false);
        };
        let bounds = hit_contact(p);
        if !bounds.origin[0].is_finite() || bounds.size.iter().any(|v| *v < 0.) {
            return Ok(false);
        }
        let owner = self.attack_owner(source.identity());
        let target = &self.monsters[t];
        let before = target.hp;
        let key = target.hit_key();
        let resistance = target.data.piercing_resistance;
        let controller = target.master() == Some(self.roster.local);
        let (attack, right, x, direction) = if let Some((_, i)) = projectile {
            let o = &source.objects.instances[i];
            if o.dead || !o.attack_enabled || o.history.objects.contains(&key) {
                return Ok(false);
            }
            (
                o.attack.as_ref(),
                o.motion.right,
                o.position()[0],
                Some(o.direction(target.position()[0])),
            )
        } else {
            let State::Attack(i) = source.state else {
                return Ok(false);
            };
            (
                source.data.skills[i].attack.as_ref(),
                source.right,
                source.position()[0],
                None,
            )
        };
        let Some(attack) = attack.filter(|v| v.attack_enemy) else {
            return Ok(false);
        };
        let mut pair = MonsterCollision {
            attacker: p.attacker,
            stats: source.data.attacker.clone(),
            right,
            x,
            direction,
            attack: attack.clone(),
            controller,
            owner,
            now,
            seed: 0,
            player,
            effects: &mut self.effects,
            target: &mut self.monsters[t],
            rules: &self.rules,
        };
        let accepted = receive_hit(p, &mut pair)?;
        if accepted {
            if owner == Some(self.roster.local) && !p.stuck {
                self.target_hit = Some((p.target, before));
            }
            if let Some((_, i)) = projectile {
                let o = &mut self.monsters[a].objects.instances[i];
                o.history.objects.insert(key);
                if !p.stuck {
                    o.hit(now)?;
                    if sender == self.roster.local {
                        let d = &mut player.runtime.damage;
                        o.resolve_piercing(resistance, || {
                            next_time_random(None, &mut d.random.borrow_mut(), &mut d.clock)
                        })?;
                    }
                }
            } else {
                self.monsters[a].consumed = true;
            }
        }
        Ok(accepted)
    }
}

struct MonsterCollision<'a> {
    attacker: [u16; 2],
    stats: AttackerDamageProperties,
    right: bool,
    x: i32,
    direction: Option<MovementDirection>,
    attack: AttackInfo,
    controller: bool,
    owner: Option<u16>,
    now: i32,
    seed: u32,
    player: &'a mut PlayerCharacter,
    effects: &'a mut Vec<HitEffect>,
    target: &'a mut Monster,
    rules: &'a DamageRules,
}

impl HitReceiveEnvironment for MonsterCollision<'_> {
    /// 原 944648 用双方身份、接触点和 13 的随机数还原种子。
    fn set_hit_seed(&mut self, seed: i32) {
        self.seed = seed as u32;
    }
    /// 原 51CC50 只查本次已验证的两个实体。
    fn find_collision_object(&mut self, id: [u16; 2]) -> Result<Option<u32>> {
        Ok(if id == self.attacker {
            Some(1)
        } else if id == self.target.identity() {
            Some(2)
        } else {
            None
        })
    }
    /// 本体攻击的碰撞主体就是该 MOB。
    fn collision_owner(&mut self, id: u32) -> Result<u32> {
        Ok(id)
    }
    /// 501600 保留直接攻击对象，只有追溯到角色才替换原角色归属。
    fn hit_callback(
        &mut self,
        callback: HitCallback,
        _receiver: u32,
        _other: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        if !matches!(callback, HitCallback::Target) || stuck {
            return Ok(());
        }
        let attack = &self.attack;
        let target = &mut self.target;
        let direction = self.direction.unwrap_or_else(|| {
            HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: self.x,
                target_x: target.position()[0],
                attacker_facing: facing(self.right),
                attacker_horizontal_motion: 0,
            }
            .direction()
        });
        self.player.runtime.resources.play(&attack.hit_wav);
        if attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0 {
            let hit = Contact {
                bounds: *contact,
                direction,
                facing: facing(self.right),
                custom: None,
            };
            target.contact = Some(contact.origin.map(|v| v as i32));
            self.effects
                .push(hit.effect(attack, target.position()[1], self.player));
        }
        if !self.controller {
            target.pause_reaction(attack.hit_integer, self.now)?;
            return Ok(());
        }
        let mut event = DamageEvent::initial_character(
            self.seed,
            100,
            HitDirectionContext::back_attack(attack, direction, facing(target.right)),
            matches!(target.state, State::Attack(_)),
        );
        event.target_rate_categories = [false, false, true];
        let input = DamageCalculationInput {
            attack: attack.clone(),
            attacker: self.stats.clone(),
            defender: target.data.defender.clone(),
            event,
            rules: self.rules.clone(),
        };
        let damage = input.calculate(&mut InitialEnvironment)?.damage;
        target.control.attacker = self.owner.or(target.control.attacker);
        let owner = target.control.attacker;
        if target.is_map_monster() && owner.is_none() {
            return Ok(());
        }
        // 4C1FF6…4C2041 只有实际攻击者具有角色属性时才读取僵直度。MOB 不借用主人的装备值。
        target.apply_damage(damage, owner, attack, direction, 0, self.now)
    }
    /// MOB 具备原 +2C 的活动对象标志。
    fn target_is_active(&mut self, target: u32) -> Result<bool> {
        Ok(target == 2)
    }
    /// +2BC 的角色允许为空，不能把控制端当成伤害来源。
    fn attacker_character(&mut self, _attacker: u32) -> Result<Option<u32>> {
        Ok(self.owner.map(u32::from))
    }
}
