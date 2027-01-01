//! 存活角色的普通受击与浮空生命周期；入口和阶段转换分别对应 4CA481/4CA65E、4CC623..4CCC39。
use crate::global::attack::GetAttackInfoHitDelayRateDamager;
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex, IsPause};
use crate::global::attack::GetAttackType;
use crate::global::motion::{
    GetOppositeDirection, GetUniformVelocity, GetVelocity, SetVelocity, SetZVelocity,
    SetZVelocityByHeight,
};
use crate::global::object::{
    GetDirection, GetObjectWeight, GetState, GetXPos, GetZPos, IsMyControlObject,
};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::IsValidActiveStatus;
mod protection;
pub(super) use protection::StandingProtection;
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion},
    movement::{MovementAxisParameters, MovementDirection},
    movement_control::MovementAxisControl,
    runtime::CharacterRuntime,
    state::{CharacterState, DamagePhase, GravityMode, PauseKind},
};
use crate::{
    attack::AttackInfo,
    combat::hit_reaction::{HitRecoveryRule, KnockbackContext, living_character_reaction},
    numeric::truncate_i32,
    physics::{AxisMotionState, compute_lift_velocity},
    random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom, next_time_random},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use crate::combat::damage_motion::{DamageMotionBonusRules, DamageMotionBonusState, DamageMotionCategory, DamageMotionContext};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, rc::Rc};

/// 原角色本体五个阶段帧；由所属职业初始化，不在公共受击代码中判断职业。
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct DamageFrames {
    pub airborne_hold: i32,
    pub airborne_end: i32,
    pub landing_start: i32,
    pub landing_end: i32,
    pub recovery_start: i32,
}
#[allow(non_snake_case)]
impl DamageFrames {
    /// A150 4CC6ED 浮空上升的保持帧。
    pub fn getDownUpFrame(&self) -> i32 {
        self.airborne_hold
    }

    /// A151 4CC6FE 浮空下落的段末帧，允许和上升帧相同。
    pub fn getDownDownFrame(&self) -> i32 {
        self.airborne_end
    }

    /// A152 4CCA05 着地反弹起帧。动作缺失的负值由使用方判断。
    pub fn getDownBounceUpFrame(&self) -> i32 {
        self.landing_start
    }

    /// A153 4CAD17 取躺地恢复起帧，不能以落地段末帧替代。
    pub fn getDownLieFrame(&self) -> i32 {
        self.recovery_start
    }
}

/// 5E60A0 保存分担比例和来源。源附加一旦注销，所有旧受体的弱引用即刻失效。
struct CNDamageDealFromSlowAura {
    order:u64,
    percent:i32,
    source:std::sync::Weak<std::sync::atomic::AtomicI32>,
}

// 4CA65E、4CC862 的第三参数。反弹型先下砸，着地后才按保存的距离或力量弹起。
super::state::numeric_substate!(FallKind, Distance, {
    Distance = 0,
    Power = 1,
    BounceDistance = 2,
    BouncePower = 3,
});

impl FallKind {
    /// 4CA73F 强制下砸时保留传入的两项速度，落地再恢复。
    fn bounces(self) -> bool {
        matches!(self, Self::BounceDistance | Self::BouncePower)
    }

    /// 角色和怪物的状态四都按方向、阶段、类别、水平推力和竖直分量传递。
    pub(crate) fn arguments(
        self, direction: MovementDirection, phase: DamagePhase, push: i32, lift: i32,
    ) -> [i32; 5] {
        [direction as i32, phase.native_code(), self.native_code(), push, lift]
    }

    /// 原调用方没有指定水平朝向的首次浮空。
    pub(crate) fn impact(self, push: i32, lift: i32) -> Vec<i32> {
        self.arguments(MovementDirection::Stopped, DamagePhase::Impact, push, lift).to_vec()
    }

    /// 睡眠、倒地结束与强制躺地都不再产生水平或竖直位移。
    pub(crate) fn recovery(self) -> Vec<i32> {
        self.arguments(MovementDirection::Stopped, DamagePhase::Recovery, 0, 0).to_vec()
    }
}

impl DamageRuntime {
    /// 5E6100 按来源保持原顺序；500 毫秒扫描未出圈时不重置相对其他附加的先后。
    pub(crate) fn damage_deal(&mut self, source:&std::sync::Arc<std::sync::atomic::AtomicI32>, percent:i32, enter:bool) {
        let weak=std::sync::Arc::downgrade(source);
        self.deals.retain(|a|a.source.strong_count()!=0 && (enter || !a.source.ptr_eq(&weak)));
        if enter && !self.deals.iter().any(|a|a.source.ptr_eq(&weak)) {
            self.deals.push(CNDamageDealFromSlowAura{order:super::appendage_order(),percent,source:weak});
        }
    }
    /// 4C1C82 → 4C5DB0 → 5E5F30。每次以当时的整数伤害分担，+40C 的请求不再触发受击。
    pub(crate) fn adjust_damage(&self, damage:i32, reductions:impl Iterator<Item=(u64,i32)>)->i32 {
        if self.deals.is_empty() {return self.brawler.adjust_damage(damage,reductions);}
        self.adjust_damage_with(damage, reductions, |_, value| value)
    }
    /// 4C5DB0 依次合并慢速光环、守护徽章与已有的减伤及网，保持各自的整数截断点。
    pub(crate) fn adjust_damage_with<R: Into<crate::jobs::common::DamageReduction>>(&self, damage: i32, reductions: impl Iterator<Item=(u64,R)>, mut before: impl FnMut(u64, i32) -> i32) -> i32 {
        let mut shares=self.deals.iter().peekable();
        self.brawler.adjust_damage_with(damage,reductions,|order,mut value|{
            while let Some(a)=shares.next_if(|a|a.order<order) {
                value = before(a.order, value);
                if let Some(source)=a.source.upgrade() {
                    let amount=value.wrapping_mul(a.percent)/100;
                    value=value.wrapping_sub(amount);
                    source.fetch_add(amount,std::sync::atomic::Ordering::Relaxed);
                }
            }
            before(order, value)
        })
    }
    /// 没有次序相关的受击附加时仍走原来的快速路径。
    pub(crate) fn has_ordered_damage(&self)->bool { !self.deals.is_empty() || self.brawler.active() }
}

pub struct DamageRuntime {
    deals:Vec<CNDamageDealFromSlowAura>,
    /// 77B540 由每个实际命中的来源持有，收到 1A 后开始修改关系。
    pub(crate) contrition: Vec<std::sync::Weak<std::sync::OnceLock<()>>>,
    /// 6E2886 的临时物理暴击修正，由附加效果持有，过期、换房或注销立即失效。
    pub(crate) critical_vulnerability:std::sync::Weak<std::sync::OnceLock<f32>>,
    pub(crate) brawler: crate::jobs::fighter::brawler_strikes::Target,
    /// 4C9459 只在离开浮空跟踪的首帧清零。
    gravity_was_active: bool,
    pub last_collision: Option<[u16; 2]>,
    protection: Option<(DamageMotionBonusRules, DamageMotionBonusState)>,
    pub labels: crate::combat::hit_effect::HitLabels,
    pub(crate) delayed: Vec<super::equipment_effects::Restore>,
    pub(crate) last_hit:crate::combat::damage_number::LastHit,
    pub reports: Vec<dnf_protocol::peer::HpDamagePacket>,
    pub(crate) pauses: Vec<dnf_protocol::peer::PauseObjectPacket>,
    pub disease_numbers: Vec<i32>,
    pub frames: DamageFrames,
    pub rule: HitRecoveryRule,
    pub recovery: i32,
    pub kind: FallKind,
    pub max_height: i32,
    pub horizontal_speed: i32,
    /// 4CA6BB 记录本次倒地入口横坐标，首次有效撞墙后清除。
    pub impact_start_x: Option<i32>,
    /// 4CA73F 的 +1FE0 在弹起时设置，后续连续落地段保留。
    pub(crate) bounced: bool,
    pub saved_lift: i32,
    pub saved_push: i32,
    pub knockback_motion: i32,
    pub knockback_duration_ms: i32,
    pub random: Rc<RefCell<SeededRandom>>,
    pub clock: fn() -> u32,
}
impl DamageRuntime {
    /// 936843 防御方的暴击抗性先于随机数检查。折颈只改变物理攻击。
    pub(crate) fn physical_vulnerability(&self,attack_type:i32)->f32 {
        if attack_type!=0 {return 0.;}
        self.critical_vulnerability.upgrade().and_then(|v|v.get().copied()).unwrap_or_default()
    }
    /// 44C358 和 44D202 使用同一份 ETC 的决斗场硬直参数和两组受击动作权重。
    pub(crate) fn enter_pvp(&mut self, archive: &Archive) -> Result<()> {
        self.rule = HitRecoveryRule::load(archive, true)?;
        self.protection = Some((DamageMotionBonusRules::load(archive)?, Default::default()));
        self.last_collision = None;
        Ok(())
    }

    /// 4E1A00 比较当前主体，按上一动作累计。不能用状态号替代被抓、倒地时的实际动作。
    pub(crate) fn advance_protection(&mut self, body: Option<ActionMotion>, elapsed: i32) -> Result<()> {
        if let Some((rules, state)) = &mut self.protection {
            let category = body.map(|m| match m {
                ActionMotion::Damage1 | ActionMotion::Damage2 => DamageMotionCategory::Damage,
                ActionMotion::DamageDown => DamageMotionCategory::Down,
                ActionMotion::Overturn => DamageMotionCategory::Overturn,
                _ => DamageMotionCategory::Other,
            });
            state.update(category, DamageMotionContext::PVP, rules, || elapsed)?;
        }
        Ok(())
    }

    /// 4BD147 查询角色自己的闪避加成，普通场景不装入决斗场参数。
    pub fn stuck_bonus(&self) -> f64 {
        self.protection.as_ref().map_or(0., |(rules, state)| {
            state.stuck_bonus(DamageMotionContext::PVP, &rules.stuck)
        })
    }
    /// 从当前 CHR 初始属性读取硬直；模式参数读取同一完整 PVF。
    pub fn load(archive: &Archive, path: &str, frames: DamageFrames) -> Result<Self> {
        let attributes = super::attributes::CharacterAttributes::load_initial(archive, path)?;
        Ok(Self::new(
            frames,
            HitRecoveryRule::load(archive, false)?,
            attributes.integer("[hit recovery]")?,
        ))
    }
    /// 公共受击记录。角色和 MOB 分别提供自身的阶段帧、模式及硬直恢复值。
    pub(crate) fn new(frames: DamageFrames, rule: HitRecoveryRule, recovery: i32) -> Self {
        Self {
            deals:Vec::new(),
            gravity_was_active: false,
            contrition: Vec::new(),
            critical_vulnerability:Default::default(),
            brawler: Default::default(),
            frames,
            last_collision: None,
            protection: None,
            rule,
            recovery,
            kind: FallKind::Distance,
            max_height: 0,
            horizontal_speed: 0,
            last_hit:Default::default(),
            labels: Default::default(),
            reports: vec![],
            pauses: vec![],
            delayed: vec![],
            disease_numbers: vec![],
            impact_start_x: None,
            bounced: false,
            saved_lift: 0,
            saved_push: 0,
            knockback_motion: 0,
            knockback_duration_ms: 0,
            random: Rc::new(RefCell::new(SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED,
            })),
            clock: system_milliseconds,
        }
    }
    /// 原 92B830(0) 每次抽取分别查询系统毫秒时钟；自动化可注入固定时钟。
    pub fn random_value(&mut self) -> u32 {
        next_time_random(None, &mut self.random.borrow_mut(), &mut self.clock)
    }
    /// 原 43F720 → BC7400，两个整数端点先写 f32，再按 999 插值并截断。
    fn varied(&mut self, value: i32, first: f64, last: f64) -> i32 {
        let lower = truncate_i32(f64::from(value) * first) as f32;
        let upper = truncate_i32(f64::from(value) * last) as f32;
        GetUniformVelocity(lower, upper, (self.random_value() % 1000) as i32, 999)
    }
}

/// 原 Windows 随机入口使用 timeGetTime；其它平台只提供本机系统毫秒，不声称跨平台随机序列相同。
pub fn system_milliseconds() -> u32 {
    #[cfg(windows)]
    {
        #[link(name = "winmm")]
        unsafe extern "system" {
            /// 原客户端导入的系统毫秒计时函数。
            fn timeGetTime() -> u32;
        }
        // 此接口只读取系统启动后的毫秒计数，不操作窗口、输入或进程。
        unsafe { timeGetTime() }
    }
    #[cfg(not(windows))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u32
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HitPause {
    pub until_ms: i32,
    pub resume_paused: bool,
}

impl HitPause {
    /// 4F9350 调用 +13C 读取剩余时间。只有更长的停顿才重设起点，同帧多目标不相加。
    pub(crate) fn extend(
        previous: Option<Self>,
        now: i32,
        duration: i32,
        paused: impl FnOnce() -> bool,
    ) -> Option<Self> {
        if duration <= 0 || previous.is_some_and(|p| p.until_ms.wrapping_sub(now) >= duration) {
            return None;
        }
        Some(Self {
            until_ms: now.wrapping_add(duration),
            resume_paused: previous.map_or_else(paused, |p| p.resume_paused),
        })
    }

    /// 4A8980 在运动更新前解除到期的停顿。跨结束边界只冻结已覆盖的时间。
    pub(crate) fn frozen_ms(self, start: i32, elapsed: i32) -> i32 {
        elapsed.min(self.until_ms.wrapping_sub(start).max(0))
    }
}

impl CharacterRuntime {
    /// 4C9960 在受击和预读硬直时间时均叠加受体当前的恢复倍率。
    pub(crate) fn knockback_recovery(&self) -> Result<i32> {
        let bonus = self.damage.brawler.recovery_bonus();
        if bonus == 0. { return Ok(self.damage.recovery); }
        let mut value = self.attributes.get("[hit recovery]")?;
        value.multiplier += bonus;
        Ok(value.integer())
    }

    /// 原 942D75..942DBE 在调用职业状态入口之前暂时解除对象暂停，方向参数才能安装。
    pub fn suspend_hit_pause_for_state(&mut self) -> Result<Option<HitPause>> {
        let pause = self.hit_pause.take();
        if let Some(pause) = pause {
            self.resources
                .motions
                .set_paused(pause.resume_paused, self.resources.now_ms)?;
            self.movement.pause_kind = PauseKind::None;
        }
        Ok(pause)
    }
    /// 原 942DC4..942E00：角色主动切换状态结束有限部分暂停，受击、死亡和倒地恢复原暂停。
    pub fn restore_hit_pause_after_state(
        &mut self,
        pause: Option<HitPause>,
        requested: CharacterState,
    ) -> Result<()> {
        if let Some(mut pause) = pause
            && (self.queue.object_flags & 0x11 != 0x11
                || matches!(
                    requested,
                    CharacterState::Knockback
                        | CharacterState::Damage
                        | CharacterState::Dead
                        | CharacterState::Down
                ))
        {
            pause.resume_paused = GetCurrentAnimation(&self.resources.motions)
                .is_some_and(|(_, clock)| IsPause(clock));
            self.resources
                .motions
                .set_paused(true, self.resources.now_ms)?;
            self.movement.pause_kind = PauseKind::Partial;
            self.hit_pause = Some(pause);
        }
        Ok(())
    }
    /// 46E6A6…46E882 只在目标控制端申请状态 3。其他席位沿 05 重放，不再随机受击动作。
    pub fn equipment_knockback(&mut self, owner_knockback: bool) {
        if !IsMyControlObject(self) || self.hp.dead {
            return;
        }
        let index = if owner_knockback {
            1 - self.damage.knockback_motion
        } else {
            (self.damage.random_value() & 1) as i32
        };
        let args = DamageRuntime::equipment_knockback_arguments(
            self.resources.motions.attack.clone(),
            GetDirection(&self.resources),
            index,
            self.attributes.hit_stun.integer(),
        );
        AddSetStatePacketActiveObject(&mut self.queue, CharacterState::Knockback, args, 3, true);
    }

    /// 返回本击实际选中的反应。远端只识别反应，状态仍由受击控制端的 05h 提交。
    pub fn request_living_hit(
        &mut self,
        attack: &AttackInfo,
        direction: MovementDirection,
        attacker_rigidity: i32,
        counter: bool,
    ) -> Result<Option<CharacterState>> {
        // 4BE683…4BE6E2 普通反应只强制保留状态四。贴地的状态九仍能转为站立硬直。
        let airborne = self.airborne_for_hit() || GetState(&self.action) == CharacterState::Damage;
        let Some(down) = living_character_reaction(attack, airborne)? else {
            return Ok(None);
        };
        // 4C1E2B..4C1E82，初始活动角色有有效受击反应时播放 +504。
        self.resources.play(self.resources.sounds.damage);
        let (state, arguments) = if down {
            let old = (GetState(&self.action) == CharacterState::Damage)
                .then_some(crate::global::state::GetDownState(&self.action));
            (
                CharacterState::Damage,
                DamageRuntime::fall_arguments(attack, direction, old, counter),
            )
        } else {
            let index = if GetState(&self.action) == CharacterState::Knockback {
                1 - self.damage.knockback_motion
            } else {
                (self.damage.random_value() % 2) as i32
            };
            (
                CharacterState::Knockback,
                DamageRuntime::knockback_arguments(attack, direction, index, attacker_rigidity),
            )
        };
        let accepted =
            AddSetStatePacketActiveObject(&mut self.queue, state, arguments, 3, self.controlling);
        Ok((accepted || !IsMyControlObject(self)).then_some(state))
    }
    /// 原 4A7960 的部分暂停：主体、物理和状态计时器暂停，延长时不缩短已有剩余时间。
    pub fn pause_for_hit(&mut self, duration_ms: i32) -> Result<()> {
        if !self.hit_pause_enabled { return Ok(()); }
        let now = self.resources.now_ms;
        let Some(pause) = HitPause::extend(self.hit_pause, now, duration_ms, || {
            GetCurrentAnimation(&self.resources.motions).is_some_and(|(_, clock)| IsPause(clock))
        }) else {
            return Ok(());
        };
        self.resources.motions.set_paused(true, now)?;
        self.movement.pause_kind = PauseKind::Partial;
        self.hit_pause = Some(pause);
        Ok(())
    }
    /// 推进物理前计算实际未暂停时间，跨结束边界只积分剩余部分，不在恢复帧补算暂停期间位移。
    pub fn hit_pause_elapsed(&mut self, now_ms: i32) -> Result<i32> {
        let old = self.resources.now_ms;
        let elapsed = now_ms.wrapping_sub(old);
        ensure!(elapsed >= 0, "negative character elapsed");
        let Some(pause) = self.hit_pause else {
            return Ok(elapsed);
        };
        let frozen = pause.frozen_ms(old, elapsed);
        self.resources.state_started_ms = self.resources.state_started_ms.wrapping_add(frozen);
        if now_ms.wrapping_sub(pause.until_ms) >= 0 {
            self.resources
                .motions
                .set_paused(pause.resume_paused, pause.until_ms)?;
            self.movement.pause_kind = PauseKind::None;
            self.hit_pause = None;
        }
        Ok(elapsed - frozen)
    }
    /// 原两种受击共用轴参数、固定倍率和反向推移消费者；速度与渲染位置不另设副本。
    fn set_damage_movement(
        &mut self,
        speed: i32,
        acceleration: i32,
        stop: bool,
        direction: MovementDirection,
    ) -> Result<()> {
        for axis in 0..2 {
            self.movement.SetStaticMoveInfo(
                axis,
                MovementAxisControl {
                    parameters: MovementAxisParameters {
                        straight_speed: if axis == 0 { speed } else { 0 },
                        diagonal_speed: if axis == 0 { speed } else { 0 },
                        acceleration: if axis == 0 { acceleration } else { 0 },
                    },
                    accept_direction_input: false,
                    stop_at_zero_velocity: axis == 0 && stop,
                },
                &mut self.physics,
            )?;
        }
        self.movement.SetStaticSpeedInfo(
            [0, 0],
            [1000, 1000],
            [1.; 2],
            &mut self.physics,
            &mut self.resources,
        )?;
        // 原状态入口也会在暂停期间安装运动参数；方向门仍保持原暂停语义。
        self.movement.set_directions(
            [GetOppositeDirection(direction), MovementDirection::Stopped],
            false,
            &mut self.physics,
            &mut self.resources,
        )?;
        Ok(())
    }
    /// 原 4CA481/4CA65E 的存活角色受击入口；复合 ANI、异常状态与死亡仍由各自机制接入。
    pub(crate) fn enter_damage(&mut self, mut request: ActionEntryRequest) -> Result<bool> {
        if request.state == CharacterState::Damage {self.damage.brawler.fall();}
        let args = &request.arguments;
        ensure!(
            args.len()
                >= if request.state == CharacterState::Damage {
                    5
                } else {
                    3
                },
            "missing damage state arguments"
        );
        let old = GetState(&self.action);
        self.character.begin_common_entry(old, &mut self.resources);
        self.action.begin_common_entry(&mut self.resources);
        let old_phase = crate::global::state::GetDownState(&self.action);
        let now = self.resources.now_ms;
        let mut direction = match args[0] {
            0 => MovementDirection::Left,
            1 => MovementDirection::Right,
            2 => MovementDirection::Up,
            3 => MovementDirection::Down,
            4 => GetDirection(&self.resources),
            _ => anyhow::bail!("invalid hit direction"),
        };
        let mut seek = None;
        if request.state == CharacterState::Knockback {
            let recovery = self.knockback_recovery()?;
            let motion = self.damage.knockback(args, recovery)?;
            self.resources.facing = direction;
            self.set_damage_movement(motion.speed, motion.acceleration, true, direction)?;
            SetZVelocity(&mut self.physics, 0.)?;
            self.action.SetZAccel(
                GravityMode::WeightAdjusted,
                0,
                &mut self.physics,
                &mut self.resources,
            )?;
            let key = if args[2] == 0 {
                ActionMotion::Damage1
            } else {
                ActionMotion::Damage2
            };
            let body = self.resources.body_motion(key, 0);
            self.resources.install_body_motion(body)?;
        } else {
            let previous = (old == CharacterState::Damage).then_some(old_phase);
            let fall = self.damage.fall(
                args,
                previous,
                self.position(),
                direction,
                GetObjectWeight(&self.resources.attributes),
                self.resources.gravity_acceleration(true)?,
            )?;
            self.action.damage_phase = fall.phase;
            direction = fall.direction;
            if !fall.landed {
                self.resources.facing = direction;
            }
            let body = self
                .resources
                .body_motion(ActionMotion::DamageDown, 0)
                .or_else(|| self.resources.body_motion(ActionMotion::Sitting, 0));
            self.resources.install_body_motion(body)?;
            self.set_damage_movement(self.damage.horizontal_speed, 0, false, direction)?;
            self.action.SetZAccel(
                GravityMode::Fixed,
                0,
                &mut self.physics,
                &mut self.resources,
            )?;
            SetZVelocityByHeight(&mut self.physics, fall.distance)?;
            seek = fall.frame;
            if fall.landed {
                // 4CAA12..4CAA67 只在非恢复阶段按重量播放着地声。
                if crate::global::state::GetDownState(&self.action) != DamagePhase::Recovery {
                    self.resources
                        .play(match GetObjectWeight(&self.resources.attributes) {
                            ..=60000 => "DOWN_LIGHT",
                            60001..=100000 => "DOWN_MIDDLE",
                            _ => "DOWN_HEAVY",
                        });
                }
                self.resources
                    .outputs
                    .push(super::runtime_resources::ActionOutput::DamageLanding(
                        crate::global::state::GetDownState(&self.action),
                    ));
            }
        }
        if let Some(frame) = seek {
            self.resources.motions.set_paused(false, now)?;
            self.resources.motions.seek_frame(frame, now)?;
            request.reset_body_motion = false;
        }
        self.action.current_attack_skill = crate::skill::NO_ATTACK_SKILL;
        let requested = request.state;
        self.action
            .finish_common_entry(request, &mut self.resources)?;
        self.character
            .finish_common_entry(&mut self.action, requested, &mut self.resources)?;
        Ok(true)
    }
    /// 原 4CC623..4CCC39：地面硬直到期，空中保持、两次落地及起身分别请求原状态参数。
    pub(crate) fn update_damage(&mut self) -> Result<()> {
        let now = self.resources.now_ms;
        if GetState(&self.action) == CharacterState::Knockback {
            if self.resources.GetStateTimer()
                >= self.damage.knockback_duration_ms
            {
                // 4CC643 硬直结束时，仍眩晕则转入状态九。
                let stunned = IsValidActiveStatus(self, super::active_status::ActiveStatus::Stun);
                AddSetStatePacketActiveObject(
                    &mut self.queue,
                    if stunned {
                        CharacterState::Down
                    } else {
                        CharacterState::Standing
                    },
                    Vec::new(),
                    if stunned { 3 } else { 0 },
                    self.controlling,
                );
            }
            return Ok(());
        }
        if GetState(&self.action) != CharacterState::Damage {
            return Ok(());
        }
        self.damage.max_height = self.damage.max_height.max(GetZPos(self));
        let phase = crate::global::state::GetDownState(&self.action);
        let frame = self.resources.motions.motion_snapshot();
        if phase != DamagePhase::Recovery && GetVelocity(&self.physics, 2) <= 0. {
            let (hold, end) = if phase == DamagePhase::Impact {
                (
                    self.damage.frames.getDownUpFrame(),
                    self.damage.frames.getDownDownFrame(),
                )
            } else {
                (
                    self.damage.frames.getDownBounceUpFrame(),
                    self.damage.frames.landing_end,
                )
            };
            if hold != end && frame.is_some_and(|motion| GetCurrentFrameIndex(&motion) == hold) {
                self.resources.motions.seek_frame(hold + 1, now)?;
            }
        }
        // 4CC756..4CC7D5 仅浮空第一段检查横轴阻挡。保留有符号速度给 4CC8C5 的着地请求。
        if phase == DamagePhase::Impact
            && self.horizontal_motion == AxisMotionState::Blocked
            && self
                .damage
                .impact_start_x
                .is_some_and(|x| x != GetXPos(self))
        {
            self.damage.horizontal_speed /= -5;
            SetVelocity(&mut self.physics, 0, self.damage.horizontal_speed as f32)?;
            self.damage.impact_start_x = None;
        }
        if IsMyControlObject(self) {
            let paused = crate::global::state::GetPauseType(&self.movement) != PauseKind::None;
            if !paused && self.request_dead_after_landing() {
                return Ok(());
            }
            // 4CC0D4 先推进附加，4CCC34 才请求起身。当前帧的角色附加在命令阶段更新，
            // 已经截获致死请求时，先让落地回调读完 +530，避免起身动作提前取走恢复阶段。
            let waiting = !self.hp.dead && self.common_skills.awaiting_damage_landing();
            let protected = !waiting && !self.hp.dead && self.down_recovery_due();
            let landed = !paused
                && GetVelocity(&self.physics, 2) <= 0.
                && self.vertical_motion == AxisMotionState::Blocked;
            if phase == DamagePhase::Recovery {
                // 4CCC0E 的保护分支与动画结束位无关，不受前两段的落地暂停门限制。
                if waiting || !protected && (paused || !frame.is_some_and(|motion| motion.finished)) {
                    return Ok(());
                }
            } else if !landed {
                return Ok(());
            } else if !protected {
                let arguments = self.damage.landing_arguments(phase);
                AddSetStatePacketActiveObject(
                    &mut self.queue,
                    CharacterState::Damage,
                    arguments,
                    3,
                    true,
                );
                return Ok(());
            }
            self.request_damage_recovery();
        }
        Ok(())
    }

    /// 4C9660 → 7A6B50。正常恢复和保护提前恢复共用同一睡眠、眩晕与坐姿动作查询。
    fn request_damage_recovery(&mut self) {
        use super::active_status::ActiveStatus;
        if IsValidActiveStatus(self, ActiveStatus::Sleep) {
            return;
        }
        let (state, priority) = if IsValidActiveStatus(self, ActiveStatus::Stun) {
            (CharacterState::Down, 3)
        } else if self.resources.body_motion(ActionMotion::Sitting, 0).is_some()
            || self.resources.compound_motion(ActionMotion::Sitting, 0).is_some()
        {
            (CharacterState::SittingMotion, 0)
        } else {
            (CharacterState::Standing, 0)
        };
        AddSetStatePacketActiveObject(
            &mut self.queue,
            state,
            Vec::new(),
            priority,
            self.controlling,
        );
    }
}

impl DamageRuntime {
    /// 4C1F16…4C2080 生成状态 3 的原始参数，保留可选的第六项。
    pub(crate) fn knockback_arguments(
        attack: &AttackInfo,
        direction: MovementDirection,
        index: i32,
        attacker_rigidity: i32,
    ) -> Vec<i32> {
        let direction = direction as i32;
        let mut scale = GetAttackInfoHitDelayRateDamager(attack);
        if f64::from(scale).abs() * f64::from(f32::EPSILON) >= (f64::from(scale) + 1.).abs() {
            scale = 1.;
        }
        if GetAttackType(attack) == 1 {
            scale = (f64::from(scale) * f64::from(0.7_f32)) as f32;
        }
        // 4C2032 → 46FD20 将攻击方僵直度作为第五项传给 4C9960。
        let mut arguments = vec![
            direction,
            truncate_i32(100. * f64::from(scale)),
            index,
            attack.hit_attack_type,
            attacker_rigidity,
        ];
        if attack.knuck_back != 0 {
            arguments.push(attack.knuck_back);
        }
        arguments
    }

    /// 4C20A6…4C228F 根据旧倒地阶段和反弹标志创建状态 4 的五个参数。
    pub(crate) fn fall_arguments(
        attack: &AttackInfo,
        direction: MovementDirection,
        previous: Option<DamagePhase>,
        counter: bool,
    ) -> Vec<i32> {
        let phase = if previous.is_some_and(|p| p.reached(DamagePhase::Motion)) && attack.bounce == 0 {
            DamagePhase::Motion
        } else {
            DamagePhase::Impact
        };
        let kind = match (attack.bounce != 0, attack.ignore_weight != 0) {
            (true, true) => FallKind::BounceDistance,
            (true, false) => FallKind::BouncePower,
            (false, true) => FallKind::Distance,
            (false, false) => FallKind::Power,
        };
        // 4C1A40 保存受击前的破招结果。4C221C…4C2244 只给非零类型的第五项加 50。
        // 类型零直接传距离。类型二和三把加成后的力留给落地反弹，接收端不再追加。
        let lift = if counter && kind != FallKind::Distance {
            attack.lift_up.wrapping_add(50)
        } else {
            attack.lift_up
        };
        kind.arguments(direction, phase, attack.push_aside, lift).to_vec()
    }

    /// 4CA481…4CA568 由收到的状态参数写入受击序号和独立硬直时长。
    pub(crate) fn knockback(
        &mut self,
        args: &[i32],
        recovery: i32,
    ) -> Result<crate::combat::hit_reaction::KnockbackMotion> {
        ensure!(args.len() >= 3, "missing knockback arguments");
        self.knockback_motion = args[2];
        let motion = self.knockback_motion_for(
            args.get(5).copied().unwrap_or(0), args.get(3) == Some(&2),
            (f64::from(args[1]) * f64::from(0.01_f32)) as f32,
            recovery, args.get(4).copied().unwrap_or(0),
        )?;
        self.knockback_duration_ms = motion.duration_ms;
        Ok(motion)
    }

    /// 4C9960 和 75F894 的 +540 共用只读计算。预读不会写入受击序号或计时。
    pub(crate) fn knockback_motion_for(
        &self, kind: i32, no_push: bool, hit_scale: f32, recovery: i32,
        attacker_recovery_reduction: i32,
    ) -> Result<crate::combat::hit_reaction::KnockbackMotion> {
        KnockbackContext {
            kind,
            no_push,
            hit_scale,
            recovery,
            recovery_multiplier: 1.,
            damage_motion_bonus: self.protection.as_ref().map_or(0, |(rules, state)| {
                state.hit_recovery_bonus(DamageMotionContext::PVP, &rules.hit_recovery)
            }),
            attacker_recovery_reduction,
            push_enabled: true,
        }
        .motion(self.rule)
    }

    /// 4CA65E…4CADCD 输入和输出沿用原状态 4 的方向、阶段、击飞速度和高度差。
    pub(crate) fn fall(
        &mut self,
        args: &[i32],
        previous: Option<DamagePhase>,
        position: [i32; 3],
        mut direction: MovementDirection,
        weight: i32,
        gravity: i32,
    ) -> Result<Fall> {
        ensure!(args.len() == 5, "missing fall arguments");
        let old_phase = previous.unwrap_or(DamagePhase::Impact);
        let old_kind = self.kind;
        let mut phase = DamagePhase::from_native(args[1]);
        let kind = FallKind::from_native(args[2]);
        ensure!(
            !matches!(phase, DamagePhase::Unrecognized(_)) && !matches!(kind, FallKind::Unrecognized(_)),
            "unsupported damage phase or kind"
        );
        self.kind = kind;
        self.max_height = 0;
        self.impact_start_x = Some(position[0]);
        let landed = previous.is_some()
            && position[2] == 0
            && (old_kind.bounces() || phase.native_code() > old_phase.native_code());
        self.bounced = self.kind.bounces() || (landed && self.bounced);
        let mut speed;
        let mut distance;
        if self.kind == FallKind::Distance {
            speed = args[3];
            distance = args[4];
            if phase == DamagePhase::Motion && distance <= 0 && position[2] <= 0 {
                phase = DamagePhase::Recovery;
            }
        } else {
            let mut power = args[4];
            if self.kind.bounces() {
                if previous.is_some() && old_phase.reached(DamagePhase::Recovery) {
                    power /= 2;
                }
                self.saved_lift = power;
                self.saved_push = args[3];
                power = -400;
            }
            speed = truncate_i32(f64::from(compute_lift_velocity(args[3], weight, 100)?));
            let velocity = truncate_i32(f64::from(compute_lift_velocity(power, weight, 100)?));

            distance = velocity
                .wrapping_mul(velocity)
                .checked_div(gravity.wrapping_neg().wrapping_mul(2))
                .context("invalid damage gravity")?;
            if velocity < 0 {
                distance = distance.wrapping_neg();
            }
            if phase == DamagePhase::Motion && velocity > 0 {
                distance = distance.max(1);
            }
        }
        if !landed && speed < 0 {
            direction = GetOppositeDirection(direction);
            speed = speed.wrapping_neg();
        }
        speed /= 2;
        if phase == DamagePhase::Motion && previous.is_some() && old_phase.reached(DamagePhase::Motion) {
            distance /= 4;
        }
        if phase == DamagePhase::Recovery {
            speed = 0;
            distance = 0;
        }
        self.horizontal_speed = self.varied(speed, 0.8, 1.2);
        distance = self.varied(distance, 0.9, 1.1);
        let entry = if previous.is_some() && old_kind.bounces() {
            DamagePhase::Motion
        } else {
            phase
        };
        let frame = match entry {
            DamagePhase::Motion => Some(self.frames.getDownBounceUpFrame()),
            DamagePhase::Recovery => Some(self.frames.getDownLieFrame()),
            _ => None,
        };
        Ok(Fall {
            direction,
            phase,
            distance,
            landed,
            frame,
        })
    }
    /// 6E6B96 要求状态四已结束强制下砸，不能在刚被投出时生成落地冲击波。
    pub(crate) fn landed_after_bounce(&self, phase: DamagePhase) -> bool {
        self.bounced && phase == DamagePhase::Impact && !self.kind.bounces()
    }

    /// 4CC862…4CCB9C 着地后按阶段进入反弹、再浮空或恢复，保留受击水平速度的符号。
    pub(crate) fn landing_arguments(&self, phase: DamagePhase) -> Vec<i32> {
        if phase == DamagePhase::Motion {
            FallKind::Distance.recovery()
        } else if self.kind.bounces() {
            let kind = if self.kind == FallKind::BounceDistance { FallKind::Distance } else { FallKind::Power };
            kind.impact(self.saved_push, self.saved_lift)
        } else {
            FallKind::Distance.arguments(
                MovementDirection::Stopped, DamagePhase::Motion, self.horizontal_speed, self.max_height / 5,
            ).to_vec()
        }
    }
}

pub(crate) struct Fall {
    pub direction: MovementDirection,
    pub phase: DamagePhase,
    pub distance: i32,
    pub landed: bool,
    pub frame: Option<i32>,
}

impl DamageRuntime {
    /// 46E7B5 与 46E85C 只改本次击退的类型和第六项，不改变目标下一次攻击。
    pub(crate) fn equipment_knockback_arguments(
        mut attack: AttackInfo, direction: MovementDirection, index: i32, rigidity: i32,
    ) -> Vec<i32> {
        if attack.hit_attack_type == 2 { attack.hit_attack_type = 3; }
        attack.knuck_back = 1;
        Self::knockback_arguments(&attack, direction, index, rigidity)
    }
}
