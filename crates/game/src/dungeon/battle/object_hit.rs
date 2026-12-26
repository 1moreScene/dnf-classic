//! 4FED50、4FAF50、944433 的地图物件目标。攻击端记录历史，目标控制端封送耐久状态。
use super::*;
use crate::{
    action::Key,
    combat::{
        character_hit::{HitCharacter, passive_attacker_hit},
        hit_attempt::{AttackPermissions, HitAttempt, HitEnvironment, attempt_hit},
        hit_history::{CollisionHitHistories, HitHistory},
        hit_receive::{HitCallback, HitReceiveEnvironment, hit_contact, receive_hit},
    },
    passive_object::PassiveObject,
};
#[cfg(test)]
mod tests;

struct Pair<'a> {
    player: &'a mut PlayerCharacter,
    projectile: Option<usize>,
    target: &'a mut PassiveObject,
    rules: &'a DamageRules,
    seed: u32,
    stop: bool,
}
impl Pair<'_> {
    /// 攻击者身份为实际碰撞源，四维来自发射角色。
    fn source(&self) -> Option<&PassiveObject> {
        self.projectile.map(|i| &self.player.objects.instances[i])
    }
    /// 不使用已收招的本体 ATK 替代飞行物 ATK。
    fn attack(&self) -> Option<&AttackInfo> {
        match self.source() {
            Some(o)
                if o.attack_enabled
                    && !o.dead
                    && o.fairy().is_none()
                    && !o.device_attack()
                    && !o.excludes_target(self.target.local_identity()) =>
            {
                o.attack.as_ref()
            }
            None if self.player.runtime.attack_enabled => {
                Some(&self.player.runtime.resources.motions.attack)
            }
            _ => None,
        }
    }
    /// 历史以网络域和行号为键，同一 OBJ 模板的两份实例不相互抑制。
    fn history_key(&self) -> u32 {
        let [net, row] = self.target.local_identity();
        (u32::from(net) << 16) | u32::from(row)
    }
    /// 只有新命中写入真实历史。接收 13 不再以到包时的动画重新判交。
    fn accept(&mut self, packet: &HitPacket) -> Result<bool> {
        let bounds = hit_contact(packet);
        if self.attack().is_none()
            || self.target.dead
            || self.target.local_grass()
            || (self.target.is_bound_seal() && !self.target.map_target())
            || !self.target.damage_box_enabled
            || !bounds.origin[0].is_finite()
            || bounds.size.iter().any(|v| *v < 0.)
            || packet.target != self.target.local_identity()
        {
            return Ok(false);
        }
        // 远端 13 也必须满足本次 ATK 的敌我许可，不能借用本机判交前的检查结果。
        let attack = self.attack().context("missing attack")?;
        if self.target.native_defense_response(attack).kind==3 {return Ok(false);}
        let (friend, enemy) = (attack.attack_friend, attack.attack_enemy);
        let opposed = self.is_enemy(1, 2)?;
        if (opposed && !enemy) || (!opposed && !friend && !self.bypass_friend_filter(2)?) {
            return Ok(false);
        }
        let key = self.history_key();
        let history = match self.projectile {
            Some(i) => &mut self.player.objects.instances[i].history,
            None => &mut self.player.runtime.resources.motions.hit_history,
        };
        if !history.objects.insert(key) {
            return Ok(false);
        }
        let hit = receive_hit(packet, self)?;
        if hit && let Some(i) = self.projectile {
            let o = &mut self.player.objects.instances[i];
            o.hit_target = Some(self.target.candidate().key);
            o.complete_hit(packet.stuck, self.stop)?;
        }
        Ok(hit)
    }
    /// 4AC588 的普通物件防御接口 43E550 返回 100。无父对象不继承角色装备防御。
    fn damage(&self, attack: &AttackInfo) -> Result<i32> {
        if !attack.weapon_damage_apply && attack.damage <= 0. && attack.absolute_damage <= 0 {
            return Ok(0);
        }
        let r = &self.player.runtime;
        let attacker = AttackerDamageProperties::from_attack_source(r, self.source())?;
        let x = self.target.position()[0];
        let direction = self.source().map_or_else(|| r.hit_direction_at(x), |o| o.direction(x));
        self.target.map_hit_damage(
            attack, attacker, direction, self.rules, self.seed,
            r.resources.statuses.room_seed, r.attributes.elemental_damage.map(|v| v.integer()),
        )
    }
}

impl PassiveObject {
    /// 4AC588…4AC5AB 的防御和伤害计算由角色与怪物共用。命中种子和房间种子各自独立。
    fn map_hit_damage(
        &self,
        attack: &AttackInfo,
        attacker: AttackerDamageProperties,
        direction: MovementDirection,
        rules: &DamageRules,
        seed: u32,
        room_seed: u32,
        reinforcement: [i32; 4],
    ) -> Result<i32> {
        let mut defender = DefenderDamageProperties::base(
            self.object_flags(), self.source_level as i8, [0; 2], [0; 2],
        );
        for (resist, reinforce) in defender.elemental_resistance.iter_mut().zip(reinforcement) {
            *resist = resist.wrapping_sub(reinforce);
        }
        let mut event = DamageEvent::initial_character(
            seed, 100,
            HitDirectionContext::back_attack(attack, direction, facing(self.motion.right)), false,
        );
        event.hp_damage_addition = attack.weakness_damage(room_seed, self.hp.unwrap_or_default(), None);
        let input = DamageCalculationInput {
            attack: attack.clone(), attacker, defender, event, rules: rules.clone(),
        };
        Ok(input.calculate(&mut InitialEnvironment)?.damage)
    }
}

impl Monster {
    /// 624D30 先在各端计次，再进 4AC520。仅目标控制端结算耐久，05 保留原怪物双标识。
    pub(super) fn hit_durable_trap(
        &mut self, target: &mut PassiveObject, packet: &HitPacket,
        rules: &DamageRules, room_seed: u32, now: i32,
    ) -> Result<bool> {
        let State::Attack(slot) = self.state else { return Ok(false) };
        let [network, row] = packet.target;
        let key = (u32::from(network) << 16) | u32::from(row);
        if !target.damage_box_enabled || self.grass_history.objects.contains(&key) {
            return Ok(false);
        }
        let Some(attack) = self.attack_skill(&self.data.skills,slot).active_attack(
            self.attack_body(), self.act_movement.as_deref(), self.animation.frame.unwrap_or_default(),
        ) else { return Ok(false) };
        target.trigger_contact(attack.can_combo(), attack.elemental_properties.contains(&0),
            attack.hit_attack_type == 1, now)?;
        let amount = if target.controls_damage()
            && (attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0)
        {
            let direction = HitDirectionContext {
                hit_direction: attack.hit_direction, attacker_flags: MONSTER,
                attacker_x: self.position()[0], target_x: target.position()[0],
                attacker_facing: facing(self.right), attacker_horizontal_motion: 0,
            }.direction();
            let attack = self.display().enchanted(attack, false);
            target.map_hit_damage(&attack, self.attack_values(), direction, rules,
                crate::combat::hit_receive::hit_receive_seed(packet) as u32, room_seed, [0; 4])?
        } else { 0 };
        self.grass_history.objects.insert(key);
        target.damage_contact_from(Some((Key::Monster(self.identity()), self.identity())), amount,
            hit_contact(packet).origin.map(|v| v as i32), false, now)?;
        Ok(true)
    }
}
impl HitReceiveEnvironment for Pair<'_> {
    /// 944433 的种子与其他目标共用同一解码器。
    fn set_hit_seed(&mut self, seed: i32) {
        self.seed = seed as u32;
    }
    /// 匹配完整网络身份。
    fn find_collision_object(&mut self, id: [u16; 2]) -> Result<Option<u32>> {
        let source = self
            .source()
            .map(PassiveObject::local_identity)
            .or(self.player.runtime.network_identity);
        Ok(if Some(id) == source {
            Some(1)
        } else if id == self.target.local_identity() {
            Some(2)
        } else {
            None
        })
    }
    /// 独立的两具碰撞体各自拥有历史。
    fn collision_owner(&mut self, id: u32) -> Result<u32> {
        Ok(id)
    }
    /// 攻击端执行贯穿判定，控制端计算生命，副本只消费回调。
    fn hit_callback(
        &mut self,
        callback: HitCallback,
        receiver: u32,
        _: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        if receiver == 1 && self.projectile.is_none() {
            self.player.hit_notification(callback, stuck)?;
        }
        match callback {
            HitCallback::Attacker => {
                if let Some(i) = self.projectile {
                    let tolerance = self
                        .target
                        .definition
                        .document
                        .piercing_tolerance
                        .unwrap_or_default();
                    self.stop = passive_attacker_hit(
                        &mut self.player.runtime,
                        &self.player.objects.instances[i],
                        stuck,
                        || Ok(tolerance),
                    )?;
                } else {
                    let r = &mut self.player.runtime;
                    r.pause_for_hit(r.resources.motions.attack.hit_integer)?;
                }
            }
            HitCallback::Target => {
                let source = self
                    .player
                    .runtime
                    .network_identity
                    .context("missing attack owner")?;
                let attack = self.attack().context("missing attack")?;
                if !self.target.accepts_object_damage_callback(attack) {return Ok(());}
                let positive = attack.can_combo();
                let fire=attack.elemental_properties.contains(&0);
                let cut=attack.hit_attack_type==1;
                if self.target.explosive_oil_contact(fire).is_some(){return Ok(());}
                if self.target.leg_target().is_some() {
                    self.target.hit_grabbing_leg(positive, self.player.runtime.resources.now_ms)?;
                    return Ok(());
                }
                let source_x = self
                    .source()
                    .map_or_else(|| self.player.runtime.position()[0], |o| o.position()[0]);
                let element = fire;
                if self.target.trigger_contact(
                    positive,
                    element,
                    cut,
                    self.player.runtime.resources.now_ms,
                )? {
                    return Ok(());
                }
                if self.target.map_contact(
                    stuck,
                    positive,
                    source_x,
                    self.player.runtime.resources.now_ms,
                )? {
                    return Ok(());
                }
                let amount = if !stuck && self.target.controls_damage() {
                    self.damage(self.attack().context("missing attack")?)?
                } else {
                    0
                };
                let attacker = self.source().map_or((Key::Character(source), source), |o| {
                    self.target.damage_source(o)
                });
                self.target.damage_contact_from(
                    Some(attacker),
                    amount,
                    contact.origin.map(|v| v as i32),
                    stuck,
                    self.player.runtime.resources.now_ms,
                )?;
                if self.target.is_skeleton_head() {
                    self.target.strike_head(self.player.runtime.position()[0],self.player.runtime.resources.now_ms)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 目标不具有活动角色的异常接口。
    fn target_is_active(&mut self, _: u32) -> Result<bool> {
        Ok(false)
    }
    /// 本体回调仅在本体攻击时派发。
    fn attacker_character(&mut self, _: u32) -> Result<Option<u32>> {
        Ok(self.projectile.is_none().then_some(1))
    }
}
impl HitEnvironment for Pair<'_> {
    /// 本机只发起本机角色和自己发射物的判交。
    fn is_controlled(&mut self, _: u32) -> Result<bool> {
        Ok(self.player.runtime.controlling)
    }
    /// 地图物件没有角色父对象。
    fn attack_owner(&mut self, id: u32) -> Result<u32> {
        Ok(id)
    }
    /// 4AD88C 安装目标的 +424。
    fn bypass_friend_filter(&self, _: u32) -> Result<bool> {
        Ok(self.target.definition.document.allow_friend_hit)
    }
    /// 4AC159 地图默认队伍 200，角色发射物允许覆盖角色队伍。
    fn is_enemy(&mut self, _: u32, _: u32) -> Result<bool> {
        Ok(self.source().and_then(|o| o.candidate().team).unwrap_or(0)
            != self.target.candidate().team.unwrap_or(200))
    }
    /// 4FA010 只使用当前帧和当前朝向。
    fn intersect_hit(&mut self, _: u32, _: u32) -> Result<Option<CollisionBox>> {
        let r = &self.player.runtime;
        let (boxes, pos, right) = match self.source() {
            Some(o) => (o.attack_boxes(), o.position(), o.motion.right),
            None => (
                r.resources.motions.current_attack_boxes(),
                r.position(),
                r.resources.facing == MovementDirection::Right,
            ),
        };
        Ok(intersect_animation_boxes(
            &boxes,
            pos,
            right,
            self.target.damage_boxes(),
            self.target.position(),
            self.target.motion.right,
        ))
    }
    /// 43E55C 返回类型零。
    fn defense_response(&mut self, _: u32, _: u32, _: i32) -> Result<i32> {
        Ok(self.attack().map_or(3,|attack|self.target.native_defense_response(attack).kind))
    }
    /// 命中后统一在 accept 中提交真实历史和通知。
    fn dispatch_hit(&mut self, _: u32, _: u32, _: CollisionBox, _: bool, _: bool) -> Result<()> {
        Ok(())
    }
}
/// 61C278 只访问当前攻击源。先检查血液标志和历史，通过 ANI 判交后仅通知目标。
fn cut_grass(
    world: &mut ObjectWorld,
    history: &mut HitHistory,
    blood: bool,
    boxes: &[[i32; 6]],
    position: [i32; 3],
    right: bool,
    now: i32,
) -> Result<()> {
    if boxes.is_empty() {
        return Ok(());
    }
    for target in &mut world.instances {
        if !target.can_cut(blood) {
            continue;
        }
        let [net, row] = target.local_identity();
        let key = (u32::from(net) << 16) | u32::from(row);
        if !history.objects.contains(&key)
            && intersect_animation_boxes(
                boxes,
                position,
                right,
                target.damage_boxes(),
                target.position(),
                target.motion.right,
            )
            .is_some()
        {
            target.cut_grass(now)?;
            history.objects.insert(key);
        }
    }
    Ok(())
}

/// 生成物使用自身 ATK，不能继承发射者后续换装或收招的状态。
fn projectile_grass(world: &mut ObjectWorld, sources: &mut ObjectWorld, now: i32) -> Result<bool> {
    let mut active = false;
    for o in &mut sources.instances {
        if o.dead || !o.attack_enabled {
            continue;
        }
        let Some(a) = &o.attack else { continue };
        let boxes = o.attack_boxes();
        if boxes.is_empty() {
            continue;
        }
        active = true;
        let position = o.position();
        cut_grass(
            world,
            &mut o.history,
            a.blood,
            &boxes,
            position,
            o.motion.right,
            now,
        )?;
    }
    Ok(active)
}

/// 本体使用角色安装后的攻击资料及装备层，所有草共用本帧的一份攻击框。
fn character_grass(world: &mut ObjectWorld, player: &mut PlayerCharacter) -> Result<bool> {
    let r = &mut player.runtime;
    let now = r.resources.now_ms;
    let mut active = false;
    if !r.hp.dead && r.attack_enabled {
        let position = r.position();
        let m = &mut r.resources.motions;
        let boxes = m.current_attack_boxes();
        active = !boxes.is_empty();
        cut_grass(
            world,
            &mut m.hit_history,
            m.attack.blood,
            &boxes,
            position,
            r.resources.facing == MovementDirection::Right,
            now,
        )?;
    }
    Ok(projectile_grass(world, &mut player.objects, now)? || active)
}

impl Battle {
    /// 房间内的怪物、召唤物和 APC 也参与草的局部判交，不占用怪物对玩家的命中记录。
    pub fn attack_room_grass(&mut self, world: &mut ObjectWorld, now: i32) -> Result<()> {
        if !world.instances.iter().any(PassiveObject::local_grass) {
            return Ok(());
        }
        for m in &mut self.monsters {
            if m.hp > 0
                && let State::Attack(i) = m.state
                && let Some(frame) = m.animation.frame
                && let Some(attack) = m.attack_skill(&m.data.skills,i).active_attack(
                    m.changed_motion
                        .as_deref()
                        .unwrap_or(&m.data.skills[i].motion),
                    m.act_movement.as_deref(),frame,
                )
            {
                let position = m.position();
                cut_grass(
                    world,
                    &mut m.grass_history,
                    attack.blood,
                    &m.data.skills[i].motion.clip.frames[frame].attack_boxes,
                    position,
                    m.right,
                    now,
                )?;
            }
            projectile_grass(world, &mut m.objects, now)?;
        }
        for apc in &mut self.apcs {
            character_grass(world, &mut apc.player)?;
        }
        world.collect_outputs();
        Ok(())
    }
    /// 4FAF50 对没有活动类型 11h 的普通物件跳过 STUCK 抽样。
    pub fn attack_map_objects(
        &self,
        player: &mut PlayerCharacter,
        world: &mut ObjectWorld,
        packets: &mut Vec<HitPacket>,
    ) -> Result<()> {
        if world.instances.is_empty() || !character_grass(world, player)? {
            return Ok(());
        }
        if !player.runtime.controlling || player.runtime.hp.dead {
            world.collect_outputs();
            return Ok(());
        }
        Self::attack_objects(&self.rules, player, &mut world.instances, packets)?;
        world.collect_outputs();
        Ok(())
    }
    /// MAP 物件与怪物生成的可受击物件共用 13、接触框、穿透和攻击历史。
    fn attack_objects<'a>(rules: &DamageRules, player:&mut PlayerCharacter,
        targets:impl IntoIterator<Item=&'a mut PassiveObject>, packets:&mut Vec<HitPacket>) -> Result<()> {
        let owner = player.runtime.network_identity.context("missing actor")?;
        for target in targets {
            if target.local_grass()
                || (!target.map_target() && target.leg_target().is_none() && !target.native_damageable())
                || target.damage_boxes().is_empty()
            {
                continue;
            }
            for projectile in
                std::iter::once(None).chain((0..player.objects.instances.len()).map(Some))
            {
                if target.dead {
                    break;
                }
                let mut pair = Pair {
                    player,
                    projectile,
                    target,
                    rules,
                    seed: 0,
                    stop: false,
                };
                let Some(attack) = pair.attack() else {
                    continue;
                };
                let permissions = AttackPermissions::from(attack);
                let key = pair.history_key();
                let previous = pair
                    .source()
                    .map_or(&pair.player.runtime.resources.motions.hit_history, |o| {
                        &o.history
                    });
                if previous.objects.contains(&key) {
                    continue;
                }
                let request = HitAttempt {
                    attacker: 1,
                    target: key,
                    execute: false,
                    copy_contact: true,
                    collision_mode: 0,
                    now_ms: pair.player.runtime.resources.now_ms,
                };
                let mut histories =
                    CollisionHitHistories::from_owners(BTreeMap::from([(1, 1), (key, key)]))?;
                let Some(bounds) =
                    attempt_hit(permissions, request, &mut histories, &mut pair)?.contact
                else {
                    continue;
                };
                let id = pair.source().map_or(owner, PassiveObject::local_identity);
                let registered = pair.source().is_none_or(|o| o.peer_id.is_some());
                let packet = hit::contact_packet(
                    pair.player,
                    id,
                    pair.target.local_identity(),
                    bounds,
                    false,
                );
                if pair.accept(&packet)? && registered {
                    packets.push(packet);
                }
            }
        }
        Ok(())
    }

    /// 6CA5E0 只在抓中动作的 DAMAGE BOX 上判交。没有登记中的目标时跳过角色攻击查询。
    pub(super) fn attack_grabbing_legs(&mut self,player:&mut PlayerCharacter,network:bool) -> Result<()> {
        if !player.runtime.controlling || player.runtime.hp.dead { return Ok(()); }
        let start = self.hits.len();
        for m in &mut self.monsters {
            if !m.objects.instances.is_empty() {
                Self::attack_objects(&self.rules,player,m.objects.instances.iter_mut()
                    .filter(|o|o.leg_target().is_some() ||o.is_explosive_oil() ||o.native_damageable()),&mut self.hits)?;
            }
        }
        if !network { self.hits.truncate(start); }
        Ok(())
    }

    /// 13 指向已抓中的触手时按原物件身份处理。重放仍需通过实际攻击物与历史复核。
    pub(super) fn receive_leg_hit(&mut self,player:&mut PlayerCharacter,p:&HitPacket)->Result<Option<bool>> {
        let Some(target) = self.monsters.iter_mut()
            .flat_map(|m|&mut m.objects.instances).find(|o|o.peer_id==Some(p.target)&&(o.leg_target().is_some() ||o.is_explosive_oil() ||o.native_damageable()))
        else {return Ok(None)};
        Self::accept_object_hit(&self.rules,player,target,p).map(Some)
    }

    /// 由发送席位的角色对象表核对 13 攻击来源，伤害只由房主写入。
    pub fn receive_map_hit(
        &self,
        player: &mut PlayerCharacter,
        world: &mut ObjectWorld,
        packet: &HitPacket,
    ) -> Result<bool> {
        let Some(target) = world
            .instances
            .iter_mut()
            .find(|o| o.peer_id == Some(packet.target) && !o.dead)
        else {
            return Ok(false);
        };
        let accepted = Self::accept_object_hit(&self.rules,player,target,packet)?;
        world.collect_outputs();
        Ok(accepted)
    }

    /// 944433 以发送角色的对象表解析本体和飞行物，不从其他席位借用攻击资料。
    fn accept_object_hit(rules:&DamageRules,player:&mut PlayerCharacter,target:&mut PassiveObject,packet:&HitPacket)->Result<bool>{
        let projectile = if Some(packet.attacker) == player.runtime.network_identity {
            None
        } else if let Some(i) = player
            .objects
            .instances
            .iter()
            .position(|o| o.peer_id == Some(packet.attacker) && !o.dead)
        {
            Some(i)
        } else {
            return Ok(false);
        };
        let mut pair = Pair {
            player,
            projectile,
            target,
            rules,
            seed: 0,
            stop: false,
        };
        pair.accept(packet)
    }
}
