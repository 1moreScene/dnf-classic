//! 6F0981、6E8C88 和 6EC9B0：旋风腿主体及两层缓存共用周期和公共命中历史。
use crate::global::animation::CurrentAnimationProc;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackeDamageAct};
use crate::global::motion::SetZVelocity;
use crate::global::object::{GetDirection, GetState, GetZPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::FighterState;
use crate::{
    character::{
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        runtime::CharacterRuntime,
        runtime_resources::ActionOutput,
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode, JumpMode, JumpPhase, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::EffectClip,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;

pub(super) struct WhirlwindKick {
    attack: u32,
    layers: usize,
    timer: Option<IntervalTimer>,
    pub(super) from_ground: bool,
}
impl WhirlwindKick {
    /// 6F099F 取 CHR 额外动作十八，6F0B92 取额外 ATK 十六；隐式附层只取原两条路径。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        melee_start: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        r.resources.motions.load_extra(pvf, 18, now)?;
        let attack = r
            .resources
            .load_attack(
                pvf,
                crate::character::motion_player::AttackSelection::Extra(16),
            )?
            .context("missing WhirlWindKick ATK")?;
        let layers = effects.len() - melee_start;
        for (layer, path) in [
            (-1, "character/fighter/effect/animation/whirlwindkick1.ani"),
            (1, "character/fighter/effect/animation/whirlwindkick2.ani"),
        ] {
            effects.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer,
                path: path.into(),
                animation: EffectClip::load(pvf, path)?.start(now)?,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        Ok(Self {
            attack,
            layers,
            timer: None,
            from_ground: false,
        })
    }
    /// 6EAD6C 的六个普通入口保留职业边界，柔化肌肉额外入口由其自身机制负责开放。
    pub(super) fn process(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut crate::character::StateRequestQueue,
    ) -> Result<bool> {
        if !c.controlling
            || c.pause_kind == PauseKind::Full
            || !super::striker_status::shift_state(c.state) && !matches!(
                c.state,
                CharacterState::Standing
                    | CharacterState::Running
                    | CharacterState::Jump
                    | CharacterState::NormalAttack
                    | CharacterState::DashAttack
            )
        {
            return Ok(false);
        }
        basic::request_skill(
            input,
            queue,
            58,
            CharacterState::for_job(FighterState::WhirlwindKick),
            &[],
        )
    }
    /// 按职业枚举识别状态三十四，避免把别的职业同号状态视为旋风腿。
    pub(super) fn handles(state: CharacterState) -> bool {
        state.job::<FighterState>() == Some(FighterState::WhirlwindKick)
    }
    /// 6F0981 安装两个定向轴、最低三十高度、零重力、原攻击和完整动画周期。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        anyhow::ensure!(
            request.arguments.is_empty(),
            "invalid WhirlwindKick arguments"
        );
        basic::begin_motion(r, 18, self.attack)?;
        let skill = GetSkill(&r.skills, 58)
            .filter(|s| s.level > 0)
            .context("unlearned WhirlwindKick")?;
        SetCurrentAttackBonusRate(
            &mut r.resources.motions.attack,
            GetAttackBonusRate(skill, 0, Some(modifier)).wrapping_sub(100),
        );
        let repeats = GetLevelData(skill, 1, skill.level, Some(modifier));
        for axis in 0..2 {
            let speed = GetIntData(skill, axis as i32, Some(modifier));
            r.movement.SetStaticMoveInfo(
                axis,
                MovementAxisControl {
                    parameters: MovementAxisParameters {
                        straight_speed: speed,
                        diagonal_speed: speed,
                        acceleration: 0,
                    },
                    accept_direction_input: axis == 1,
                    stop_at_zero_velocity: false,
                },
                &mut r.physics,
            )?;
        }
        basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
        r.movement
            .SetStaticSpeedInfo([2; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        // 6F0B38 在设置最低高度之前记录 +36A0，供柔化肌肉的地面分支读取。
        self.from_ground = GetZPos(r) == 0;
        r.physics.axes[2].position = r.physics.axes[2].position.max(30.);
        SetZVelocity(&mut r.physics, 0.)?;
        r.action
            .SetZAccel(GravityMode::Explicit, 0, &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, request)?;
        let duration = r
            .resources
            .motions
            .body_duration(crate::character::action_entry::ActionMotion::Extra, 18)?;
        let interval = crate::numeric::truncate_i32(
            f64::from(duration) / f64::from(r.resources.animation_percent) * 100.,
        );
        self.timer = Some(IntervalTimer::new(
            if interval < 0 { i32::MAX } else { interval },
            repeats,
            false,
            false,
        ));
        self.timer.as_mut().unwrap().reset();
        effects.attach_melee_range(r, 1., [0; 2], self.layers..self.layers + 2)?;
        r.resources.play("FT_MOUNTAIN_ATK_01");
        r.resources
            .outputs
            .push(ActionOutput::StatusLoop("WHIRL_WIND_LOOP".into(), 21));
        Ok(())
    }
    /// 6E8C88 位于控制门之前：双方每周期重启三份动画、清历史，控制端独占跳跃状态请求。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        jump: bool,
    ) -> Result<()> {
        if !Self::handles(GetState(&r.action)) {
            return Ok(());
        }
        let timer = self.timer.as_mut().context("missing WhirlwindKick timer")?;
        // 原 +50 与状态钟同受命中暂停冻结；只使用相对差值，不借未冻结的通知 +20 钟。
        let now = r.resources.GetStateTimer();
        let mut finished = false;
        if timer.isOnEvent(now) {
            if timer.count() == timer.getEventMaxCount() {
                finished = true;
            } else {
                r.resources.motions.restart(r.resources.now_ms)?;
                CurrentAnimationProc(&mut r.resources.motions, r.resources.now_ms)?;
                effects.attach_melee_range(r, 1., [0; 2], self.layers..self.layers + 2)?;
                r.resources.motions.hit_history.reset_for_attack();
                if timer.count() == timer.getEventMaxCount().wrapping_sub(1) {
                    SetCurrentAttackeDamageAct(&mut r.resources.motions.attack, 2);
                }
            }
        }
        if IsMyControlObject(r) && (finished || jump) {
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Jump,
                JumpPhase::Airborne.arguments(JumpMode::Normal, 50),
                0,
                r.controlling,
            );
        }
        Ok(())
    }
    /// 6DF460 的旋风腿分支每次攻击反馈都调用技能耐久请求，不另制造接触或伤害。
    pub(super) fn hit(r: &mut CharacterRuntime) {
        if let Some(skill) = GetSkill(&r.skills, 58)
            && let Some(rate) = skill.data.durability_decrease_rate
        {
            r.skill_wear(rate, skill.data.weapon_effect_type);
        }
    }
    /// 6ECD66 撤下两层并停止对象二十一声组；原缓存留给下一次发动。
    pub(super) fn leave(&mut self, r: &mut CharacterRuntime, next: CharacterState) {
        // 6ED665 的 6FB6A0 实参为下一状态；最后一次用尽后不满足剩余次数检查。
        if self.from_ground && super::striker_status::can_shift(r, next) {
            r.physics.axes[2].position = 0.;
        }
        self.timer = None;
        r.resources.outputs.push(ActionOutput::StopSoundGroup(21));
    }
}
