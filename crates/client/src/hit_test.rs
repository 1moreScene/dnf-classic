//! 独立本地双角色验证；几何、去重、资格与 STUCK 仍调用真实公共消费者。
use anyhow::{Result, ensure};
use dnf_game::{
    character::{movement::MovementDirection, runtime::CharacterRuntime},
    collision::{CollisionBox, intersect_animation_boxes},
    combat::{
        character_hit::receive_attack_hit,
        damage::{DamageCalculationResult, DamageRules},
        hit_attempt::{AttackPermissions, HitAttempt, HitEnvironment, attempt_hit},
        hit_dispatch::{
            HitDispatchEnvironment, HitDispatchRequest, StuckAttackValues, dispatch_hit,
            quantize_hit_contact,
        },
        hit_history::CollisionHitHistories,
        hit_receive::HitCallback,
        relation::EnemyRelationContext,
    },
    jobs::player::PlayerCharacter,
    passive_object::PassiveObject,
    random::{SeededRandom, next_time_random},
};
use dnf_protocol::peer::HitPacket;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::{cell::RefCell, rc::Rc};

/// 已解码的命中特效沿用碰撞时坐标，生命周期不依赖受击者切帧或子弹回收。
pub struct Impact {
    pub position: [i32; 3],
    pub mirrored: bool,
    pub path: String,
    pub animation: dnf_game::animation::CNRDAnimation,
}
pub struct HitTest {
    pub impacts: Vec<Impact>,
    pending: Vec<dnf_game::combat::hit_effect::HitEffect>,
    pub target: PlayerCharacter,
    pub(crate) appearance: crate::action_test::TestAppearance,
    pub notifications: Vec<HitPacket>,
    pub last_hit_ms: Option<i32>,
    last_object_hit: Option<Value>,
    pub last_damage: Option<DamageCalculationResult>,
    pub callbacks: Vec<HitCallback>,
    pub(crate) rules: DamageRules,
    pub(crate) ui: crate::game_ui::GameUi,
    last_stuck_ms: i32,
    random: Rc<RefCell<SeededRandom>>,
    pub clock: fn() -> u32,
}
impl HitTest {
    /// 身份与敌我队伍只属于隔离测试场景，资源和动作使用两个真实角色实例。
    pub(crate) fn new(
        target: PlayerCharacter,
        appearance: crate::action_test::TestAppearance,
        rules: DamageRules,
        ui: crate::game_ui::GameUi,
    ) -> Self {
        let random = target.runtime.damage.random.clone();
        Self {
            target,
            appearance,
            notifications: Vec::new(),
            impacts: vec![],
            pending: vec![],
            last_hit_ms: None,
            last_object_hit: None,
            last_damage: None,
            callbacks: Vec::new(),
            rules,
            ui,
            last_stuck_ms: -1,
            random,
            clock: dnf_game::character::damage::system_milliseconds,
        }
    }
    /// 从两个主体的当前 ANI 帧取框，公共资格通过后再编码和解码真正的 25 字节通知正文。
    pub fn check_attack(
        &mut self,
        attacker: &mut PlayerCharacter,
        map: &dnf_game::world::CNRDMap,
    ) -> Result<()> {
        let direct = attacker.sync_target(&mut self.target, 2, map)?;
        self.check_source(attacker, None, direct)?;
        if attacker.runtime.pending_request().is_some() {
            attacker.apply_local_notifications()?;
            attacker.sync_target(&mut self.target, 2, map)?;
        }
        let mut instances = std::mem::take(&mut attacker.objects.instances);
        let result = instances
            .iter_mut()
            .filter(|o| !o.dead && o.attack_enabled && o.attack.is_some())
            .try_for_each(|o| self.check_source(attacker, Some(o), None));
        attacker.objects.instances = instances;
        result
    }
    /// 身份、命中历史、当前帧和攻击资料统一取自本次碰撞源。
    fn check_source(
        &mut self,
        attacker: &mut PlayerCharacter,
        mut object: Option<&mut PassiveObject>,
        direct: Option<CollisionBox>,
    ) -> Result<()> {
        let identity = object
            .as_deref()
            .map_or([0, 1], PassiveObject::local_identity);
        let source = &mut attacker.runtime;
        if object.is_none() && !source.attack_enabled {
            return Ok(());
        }
        source.network_identity = Some([0, 1]);
        self.target.runtime.network_identity = Some([0, 2]);
        let now = source.resources.now_ms;
        let mut histories = CollisionHitHistories::from_owners(BTreeMap::from([(1, 1), (2, 2)]))?;
        histories
            .objects
            .get_mut(&1)
            .expect("registered attacker")
            .history = object
            .as_deref()
            .map_or(&source.resources.motions.hit_history, |o| &o.history)
            .clone();
        let history_count = histories.objects[&1].history.objects.len() as i32;
        source.damage.random = self.random.clone();
        let mut random = self.random.borrow_mut();
        let mut environment = Environment {
            object: object.as_deref(),
            source,
            target: &mut self.target,
            contact: None,
            packet: None,
            history_count,
            now,
            last_hit: self.last_hit_ms,
            last_stuck: &mut self.last_stuck_ms,
            random: &mut random,
            clock: &mut self.clock,
        };
        let hit = if let Some(contact) = direct {
            environment.dispatch_hit(1, 2, contact, false, false)?;
            true
        } else {
            attempt_hit(
                AttackPermissions::from(environment.attack()),
                HitAttempt {
                    attacker: 1,
                    target: 2,
                    execute: true,
                    copy_contact: true,
                    collision_mode: 0,
                    now_ms: now,
                },
                &mut histories,
                &mut environment,
            )?
            .hit
        };
        let packet = environment.packet;
        drop(random);
        *object
            .as_deref_mut()
            .map_or(&mut source.resources.motions.hit_history, |o| {
                &mut o.history
            }) = histories
            .objects
            .remove(&1)
            .expect("registered attacker")
            .history;
        if !hit {
            return Ok(());
        }
        let Some(packet) = packet else {
            return Ok(());
        };
        let packet = HitPacket::decode_body(&packet.encode_body())?;
        ensure!(
            packet.attacker == identity && packet.target == [0, 2],
            "local hit identity mismatch"
        );
        let result = receive_attack_hit(
            &packet,
            attacker,
            &mut self.target,
            &self.rules,
            object.as_deref_mut(),
        )?;
        self.last_object_hit = None;
        if result.received
            && let Some(o) = object
        {
            // 未贯穿时对象在下一帧即回收，记录实际通知时的碰撞源以供回放核对。
            self.last_object_hit = Some(
                json!({"id":o.id,"index":o.definition.index,"hits":o.history.objects,
                "velocity":o.motion.velocity,"power":o.piercing_power,"destroyed":o.dead}),
            );
        }
        self.pending.extend(result.effect);
        self.last_damage = result.damage;
        self.callbacks = result.callbacks;
        self.target.apply_local_notifications()?;
        if result.damage.is_some() {
            self.last_hit_ms = Some(now);
        }
        self.notifications.push(packet);
        Ok(())
    }
    /// 不给目标输入指令；更新和落地仍执行所属职业与公共角色的同一条链。
    pub fn update(&mut self, now: i32, map: &dnf_game::world::CNRDMap) -> Result<()> {
        self.target.update(now, &BTreeSet::new(), Some(map))?;
        self.target.apply_local_notifications()?;
        Ok(())
    }
    /// 碰撞回调完成后统一建立附加 ANI，独立时钟推进并回收已结束实例。
    pub fn advance_effects(&mut self, assets: &mut crate::assets::Assets, now: i32) -> Result<()> {
        for effect in self.pending.drain(..) {
            for path in effect.paths {
                let animation =
                    dnf_game::animation::CNRDAnimation::new(assets.game_animation(&path)?, now)?;
                self.impacts.push(Impact {
                    path,
                    position: effect.position,
                    mirrored: effect.mirrored,
                    animation,
                });
            }
        }
        for effect in &mut self.impacts {
            effect.animation.advance(now)?;
        }
        self.impacts.retain(|e| !e.animation.finished);
        self.target.advance_particles(&assets.pvf)?;
        Ok(())
    }
    /// 导出真实物理、动作与通知，不能用截图存在代替命中或落地验收。
    pub fn snapshot(&self) -> Value {
        let base = &self.target.runtime;
        json!({"job":self.appearance.character.job,"pause_until":base.hit_pause.map(|p|p.until_ms),"state":base.action.state.native_code(),"state_name":format!("{:?}",base.action.state),"damage_phase":base.action.damage_phase.native_code(),
            "position":base.physics.axes.map(|axis|axis.position),"velocity":base.physics.axes.map(|axis|axis.velocity),"facing":base.resources.facing,
            "frame":base.resources.motions.motion_snapshot().map(|motion|motion.frame),"motion":base.resources.motions.current_path(),
            "paused":base.hit_pause.is_some(),"state_started_ms":base.resources.state_started_ms,"recovery_duration_ms":base.damage.knockback_duration_ms,
            "hp":base.hp,"maximum_hp":base.attributes.integer("[hp max]").ok(),"callbacks":self.callbacks,
            "damage":self.last_damage.map(|value|json!({"damage":value.damage,"critical":value.critical})),"death_outputs":base.death_outputs,
            "impacts":self.impacts.iter().map(|e|json!({"path":e.path,"position":e.position,"frame":e.animation.frame,"mirrored":e.mirrored})).collect::<Vec<_>>(),
            "particles":self.target.particles.particles.len(),"speed":base.resources.animation_percent,
            "hits":self.notifications,"last_hit_ms":self.last_hit_ms,"object_hit":self.last_object_hit})
    }
}

struct Environment<'a> {
    object: Option<&'a PassiveObject>,
    source: &'a CharacterRuntime,
    target: &'a mut PlayerCharacter,
    contact: Option<CollisionBox>,
    packet: Option<HitPacket>,
    history_count: i32,
    now: i32,
    last_hit: Option<i32>,
    last_stuck: &'a mut i32,
    random: &'a mut SeededRandom,
    clock: &'a mut fn() -> u32,
}
impl Environment<'_> {
    /// 公共资格和 STUCK 都读取当前碰撞源的 ATK。
    fn attack(&self) -> &dnf_game::attack::AttackInfo {
        self.object
            .and_then(|o| o.attack.as_ref())
            .unwrap_or(&self.source.resources.motions.attack)
    }
}
impl HitEnvironment for Environment<'_> {
    /// 两个测试对象均由本地控制，目标没有按键并不等于无物理控制权。
    fn is_controlled(&mut self, object: u32) -> Result<bool> {
        Ok(if object == 1 {
            self.source.controlling
        } else {
            self.target.runtime.controlling
        })
    }
    /// 两个主体都没有附加攻击对象，碰撞与攻击归属为本体。
    fn attack_owner(&mut self, object: u32) -> Result<u32> {
        Ok(object)
    }
    /// 本地普通角色未装入友方过滤覆盖效果。
    fn bypass_friend_filter(&self, _target: u32) -> Result<bool> {
        Ok(false)
    }
    /// 测试队伍不同，仍经过原公共关系消费者，后续测试可以直接检查同队排除。
    fn is_enemy(&mut self, _attacker: u32, _target: u32) -> Result<bool> {
        Ok(EnemyRelationContext {
            target_present: true,
            attribute_source_present: true,
            attribute_source_is_target: false,
            attribute_source_confused: false,
            target_flags: self.target.runtime.queue.object_flags,
            mode: 0,
            attacker_character_present: true,
            target_character_present: true,
            mode6_relation_flag: false,
            attacker_team: 0,
            target_team: 1,
        }
        .is_enemy(|_| {}))
    }
    /// 每次资格查询读取当前主体帧，不合并所有帧，也不把距离阈值作为命中框。
    fn intersect_hit(&mut self, _attacker: u32, _target: u32) -> Result<Option<CollisionBox>> {
        if !self.target.runtime.hit_enabled {
            return Ok(None);
        }
        let source = if let Some(o) = self.object {
            o.attack_boxes()
        } else {
            self.source.resources.motions.current_attack_boxes()
        };
        let target = self.target.runtime.resources.motions.current_frame();
        self.contact = match target {
            Some(target) => intersect_animation_boxes(
                &source,
                self.object
                    .map_or_else(|| self.source.position(), PassiveObject::position),
                self.object.map_or(
                    self.source.resources.facing == MovementDirection::Right,
                    |o| o.motion.right,
                ),
                &target.damage_boxes,
                self.target.runtime.position(),
                self.target.runtime.resources.facing == MovementDirection::Right,
            ),
            _ => None,
        };
        Ok(self.contact)
    }
    /// 几何和历史检查之后才查询目标的真实防御及上挑霸体。
    fn defense_response(&mut self, _target: u32, attacker: u32, _percent: i32) -> Result<i32> {
        Ok(self.target.defense_response(attacker)?.kind)
    }
    /// 资格入口已记录本次命中，再进入实际公共 STUCK 和通知消费者。
    fn dispatch_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: CollisionBox,
        require_target_control: bool,
        check_stuck: bool,
    ) -> Result<()> {
        self.history_count += 1;
        dispatch_hit(
            HitDispatchRequest {
                attacker: Some(attacker),
                target: Some(target),
                contact,
                require_target_control,
                check_stuck,
            },
            self,
        )?;
        Ok(())
    }
}
impl HitDispatchEnvironment for Environment<'_> {
    /// 普通角色主体就是直接碰撞归属。
    fn collision_owner(&mut self, object: u32) -> Result<u32> {
        Ok(object)
    }
    /// 原死亡动作关闭的受击门来自同一个活动对象。
    fn can_receive_hit(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.target.runtime.hit_enabled)
    }
    /// 原角色类型位包含 0x11，执行实际 STUCK 计算。
    fn target_checks_stuck(&mut self, _target: u32) -> Result<bool> {
        Ok(true)
    }
    /// 463902 的装备追加在 ATK 一侧与基础值相加，先于命中次数与背击修正。
    fn stuck_attack_values(&mut self, _attacker: u32) -> Result<StuckAttackValues> {
        let a = self.attack();
        Ok(StuckAttackValues {
            rate: a.stuck + self.source.attributes.equipment_stuck,
            increase_by_hits: a.stuck_prob_increase,
        })
    }
    /// 本次命中资格已经向同一本体历史记入目标。
    fn hit_history_count(&mut self, _attacker: u32) -> Result<i32> {
        Ok(self.history_count)
    }
    /// 未发生命中时不触发最近五十毫秒的另一攻击者修正。
    fn since_target_hit_ms(&mut self, _target: u32) -> Result<i32> {
        Ok(self.last_hit.map_or(-1, |last| self.now.wrapping_sub(last)))
    }
    /// 本场景只有一个攻击者。
    fn same_previous_attacker(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.last_hit.is_some())
    }
    /// 原共同背击判定，包括伤害存在门。
    fn is_back_attack(&mut self, _target: u32, _attacker: u32) -> Result<bool> {
        Ok(self.object.map_or_else(
            || self.source.hit_direction_to(&self.target.runtime),
            |o| o.direction(self.target.runtime.position()[0]),
        ) != self.target.runtime.resources.facing
            && (self.attack().weapon_damage_apply
                || self.attack().damage > 0.
                || self.attack().absolute_damage > 0))
    }
    /// 4FB0EE 单独读 +338，不能重复应用已经进 ATK 的装备值。
    fn attacker_stuck_modifier(&mut self, _attacker: u32) -> Result<f32> {
        Ok(self.source.attributes.stuck_on_attack)
    }
    /// 初始角色的 STUCK 点数仍查询当前属性，普通模式无受击保护及背击追加。
    fn target_stuck_modifier(&mut self, _target: u32, _attacker: u32) -> Result<f64> {
        Ok(f64::from(
            (f64::from(
                self.target
                    .runtime
                    .attributes
                    .integer("[stuck resistance]")?,
            ) * f64::from(0.1_f32)) as f32,
        ))
    }
    /// 本地普通场景未开启 PvP STUCK 恢复缩放。
    fn scale_stuck_modifiers(&mut self) -> bool {
        false
    }
    /// 保留实际发生 STUCK 的本体时钟。
    fn since_target_stuck_ms(&mut self, _target: u32) -> Result<i32> {
        Ok(if *self.last_stuck == -1 {
            -1
        } else {
            self.now.wrapping_sub(*self.last_stuck)
        })
    }
    /// 与受击随机相同的原系统时钟随机入口；自动回放可以注入固定来源。
    fn random_value(&mut self) -> u32 {
        next_time_random(None, self.random, self.clock)
    }
    /// STUCK 消费更新本地目标记录。
    fn record_target_stuck(&mut self, _target: u32) -> Result<()> {
        *self.last_stuck = self.now;
        Ok(())
    }
    /// 当前没有注册攻击前置附加效果。
    fn before_attacker_hit(
        &mut self,
        _attacker: u32,
        _target: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 当前没有注册受击前置附加效果。
    fn before_target_hit(
        &mut self,
        _target: u32,
        _attacker: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 编码前复用公共接触框量化，不改变原 f32/i16/u16 宽度。
    fn send_hit(
        &mut self,
        _attacker: u32,
        _target: u32,
        contact: CollisionBox,
        stuck: bool,
        random_seed: u16,
    ) -> Result<()> {
        let (contact_x_bits, contact_remaining) = quantize_hit_contact(contact);
        self.packet = Some(HitPacket {
            attacker: self.object.map_or([0, 1], PassiveObject::local_identity),
            target: [0, 2],
            contact_x_bits,
            contact_remaining,
            stuck,
            random_seed,
        });
        Ok(())
    }
}
