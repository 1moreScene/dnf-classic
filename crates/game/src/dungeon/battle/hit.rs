//! 944433 对本机和队友使用同一 0x13 接收路径。碰撞源、角色属性所有者与目标控制者分开处理。
use crate::character::damage::FallKind;
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::attack::{
    AddHitObject, GetAttackType, GetCurrentAttackBonusRate, GetCurrentAttackeDamageAct,
    SetCurrentAttackDirection, SetCurrentAttackPower, SetCurrentAttackeDamageAct,
};
use crate::global::object::{GetDirection, GetState, GetXPos, IsInCategory, IsMyControlObject, getJob};
use crate::global::status::{IsSetActiveStatus, IsValidActiveStatus};
use super::*;
use crate::combat::{
    character_hit::{HitCharacter, passive_attacker_hit},
    defense_response::DefenseResponse,
    hit_receive::{HitCallback, HitReceiveEnvironment, hit_contact, receive_hit},
};

/// 只有攻击角色的控制端提供计分和装备事件出口，受击端和观察端不重复抽取概率。
pub(super) struct LocalHit<'a> {
    pub score: &'a mut crate::dungeon::score::Score,
    pub equipment: &'a mut Vec<(EquipmentEvent, EventContext)>,
    pub now: i32,
}

struct Collision<'a> {
    packet: &'a HitPacket,
    player: &'a mut PlayerCharacter,
    monster: &'a mut Monster,
    object: Option<usize>,
    immediate: Option<(&'a dnf_protocol::peer::StatusObjectPacket, &'a AttackInfo)>,
    seed: u32,
    controller: bool,
    stop: bool,
    request_zero: bool,
    rules: &'a DamageRules,
    effects: &'a mut Vec<HitEffect>,
    local: Option<LocalHit<'a>>,
}

impl crate::combat::body_contact::BodyContactTarget for Monster {
    /// 怪物按命中时的保护和实际攻击重新查询防御。
    fn contact_defense(&mut self, attack: &AttackInfo) -> Result<DefenseResponse> {
        Ok(self.monster_defense(attack, false))
    }

    /// 原始分类与人体护甲标记并存。固定物的拉取限制独立于受击框。
    fn body_contact(&mut self) -> crate::combat::body_contact::BodyContact<'_> {
        let categories = &self.display().categories;
        crate::combat::body_contact::BodyContact {
            identity: Some(self.identity()),
            position: self.position(),
            height: self.hit_height(),
            kind: self.target_kind(),
            armor: crate::combat::target_kind::has_human_armor(categories),
            fixture: crate::global::object::IsFixture(categories),
            hit_enabled: self.hp > 0 && self.has_damage_box(),
            in_damage: self.state == State::Damage,
            floating_height: self.data.floating_height,
            facing: facing(self.right),
            damage: &mut self.reaction.runtime,
        }
    }
}

impl Monster {
    /// 身体接触时才读取当前模型的高度和分类，保留精英与 12h 标签并存的情况。
    fn body_target(&self) -> Option<crate::combat::target_kind::BodyTarget> {
        use crate::combat::target_kind::{BodyTarget, has_human_armor};
        (self.hp > 0).then(|| BodyTarget {
            key: crate::action::Key::Monster(self.identity()),
            at: self.position(),
            height: self.hit_height(),
            kind: self.target_kind(),
            armor: has_human_armor(&self.display().categories),
        })
    }
    /// 4C1BC7 和 4BE4D2 各自调用 +32C。848850 在进入 5067A0 前直接返回 1，保留初值 100。
    pub(super) fn monster_defense(&self, attack: &AttackInfo, special: bool) -> DefenseResponse {
        if self.absorbs_light(attack){return DefenseResponse{kind:2,damage_percent:0}}
        if self.ivan_captain() {
            return DefenseResponse { kind: 1, damage_percent: 100 };
        }
        if self.display().immune(attack) || self.vilmark_protected() {
            return DefenseResponse { kind: 2, damage_percent: 0 };
        }
        // 80A111、80A166 返回 2 时仍保留实算百分比，用于防御特效和伤害结算各自的判断。
        DefenseResponse {
            kind: if self.knight_defending() { 2 } else { 0 },
            damage_percent: self.monster_damage_percent(attack, special),
        }
    }

    /// 普通地下城 4FEF15 已先记入本次目标。接收端才真正插入历史，此处只计一次。
    pub(super) fn stuck_chance(
        &self,
        attack: &AttackInfo,
        direction: MovementDirection,
        prior_hits: usize,
        owner: [u16; 2],
        active_source: bool,
        modifier: f32,
        now: i32,
    ) -> f32 {
        if self.training.is_some_and(|t| t.accurate) { return 0.; }
        let back = HitDirectionContext::back_attack(attack, direction, facing(self.right));
        // 833FC0 与 833E80 改同一个 +150，试图命中时仍走通常的 STUCK 公式。
        let base = self.data.stuck_resistance
            .wrapping_add(if self.lord_shield(){50}else{0})
            .wrapping_add(self.chandelier_switches.resistance)
            .wrapping_add(self.spirit_bonus(lower_spirit::Class::Stalker))
            .wrapping_add(self.attack_armor().unwrap_or(0));
        let points = self.modified("[stuck resistance]", base)
            + if self.native.barrier > 0 { 100000 } else { 0 }
            + if self.praying() { 100 } else { 0 };
        let defense = crate::combat::stuck_defense::base_modifier(points, 1.);
        let bonus = if GetAttackType(attack) == 0 {
            self.data.physical_stuck_bonus[usize::from(active_source)]
        } else {
            0
        };
        StuckAttackValues::from(attack).chance(
            prior_hits.wrapping_add(1) as i32,
            self.sync.last_hit.recent_other(now, owner),
            back,
            modifier,
            f64::from(defense) + f64::from(bonus),
            None,
        )
    }

    /// 4FEC00 仅在攻击者本次攻击的历史中登记目标。接收时拒绝未知、已销毁和未同步的独立对象。
    pub(super) fn receive_attack(
        &mut self,
        player: &mut PlayerCharacter,
        packet: &HitPacket,
        controller: bool,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        local: Option<LocalHit<'_>>,
    ) -> Result<bool> {
        self.receive_attack_from(player, packet, controller, rules, effects, local, None)
    }

    /// 本机判交已知来源下标，直接复核该实例的双标识。网络通知才需要在当前对象表查找。
    pub(super) fn receive_attack_from(
        &mut self,
        player: &mut PlayerCharacter,
        packet: &HitPacket,
        controller: bool,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        local: Option<LocalHit<'_>>,
        index: Option<usize>,
    ) -> Result<bool> {
        let same_flower=self.nen_flower.is_some() && !self.enemy_of_character(player,player.runtime.combat_team());
        let r = &player.runtime;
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
                || !self.accepts_nen_attack(&r.resources.motions.attack,same_flower)
                || r.resources.motions.hit_history.objects.contains(&key)
                // 763622、763917 的 4FAF50(1,0) 均检查受体 +308，指定受体不再抽 STUCK。
                || !IsMyControlObject(r) && player.home_run_confirmation(packet.target)
                    && (packet.stuck || !self.has_damage_box() || !player.receive_direct(packet.target))
                || !IsMyControlObject(&player.runtime) && (player.checked_direct_hit() || player.poke_throw_direct()) && !player.receive_direct(packet.target)
            {
                return Ok(false);
            }
            // 13 重传先查同一攻击的历史，不能提前用掉下一拳的接收次数。
            AddHitObject(&mut player.runtime.resources.motions.hit_history, key);
            None
        } else {
            let instances = &mut player.objects.instances;
            let matches = |o: &crate::passive_object::PassiveObject| {
                // 9446C3 已受理的本机 13h 复查原实例，不受前一份回调关闭碰撞框的影响。
                !o.dead
                    && (o.accepts_notified_attack()
                        || index.is_some() && IsMyControlObject(r) && o.stopping())
                    && (o.peer_id == Some(packet.attacker)
                        || (IsMyControlObject(r) && o.local_identity() == packet.attacker))
            };
            let Some(i) = index.or_else(|| instances.iter().position(matches)) else {
                return Ok(false);
            };
            let Some(o) = instances.get_mut(i).filter(|o| matches(o)) else {
                return Ok(false);
            };
            if o.will_driver.is_some() && o.driver_contact(self.position()).is_none() {
                return Ok(false);
            }
            if !o.accepts_temporary_hit(packet) || o.native_contact_only() && !o.accepts_native_contact(crate::action::Key::Monster(self.identity())) {return Ok(false);}
            // 场地攻击必须由已核对目标控制席的路径提供来源下标，禁止从普通 13 旁路进入。
            if o.target_controls_contact(packet.target)
                && (index.is_none() || packet.stuck && !o.area_contact_flags(packet.target)[1]
                    || o.area_contact_for(self.identity(), self.position(), self.hit_height(), true).is_none())
            {
                return Ok(false);
            }
            if !o.accept_dual_hit(packet) || o.excludes_target(packet.target)
                || !self.accepts_attacking_object(o,r,same_flower)
                || !o.consume_triggered_contact(packet.target)
                || !o.register_monster_contact(key, packet)
            {
                return Ok(false);
            }
            o.fluore_history(packet.target,key);
            Some(i)
        };
        let mut pair = Collision {
            packet,
            player,
            monster: self,
            object,
            immediate: None,
            seed: 0,
            controller,
            stop: false,
            request_zero: false,
            rules,
            effects,
            local,
        };
        let was_alive=pair.monster.hp>0 && pair.monster.death.is_none();
        let received = receive_hit(packet, &mut pair)?;
        if received && !packet.stuck && was_alive {
            // 6A7EF0、6A7F50 对比同一目标命中前后的 +400。13 只登记命中，施放者由原 1A 指定。
            let nirvana=object.is_some_and(|i|pair.player.objects.instances[i].definition.index==24009)
                && crate::combat::target_kind::is_undead_devil_or_spirit(&pair.monster.display().categories);
            if controller {
                if nirvana && (pair.monster.hp<=0 || pair.monster.death.is_some()) {
                    pair.monster.sync.nirvana_kill=pair.player.nirvana_kill()?;
                }
            } else {
                pair.monster.sync.nirvana_owner=pair.player.runtime.network_identity.filter(|_|nirvana);
            }
        }
        if received && !packet.stuck {
            pair.player.runtime.kalla_contact(
                object.map(|i| &pair.player.objects.instances[i]),
                packet.target, bounds, pair.monster.position(),
            );
        }
        if received && let Some(i) = object {
            let o = &mut pair.player.objects.instances[i];
            if let Some(status)=o.record_group_hit(packet.target,packet.stuck)
                && controller && pair.monster.hp>0 {
                let r=&pair.player.runtime;
                let source=crate::character::active_status::ActiveStatusSource::character(r)?;
                let kind=crate::character::active_status::ActiveStatus::from_id(status.status)?;
                let target_level=pair.monster.info.monster_level;
                let states=pair.monster.monster_statuses(&r.resources.statuses);
                let mut adjusted=status;
                source.adjust_request(kind,&mut adjusted);
                let delta=states.level_delta(adjusted.level,source,target_level);
                kind.adjust(&states.table,delta,&mut adjusted);
                states.request_monster_status(packet.target,kind,&adjusted,source,r.resources.now_ms)?;
            }
            o.launcher_contact(packet.target,pair.monster.position(),pair.monster.hit_height(),bounds,pair.player.runtime.resources.now_ms)?;
            o.flash_contact(pair.player.runtime.resources.now_ms)?;
            o.sniping_contact();
            o.frost_contact(pair.monster.position(),Some(packet.target),packet.stuck,pair.player.runtime.resources.now_ms)?;
            if !packet.stuck {
                o.contact_effect(bounds,crate::passive_object::ContactTarget{position:pair.monster.position(),height:pair.monster.hit_height(),identity:Some(pair.monster.identity())},pair.player.runtime.resources.now_ms)?;
                o.record_monster_hit(packet.target);
                if o.definition.index==20026 {
                    let target=&pair.monster;
                    pair.player.runtime.record_ghost_slash(packet.target,target.position(),target.hit_height(),target.eligible_for_grab());
                }
                if o.definition.index==20042 {
                    let scale=pair.player.runtime.attributes.pvp.map_or(1.,|row|row[1]);
                    let mut source = crate::skill::SkillSource {
                        skills: &pair.player.runtime.skills,
                        modifier: &mut pair.player.skill_environment.modifier,
                    };
                    o.bind_rasa(packet.target,pair.monster.target_kind(),[scale,1.],pair.monster.hit_height(),pair.player.runtime.resources.now_ms,&mut source)?;
                }
                if pair.monster.position()[2] == 0 && let Some(binding) = o.register_vine(packet.target) {
                    let resources = &pair.player.runtime.resources;
                    pair.monster.apply_vine(binding, &resources.statuses, resources.now_ms)?;
                }
            }
            o.complete_hit(packet.stuck, pair.stop)?;
            let requests = o.take_hit_statuses();
            if controller && !packet.stuck && !requests.is_empty() && pair.monster.hp > 0 {
                let r = &mut pair.player.runtime;
                pair.monster.install_hit_statuses(r, &requests, packet.attacker, None,
                    r.resources.now_ms, None, false, false)?;
            }
        }
        Ok(received)
    }
}

impl Monster {
    /// 即时攻击没有持续碰撞框、动作或运动，直接把已解析模板交给同一组通知回调。
    pub(super) fn receive_immediate(
        &mut self,
        player: &mut PlayerCharacter,
        p: &dnf_protocol::peer::StatusObjectPacket,
        attack: &AttackInfo,
        packet: &HitPacket,
        controller: bool,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
    ) -> Result<bool> {
        let mut pair = Collision {
            packet,
            player,
            monster: self,
            object: None,
            immediate: Some((p, attack)),
            seed: 0,
            controller,
            stop: false,
            request_zero: false,
            rules,
            effects,
            local: None,
        };
        receive_hit(packet, &mut pair)
    }
}

impl Monster {
    /// 946CF0 只将活动目标的实际被动物件交给附加，控制权以本次受击处理为准。
    fn object_hit_effects(&mut self,packet:&HitPacket,index:u32,now:i32,controller:bool){
        if self.hp<=0 || packet.stuck || self.statuses.is_none(){return}
        let at=self.position();
        let height=self.hit_height();
        if let Some(states)=self.statuses.as_mut() {
            states.object_hit_effects(packet,index,now,at,height,controller);
        }
    }
    /// 角色、投射物和召唤物命中均用受击前的动作和朝向，远端实例不额外提交评分。
    pub(super) fn record_hit_labels(
        &mut self,
        attack: &AttackInfo,
        direction: MovementDirection,
        now: i32,
        template: &crate::character::active_status::ActiveStatuses,
    ) {
        if attack.triggers_weakness(template.room_seed) {
            let (height, speed) = (self.hit_height(), self.animation.speed_percent);
            self.monster_statuses(template).attach_weakness(now, height, speed);
        }
        let hit = self.scoring_hit(attack, direction);
        self.reaction.runtime.labels.hit(now, hit.back, hit.counter);
    }

    /// 普通怪物的攻击动作对应状态八。评分、破招提示和受击参数使用同一判定。
    pub(super) fn counter_attack(&self, attack: &AttackInfo) -> bool {
        attack.can_counter_attack() && (self.training.is_some_and(|t| t.counter) || matches!(self.state, State::Attack(_)))
    }

    /// 4F941E、4F946E、4F9880、4F98F0 都取受击前的实际目标和攻击资料。
    pub(super) fn scoring_hit(
        &self,
        attack: &AttackInfo,
        direction: MovementDirection,
    ) -> crate::dungeon::score::ScoringHit {
        crate::dungeon::score::ScoringHit {
            airborne: (attack.can_combo() && self.monster_defense(attack, false).kind != 2)
                .then(|| self.position()[2] > 0 && self.state == State::Damage),
            back: HitDirectionContext::back_attack(attack, direction, facing(self.right)),
            counter: self.counter_attack(attack),
        }
    }
}

impl crate::passive_object::PassiveObject {
    /// 受击回调只读当次接触的攻击副本。每个目标重新查询发射者的实际穿戴和自己的类别。
    pub(super) fn contact_attack(
        &self, target: [u16; 2], categories: &[usize], weapon: Option<u32>,
    ) -> Result<AttackInfo> {
        let mut attack = self.shock_attack(target).or_else(|| self.attack.clone()).context("missing passive attack")?;
        self.nirvana_category_attack(&mut attack, categories);
        if self.gunner_bullet {
            let bonus = self.gunner_bullet_bonus(weapon, categories.contains(&7));
            attack.damage_bonus = GetCurrentAttackBonusRate(&attack).wrapping_add(bonus);
        }
        if self.suppress_blast_reaction(target) {
            SetCurrentAttackeDamageAct(&mut attack, 0);
        }
        Ok(attack)
    }
}

impl Collision<'_> {
    /// 以实际碰撞源取攻击资料。投射物飞行时，发射者可切换到另一套动作与 ATK。
    fn source(&self, bounds: CollisionBox) -> Result<(AttackInfo, Contact)> {
        let x = self.monster.position()[0];
        let r = &self.player.runtime;
        Ok(if let Some((p, base)) = self.immediate {
            let attack = base.clone();
            let direction = HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: 0,
                attacker_x: p.position[0].into(),
                target_x: x,
                attacker_facing: facing(true),
                attacker_horizontal_motion: 0,
            }
            .direction();
            (
                attack,
                Contact {
                    bounds,
                    direction,
                    facing: facing(true),
                    custom: None,
                },
            )
        } else if let Some(i) = self.object {
            let o = &self.player.objects.instances[i];
            let attack = o.contact_attack(
                self.monster.identity(),
                &self.monster.display().categories,
                self.player.skill_environment.modifier.slots[9].item_index,
            )?;
            (
                attack,
                Contact {
                    bounds,
                    direction: o.direction(x),
                    facing: facing(o.motion.right),
                    custom: o.hit_effect,
                },
            )
        } else {
            (
                if self.monster.nen_flower.is_none() && !self.monster.enemy_of_character(self.player,r.combat_team()) {
                    self.player.whip_friend_attack(true).unwrap_or(&r.resources.motions.attack).clone()
                } else {
                    let mut attack=r.resources.motions.attack.clone();
                    crate::combat::character_hit::HitCharacter::adjust_contact_attack(self.player,&mut attack,self.monster.statuses.as_deref());
                    self.player.priest_category_attack(&mut attack, &self.monster.display().categories);
                    if self.monster.state==State::Damage {
                        self.player.adjust_damage_pose_attack(&mut attack,self.monster.position()[2]);
                    }
                    attack
                },
                Contact {
                    bounds,
                    direction: r.hit_direction_at(x),
                    facing: GetDirection(&r.resources),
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
        let source = self.immediate.map(|(p, _)| p.identity).or_else(|| {
            self.object
                .map(|i| self.player.objects.instances[i].local_identity())
                .or(self.player.runtime.network_identity)
        });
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
        if callback == HitCallback::AttackerBefore && let Some(i) = self.object {
            self.player.objects.instances[i].adjust_contact_distance(contact);
            self.player.objects.instances[i].before_contact(|| self.player.runtime.damage.random_value());
        }
        if let Some(phase) = callback.attack_modifier_phase()
            && let Some(i) = self.object
        {
            let monster = &self.monster;
            self.player.objects.instances[i].contact_modifiers(
                phase,
                crate::combat::target_kind::HitTarget::Monster(&monster.display().categories),
                |attack| monster.counter_attack(attack),
            );
        }
        if callback == HitCallback::TargetAfter {
            self.monster.guard_contact();
            self.monster.held_contact(self.player.runtime.resources.now_ms);
            self.monster.knight_contact(self.player.runtime.resources.now_ms);
            if self.monster.starfish_actor() {
                let (attack,_) = self.source(*contact)?;
                self.monster.starfish_hit(attack.blood, stuck, self.controller, ||self.player.runtime.damage.random_value());
            }
        }
        if callback==HitCallback::Target {
            let now = self.player.runtime.resources.now_ms;
            if self.monster.bones.is_some() && self.immediate.is_none() {
                let o=self.object.map(|i|&self.player.objects.instances[i]);
                let attacker=o.map(|v|v.candidate().key)
                    .or_else(||self.player.runtime.network_identity.map(crate::action::Key::Character));
                if let Some(key)=attacker {
                    let pos=o.map_or_else(||self.player.runtime.position(),|v|v.position());
                    self.monster.looger_contact(key,pos,self.controller && o.is_some_and(|v|v.is_projectile()),
                        now,||self.player.runtime.damage.random_value());
                }
            }
            self.monster.cancel_zepplin_unload();
            self.monster.lord_contact(now)?;
            if self.controller && self.monster.dragon.is_some() {
                let projectile = self.object.is_some_and(|i| self.player.objects.instances[i].is_projectile());
                let r = &mut self.player.runtime;
                self.monster.dragon_alert(projectile, r.network_identity, now, || r.damage.random_value());
            }
            // 824970 先取 +2B4。43EE00 将角色持有的物件追溯到角色本体。
            if self.monster.data.lower_spirit.is_some() {
                let position = self.immediate.filter(|(p,_)|p.owner.is_none())
                    .map_or_else(||self.player.runtime.position(),|(p,_)|p.position.map(i32::from));
                self.monster.wisp_hit(self.controller,position,||self.player.runtime.damage.random_value());
            }
            if self.monster.data.attack_motion.king.is_some() {
                let (attack,_)=self.source(*contact)?;
                self.monster.king_contact(stuck, self.controller, GetAttackType(&attack), ||self.player.runtime.damage.random_value());
            }
            self.monster.vehicle_hit(&mut self.player.particles, now)?;
            self.monster.soldier_hit(self.player, stuck, now);
            self.monster.target_hit_sound();
            self.monster.hit_hakudo(self.player, self.controller, now)?;
            if self.object.is_none() && self.immediate.is_none() {
                let r = &mut self.player.runtime;
                self.monster.naias_counter(
                    GetDirection(&r.resources) == MovementDirection::Right,
                    self.controller,
                    || r.damage.random_value(),
                );
            }
            if (self.monster.rider.is_some() || self.monster.hunter.is_some())
                && self.object.is_some_and(|i|self.player.objects.instances[i].is_projectile()) {
                self.monster.rolling_counter(self.player,self.controller,now)?;
                self.monster.rider_counter(self.player,self.controller)?;
            }
            let (attack,hit)=self.source(*contact)?;
            if self.monster.tree.is_some() || self.monster.info.monster_index==50000 {
                self.monster.stop_tree_gauge();
                self.monster.gardener_hit(self.player.runtime.resources.statuses.room_seed, self.controller);
                if self.controller {
                    let r=&mut self.player.runtime;
                    self.monster.jungle_hit(&attack,now,hit.direction,
                        r.network_identity.filter(|&id|self.monster.control.target==Some(crate::action::Key::Character(id))).map(|_|GetXPos(r)),
                        self.object.and(r.network_identity).map(|_|r.position()),||r.damage.random_value())?;
                }
            }
            self.monster.native_target_speech(&attack, stuck, self.controller);
            self.monster.doll_hit(&attack,stuck);
            if self.monster.golem.is_some(){self.monster.golem_contact(&attack,stuck,now);}
            if !stuck && self.monster.knight_defending() {
                let x = self.immediate.map(|(p, _)| i32::from(p.position[0]))
                    .or_else(|| self.object.map(|i| GetXPos(&self.player.objects.instances[i])))
                    .unwrap_or_else(|| GetXPos(&self.player.runtime));
                self.monster.knight_guard_hit(self.player, &attack, x, self.controller, *contact, now)?;
            }
        }
        if callback == HitCallback::Target && self.monster.knight.is_some() {
            self.monster.knight_counter_contact(self.player,self.controller,self.player.runtime.resources.now_ms)?;
        }
        // 646145 对装备 +1D0 的通知属于 944736，20037 的 +268 则只创建剑气命中特效。
        if receiver == 1 && self.object.is_none() && self.immediate.is_none() {
            let blocked = callback == HitCallback::Attacker && self.player.body_checks_defense()
                && self.monster.monster_defense(&self.player.runtime.resources.motions.attack,false).damage_percent <= 0;
            if matches!(callback,HitCallback::AttackerBefore|HitCallback::AttackerAfter){
                self.player.body_life_event(callback,self.monster.identity(),self.monster.position(),self.monster.hp<=0,stuck,self.controller)?;
            }
            self.player.body_hit_callback(callback,self.monster.identity(),self.monster.position(),*contact,stuck || blocked,self.monster.master(),self.controller)?;
            self.player.hit_notification(callback, stuck)?;
            if callback == HitCallback::Attacker {
                self.player.attack_contact_point(*contact, self.monster.position()[1])?;
                if self.player.tackle_active() && !stuck && self.monster.data.down.is_some()
                    && !self.monster.super_armor() && self.monster.monster_defense(&self.player.runtime.resources.motions.attack,false).kind==0 {
                    self.player.tackle_body(self.monster.identity())?;
                }
                self.player.gunner_body_contact(|| self.monster.body_target(), *contact, stuck)?;
                if !stuck && self.player.has_crusader_attack() && self.monster.hp>0 {
                    let m=&mut *self.monster;
                    let grounded = !crate::combat::body_contact::BodyContact::hurt_at(
                        m.state == State::Damage, m.data.floating_height, m.position()[2],
                    );
                    self.player.crusader_impact(m.identity(),m.position(),m.hit_height(),m.target_kind(),
                        grounded.then_some(m.reaction.runtime.recovery),&mut m.reaction.runtime)?;
                }
                self.player.fighter_body_contact(self.monster, *contact, stuck)?;
            }
        }
        // 679D96 → 6795E0。13 双方使用同一种子，4A8E70 只允许受体控制席提交零 HP。
        if callback == HitCallback::Attacker && !stuck && self.immediate.is_none()
            && self.player.sudden_death_contact(
                self.object,
                self.monster.identity(),
                self.monster.position(),
                self.monster.max_hp(),
                IsInCategory(&self.monster.display().categories, 18),
                self.seed,
                *contact,
            )?
            && self.controller
        {
            self.request_zero = true;
        }
        // 944751 的目标回调只有控制端进入 7ACCE0 的事件。普通投射物取发射者，
        // 此处不将没有角色所有者的即时对象当作本机角色。
        if matches!(callback, HitCallback::Target) && self.controller && self.immediate.is_none() {
            if !stuck && crate::passive_object::native_rtti::ai_hit_event(self.monster.info.monster_index.into()) {
                let (attack, _) = self.source(*contact)?;
                if attack.can_combo() { self.monster.record_active_attacker(self.player.runtime.network_identity); }
            }
            let r = &mut self.player.runtime;
            if self.monster.hit_event(
                r.position(),
                GetState(&r.action).native_code(),
                ai::Event::Hit(stuck),
                r.resources.now_ms,
                || r.damage.random_value(),
                |kind| r.resources.statuses.has(kind),
            )? {
                return Ok(());
            }
        }
        if callback == HitCallback::Target && self.immediate.is_none() && self.monster.can_reflect_projectile() {
            let source = self.object.map(|i| &mut self.player.objects.instances[i]);
            let r = &mut self.player.runtime;
            if self.monster.reflect_contact(source, self.controller, r.resources.now_ms, ||r.damage.random_value())? {
                if self.controller && let Some(i)=self.object && let Some(id)=self.player.objects.instances[i].network_identity(){
                    self.player.objects.published.remove(&id);
                }
                return Ok(());
            }
        }
        // 861D62 的反击锁早于 4A8E70，观察席记录来源但不发起状态。
        if callback == HitCallback::Target && self.immediate.is_none() && self.monster.elite_counter().is_some()
            && let Some(o) = self.object.map(|i| &self.player.objects.instances[i]).filter(|o|o.is_projectile())
        {
            self.monster.elite_contact(o.candidate().key, self.controller, self.player.runtime.resources.now_ms,
                || self.player.runtime.damage.random_value())?;
        }
        if callback == HitCallback::Target && self.controller && self.immediate.is_none() {
            self.monster.interrupt_hold(self.player.runtime.network_identity);
            if self.monster.shavante.is_some() {
                self.monster.shavante_contact(self.object.is_some_and(|i| self.player.objects.instances[i].is_projectile()),
                    self.player.runtime.resources.now_ms, || self.player.runtime.damage.random_value())?;
            }
            let (attack, _) = self.source(*contact)?;
            if !stuck
                && self.monster.counter_on_hit(&attack, self.object.is_some_and(|i| self.player.objects.instances[i].is_projectile()),
                    self.player.runtime.resources.now_ms, || self.player.runtime.damage.random_value())? {
                return Ok(());
            }
        }
        if callback == HitCallback::Target && self.controller {
            self.monster.begin_alert(|| self.player.runtime.damage.random_value());
        }
        match callback {
            HitCallback::Attacker if self.immediate.is_none() => {
                let (mut attack, hit) = self.source(*contact)?;
                if let Some(i) = self.object {
                    // 6CB750、6CB7A0 只对 211h 的本次命中修改当前 ATK，物品和怪物投掷共用。
                    self.player.objects.instances[i].bomb_monster_contact(&mut attack);
                    self.player.objects.instances[i].release_extruder(self.monster.identity());
                    // 6B221F…6B229C 在非 STUCK 后检查受击资格、固定物、死亡、霸体和防御类别。
                    if self.player.objects.instances[i].spear_accepts_contact(stuck)
                        && self.monster.has_damage_box()
                        && !crate::global::object::IsFixture(&self.monster.display().categories)
                        && self.monster.hp > 0
                        && !self.monster.super_armor()
                        && crate::character::grab::GrabCheck::Unarmored
                            .accepts(self.monster.monster_defense(&attack, false), false)
                    {
                        self.player.objects.instances[i].pin_spear_target(self.monster.identity());
                    }
                    // 666C00 对敌方活体只查 +310 和类别 24，登记跟随以 1A 为准。
                    if self.player.objects.instances[i]
                        .collecting_extruder(self.monster.identity(), stuck)
                        && self.monster.has_damage_box()
                        && !crate::global::object::IsFixture(&self.monster.display().categories)
                        && crate::character::grab::GrabCheck::Hittable
                            .accepts(self.monster.monster_defense(&attack, false), false)
                    {
                        self.player.objects.instances[i].extruder_hit(self.monster.identity());
                    }
                    // 657C2D 在 +268 先查 +310。普通受体和固定物都须通过本次攻击的防御检查。
                    if self.player.objects.instances[i].collecting_typhoon(self.monster.identity(), stuck)
                        && self.monster.has_damage_box()
                        && crate::character::grab::GrabCheck::Hittable.accepts(self.monster.monster_defense(&attack, false), false)
                    {
                        use crate::combat::target_kind::TargetKind::{Boss, Special, Hell};
                        self.player.objects.instances[i].typhoon_hit(
                            self.monster.identity(),
                            crate::global::object::IsFixture(&self.monster.display().categories),
                            matches!(self.monster.target_kind(), Boss | Special | Hell),
                        );
                    }
                    self.player.objects.instances[i].ancient_pull_hit(
                        self.monster.identity(),
                        stuck,
                        crate::global::object::IsFixture(&self.monster.display().categories),
                        self.player.runtime.resources.now_ms,
                    );
                    self.player.target_it_contact(
                        i,
                        crate::action::Key::Monster(self.monster.identity()),
                        stuck,
                        self.monster.hit_height(),
                    )?;
                    if !stuck
                        && let Some((duration, changes, category)) =
                            self.player.objects.instances[i].acid_changes()
                    {
                        self.monster.attach_stat_group(
                            changes,
                            duration,
                            self.player.runtime.resources.now_ms,
                            false,
                            Some(category),
                        );
                    }
                    if !stuck {
                        let object = &mut self.player.objects.instances[i];
                        object.collider_hold(self.monster.identity(), self.player.runtime.resources.now_ms,
                            || self.monster.eligible_for_grab());
                        if object.anti_gravity_starter() {
                            self.monster.gravity_hit(self.player, i, self.controller)?;
                        }
                    }
                    // 5F53C0 位于基础 +268 前，STUCK 同样进入。
                    if let Some((source,slot))=self.player.objects.instances[i].void_contact(
                        &mut self.player.runtime,self.monster.identity(),MONSTER)? {
                        let id=self.monster.identity();
                        let resources=&self.player.runtime.resources;
                        self.monster.monster_statuses(&resources.statuses).request_monster_status(
                            id,crate::character::active_status::ActiveStatus::Curse,&slot,source,resources.now_ms)?;
                    }
                    // 642C10 接触就刷新原有附加效果，只有有效命中能创建新效果和请求状态四。
                    let o=&self.player.objects.instances[i];
                    // 69EAA0 先调用目标 +428，再转 4AA6D0，后面的目标 +274 应能读取解除后的异常槽。
                    if self.controller && o.definition.index == crate::passive_object::device::FUSION_END {
                        let id = self.monster.identity();
                        if let Some(states) = self.monster.statuses.as_deref_mut() {
                            o.release_pluto_monster(states, id, stuck, self.player.runtime.resources.now_ms)?;
                        }
                    }
                    // 怪物使用本轮攻击副本查询防御，由受体控制席执行受击动作。
                    if let Some(args) = o.launch_reaction(
                        self.controller, stuck, hit.direction as i32, self.monster.position()[2],
                        || Ok(self.monster.eligible_for_grab().then(|| self.monster.monster_defense(&attack, false))),
                    )? {
                        self.monster.enter_reaction(State::Damage, args, self.player.runtime.resources.now_ms)?;
                    }
                    if let Some(inside)=o.column_contact(*contact) {
                        let now=self.player.runtime.resources.now_ms;
                        let push = self.monster.eligible_for_grab();
                        self.monster.touch_column(now, stuck, inside, push, o.column_finishing());
                        if !stuck && inside && self.controller && push {
                            self.monster.enter_reaction(State::Damage,
                                vec![hit.direction as i32,0,1,attack.push_aside,attack.lift_up],now)?;
                        }
                    }
                    if !stuck && o.definition.index == 23008
                        && self.monster.monster_defense(&attack, false).damage_percent > 0
                    {
                        self.player.objects.contact_creation(i, contact, self.monster.master(),
                            self.controller, self.player.runtime.resources.now_ms)?;
                    }
                    if self.player.objects.instances[i].gunner_bullet {
                        let silver = !stuck && self.player.objects.instances[i].elemental_bullet()
                            && self.monster.monster_defense(&attack,false).damage_percent > 0;
                        let r = &mut self.player.runtime;
                        self.player.objects.instances[i].bullet_contact(
                            self.monster.identity(), self.monster.position(), *contact,
                            silver.then(|| self.monster.display().categories.as_slice()),
                            r.resources.now_ms, || r.damage.random_value(),
                        )?;
                    }
                    if !stuck {
                        self.player.twin_object_contact(i, *contact)?;
                        self.player.reinforce_object_hit(i, self.monster.identity(), self.monster.position(), *contact);
                    }
                    self.stop = passive_attacker_hit(
                        &mut self.player.runtime,
                        &self.player.objects.instances[i],
                        stuck,
                        || Ok(self.monster.data.piercing_resistance),
                    )?;
                } else {
                    if !stuck {
                        self.player.mage_melee_contact(
                            *contact,
                            self.monster.position(),
                            Some(self.monster.identity()),
                        )?;
                        if self.local.is_none()
                            && IsMyControlObject(&self.player.runtime)
                            && self.player.mage_chasers_enabled()
                            && self
                                .monster
                                .enemy_of_character(self.player, self.player.runtime.combat_team())
                        {
                            let back = self.monster.scoring_hit(&attack, hit.direction).back;
                            self.player
                                .chaser_character_hit(self.monster.identity(), back)?;
                            self.player.teana_hit(
                                self.monster.identity(),
                                self.monster.position(),
                                self.monster.hit_height(),
                            )?;
                        }
                        if let Some(params)=self.player.palm_hit()
                            && let Some(actor)=self.player.runtime.network_identity
                            && self.monster.data.down.is_some() && !self.monster.super_armor() && self.monster.monster_defense(&attack,false).kind==0 {
                            self.monster.begin_palm_flight(actor,params);
                        }
                        if self.monster.team()==self.player.runtime.combat_team()
                            && let Some(effect)=self.player.whip_effect(true) {
                            self.monster.attach_whip(effect,self.player.runtime.resources.now_ms);
                        }
                        self.player.draw_contact_effect(
                            *contact,
                            self.monster.position()[1],
                            !crate::global::object::IsFixture(&self.monster.display().categories),
                        )?;
                        self.player.twin_contact(
                            self.monster.identity(),
                            self.monster.position(),
                            !crate::global::object::IsFixture(&self.monster.display().categories),
                        );
                        self.player.draw_contact(
                            self.monster.identity(),
                            self.monster.target_kind(),
                            self.monster.hit_key(),
                        );
                        if self.player.probing_grab() {
                            self.monster.grab_contact(self.player, &attack, *contact, self.controller)?;
                        }
                        self.player.observe_grab_body(self.monster.identity(),self.monster.position(),self.monster.hit_height());
                        self.player.jump_contact(self.monster.identity(), self.monster.landed_after_bounce(), self.monster.position()[2]);
                    }
                    self.player.dual_contact(self.monster.identity(),self.monster.position(),*contact)?;
                    self.player.runtime.pause_for_hit(attack.hit_integer)?;
                }
                if let Some(local) = &mut self.local {
                    let r = &self.player.runtime;
                    let actor = r.network_identity.context("missing attack owner")?[1];
                    let scoring = self.monster.scoring_hit(&attack, hit.direction);
                    let start=local.score.pending.len();
                    local.score.attack(actor, local.now, scoring, stuck);
                    if self.player.mage_chasers_enabled() {
                        let combo=local.score.combo_counts()[0];
                        self.player.chaser_score(combo,&local.score.pending[start..])?;
                        if self.object.is_none() && !stuck && self.monster.enemy_of_character(self.player,self.player.runtime.combat_team()) {
                            self.player.chaser_hit(self.monster.identity(),scoring.back,combo)?;
                            self.player.teana_hit(self.monster.identity(),self.monster.position(),self.monster.hit_height())?;
                        }
                    }
                    let r=&self.player.runtime;
                    let back_attack = scoring.back;
                    let counter = matches!(self.monster.state, State::Attack(_));
                    // 944736 在目标 +274 改写朝向、动作和 HP 之前通知角色装备。
                    if let Some(mut ctx) = EventContext::from_attack_hit(
                        self.player, self.object.map(|i| &self.player.objects.instances[i]), &attack, self.packet,
                    ) {
                        ctx.categories = self.monster.display().categories.clone();
                        ctx.target_statuses = self.monster.status_kinds();
                        ctx.back_attack = back_attack;
                        ctx.counter = counter;
                        ctx.distance = Some(crate::global::motion::GetDistanceObject(r.position(), self.monster.position(), false));
                        // 4FB1F3 → 4BBBF0 先于 13，944736 → 4BEAC0 在本地命中通知时执行。
                        if self.object.is_none() {
                            local.equipment.push((EquipmentEvent::EventAttackSuccess, ctx.clone()));
                        }
                        local.equipment.push((EquipmentEvent::AttackSuccess, ctx));
                    }
                }
            }
            HitCallback::Target if stuck => {
                self.monster.barrier_hit();
                let (attack, hit) = self.source(*contact)?;
                if self.controller && attack.can_combo() {
                    self.monster.record_active_attacker(self.immediate.and_then(|(p,_)|p.owner).or(self.player.runtime.network_identity));
                } else if !self.controller {
                    let actor = self.immediate.map_or(self.player.runtime.network_identity, |(p, _)| p.owner);
                    self.monster.observe_goblin_attacker(actor, &attack);
                }
                // 944751 → DF6634+274 → 7D6040 在把 STUCK 传给 50A220 之前已累加光攻击。
                let absorb=self.monster.absorbs_light(&attack);
                if absorb || self.monster.knight.is_some() && self.controller {
                    let now=self.player.runtime.resources.now_ms;
                    let attacker=self.immediate.map(|(p,_)|p.identity).or_else(||self.object.map(|i|self.player.objects.instances[i].local_identity()))
                        .or(self.player.runtime.network_identity).context("missing contact source")?;
                    self.monster.apply_hit(self.player,self.rules,MonsterHit{object:self.object,immediate:self.immediate.map(|(p,_)|p),attacker,attack:attack.clone(),hit:Contact{bounds:hit.bounds,direction:hit.direction,facing:hit.facing,custom:hit.custom},now,controller:self.controller,seed:self.seed},self.effects,!absorb)?;
                }
                self.effects.push(HitEffect::stuck(*contact, self.monster.position()[1], hit.direction));
                self.player.runtime.resources.play(attack.hit_sound(true));
                if self.controller {
                    let was_down = self.monster.state == State::Damage;
                    self.monster.sleep_after_hit(was_down, self.player.runtime.resources.now_ms)?;
                }
            }
            HitCallback::Target => {
                self.monster.barrier_hit();
                let (attack, hit) = self.source(*contact)?;
                if !self.controller {
                    let actor = self.immediate.map_or(self.player.runtime.network_identity, |(p, _)| p.owner);
                    self.monster.observe_goblin_attacker(actor, &attack);
                }
                let now = self.player.runtime.resources.now_ms;
                let before = self.monster.hp;
                if self.monster.drake.is_some(){self.monster.drake_hit_color(&attack,now);}
                if self.immediate.is_none() && let Some(i)=self.object
                    && self.player.objects.instances[i].desperado
                    && let Some(targets)=self.player.gunner_actions.desperado.as_ref().and_then(|s|s.targets()) {
                    self.monster.note_desperado(targets,self.player.objects.instances[i].local_identity());
                }
                let result = self.monster.apply_hit_request(
                    self.player,
                    self.rules,
                    MonsterHit {
                        object: self.object,
                        immediate: self.immediate.map(|(p, _)| p),
                        attacker: self
                            .immediate
                            .map(|(p, _)| p.identity)
                            .or_else(|| {
                                self.object
                                    .map(|i| self.player.objects.instances[i].local_identity())
                            })
                            .or(self.player.runtime.network_identity)
                            .context("missing attacker")?,
                        attack,
                        hit,
                        controller: self.controller,
                        now,
                        seed: self.seed,
                    },
                    self.effects,
                    false, self.request_zero,
                )?;
                if self.immediate.is_none() && self.object.is_none() && let Some(s) = self.player.gunner_actions.desperado.as_mut() {
                    if self.controller && let Some(lift) = s.crash_lift(&self.player.runtime,
                        &mut self.player.skill_environment.modifier, self.monster.position()[2])
                        && self.monster.eligible_for_grab_with(crate::character::grab::GrabCheck::IgnoreGrabFlag) {
                        self.monster.enter_reaction(State::Damage, FallKind::Distance.impact(0, lift), now)?;
                    }
                }
                // 944751 → 848B48 位于基类结算之后，双方在非 STUCK 的 13 上各查当时的 HP。
                if self.monster.ivan() && self.monster.hp > 0 {
                    let source = match self.immediate {
                        Some((packet, _)) => packet.owner,
                        None => self.player.runtime.network_identity,
                    };
                    if let Some(source) = source {
                        let projectile = self
                            .object
                            .map(|i| &self.player.objects.instances[i])
                            .filter(|o| o.is_projectile())
                            .map(|o| o.definition.index);
                        self.monster.ivan_hit(
                            GetXPos(&self.player.runtime),
                            source,
                            getJob(&self.player.skill_environment),
                            projectile,
                            now,
                        )?;
                    }
                }
                if self.monster.drake.is_some() && self.object.is_none() && self.immediate.is_none()
                    && let Some([0x111,owner])=self.player.runtime.network_identity {
                    self.monster.hit_offering(owner,self.controller,now)?;
                }
                if before > 0 && self.monster.hp == 0 && self.controller
                    && let Some(i) = self.object
                {
                    let attacker = self.player.objects.instances[i].local_identity();
                    self.player.object_kill(attacker, self.monster.position(), self.monster.hit_height());
                }
                if self.object.is_none() && self.immediate.is_none() && !stuck
                    && result.as_ref().is_some_and(|v| v.damage>0) {
                    self.player.absorb_hit(self.monster.target_kind(),self.monster.position());
                    if before>0 && self.monster.hp==0 {
                        self.player.frenzy_kill(self.monster.identity(),self.monster.position(),self.monster.max_hp());
                    }
                }
                // 461D76 和 461DE9 在扣血前分别查询伤害阈值和严格击杀条件。
                if self.immediate.is_none()
                    && IsMyControlObject(&self.player.runtime)
                    && let Some(value) = result
                    && let Some(local) = &mut self.local
                    && let Some((EquipmentEvent::AttackSuccess, ctx)) = local.equipment.last_mut()
                    && ctx.hit.as_ref() == Some(self.packet)
                {
                    ctx.record_attack(before, self.monster.data.hp, value.damage, value.critical);
                }
            }
            _ => {}
        }
        if callback == HitCallback::Target && self.controller {
            self.monster.finish_alert(self.player.runtime.resources.now_ms, || self.player.runtime.damage.random_value())?;
        }
        Ok(())
    }
    /// 9447F1 → 946C70 在六回调后按 +2B8 取实际攻击者。6C2079 的 +314 用角色本体和 100%。
    fn character_hit_effects(&mut self,_character:u32,_attacker:u32,_target:u32,contact:&mut CollisionBox,stuck:bool)->Result<()> {
        if self.object.is_none() && self.immediate.is_none() {
            self.player.body_attack_appendages(self.monster.identity(),self.monster.position(),*contact)?;
        }
        if !stuck && self.immediate.is_none() && self.player.runtime.has_revenge() {
            let object = self.object.and_then(|i| self.player.objects.instances.get(i));
            let attack = object.and_then(|o|o.attack.as_ref()).unwrap_or(&self.player.runtime.resources.motions.attack);
            if object.is_none_or(|o| o.gunner_bullet) && attack.can_counter_attack()
                && self.monster.animation.current_frame().and_then(|f| f.damage_type) != Some(2)
                && self.monster.monster_defense(attack, false).damage_percent != 0 {
                self.player.runtime.trigger_lightning(true, self.monster.position(), self.seed)?;
            }
        }
        if !stuck && let Some(i)=self.object
            && let Some(weak)=self.player.weak_target(i,self.player.runtime.resources.now_ms) {
            self.monster.act_attributes.get_or_insert_with(Default::default).elemental_weak.attach(weak);
        }
        let r=&self.player.runtime;
        let now=r.resources.now_ms;
        let local=IsMyControlObject(r);
        let index=self.monster.info.monster_index;
        if self.immediate.is_some() || stuck || self.monster.data.braze.is_none()
            || (local && !r.appendages.revenge.eligible(now,index,stuck)) || index!=0x41a {return Ok(())}
        let Some(owner)=r.network_identity else{return Ok(())};
        let target=self.monster.identity();
        let position=r.position();
        let height=r.height;
        let event=MonsterHit{object:None,immediate:None,attacker:owner,
            attack:r.resources.motions.attack.clone(),hit:Contact{bounds:*contact,direction:r.hit_direction_at(self.monster.position()[0]),
                facing:GetDirection(&r.resources),custom:None},now,controller:false,seed:self.seed};
        if let Some(v)=self.monster.apply_hit(self.player,self.rules,event,self.effects,true)? {
            self.player.runtime.appendages.revenge.record(now,local,owner,target,v.damage,position,height);
        }
        Ok(())
    }

    /// +2C 以实际怪物对象的活动标志分派后置效果。
    fn target_is_active(&mut self, target: u32) -> Result<bool> {
        Ok(target == 2 && MONSTER & 0x11 == 0x11)
    }
    /// 946CF0 的目标附加接收直接碰撞对象。投射物不把反击传回发射角色。
    fn target_hit_effects(&mut self, _:u32, _:u32, _:&mut CollisionBox, _:bool) -> Result<()> {
        let r=&self.player.runtime;
        if self.monster.hp > 0 && !self.packet.stuck {
            let now=r.resources.now_ms;
            if let Some(i)=self.object {
                let o=&self.player.objects.instances[i];
                if o.emp_lightning().is_some() {
                    self.monster.monster_statuses(&r.resources.statuses).attach_emp(o,self.packet.target,now);
                }
                self.monster.object_hit_effects(self.packet,o.definition.index,now,self.controller);
            } else if let Some((o,_))=self.immediate {
                self.monster.object_hit_effects(self.packet,o.index.into(),now,self.controller);
            }
        }
        let active = (self.object.is_none() && self.immediate.is_none() && IsMyControlObject(r))
            .then_some(r.queue.object_flags);
        if let Some(slot) = self.monster.chilling_contact(
            r.resources.now_ms,
            self.controller,
            active,
            self.player,
        )? {
            IsSetActiveStatus(
                &mut self.player.runtime,
                &slot,
                self.monster.status_source(),
            )?;
        }
        Ok(())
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
    /// 4FB700 → 4FF2C0 在普通队伍和混乱判断后应用来源的关系附加。
    pub(super) fn attacks_team(&self,team:u16,flags:u32)->bool {
        let base=crate::combat::relation::EnemyRelationContext::dungeon(
            self.team().into(), team.into(), self.confused(), false, flags);
        self.reaction.runtime.enemy_relation(self.team(),team,base)
    }
    /// 友方召唤物可被敌方 MOB 选中，双方共用相同的队伍和存活判定。
    pub(super) fn enemy_of_character(&self, p: &PlayerCharacter, team: u16) -> bool {
        self.enemy_of_runtime(&p.runtime, team)
    }

    /// 瞄准和完整角色查询共用一次队伍与混乱判断，瞄准只需要角色运行时。
    pub(super) fn enemy_of_runtime(&self, r: &crate::character::runtime::CharacterRuntime, team: u16) -> bool {
        r.damage.enemy_relation(
            team,
            self.team(),
            crate::combat::relation::EnemyRelationContext::dungeon(
                team.into(),
                self.team().into(),
                IsValidActiveStatus(
                    r,
                    crate::character::active_status::ActiveStatus::Confuse,
                ),
                false,
                MONSTER,
            ),
        )
    }

    /// 4FB700 按实例和队伍判断，控制席相同不代表同一个对象。
    fn permits_monster(&self, other: &Monster, enemy: bool, friend: bool) -> bool {
        if !other.active() || other.acknowledged || other.hp <= 0 || self.identity() == other.identity() {
            return false;
        }
        let confused = self.confused();
        // 4FB700 的队伍判断同样适用于原图上的敌方怪物与非必杀保护对象。
        let can_fight = self.summon.is_some() || other.summon.is_some() || confused || self.reaction.runtime.contrite()
            || nonblocking_monster(other.info.monster_index);
        if !friend && (!enemy || !can_fight) {
            return false;
        }
        if self.attacks_team(other.team(),MONSTER) {
            enemy && can_fight
        } else {
            friend
        }
    }

    /// 原有敌对选取只允许攻击对方，不把友方攻击权限带入寻敌。
    pub(super) fn opposes(&self, other: &Monster) -> bool {
        self.permits_monster(other, true, false)
    }

    /// 4FEDBC…4FEE44 的 +258 允许独立物件命中其 +2B4。普通寻敌和本体攻击仍排除自己。
    fn projectile_permits(&self, other: &Monster, o: &crate::passive_object::PassiveObject) -> bool {
        use crate::combat::hit_attempt::{AttackPermissions, RelationQuery};
        o.attack.as_ref().is_some_and(|attack| {
            if self.identity() == other.identity() {
                if !attack.attack_myself || !other.active() || other.acknowledged || other.hp <= 0
                    || o.attack_root() != other.identity() || o.fairy().is_some() || o.device_attack()
                {
                    return false;
                }
                return AttackPermissions::from(attack).permits_relation(|query| Ok(match query {
                    RelationQuery::SameOwner => true,
                    RelationQuery::BypassFriend => false,
                    RelationQuery::Enemy => crate::combat::relation::EnemyRelationContext::dungeon(
                        o.candidate().team.unwrap_or(self.team().into()), other.team().into(),
                        self.confused(), true, MONSTER,
                    ),
                })).unwrap_or(false);
            }
            self.permits_monster(other, attack.attack_enemy, attack.attack_friend)
                && o.can_attack_with_source(self.team(),other.team(),&self.reaction.runtime,self.confused())
        })
    }

    /// +1A8 先查特殊冲锋，再取本体 ACT 当前帧。703AB8 的临时相交和 13 的实际伤害共用。
    pub(super) fn current_body_attack(&self) -> Option<&AttackInfo> {
        let attack = if let Some(rush) = self.tempester_rush_attack() {
            let frame = GetAnimationFrameIndex(&self.animation)
                .and_then(|i| self.animation.clip.frames.get(i));
            frame
                .filter(|a| !a.attack_boxes.is_empty())
                .map(|_| rush.as_ref())
        } else {
            match self.state {
                State::Attack(i) => self.attack_skill(&self.data.skills, i).active_attack(
                    self.attack_body(),
                    self.act_movement.as_deref(),
                    GetAnimationFrameIndex(&self.animation).unwrap_or_default(),
                ),
                _ => self.data.extra_contact(self.state),
            }
        };
        self.air_heading().or(attack)
    }

    /// 4FED50 的本体攻击使用当前 ATK 与已命中对象，发包和收包共用。
    fn body_permits(&self, other: &Monster, attack: &AttackInfo) -> bool {
        self.permits_monster(other, attack.attack_enemy, attack.attack_friend)
            && !other.damage_protected()
            && !(attack.attack_friend && self.grass_history.objects.contains(&other.hit_key()))
    }

    /// 4FAF50 用实际 MOB 身份发送 13。跨帧时依次检查经过的原攻击框，不能改写成玩家普攻。
    pub(super) fn contact_monsters(
        &self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        f: usize,
        attack: &AttackInfo,
    ) -> Vec<HitPacket> {
        let mut contacts = Vec::new();
        for m in party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| self.body_permits(m, attack))
        {
            let Some(frame) = m.animation.current_frame() else {
                continue;
            };
            if !matches!(frame.damage_type, None | Some(0 | 1)) {
                continue;
            }
            let Some(bounds) = intersect_animation_boxes(
                &self.animation.clip.frames[f].attack_boxes,
                self.position(),
                self.right,
                &frame.damage_boxes,
                m.position(),
                m.right,
            ) else {
                continue;
            };
            let direction = HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: self.position()[0],
                target_x: m.position()[0],
                attacker_facing: facing(self.right),
                attacker_horizontal_motion: 0,
            }.direction();
            let r = &mut player.runtime;
            let rate = m.stuck_chance(
                attack, direction, 0, self.source().unwrap_or(self.identity()),
                true, 0., r.resources.now_ms,
            );
            let stuck = StuckAttackValues::roll(rate, || r.damage.random_value());
            contacts.push(crate::global::network::SendHitObjectPacket(
                player,
                self.identity(),
                m.identity(),
                bounds,
                stuck,
            ));
            if !attack.attack_friend {
                break;
            }
        }
        contacts
    }
}

impl Battle {
    /// 4E43F0 使用本机角色实际敌我关系、足迹和可受击高度。决斗场改由房间提供敌对角色。
    pub(crate) fn projectile_targets(&self, player: &crate::character::runtime::CharacterRuntime) -> Vec<crate::passive_object::AimTarget> {
        use crate::passive_object::AimTarget;
        self.monsters.iter()
            .filter(|m| m.active() && !m.acknowledged && m.hp > 0 && m.enemy_of_runtime(player, 0))
            .map(|m| AimTarget::bounds(m.position(), m.data.width, m.hit_height()))
            .chain(self.apcs.iter()
                .filter(|a| a.team != 0 && !a.acknowledged && !a.unsummoning())
                .filter_map(|a| AimTarget::character(&a.player.runtime)))
            .collect()
    }

    /// 63DFE0 每帧只出队一次。无碰撞动作的 20029 按 4FAF50 单独检查 STUCK，
    /// 继续使用 13 的目标控制端扣血、伤害反馈、死亡及装备事件。
    pub(super) fn advance_dual_hit(&mut self, player: &mut PlayerCharacter, now: i32, network: bool) -> Result<()> {
        // 角色域由指定接触处理。这里仅遍历怪物目标，APC 控制者也使用同一份队列和攻击副本。
        let sources = std::iter::once((None, player)).chain(self.apcs.iter_mut()
            .filter(|a| !a.acknowledged && !a.unsummoning())
            .map(|a| (Some(a.team), &mut a.player)));
        for (team, player) in sources {
            if !IsMyControlObject(&player.runtime) || player.runtime.hp.dead {
                continue;
            }
            let Some(o) = player.objects.instances.iter_mut()
                .find(|o| o.due_dual_target(now).is_some_and(|id| id[0] != dnf_protocol::peer::APC_NETWORK)) else { continue };
            let attacker = o.local_identity();
            let registered = o.peer_id.is_some();
            let attacker_x = GetXPos(o);
            let attacker_facing = facing(o.motion.right);
            let Some((m, event)) = o.next_dual(now, |id| {
                self.monsters
                    .iter_mut()
                    .find(|m| m.identity() == id && m.hp > 0 && !m.acknowledged
                        && m.enemy_of_runtime(&player.runtime, team.unwrap_or_else(||player.runtime.combat_team())))
            }) else {
                continue;
            };
            let target = m.identity();
            let contact = event.contact(
                player.runtime.position(),
                m.position(),
                m.right,
                m.hit_height(),
                || {
                    m.attack_body().body_images.current(
                        &self.monster_resources.frames,
                        &m.animation,
                        m.motion_scale(),
                    )
                },
            )?;
            let attack = &event.attack;
            let hero = player
                .runtime
                .network_identity
                .context("missing delayed attacker")?;
            let direction = crate::combat::hit_direction::HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: 0,
                attacker_x,
                target_x: m.position()[0],
                attacker_facing,
                attacker_horizontal_motion: 0,
            }
            .direction();
            let rate = m.stuck_chance(
                attack,
                direction,
                0,
                hero,
                false,
                player.runtime.attributes.stuck_on_attack,
                now,
            );
            let stuck = StuckAttackValues::roll(rate, || player.runtime.damage.random_value());
            let packet =
                crate::global::network::SendHitObjectPacket(player, attacker, target, contact, stuck);
            let before = m.hp;
            if m.receive_attack(player, &packet, m.master() == Some(self.roster.local), &self.rules,
                &mut self.effects, team.is_none().then_some(LocalHit { score: &mut self.score, equipment: &mut self.equipment_hits, now }))? {
                if team.is_none() && !stuck { self.target_hit = Some((target, before)); }
                if registered && network { self.hits.push(packet); }
            }
        }
        Ok(())
    }
    /// 6408DE、4FAF50。独立物件可以来自队友，只有目标当前的控制者抽取 STUCK 并发送 13。
    pub fn resolve_controlled_areas(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
        network: bool,
    ) -> Result<()> {
        let Some(owner) = player.runtime.network_identity else {
            return Ok(());
        };
        if player.runtime.hp.dead {
            return Ok(());
        }
        let local = IsMyControlObject(&player.runtime);
        let team = player.runtime.combat_team();
        for i in 0..player.objects.instances.len() {
            if !player.objects.instances[i].area_due() {
                continue;
            }
            for m in &mut self.monsters {
                if m.master() != Some(self.roster.local)
                    || m.damage_protected()
                    || !m.active()
                    || m.acknowledged
                    || m.hp <= 0
                    || !m.enemy_of_character(player, team)
                {
                    continue;
                }
                let o = &player.objects.instances[i];
                let Some(bounds) = o.area_contact_for(m.identity(), m.position(), m.hit_height(), false) else {
                    continue;
                };
                if o.history.objects.contains(&m.hit_key())
                    || o.excludes_target(m.identity())
                    || !o.can_attack_with_source(
                        team,
                        m.team(),
                        &player.runtime.damage,
                        IsValidActiveStatus(
                            &player.runtime,
                            crate::character::active_status::ActiveStatus::Confuse,
                        ),
                    )
                {
                    continue;
                }
                let id = o.local_identity();
                let registered = o.peer_id.is_some();
                // 4FAF85 与 4FAFAB 两个开关相互独立，按原调用点决定受击资格和 STUCK。
                let [check_target, check_stuck] = o.area_contact_flags(m.identity());
                if check_target {
                    m.animation.GetCurrentFrame(now)?;
                    if !m.has_damage_box() {
                        continue;
                    }
                }
                let stuck = if !check_stuck {
                    false
                } else {
                    let chance = m.stuck_chance(
                        o.attack.as_ref().context("missing area attack")?,
                        o.direction(m.position()[0]),
                        o.history.objects.len(),
                        owner,
                        false,
                        player.runtime.attributes.stuck_on_attack,
                        now,
                    );
                    StuckAttackValues::roll(chance, || player.runtime.damage.random_value())
                };
                let packet = crate::global::network::SendHitObjectPacket(
                    player,
                    id,
                    m.identity(),
                    bounds,
                    stuck,
                );
                let before = m.hp;
                let events = local.then_some(LocalHit {
                    score: &mut self.score,
                    equipment: &mut self.equipment_hits,
                    now,
                });
                if m.receive_attack_from(
                    player,
                    &packet,
                    true,
                    &self.rules,
                    &mut self.effects,
                    events,
                    Some(i),
                )? {
                    if local && !stuck {
                        self.target_hit = Some((m.identity(), before));
                    }
                    if network && registered {
                        self.hits.push(packet);
                    }
                }
            }
        }
        Ok(())
    }

    /// 场地的 13 必须由受击者控制席发出。技能与攻击属性仍然归属于 15 登记的召唤者。
    pub fn receive_area_hit(&mut self, sender: u16, owner: &mut PlayerCharacter, packet: &HitPacket) -> Result<bool> {
        if sender == self.roster.local { return Ok(false); }
        let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == packet.target
            && m.master() == Some(sender) && m.active() && !m.acknowledged && m.hp > 0)
        else { return Ok(false); };
        let Some(i) = owner.objects.instances.iter().position(|o| o.peer_id == Some(packet.attacker)
            && o.target_controls_contact(packet.target)) else { return Ok(false); };
        if !m.enemy_of_character(owner, owner.runtime.combat_team()) { return Ok(false); }
        let events = IsMyControlObject(&owner.runtime).then_some(LocalHit {
            score: &mut self.score,
            equipment: &mut self.equipment_hits,
            now: owner.runtime.resources.now_ms,
        });
        let received = m.receive_attack_from(owner, packet, false, &self.rules, &mut self.effects, events, Some(i))?;
        self.received_hits += usize::from(received);
        self.received_object_hits += usize::from(received);
        Ok(received)
    }

    /// 4FEC00、4AA706 每次接触立即结算，贯穿失败就不再抽后续目标。15 的控制席不随 06 改变。
    pub(super) fn resolve_projectiles(
        &mut self, source: usize, count: usize, player: &mut PlayerCharacter, now: i32, network: bool,
    ) -> Result<()> {
        for index in 0..count {
            let world = &self.monsters[source].objects;
            let Some(id) = world.instances[index].peer_id else { continue };
            // 51D914 检查受体 +16C。远端 15 创建的牢笼同样能命中本席控制的活动对象。
            let receiver = world.instances[index].definition.index == 267;
            if !receiver && !world.published.contains(&id) {
                continue;
            }
            for target in 0..self.monsters.len() {
                let origin = &self.monsters[source];
                let o = &origin.objects.instances[index];
                let Some(attack) = o.attack.as_ref() else { break };
                if o.dead || !o.attack_enabled || o.attack_box_slice().is_empty() {
                    break;
                }
                let m = &self.monsters[target];
                if receiver && m.master() != Some(self.roster.local) { continue; }
                if m.damage_protected() || !origin.projectile_permits(m, o) || o.excludes_target(m.identity())
                    || o.history.objects.contains(&m.hit_key())
                {
                    continue;
                }
                let Some(f) = m.animation.current_frame() else { continue };
                if !matches!(f.damage_type, None | Some(0 | 1)) { continue; }
                let Some(bounds) = intersect_animation_boxes(
                    o.attack_box_slice(), o.position(), o.motion.right,
                    &f.damage_boxes, m.position(), m.right,
                ) else { continue };
                let rate = m.stuck_chance(
                    attack, o.direction(m.position()[0]), o.history.objects.len(),
                    origin.source().unwrap_or(origin.identity()), false, 0., now,
                );
                let stuck = StuckAttackValues::roll(rate, || player.runtime.damage.random_value());
                let packet = crate::global::network::SendHitObjectPacket(
                    player,
                    id,
                    m.identity(),
                    bounds,
                    stuck,
                );
                if self.monster_hit_at(
                    player,
                    self.roster.local,
                    &packet,
                    now,
                    Some((source, index, target)),
                )? && network
                {
                    self.hits.push(packet);
                }
            }
        }
        Ok(())
    }

    /// 944433 发送者只需控制攻击对象，目标在自己的控制端扣血。+2BC 只决定角色归属。
    pub(super) fn monster_hit(
        &mut self,
        player: &mut PlayerCharacter,
        sender: u16,
        p: &HitPacket,
        now: i32,
    ) -> Result<bool> {
        if self.roster.members.iter().position(|a| *a == Some(sender))
            .is_some_and(|seat| p.attacker[0] == dnf_protocol::peer::passive_network(seat as u8))
            && let Some(m) = self.monsters.iter_mut().find(|m| m.objects.has_inactive(p.attacker))
        {
            m.objects.resume_contact(p.attacker, now)?;
        }
        self.monster_hit_at(player, sender, p, now, None)
    }

    /// 本机投射物碰撞已有来源和目标下标。省去每次贯穿后对整个房间和全部子对象的重复遍历。
    pub(super) fn monster_hit_at(
        &mut self, player: &mut PlayerCharacter, sender: u16, p: &HitPacket, now: i32,
        contact: Option<(usize, usize, usize)>,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        let projectile = contact.map(|(a, i, _)| (a, i)).or_else(|| self.monsters.iter().enumerate().find_map(|(a, m)| {
            m.objects
                .instances
                .iter()
                .position(|o| o.peer_id == Some(p.attacker))
                .map(|i| (a, i))
        }));
        let a =
            if let Some((a, i)) = projectile {
                if self.monsters[a].objects.instances[i].definition.index == 267 {
                    if !self.monsters.iter().any(|m| m.identity() == p.target && m.master() == Some(sender)
                        && !m.acknowledged && m.hp > 0 && m.active()) { return Ok(false); }
                } else if p.attacker[0] != dnf_protocol::peer::passive_network(seat as u8) {
                    return Ok(false);
                }
                a
            } else if let Some(a) = self.monsters.iter().position(|m| {
                m.identity() == p.attacker && m.master() == Some(sender)
                    && (!m.consumed || m.ground_contact(p))
            }) {
                a
            } else {
                return Ok(false);
            };
        let source = &self.monsters[a];
        if source.hp <= 0 && projectile.is_none() {
            return Ok(false);
        }
        let Some(t) = contact.map(|(_, _, t)| t)
            .or_else(|| self.monsters.iter().position(|m| m.identity() == p.target))
        else {
            return Ok(false);
        };
        let ground = projectile.is_none() && source.ground_contact(p);
        if ground && (!source.accepts_ground_contact(p)
            || !self.monsters[t].source().is_some_and(|id| id[0] == 0x111)) {
            return Ok(false);
        }
        let native=a != t && projectile.is_some_and(|(_,i)|source.objects.instances[i].has_native_contact());
        if self.monsters[t].identity() != p.target || (a == t && projectile.is_none()) {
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
            if o.peer_id != Some(p.attacker) || o.dead || !o.attack_enabled || !o.accepts_temporary_hit(p) || o.excludes_target(p.target) || (!native && o.history.objects.contains(&key))
                || (!native && !source.projectile_permits(target, o))
            {
                return Ok(false);
            }
            (
                o.attack.as_ref(),
                o.motion.right,
                GetXPos(o),
                Some(o.direction(target.position()[0])),
            )
        } else {
            (
                source.current_body_attack(),
                source.right,
                source.position()[0],
                None,
            )
        };
        let Some(attack) = attack.filter(|v| projectile.is_some() || source.body_permits(target, v)) else {
            return Ok(false);
        };
        // 85852B 只替换直接攻击的元素，独立发射物保留自身属性。
        let enchant = if projectile.is_none() {source.enchanted_attack(attack)} else {None};
        let attack = enchant.as_ref().unwrap_or(attack);
        // 7AE9D0 沿召唤来源取玩家，怪物控制权和召唤归属可以不同。
        let direction = direction.unwrap_or_else(|| {
            HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: x,
                target_x: target.position()[0],
                attacker_facing: facing(right),
                attacker_horizontal_motion: 0,
            }
            .direction()
        });
        let scoring = (owner == Some(self.roster.local)).then(|| target.scoring_hit(attack, direction));
        let mut stats = source.attack_values();
        if let Some((_, i)) = projectile {
            stats = stats.monster_projectile(&source.objects.instances[i]);
        }
        // 在取得命中双方的独占引用之前完成包身份、攻击资料和历史命中的校验。
        let attack = source.display().enchanted(attack, projectile.is_some()).into_owned();
        let source_id = source.identity();
        let direct_summon=source.source().is_some_and(|id|Some(id)==player.runtime.network_identity);
        let mark_allowed = projectile.is_none_or(|(_, i)| !source.objects.instances[i].temporary_hit());
        let controls_ai = source.master() == Some(self.roster.local) && !source.acknowledged;
        let (mut origin, target) = if a == t {
            let (_, index) = projectile.context("missing independent attacker")?;
            let o = &source.objects.instances[index];
            let origin = CollisionOrigin::OwnProjectile {
                position: o.position(), state: o.received_state.unwrap_or_default(), moving: o.is_projectile(),
            };
            (origin, &mut self.monsters[t])
        } else {
            let [source, target] = self.monsters.get_disjoint_mut([a, t]).context("invalid collision pair")?;
            (CollisionOrigin::Actor(source), target)
        };
        let mut attack = attack;
        if let Some((_, i)) = projectile {
            let info = (target.info.monster_type, target.team());
            let o = origin.projectile_mut(target, i);
            o.bomb_monster_contact(&mut attack);
            if o.rock_contact(Some(info)) {
                let adjusted = o.attack.as_ref().context("missing DroppingRock ATK")?;
                SetCurrentAttackPower(&mut attack, adjusted.damage);
                SetCurrentAttackeDamageAct(&mut attack, GetCurrentAttackeDamageAct(adjusted));
            }
        }
        let mut pair = MonsterCollision {
            packet:p,
            controls_ai,
            origin,
            projectile: projectile.map(|(_, i)| i),
            stop: false,
            resistance,
            local_attacker: sender == self.roster.local,
            attacker: p.attacker,
            source: source_id,
            stats,
            right,
            direction,
            attack,
            controller,
            owner,
            now,
            seed: 0,
            player,
            effects: &mut self.effects,
            target,
            rules: &self.rules,
        };
        let accepted = receive_hit(p, &mut pair)?;
        if accepted {
            if let Some(scoring) = scoring {
                let start=self.score.pending.len();
                self.score.attack(self.roster.local, now, scoring, p.stuck);
                if pair.player.mage_chasers_enabled(){
                    pair.player.chaser_score(self.score.combo_counts()[0],&self.score.pending[start..])?;
                }
            }
            if owner == Some(self.roster.local) && !p.stuck {
                self.target_hit = Some((p.target, before));
                if controller && direct_summon && mark_allowed {pair.player.mark_attack(p.target,pair.target.position(),Some(bounds),now)?;}
            } else if controller && !p.stuck && mark_allowed && let CollisionOrigin::Actor(m)=&mut pair.origin
                && let Some(order) = &mut m.summoner_support {
                order.record_mark_contact(p.target,bounds);
            }
            if let Some((_, i)) = projectile {
                let position = pair.target.position();
                let o = pair.origin.projectile_mut(pair.target, i);
                AddHitObject(&mut o.history, key);
                if o.definition.index==267 && o.bind_cage(p.target,position,now)? {
                    o.record_monster_hit(p.target);
                    return Ok(true);
                }
                if !p.stuck {
                    o.record_monster_hit(p.target);
                }
                o.complete_notified_hit(p, pair.stop, now)?;
                o.finish_temporary_contact();
                let requests = o.take_hit_statuses();
                if controller && !p.stuck && !requests.is_empty() && pair.target.hp > 0 {
                    let source = pair.status_source();
                    pair.target.install_hit_statuses(&mut pair.player.runtime, &requests,
                        p.attacker, Some(source), now, None, false, false)?;
                }
            } else if let CollisionOrigin::Actor(source) = &mut pair.origin {
                if ground {
                    source.reinforcement.as_mut().unwrap().quake_targets.push(p.target);
                    return Ok(true);
                }
                if source.dragon_heart() && source.master() != pair.target.master()
                    && source.note_dragon_body_contact(p) && pair.controls_ai
                {
                    source.report_remote_heart(p, before, pair.target.position(), &mut self.summons);
                }
                // 4FED50 的友方命中按对象登记，不能用一次相交封死余下的吞噬目标。
                if pair.attack.attack_friend {
                    AddHitObject(&mut source.grass_history, key);
                    if !p.stuck && source.devourer_contact(pair.target, pair.controls_ai, now)? {
                        source.consumed = true;
                    }
                } else {
                    source.consumed = true;
                }
            }
        }
        Ok(accepted)
    }
}

enum CollisionOrigin<'a> {
    Actor(&'a mut Monster),
    Device(&'a crate::passive_object::PassiveObject),
    /// +268 的主体仍然是独立物件。保存接触瞬间的读数，避免重复借用同一个 MOB。
    OwnProjectile { position: [i32; 3], state: u8, moving: bool },
}

impl CollisionOrigin<'_> {
    /// 发射物命中创建者时，攻击历史和销毁也必须回写原实例。
    fn projectile_mut<'a>(&'a mut self, target: &'a mut Monster, index: usize) -> &'a mut crate::passive_object::PassiveObject {
        match self {
            Self::Actor(source) => &mut source.objects.instances[index],
            Self::OwnProjectile { .. } => &mut target.objects.instances[index],
            Self::Device(_) => unreachable!("independent device has no monster projectile index"),
        }
    }

    /// 龙和反击 AI 均读取实际接触物的运动类型。
    fn moving(&self, projectile: Option<usize>) -> bool {
        match self {
            Self::Device(o) => o.is_projectile(),
            Self::OwnProjectile { moving, .. } => *moving,
            Self::Actor(m) => projectile.is_some_and(|i| m.objects.instances[i].is_projectile()),
        }
    }
}

impl Monster {
    /// 944736 和 944751 仍走公共六次回调。机关不继承房主的攻击力、装备、智力或计分。
    pub(super) fn receive_device(
        &mut self, player: &mut PlayerCharacter, o: &mut crate::passive_object::PassiveObject,
        packet: &HitPacket, controller: bool, now: i32, rules: &DamageRules, effects: &mut Vec<HitEffect>,
    ) -> Result<bool> {
        o.rock_contact(Some((self.info.monster_type, self.team())));
        let mut pair = MonsterCollision {
            packet,
            origin: CollisionOrigin::Device(o), controls_ai: false, projectile: None, resistance: self.data.piercing_resistance,
            stop: false, local_attacker: false, attacker: o.local_identity(), source: o.local_identity(),
            stats: AttackerDamageProperties::base(o.object_flags(), o.source_level as i8, [0;2], [0.;2]).monster_projectile(o),
            right: o.motion.right, direction: o.direction(self.position()[0]),
            attack: o.attack.clone().context("missing field attack")?,
            controller, owner: None, now, seed: 0, player, effects, target: self, rules,
        };
        let accepted = receive_hit(packet, &mut pair)?;
        if accepted {
            if self.position()[2] == 0 && !matches!(self.state_packet().state, 6 | 7)
                && let Some(binding) = o.register_vine(packet.target) {
                self.apply_vine(binding, &player.runtime.resources.statuses, now)?;
            }
            o.clone_native_target(self.info.monster_index,self.info.monster_level,self.team(),self.position(),self.right)?;
            o.launcher_contact(packet.target,self.position(),self.hit_height(),hit_contact(packet),now)?;
            o.flash_contact(now)?;
            o.sniping_contact();
            o.frost_contact(self.position(),Some(packet.target),packet.stuck,now)?;
            if !packet.stuck {
                o.contact_effect(hit_contact(packet),crate::passive_object::ContactTarget{position:self.position(),height:self.hit_height(),identity:Some(self.identity())}, now)?;
                o.record_monster_hit(packet.target);
            }
            o.complete_notified_hit(packet, false, now)?;
        }
        Ok(accepted)
    }
}

struct MonsterCollision<'a> {
    packet: &'a HitPacket,
    origin: CollisionOrigin<'a>,
    controls_ai: bool,
    projectile: Option<usize>,
    resistance: i32,
    stop: bool,
    local_attacker: bool,
    source: [u16; 2],
    attacker: [u16; 2],
    stats: AttackerDamageProperties,
    right: bool,
    direction: MovementDirection,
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
        // 6D0D90 在 +264 只重抽剑雨当前接触的攻击方向，不重建 OBJ 或命中历史。
        if callback == HitCallback::AttackerBefore
            && let Some(i) = self.projectile
        {
            let o = self.origin.projectile_mut(self.target, i);
            o.before_contact(|| self.player.runtime.damage.random_value());
            if let Some(attack) = &o.attack {
                SetCurrentAttackDirection(&mut self.attack, attack.attack_direction);
            }
        }
        if callback == HitCallback::TargetAfter {
            self.target.guard_contact();
            self.target.held_contact(self.now);
            self.target.knight_contact(self.now);
            if self.target.starfish_actor() {
                self.target.starfish_hit(self.attack.blood, stuck, self.controller, ||self.player.runtime.damage.random_value());
            }
        }
        if callback==HitCallback::Target {
            self.target.cancel_zepplin_unload();
            self.target.lord_contact(self.now)?;
            if self.target.data.attack_motion.king.is_some() {
                self.target.king_contact(
                    stuck,
                    self.controller,
                    GetAttackType(&self.attack),
                    || self.player.runtime.damage.random_value(),
                );
            }
            if self.controller && self.target.dragon.is_some() {
                let projectile = self.origin.moving(self.projectile);
                self.target.dragon_alert(projectile, self.owner.map(|id| [0x111, id]), self.now,
                    || self.player.runtime.damage.random_value());
            }
            if self.target.data.lower_spirit.is_some() {
                let position = match &self.origin {
                    CollisionOrigin::Actor(m)=>m.position(),
                    CollisionOrigin::Device(o)=>o.position(),
                    CollisionOrigin::OwnProjectile { position, .. } => *position,
                };
                self.target.wisp_hit(self.controller,position,||self.player.runtime.damage.random_value());
            }
            self.target.vehicle_hit(&mut self.player.particles, self.now)?;
            self.target.soldier_hit(self.player, stuck, self.now);
            self.target.target_hit_sound();
            self.target.hit_hakudo(self.player, self.controller, self.now)?;
            if let CollisionOrigin::Actor(source)=&self.origin && self.projectile.is_none() {
                self.target.naias_counter(source.right,self.controller,||self.player.runtime.damage.random_value());
            }
            if self.origin.moving(self.projectile) {
                self.target.rolling_counter(self.player,self.controller,self.now)?;
                self.target.rider_counter(self.player,self.controller)?;
            }
            self.target.native_target_speech(&self.attack, stuck, self.controller);
            self.target.doll_hit(&self.attack,stuck);
            if self.target.golem.is_some(){self.target.golem_contact(&self.attack,stuck,self.now);}
        }
        if callback == HitCallback::Attacker && let Some(index) = self.projectile {
            // 944751 的 +268 在目标 +274 之前；临时对象的可选尾部仍在整次公共通知完成后提交。
            let target = crate::passive_object::NativeTarget {
                candidate: self.target.instance_candidate(),
                state: self.target.state_packet().state.into(),
                height: self.target.hit_height(),
                sleeping: self.target.statuses.as_ref().is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::Sleep)),
                grabbable: self.target.eligible_for_grab(),
            };
            let o = self.origin.projectile_mut(self.target, index);
            o.jol_hit(stuck, *contact);
            o.native_contact_target(target, stuck, self.now)?;
            // 4AA706 只由发射者在攻击回调抽取贯穿，目标回调及远端重放不能重新抽取。
            if self.local_attacker {
                self.stop = o.stops_on_hit(self.resistance, || self.player.runtime.damage.random_value());
            }
        }
        let source = match &mut self.origin {
            CollisionOrigin::Actor(source) => source,
            origin => {
                if callback == HitCallback::Target {
                    let (position, state) = match origin {
                        CollisionOrigin::Device(o) => (o.position(), o.received_state.unwrap_or_default()),
                        CollisionOrigin::OwnProjectile { position, state, .. } => (*position, *state),
                        CollisionOrigin::Actor(_) => unreachable!(),
                    };
                    if self.controller && self.target.hit_event(
                        position, state.into(), ai::Event::Hit(stuck), self.now,
                        || self.player.runtime.damage.random_value(), |_| false,
                    )? { return Ok(()); }
                    self.apply_target(contact, stuck)?;
                }
                return Ok(());
            }
        };
        if callback == HitCallback::Target && self.target.bones.is_some() {
            let o=self.projectile.map(|i|&source.objects.instances[i]);
            let key=o.map_or_else(||crate::action::Key::Monster(source.identity()),|v|v.candidate().key);
            let pos=o.map_or_else(||source.position(),|v|v.position());
            self.target.looger_contact(key,pos,self.controller && o.is_some_and(|v|v.is_projectile()),
                self.now,||self.player.runtime.damage.random_value());
        }
        if callback == HitCallback::Attacker && self.projectile.is_none() {
            source.kane_hit_speech();
            if source.rune_ghost_attack() {
                source.rune_contact(self.target.identity(), self.target.max_hp(), stuck, self.now)?;
            }
            if source.spirit_body_callback() {
                source.spirit_contact(self.target.identity(),self.target.position(),self.target.hit_height(),
                    stuck,self.controls_ai&&self.local_attacker,||self.player.runtime.damage.random_value());
            }
            if self.controller && source.data.lower_spirit.is_some() {
                source.spirit_monster_hit(self.target,&self.attack,self.direction,self.player,self.now)?;
            }
            if self.controls_ai && self.local_attacker {
                if (source.contact_thunder().is_some() || source.twilight_attack()) && source.champion_contacts.insert(self.target.identity()) {
                    source.roll_twilight(self.target.identity(), || self.player.runtime.damage.random_value());
                    source.roll_thunder(self.target.position(), || self.player.runtime.damage.random_value());
                }
                source.champion_monster_hit(self.target,self.player,self.now)?;
                if source.illusion_rank>0 {source.detonate_illusion(self.player,self.now)?;}
            }
            if source.bones.is_some() {source.looger_hit(self.controls_ai,stuck,self.now)?;}
            source.jump_contact(self.now)?;
        }
        if callback == HitCallback::Attacker && self.projectile.is_none() {
            source.body_contact_sound(stuck);
            source.statue_contact();
            if source.sius_monster(self.target,self.controller,self.now)? {
                self.stats = source.attack_values();
            }
            if self.controls_ai && !stuck {
                if self.controller && source.dragon_heart() {
                    source.heart_monster(self.target, *contact, self.now)?;
                }
                source.wing_impact(self.now)?;
            }
            source.ador_contact(self.now);
            if source.data.braze.is_some() && !stuck {
                source.braze_contact(self.target.act_attributes.get_or_insert_with(Default::default),stuck,self.now);
            }
        }
        if callback == HitCallback::Attacker && self.projectile.is_none() {
            let hit = Some(crate::action::Key::Monster(self.target.identity()));
            if self.controls_ai {
                source.body_act_contact(hit, self.now);
            } else if !stuck && let Some(exec) = &mut source.act_movement {
                // 远端重放 13h 也要更新实例的动作表，不在这里运行控制端 AI。
                if self.attack.attack_friend {
                    exec.confirmed_hits.insert(self.target.identity());
                }
                exec.successes
                    .push((hit, GetAnimationFrameIndex(&source.animation)));
            }
        }
        if callback == HitCallback::Target && self.target.elite_counter().is_some()
            && let Some(o) = self.projectile.map(|i| &source.objects.instances[i]).filter(|o|o.is_projectile())
        {
            self.target.elite_contact(o.candidate().key, self.controller, self.now, || self.player.runtime.damage.random_value())?;
        }
        let (actor, other, event) = match callback {
            HitCallback::Attacker if self.controls_ai => (
                source,
                &self.target,
                ai::Event::Attack(stuck),
            ),
            HitCallback::Target if self.controller => {
                (&mut self.target, &*source, ai::Event::Hit(stuck))
            }
            _ => {
                if !matches!(callback, HitCallback::Target) {
                    return Ok(());
                }
                return self.apply_target(contact, stuck);
            }
        };
        let handled = actor.hit_event(
            other.position(),
            other.state_packet().state.into(),
            event,
            self.now,
            || self.player.runtime.damage.random_value(),
            |id| other.statuses.as_ref().is_some_and(|s| s.has(id)),
        )?;
        if !handled && matches!(callback, HitCallback::Target) {
            actor.interrupt_hold(Some(other.identity()));
            if actor.shavante.is_some() {
                actor.shavante_contact(self.projectile.is_some_and(|i| other.objects.instances[i].is_projectile()),
                    self.now, || self.player.runtime.damage.random_value())?;
            }
            if !stuck && actor.counter_on_hit(&self.attack,
                self.projectile.is_some_and(|i| other.objects.instances[i].is_projectile()),
                self.now, || self.player.runtime.damage.random_value())? {
                return Ok(());
            }
            self.apply_target(contact, stuck)?;
        }
        Ok(())
    }

    /// MOB 具备原 +2C 的活动对象标志。
    fn target_is_active(&mut self, target: u32) -> Result<bool> {
        Ok(target == 2)
    }
    /// 同一附加回调也覆盖怪物本体，机关和 PTL 只触发冰盾受击表现。
    fn target_hit_effects(&mut self, _:u32, _:u32, _:&mut CollisionBox, _:bool) -> Result<()> {
        let object_index=match (&self.origin,self.projectile) {
            (CollisionOrigin::Device(o),_)=>Some(o.definition.index),
            (CollisionOrigin::Actor(m),Some(i))=>Some(m.objects.instances[i].definition.index),
            (CollisionOrigin::OwnProjectile{..},Some(i))=>Some(self.target.objects.instances[i].definition.index),
            _=>None,
        };
        if let Some(index)=object_index {
            self.target.object_hit_effects(self.packet,index,self.now,self.controller);
        }
        let active=(self.projectile.is_none() && self.controls_ai).then_some(MONSTER);
        if let Some(slot)=self.target.chilling_contact(self.now,self.controller,active,self.player)?
            && let CollisionOrigin::Actor(source)=&mut self.origin {
            source.install_hit_statuses(&mut self.player.runtime,&[slot],self.target.identity(),
                Some(self.target.status_source()),self.now,None,false,false)?;
        }
        Ok(())
    }
    /// +2BC 的角色允许为空，不能把控制端当成伤害来源。
    fn attacker_character(&mut self, _attacker: u32) -> Result<Option<u32>> {
        Ok(self.owner.map(u32::from))
    }
}

impl MonsterCollision<'_> {
    /// 保留创建时复制的等级、智力和实际召唤来源，换主不改变异常归属。
    fn status_source(&self) -> crate::character::active_status::ActiveStatusSource {
        crate::character::active_status::ActiveStatusSource {
            control: Default::default(),
            identity: Some(self.source),
            parent: None,
            user: false,
            level: self.stats.level.into(),
            intelligence: self.stats.intelligence as i32,
        }
    }

    /// 只有目标回调且未被事件树截断时才执行伤害和异常。
    fn apply_target(&mut self, contact: &mut CollisionBox, stuck: bool) -> Result<()> {
        if self.target.can_reflect_projectile() && let CollisionOrigin::Actor(source)=&mut self.origin {
            let object=self.projectile.map(|i| &mut source.objects.instances[i]);
            if self.target.reflect_contact(object,self.controller,self.now,||self.player.runtime.damage.random_value())? {
                if self.controller{source.objects.published.remove(&self.attacker);}
                return Ok(());
            }
        }
        self.target.barrier_hit();
        if self.controller {
            self.target.begin_alert(|| self.player.runtime.damage.random_value());
        }
        if self.controller && self.attack.can_combo() {
            self.target.record_active_attacker(Some(self.source));
            // +2B8 的活动归属保持 MOB 本体，+2BC 再沿召唤链取角色，不能把两项合并。
            if let Some(owner) = self.owner {self.target.control.attacker = Some(owner);}
        } else if !self.controller && matches!(self.origin, CollisionOrigin::Actor(_)) {
            self.target.observe_goblin_attacker(Some(self.source), &self.attack);
        }
        if self.target.tree.is_some() || self.target.info.monster_index==50000 {
            self.target.stop_tree_gauge();
            self.target.gardener_hit(self.player.runtime.resources.statuses.room_seed, self.controller);
            if self.controller {
                let source=match &self.origin {CollisionOrigin::Actor(m)=>Some(m.position()),_=>None};
                self.target.jungle_hit(&self.attack,self.now,self.direction,
                    source.filter(|_|self.target.control.target==Some(crate::action::Key::Monster(self.source))).map(|v|v[0]),
                    self.projectile.and(source),||self.player.runtime.damage.random_value())?;
            }
        }
        if !stuck && self.target.knight_defending() {
            let x = match &self.origin {
                CollisionOrigin::Device(o) => GetXPos(*o),
                CollisionOrigin::OwnProjectile { position, .. } => position[0],
                CollisionOrigin::Actor(m) => self
                    .projectile
                    .map_or_else(|| m.position()[0], |i| GetXPos(&m.objects.instances[i])),
            };
            self.target.knight_guard_hit(self.player, &self.attack, x, self.controller, *contact, self.now)?;
        }
        if stuck {
            self.effects.push(HitEffect::stuck(*contact, self.target.position()[1], self.direction));
            self.player.runtime.resources.play(self.attack.hit_sound(true));
            if self.controller {
                self.target.sleep_after_hit(self.target.state == State::Damage, self.now)?;
                self.target.finish_alert(self.now, || self.player.runtime.damage.random_value())?;
            }
            return Ok(());
        }
        let source = self.status_source();
        let attack = &self.attack;
        let target = &mut self.target;
        let direction = self.direction;
        target.record_hit_labels(attack, direction, self.now, &self.player.runtime.resources.statuses);
        target.armor_contact(false, contact.origin[0] as i32, self.now)?;
        // 874210 的 +274 命中入口独立于受击动作能否打断当前状态。
        if target.hall().is_some() {
            self.player.runtime.resources.play("DOOR_HIT");
        }
        let active=matches!(self.origin,CollisionOrigin::Actor(_)) && self.projectile.is_none();
        let mut response = target.monster_defense(attack, false).with_ice_wall(target.ice_wall,active);
        if target.tree.is_some() {
            target.tree_defense(attack,self.projectile.is_some() || matches!(self.origin,CollisionOrigin::Device(_)),&mut response);
        }
        if target.dragon.is_some() && response.kind != 2 {
            let x = match &self.origin {
                CollisionOrigin::Device(o) => GetXPos(*o),
                CollisionOrigin::OwnProjectile { position, .. } => position[0],
                CollisionOrigin::Actor(m) => self
                    .projectile
                    .map_or_else(|| m.position()[0], |i| GetXPos(&m.objects.instances[i])),
            };
            target.dragon_guard(attack, x, *contact, &mut response, self.controller, self.now)?;
        }
        let immune = response.kind == 2;
        if !immune {
            self.player.runtime.resources.play(&attack.hit_wav);
        }
        if !immune && attack.has_damage() {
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
            target.pause_remote_hit(response.kind, attack.hit_integer, self.now)?;
            return Ok(());
        }
        // 怪物和召唤物发出的 ATK 使用发射者的等级与智力，不能借用控制角色的属性。
        target.attack_statuses(
            &mut self.player.runtime,
            attack,
            self.attacker,
            Some(source),
            self.now,
        )?;
        let mut event = DamageEvent::initial_character(
            self.seed,
            response.damage_percent,
            HitDirectionContext::back_attack(attack, direction, facing(target.right)),
            matches!(target.state, State::Attack(_)),
        );
        event.target_rate_categories = target.data.armor_rates;
        event.hp_damage_addition = attack.weakness_damage(
            self.player.runtime.resources.statuses.room_seed,
            target.hp,
            Some((target.info.monster_type, crate::global::object::IsHellMonster(target))),
        );
        event.additional_hit_bonus = target.sync.last_hit.record(
            self.now,
            self.owner.map_or(self.attacker, |id| [0x111, id]),
            attack.has_damage(),
        );
        let input = DamageCalculationInput {
            attack: attack.clone(),
            attacker: self.stats.clone(),
            defender: target.defense_values(),
            event,
            rules: self.rules.clone(),
        };
        let mut value = if (immune && response.damage_percent == 0) || !attack.has_damage() {
            crate::combat::damage::DamageCalculationResult {
                damage: 0,
                critical: false,
                recorded_additional_damage: 0,
            }
        } else if let CollisionOrigin::Device(o) = &self.origin
            && self.player.runtime.regeneration_scene.pvp_elapsed_ms.is_some() {
            use crate::combat::{character_hit::BattleEnvironment, damage::{PvpActiveTarget, PvpDamageTarget}};
            use crate::character::state::CharacterState;
            // 451B60 未登记对象倍率为一。211 只进入 11 的浮空减伤，跳过角色 HP 分段。
            let mut input = input;
            input.event.mode = 4;
            input.event.attacker_passive_template = o.definition.index as i32;
            let state = if target.state == State::Damage {
                Some(PvpActiveTarget { state: CharacterState::Damage, height: target.position()[2] })
            } else { None };
            input.calculate(&mut BattleEnvironment {
                mode: 4,
                source: [1.; 13], target: [1.; 13],
                live: Some(PvpDamageTarget { object_flags: MONSTER, active: state, character: None }),
            })?
        } else {
            let mut input = input;
            let source = match &self.origin {
                CollisionOrigin::Actor(m) => m.data.war_rates(),
                CollisionOrigin::OwnProjectile { .. } => target.data.war_rates(),
                CollisionOrigin::Device(_) => None,
            };
            let mut environment = input.event.room_environment(
                self.player.runtime.attributes.war_room_level, source, target.data.war_rates());
            input.calculate(&mut environment)?
        };
        if !immune && attack.has_damage() {
            value.damage = target.data.durability.hit(value.damage);
            value.damage = target.mistylime_damage(attack,value.damage,true,self.now)?;
        }
        if target.knight_damage_percent(attack)==0 {value.damage=0;}
        let fort = target.data.szak_guard.is_some() && match &self.origin {
            CollisionOrigin::Actor(m) => IsInCategory(&m.display().categories, 19),
            CollisionOrigin::OwnProjectile { .. } => IsInCategory(&target.display().categories, 19),
            CollisionOrigin::Device(o) => o.definition.document.categories.iter().any(|c| c == Doc::CATEGORIES[19]),
        };
        value.damage=target.source_guard_damage(value.damage, fort);
        target.lakius_critical(&mut value);
        target.native_damage_contact(value.damage);
        target.shavante_damage(value.damage, self.now);
        let before = target.hp;
        let owner = target.control.attacker;
        // 4C1FF6…4C2041 只有实际攻击者具有角色属性时才读取僵直度。MOB 不借用主人的装备值。
        let was_down = target.state == State::Damage;
        value.damage=target.apply_damage_from(false, value.damage, owner, attack, direction, 0, self.now)?;
        target.sleep_after_hit(was_down, self.now)?;
        if target.hp < before {
            target.record_damage(self.source, value.damage);
        }
        if attack.has_damage()
            && target.hp > 0
            && let Some(states) = &mut target.statuses
        {
            states.lightning_hit(
                self.owner.map_or(self.source, |id| [0x111, id]),
                *contact,
                || self.player.runtime.damage.random_value(),
            );
        }
        if attack.reports_hit_damage() {
            target
                .sync
                .reports
                .push(crate::combat::damage_number::report(
                    self.attacker,
                    target.identity(),
                    *contact,
                    value,
                    before,
                    target.hp,
                    response.kind as u8,
                ));
        }
        target.finish_alert(self.now, || self.player.runtime.damage.random_value())?;
        Ok(())
    }
}


impl Monster {
    /// 944751 → 7D79B0 在 50A220 之前播 +118，客户端不因 STUCK 或控制席而跳过。
    fn target_hit_sound(&mut self) {
        // 824B50 在判断攻击者类型之前发声，物件命中同样经过此处。
        if crate::passive_object::native_rtti::naias_shisuke(self.info.monster_index.into()) {
            self.native.sound_groups.push((-1, Some("WATERSOUL_DMG")));
        }
        if crate::passive_object::native_rtti::skeleton_hit(self.info.monster_index.into()) {
            self.native.sounds.push("R_SKELETON_DMG");
        } else if self.data.escape_time.is_some() {
            // 7DF240 与 7D79B0 共用 +274 的命中回调。
            self.native.sounds.push("R_ROBBER_DMG");
        }
    }
}
