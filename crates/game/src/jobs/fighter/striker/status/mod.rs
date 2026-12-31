//! CNFighter 的弱点感知、柔化肌肉与武神步。职业只维护自身的阶段，属性、取消帧和冷却沿公共入口。
use crate::global::animation::{
    GetAniFrameNumber, GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::{CNFighter, FighterState};
use crate::{
    character::{
        movement::MovementDirection, player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime, state::CharacterState,
    },
    jobs::player::{EffectAnimation, PlayerEffects},
    particle_scene::ParticleScene,
    passive_object::{EffectClip, GraphicObject, GraphicReference, ObjectWorld},
    random::interpolate_range,
    skill::{CoolTimeRequest, SkillType},
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;

pub(super) const AIM: i32 = 39;
pub(super) const SHIFT: i32 = 91;
pub(super) const POWER: i32 = 70;

// 6DEED0 用 DCEDB0 建立 10DD4C0，第二列为地面、空中或两者都可。
const TARGETS: [(i32, i32); 11] = [
    (1, 0),
    (4, 0),
    (super::common::lift_upper::SKILL, 0),
    (6, 0),
    (17, 1),
    (super::striker::CLOSE, 0),
    (super::common::single_kick::SKILL, 0),
    (58, 2),
    (68, 0),
    (super::dash_punch::SKILL, 0),
    (83, 0),
];

/// 6DEF3A 用 DCEE08 建立 10DD4E8。状态 21 同时涵盖下段踢和碎骨。
pub(in crate::jobs) fn shift_state(state: CharacterState) -> bool {
    use FighterState::*;
    matches!(
        state.job::<FighterState>(),
        Some(
            ShoulderCharge
                | DamageLowKick
                | LiftUpper
                | Stomp
                | ClosePunch
                | SingleKick
                | WhirlwindKick
                | LightningDance
                | DashPunch
                | RisingUpper
                | DashAfterDash
        )
    )
}

/// 6FB6A0 在检查允许来源之前先查附加对象、有效位和次数。
pub(super) fn can_shift(r: &CharacterRuntime, state: CharacterState) -> bool {
    shift_state(state) && r.common_skills.remaining_stock(SHIFT, r.resources.now_ms) > 0
}

/// 6DC2EB 的强制技能判定与普通攻击共用 DCEC58 配对，包括碎骨和下段踢。
fn learned_cancel(r: &CharacterRuntime, skill: i32) -> bool {
    CNFighter::cancel_passive(skill)
        .and_then(|id| GetSkill(&r.skills, id))
        .is_some_and(|s| s.level > 0)
}

#[derive(Default)]
struct PowerUpOnDash {
    origin: Option<i32>,
    stopped: Option<i32>,
    back_foot: bool,
}

pub(in crate::jobs) struct StrikerStatus {
    layers: usize,
    last_skill: Option<i32>,
    waiting_cooldown: bool,
    power: PowerUpOnDash,
    floor: EffectClip,
    normal: EffectClip,
}

impl StrikerStatus {
    /// 6F85BC..6F8758 对各缓存实例设翻转，不能由 ANI 原文件或朝向替代。
    pub(super) fn load(
        pvf: &Archive,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
        now: i32,
    ) -> Result<Self> {
        let layers = effects.len() - first;
        let dust = "character/fighter/effect/animation/aimvitalpointdust.ani";
        for (layer, path, flip) in [
            (
                1,
                "character/fighter/effect/animation/aimvitalpoint.ani",
                None,
            ),
            (2, dust, None),
            (3, dust, Some(1)),
            (
                1,
                "character/fighter/effect/animation/muscleshift.ani",
                Some(3),
            ),
            (
                1,
                "character/fighter/effect/animation/powerupondash/maintain.ani",
                None,
            ),
        ] {
            let mut animation = EffectClip::load(pvf, path)?.start(now)?;
            if let Some(mode) = flip {
                animation.set_flip_type(mode);
            }
            effects.push(EffectAnimation {
                layer,
                path: path.into(),
                animation,
                attached: false,
                ground: false,
                scale: 1.,
                variation: None,
                offset: [0; 2],
                alpha: None,
            });
        }
        Ok(Self {
            layers,
            last_skill: None,
            waiting_cooldown: false,
            power: PowerUpOnDash::default(),
            floor: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/powerupondash/dashfloor.ani",
            )?,
            normal: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/powerupondash/dashnormal.ani",
            )?,
        })
    }

    /// 6F864E、6F875D 的 +104 参数与主体施放速度同步。+754 在控制端将冷却设为待定。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if GetState(&r.action) != CharacterState::Buff {
            return Ok(());
        }
        let first = self.layers;
        match r.common_skills.preparing_skill() {
            Some(AIM) => fx.attach_melee_range(r, 1., [0; 2], first..first + 3)?,
            Some(SHIFT) => {
                fx.attach_melee_range(r, 1., [0, -60], first + 3..first + 4)?;
                self.last_skill = None;
                self.waiting_cooldown = IsMyControlObject(r);
                r.endSkillCoolTime(SHIFT)?;
                Self::cast_shadows(r, fx);
            }
            _ => {}
        }
        Ok(())
    }

    /// 6D9C3D..6D9E03 以主体时钟插值，AD8BD0 与 AD5DA0 的画质选择在绘制端进行。
    fn cast_shadows(r: &CharacterRuntime, fx: &mut PlayerEffects) {
        let Some((_, clock)) = GetCurrentAnimation(&r.resources.motions) else {
            return;
        };
        let duration = GetFrameStartTime(clock, GetAniFrameNumber(clock) as i32);
        let age = clock
            .frame_start_ms
            .wrapping_add(clock.frame_elapsed_ms())
            .max(0);
        fx.body.radial_dodge = Some((
            GetUniformVelocity(0., 15., age, duration),
            GetUniformVelocity(120., 0., age, duration) as u8,
        ));
    }

    /// 6DC670、6DCCDF 在控制端开放另一技能，持续复核地空条件及期限。疾风追击的普通强制独立生效。
    pub(super) fn prepare_shift(&self, r: &mut CharacterRuntime, ground: bool) -> Result<()> {
        if !IsMyControlObject(r) || !shift_state(GetState(&r.action)) {
            return Ok(());
        }
        let shift = can_shift(r, GetState(&r.action));
        let dash = GetState(&r.action).job::<FighterState>() == Some(FighterState::DashAfterDash)
            && r.common_skills.cancel_requested;
        for (id, mode) in TARGETS {
            let enabled =
                shift && self.last_skill != Some(id) && (mode == 2 || ground == (mode == 0))
                    || dash && learned_cancel(r, id);
            if let Some(skill) = r.skills.skills.get_mut(&id) {
                skill.setCommandEnable(enabled, &mut r.checker)?;
            }
        }
        Ok(())
    }

    /// 945C54 → +4D4 → 6DC240。技能使用通知才写 +7C 并扣次数，按键匹配和分段状态通知都不扣。
    pub(in crate::jobs) fn used(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        index: i32,
        kind: SkillType,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if r.common_skills.remaining_stock(SHIFT, now) <= 0
            || !TARGETS.iter().any(|&(id, _)| id == index)
        {
            return Ok(());
        }
        self.last_skill = Some(index);
        if !shift_state(GetState(&r.action)) {
            return Ok(());
        }
        if fx.body.begin_cancel(r, kind) {
            r.resources.play("CANCEL_EFFECT");
        }
        if GetState(&r.action).job::<FighterState>() == Some(FighterState::DashAfterDash)
            && learned_cancel(r, index)
        {
            return Ok(());
        }
        r.common_skills.consume(SHIFT, now);
        if r.common_skills.remaining_stock(SHIFT, now) == 0 {
            self.start_cooldown(r, env)?;
        }
        Ok(())
    }

    /// 5CC050 的 +78 防止最后一击和收尾分别启动冷却，4DB550 只让控制者计时。
    fn start_cooldown(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        if !std::mem::take(&mut self.waiting_cooldown) || !IsMyControlObject(r) {
            return Ok(());
        }
        if let Some(skill) = GetSkill(&r.skills, SHIFT).filter(|s| s.level > 0) {
            r.skills.start_cool_time(
                SHIFT,
                CoolTimeRequest {
                    level: skill.level,
                    multiplier: 1.,
                    duration_override_ms: None,
                    now_ms: r.resources.now_ms,
                },
                Some(&mut env.owner()),
            )?;
        }
        Ok(())
    }

    /// 4E89B6 → 6D91D0。施法中断只撤下本次附层，不能进入成功分支附加状态。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        next: CharacterState,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        if GetState(&r.action) == CharacterState::Buff
            && matches!(r.common_skills.preparing_skill(), Some(AIM | SHIFT))
        {
            for i in self.layers..self.layers + 4 {
                if let Some(e) = fx.melee_layer_mut(i) {
                    e.attached = false;
                }
            }
            fx.body.radial_dodge = None;
            if next != CharacterState::Standing || r.hp.dead {
                self.start_cooldown(r, env)?;
            }
        }
        Ok(())
    }

    /// 4D3CE0 在清空准备技能之前调用中止分支。旧房间的起点不得参与新房间的距离计算。
    pub(in crate::jobs) fn leave_room(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        self.leave(r, fx, CharacterState::Buff, env)?;
        self.power.origin = None;
        if self.power.stopped.is_none() {
            r.common_skills.movement_bonus = None;
        }
        Ok(())
    }

    /// 重新进入副本释放上一实例保留的施法和奔跑标记。
    pub(in crate::jobs) fn reset(&mut self, fx: &mut PlayerEffects) {
        self.last_skill = None;
        self.waiting_cooldown = false;
        self.power = PowerUpOnDash::default();
        fx.body.radial_dodge = None;
        for i in self.layers..self.layers + 5 {
            if let Some(e) = fx.melee_layer_mut(i) {
                e.attached = false;
            }
        }
    }

    /// 5CCD90 只在状态十一累计相对起始 X 的位移，不计折返路程和纵向位移。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        particles: &mut ParticleScene,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if r.common_skills.preparing_skill() == Some(SHIFT) {
            Self::cast_shadows(r, fx);
        } else if self.waiting_cooldown && !r.common_skills.active(SHIFT) {
            self.start_cooldown(r, env)?;
        }
        let slot = self.layers + 4;
        let Some(s) = GetSkill(&r.skills, POWER).filter(|s| s.level > 0) else {
            if self.power.origin.is_some() || self.power.stopped.is_some() {
                self.power = PowerUpOnDash::default();
                r.common_skills.movement_bonus = None;
                if let Some(e) = fx.melee_layer_mut(slot) {
                    e.attached = false;
                }
            }
            return Ok(());
        };
        let now = r.resources.now_ms;
        let running = GetState(&r.action) == CharacterState::Running;
        let [x, y, _] = r.position();
        let cap = GetIntData(s, 0, Some(env));
        let per = GetLevelData(s, 0, s.level, Some(env));
        let duration = GetLevelData(s, 1, s.level, Some(env));
        let distance = self
            .power
            .origin
            .map_or(0, |start| x.abs_diff(start).min(cap.max(0) as u32) as i32);
        let scale = interpolate_range(0.4, 1., distance, cap) as f32;
        let bonus = &mut r.common_skills.movement_bonus;
        match (self.power.origin, running) {
            (None, true) => {
                *bonus = None;
                self.power = PowerUpOnDash {
                    origin: Some(x),
                    stopped: None,
                    back_foot: true,
                };
                fx.melee_layer_mut(slot)
                    .context("missing PowerUpOnDash")?
                    .attached = false;
            }
            (Some(_), true) => {
                let value = per.wrapping_mul(distance) / 100;
                *bonus = (value > 0).then_some(crate::global::status::CreateChangeStatus(
                    0,
                    false,
                    value as f32,
                ));
            }
            (Some(_), false) => {
                self.power.origin = None;
                self.power.stopped = Some(now);
                // 5CCDED 重启 Maintain，AD7B20 覆盖整份实例的缩放。5CC880 要求仍有力量加成。
                if bonus.is_some() {
                    fx.attach_persistent_melee(r, slot)?;
                    let e = fx.melee_layer_mut(slot).context("missing PowerUpOnDash")?;
                    e.animation.setSpeedRate(100., now)?;
                    e.animation.setImageRate([scale; 2]);
                }
            }
            (None, false) => {
                if self
                    .power
                    .stopped
                    .is_some_and(|t| now.wrapping_sub(t) >= duration)
                {
                    self.power.stopped = None;
                    *bonus = None;
                    fx.melee_layer_mut(slot)
                        .context("missing PowerUpOnDash")?
                        .attached = false;
                }
            }
        }
        if running {
            // 5CCF51 以 1..4 与其余帧分组，跨组时只发射一次，不逐帧重复。
            let back = !r
                .resources
                .motions
                .motion_snapshot()
                .is_some_and(|m| (1..=4).contains(&GetCurrentFrameIndex(&m)));
            if back != self.power.back_foot {
                self.power.back_foot = back;
                let right = GetDirection(&r.resources) == MovementDirection::Right;
                let point = [x + if right { 35 } else { -35 }, y, 0];
                let a = self.floor.start(now)?;
                let floor = particles.animation(self.floor.path, &a.clip, point, now)?;
                floor.motion.right = right;
                floor.scale = scale;
                std::sync::Arc::make_mut(&mut floor.document).layer = Some("[bottom]".into());
                let reference = r.network_identity.map(|id| GraphicReference {
                    object: GraphicObject::Network(id),
                    before: false,
                });
                let mut front = self.normal.referenced(now, point, right, reference)?;
                front.scale = scale;
                world.effects.push(front);
                r.resources.play("STAMPEDE_WALK");
            }
        }
        Ok(())
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 6D9FF0 先执行公共施法界面，附加有效且 +70 大于零才向 +6AC 传槽位零及图标十四。
    pub fn muscle_shift_gauge(&self) -> Option<crate::jobs::common::CountedGauge> {
        self.fighter.as_ref()?;
        let r = &self.runtime;
        if !IsMyControlObject(r) {
            return None;
        }
        r.common_skills
            .counted_gauge(SHIFT, 0, 14, r.resources.now_ms)
    }
}

#[cfg(test)]
#[path = "status_test.rs"]
mod tests;
