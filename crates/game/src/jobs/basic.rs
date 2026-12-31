//! 初始职业的动作表与职业状态入口。数值证据见 docs/resources/jobs.md。
use crate::global::animation::{CurrentAnimationProc, GetCurrentFrameIndex, setCurrentAnimationFromCutomIndex};
use crate::global::attack::{
    GetCurrentAttackBonusRate, SetCurrentAttackBonusRate, SetCurrentAttackPower, SetCurrentAttacknUpForce,
};
use crate::global::object::GetState;
use crate::global::skill::{GetAttackBonusRate, GetBonusRateWithPassive, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{JumpFrames, at_gunner, fighter, gunner, mage, priest};
use crate::character::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
    movement::{MovementAxisParameters, MovementDirection},
    movement_control::MovementAxisControl,
    runtime::CharacterRuntime,
    skill_control::{CastingSkillValues, PlayerSkillInput},
    skill_use::SkillUseOptions,
    state::{CharacterState, PauseKind},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

/// 职业入口只决定列的用途，共用 562690 和 562760 对应的参数读取。
pub(super) struct LaunchValues<'a> {
    skill: &'a crate::skill::CNRDSkill,
    modifier: &'a mut dyn crate::skill::SkillValueModifier,
}
impl LaunchValues<'_> {
    /// 浮空、推力和速度不进入伤害换算。
    pub(super) fn level(&mut self, column: i32) -> i32 {
        GetLevelData(self.skill, column, self.skill.level, Some(self.modifier))
    }
    /// 武器攻击比例列。
    pub(super) fn percent(&mut self, column: i32) -> i32 {
        GetAttackBonusRate(self.skill, column, Some(self.modifier))
    }
    /// 固定攻击力列。
    pub(super) fn damage(&mut self, column: i32) -> i32 {
        GetPower(self.skill, column, Some(self.modifier))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasicJob {
    Fighter,
    Gunner,
    Mage,
    Priest,
    AtGunner,
}

macro_rules! job_state {
    ($job:ident,$($variant:ident,$code:literal),+) => {
        impl JobState for $job {
            /// 只在所属职业内解释已确认的状态。
            fn from_native(value: i32) -> Option<Self> {
                match value { $($code => Some(Self::$variant),)+ _ => None }
            }
            /// 状态报文以原职业编号写回。
            fn native_code(self) -> i32 {
                match self { $(Self::$variant => $code,)+ }
            }
        }
    };
}
/// 仅在控制端处理站立、奔跑和可取消的普通攻击。具体技能仍须通过允许表。
pub(super) fn ground_skill_allowed(
    control: &crate::character::actions::CommonActionControl,
) -> bool {
    control.controlling
        && control.pause_kind != PauseKind::Full
        && matches!(
            control.state,
            CharacterState::Standing | CharacterState::Running | CharacterState::NormalAttack
        )
}

/// 56B360 → +78C → +2A0。快捷键和指令共享消耗、状态优先级和通知。
pub(super) fn request_skill(
    input: &mut impl PlayerSkillInput,
    queue: &mut crate::character::StateRequestQueue,
    skill: i32,
    state: CharacterState,
    arguments: &[i32],
) -> Result<bool> {
    if input.match_skill(skill)?.is_none() {
        return Ok(false);
    }
    request_matched_skill(input,queue,skill,state,arguments)
}

/// 共享 +78C 的资源消耗和 +2A0 的请求优先级，保留绑定的入口也只匹配一次。
pub(super) fn request_matched_skill(
    input: &mut impl PlayerSkillInput,
    queue: &mut crate::character::StateRequestQueue,
    skill: i32, state: CharacterState, arguments: &[i32],
) -> Result<bool> {
    if !input.use_skill(skill, SkillUseOptions::STANDARD)? {
        return Ok(false);
    }
    Ok(AddSetStatePacketActiveObject(
        queue,
        state,
        arguments.to_vec(),
        1,
        true,
    ))
}

/// 7945B3、6F2708、677811 等入口将两列参数换算后写入独立的攻击副本。
pub(super) fn set_skill_damage(
    info: &mut crate::attack::AttackInfo,
    percent: i32,
    fixed: i32,
) -> Result<()> {
    let (bonus, damage) = skill_damage_parts(percent, fixed)?;
    SetCurrentAttackBonusRate(info, bonus);
    SetCurrentAttackPower(info, damage as f32);
    Ok(())
}

/// 77864D…778673 主动攻击与 15h 的定点对象共用整数换算，写入攻击实例时才转单精度。
pub(super) fn skill_damage_parts(percent: i32, fixed: i32) -> Result<(i32, i32)> {
    let damage = fixed
        .wrapping_mul(100)
        .checked_div(percent)
        .context("invalid skill damage percentage")?;
    Ok((percent.wrapping_sub(100), damage))
}

/// 职业入口统一在公共入口之间安装 CHR 的额外动作及攻击副本。
pub(super) fn begin_motion(r: &mut CharacterRuntime, motion: usize, attack: u32) -> Result<()> {
    begin_extra(r, motion, Some(attack))
}

/// +FC → AD9BC0 共用同一主体与装备层，阶段切换只换动作，不重新安装 ATK 或清除命中历史。
pub(super) fn select_extra_motion(r: &mut CharacterRuntime, index: usize) -> Result<()> {
    let res = &mut r.resources;
    setCurrentAnimationFromCutomIndex(&mut res.motions, index)?;
    res.motions.restart(res.now_ms)?;
    res.motions.change_speed(res.animation_percent,res.now_ms)?;
    CurrentAnimationProc(&mut res.motions, res.now_ms)?;
    Ok(())
}

/// 70E948/6778CB 用追加百分比乘现有倍率，保持此前归一化的固定攻击力容器不变。
pub(super) fn multiply_skill_damage(attack: &mut crate::attack::AttackInfo, additional: i32) {
    let bonus = GetBonusRateWithPassive(GetCurrentAttackBonusRate(attack), Some(additional));
    SetCurrentAttackBonusRate(attack, bonus);
}

/// 79426A 格挡和其他职业额外动作共用入口。无攻击资料时清除前一动作的攻击框。
pub(super) fn begin_extra(r: &mut CharacterRuntime, motion: usize, attack: Option<u32>) -> Result<()> {
    let res = &mut r.resources;
    r.character.begin_common_entry(GetState(&r.action), res);
    r.action.begin_common_entry(res);
    setCurrentAnimationFromCutomIndex(&mut res.motions, motion)?;
    res.install_attack_info(attack)
}

/// 7112B5、712E20 都先选择额外动作，再停轴、停方向、应用同源倍率，最后启动主体时钟。
pub(super) fn stationary_extra(
    r: &mut CharacterRuntime,
    request: ActionEntryRequest,
    motion: usize,
    attack: Option<u32>,
    source: crate::character::movement_control::RateSource,
) -> Result<()> {
    begin_extra(r, motion, attack)?;
    CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
    directions(r, [MovementDirection::Stopped; 2])?;
    r.movement.SetStaticSpeedInfo(
        [source as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources,
    )?;
    finish_motion(r, request)
}

/// 职业动作写完运动与攻击参数后，再启动主体时钟与角色回调。
pub(super) fn finish_motion(r: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<()> {
    let state = request.state;
    r.action.finish_common_entry(request, &mut r.resources)?;
    r.character
        .finish_common_entry(&mut r.action, state, &mut r.resources)
}

/// 各职业虚接口共用的初始连段和技能允许表。
macro_rules! initial_job {
    ($name:ident,$state:ident $(, [$skill:expr,$passive:expr])* $(,$extra:path)?) => {
        pub struct $name;
        impl $name {
            /// 按与 +798 完全相同的职业配对表查询强制被动，供组合技区分普通强制与额外取消。
            pub fn cancel_passive(index: i32) -> Option<i32> {
                let z = launch();
                if index == z.skill { return Some(z.passive); }
                $(if index == $skill { return Some($passive); })*
                None
            }
        }
        impl super::CharacterJob for $name {
            type State = $state;
            type AttackContext = ();
            /// 由职业自己的初始化表提供三段跳跃切帧。
            fn jump_frames(&self) -> super::JumpFrames {
                TABLE.jump
            }
            /// 连段表不包括最后一段之后的窗口。
            fn combo_accept_frame(&self, _: (), index: i32) -> Result<Option<i32>> {
                Ok(TABLE.combo.GetAttackCancelStartFrame(index))
            }
            /// 职业强制技能和公共后跳分别检查对应被动。
            fn set_cancel_availability(
                &self,
                state: &mut crate::character::skill_availability::SkillAvailabilityState,
                requested: bool,
                access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
            ) -> Result<()> {
                state.set_common_cancel(requested, access)?;
                let z = launch();
                let enabled = state.cancel_requested && access.skill_level(z.passive)? > 0;
                access.set_skill_enabled(z.skill, enabled)?;
                $(
                    let enabled = state.cancel_requested && access.skill_level($passive)? > 0;
                    access.set_optional_skill_enabled($skill, enabled)?;
                )*
                Ok(())
            }
            /// 站立和奔跑允许职业初始技能。
            fn refresh_skill_availability(
                &self,
                state: &crate::character::skill_availability::SkillAvailabilityState,
                access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
            ) -> Result<()> {
                if matches!(
                    state.state,
                    CharacterState::Standing | CharacterState::Running
                ) {
                    access.set_skill_enabled(launch().skill, true)?;
                    $(access.set_optional_skill_enabled($skill, true)?;)*
                }
                $($extra(state,access)?;)?
                Ok(())
            }
        }
    };
}
pub(super) use {initial_job, job_state};
/// A750、A751 普攻衔接窗口。只借职业选定的切片，不含最后一击或武器行末尾的填充值。
#[derive(Clone, Copy, Debug)]
pub struct AttackCancelFrames(pub(super) &'static [i32]);

#[allow(non_snake_case)]
impl AttackCancelFrames {
    /// 77EA80 统计可接下一段的窗口数，最后一击的段号可以等于该数。
    pub(super) fn GetAttackCancelStartFrameSize(self) -> usize {
        self.0.len()
    }

    /// 781950 由当前普攻段号查询衔接起帧。负段号、末段及未开放的段都没有下一次窗口。
    pub(super) fn GetAttackCancelStartFrame(self, index: i32) -> Option<i32> {
        self.0.get(usize::try_from(index).ok()?).copied()
    }
}

#[cfg(test)]
#[path = "attack_cancel_frames_test.rs"]
mod attack_cancel_frames_test;

pub struct ActionTable {
    pub jump: JumpFrames,
    pub combo: AttackCancelFrames,
    pub dash: i32,
    pub release: [i32; 2],
    pub forward: [i32; 2],
    pub death: &'static str,
    pub sounds: crate::character::runtime_resources::CharacterSounds,
}
pub struct Launch {
    pub state: CharacterState,
    pub skill: i32,
    pub passive: i32,
    pub arguments: &'static [i32],
    pub motion: usize,
    pub attack: usize,
    pub effects: &'static [&'static str],
}
impl BasicJob {
    /// CHR 与 skilllist.lst 的原职业编号。BasicJob 不包含鬼剑士，不以 Rust 声明次序推算。
    pub(crate) const fn native_code(self) -> u8 {
        match self {
            Self::Fighter => 1,
            Self::Gunner => 2,
            Self::Mage => 3,
            Self::Priest => 4,
            Self::AtGunner => 5,
        }
    }

    /// 按职业分派原构造和动作入口。
    pub fn table(self) -> ActionTable {
        match self {
            Self::Fighter => fighter::TABLE,
            Self::Gunner => gunner::TABLE,
            Self::Mage => mage::TABLE,
            Self::Priest => priest::TABLE,
            Self::AtGunner => at_gunner::TABLE,
        }
    }
    /// 普攻状态通知和连段允许帧共用同一职业资料，静态职业直接使用构造表。
    pub fn normal_attack(self, r: &CharacterRuntime, index: i32, modifier: &crate::skill::SkillModifierChain) -> ActionTable {
        match self {
            Self::Priest if !r.resources.motions.isCarryWeapon() => priest::monk::basic_attack::table(r, modifier, index),
            Self::Priest if priest::exorcist_mastery::force_active(r) => priest::exorcist_mastery::force_table(),
            Self::Mage => mage::normal_attack(r, index),
            Self::Fighter => fighter::nen_aura::normal_attack(r),
            _ => self.table(),
        }
    }
    /// 按职业分派原构造和动作入口。
    pub fn launch(self) -> Launch {
        match self {
            Self::Fighter => fighter::launch(),
            Self::Gunner => gunner::launch(),
            Self::Mage => mage::launch(),
            Self::Priest => priest::launch(),
            Self::AtGunner => at_gunner::launch(),
        }
    }
    /// 男女枪手使用同一职业执行器，编号和资源目录保持各自独立。
    pub fn gunner(self) -> bool {
        matches!(self, Self::Gunner | Self::AtGunner)
    }
    /// 原公共后跳之后查询本职业指令，成功使用才发送对应状态。
    pub fn process(
        self,
        control: &crate::character::actions::CommonActionControl,
        input: &mut (impl PlayerSkillInput + CastingSkillValues),
        queue: &mut crate::character::StateRequestQueue,
        basic_attack: bool,
    ) -> Result<bool> {
        match self {
            Self::Gunner | Self::AtGunner => {
                return gunner::process_ground(self, control, input, queue, basic_attack);
            }
            Self::Fighter => return fighter::Fighter::process_ground(control, input, queue),
            Self::Mage | Self::Priest => {}
        }
        // 736DB8 的龙牙命中开放天击，未命中时由技能的允许位阻止消费。
        let thrust = self == Self::Mage && control.controlling && control.pause_kind != PauseKind::Full
            && control.state.job::<mage::MageState>()==Some(mage::MageState::Thrust);
        if ground_skill_allowed(control) || thrust {
            let z = self.launch();
            if request_skill(input, queue, z.skill, z.state, z.arguments)? {
                return Ok(true);
            }
            if self == Self::Priest {
                return request_skill(input, queue, priest::SMASHER, priest::smasher::state(), &[0]);
            }
            let id = mage::MAGIC_MISSILE;
            if input.match_skill(id)?.is_some()
                && input.use_skill(
                    id,
                    SkillUseOptions {
                        show_alerts: true,
                        consume_mp: true,
                        consume_items: true,
                    },
                )?
            {
                let args = crate::character::casting::Casting::arguments(
                    id,
                    input.casting_time(id)?,
                    input.static_skill_data(id, 0)?,
                    0,
                );
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    CharacterState::Casting,
                    args.to_vec(),
                    1,
                    true,
                ));
            }
        }
        Ok(false)
    }
    /// 装载职业声明引用的 ANI 和 ATK，保留原 etc 下标。
    pub fn load(self, runtime: &mut CharacterRuntime, archive: &Archive) -> Result<u32> {
        let z = self.launch();
        let res = &mut runtime.resources;
        res.motions.load_extra(archive, z.motion, res.now_ms)?;
        if self == Self::Mage {
            res.motions.load_extra(archive, 0, res.now_ms)?;
        }
        if self.gunner() {
            for index in 0..=8 {
                res.motions.load_extra(archive, index, res.now_ms)?;
            }
        }
        res.load_attack(
            archive,
            crate::character::motion_player::AttackSelection::Extra(z.attack),
        )?
        .context("job attack missing")
    }
    /// 原各入口对当前攻击资料副本写入等级列，动作状态保留职业值。
    pub(super) fn enter(
        self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        attack: u32,
        modifier: &mut crate::skill::SkillModifierChain,
    ) -> Result<LaunchPhase> {
        let z = self.launch();
        ensure!(
            request.state == z.state && request.arguments == z.arguments,
            "invalid job state or arguments"
        );
        begin_motion(r, z.motion, attack)?;
        let skill = GetSkill(&r.skills, z.skill).context("job skill missing")?;
        let mut value = LaunchValues { skill, modifier };
        let res = &mut r.resources;
        let info = &mut res.motions.attack;
        let (percent, fixed, lift, rate) = match self {
            Self::Fighter => fighter::parameters(&mut value),
            Self::Gunner | Self::AtGunner => gunner::parameters(&mut value),
            Self::Mage => mage::parameters(&mut value, info),
            Self::Priest => priest::parameters(&mut value),
        };
        set_skill_damage(info, percent, fixed)?;
        SetCurrentAttacknUpForce(info, lift);
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let source = if self.gunner() { 3 } else { 2 };
        r.movement
            .SetStaticSpeedInfo([source; 2], [1000; 2], [rate; 2], &mut r.physics, res)?;
        let phase = match self {
            Self::Fighter => fighter::start(r)?,
            Self::Gunner | Self::AtGunner => gunner::start(r, self == Self::AtGunner)?,
            Self::Mage => mage::start(r)?,
            Self::Priest => priest::start(r)?,
        };
        finish_motion(r, request)?;
        Ok(phase)
    }
}
impl BasicJob {
    /// 各职业分别更新强制取消与技能允许状态。
    pub fn refresh(self, r: &mut CharacterRuntime) -> Result<()> {
        match self {
            Self::Fighter => r.refresh_availability(&fighter::CNFighter),
            Self::Gunner => r.refresh_availability(&gunner::CNGunner),
            Self::Mage => {
                r.refresh_availability(&mage::CNMage)?;
                mage::battle_mage::teana::refresh_skills(r)
            }
            Self::Priest => r.refresh_availability(&priest::CNPriest),
            Self::AtGunner => r.refresh_availability(&at_gunner::CNAtGunner),
        }
    }
}

/// 只保存当前职业尚未执行的阶段。切换状态后丢弃，避免重入时沿用上一次的时间和方向。
#[derive(Default)]
pub(super) enum LaunchPhase {
    #[default]
    Complete,
    LiftUpper,
    AerialKnee,
    UpperSwing(MovementDirection),
    AntiairUpper,
}
impl LaunchPhase {
    /// 公共角色完成时钟更新后，职业按状态时间或实际主体帧推进一次。
    pub fn update(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut super::player::PlayerEffects,
        weapon: crate::character::weapon::WeaponSubType,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let elapsed = r.resources.GetStateTimer();
        match *self {
            Self::LiftUpper if fighter::swing(r, elapsed)? => {}
            Self::AerialKnee if gunner::kick(r, GetCurrentFrameIndex(&body))? => {}
            Self::UpperSwing(vertical) if mage::swing(r, vertical, GetCurrentFrameIndex(&body))? => {}
            Self::AntiairUpper => {
                let crate::character::weapon::WeaponSubType::Priest(kind) = weapon else {
                    anyhow::bail!("invalid antiair upper weapon");
                };
                if !priest::swing(r, effects, kind, GetCurrentFrameIndex(&body))? {
                    return Ok(());
                }
            }
            _ => return Ok(()),
        }
        *self = Self::Complete;
        Ok(())
    }
}
/// 对应 +4B0 的同速直行、斜行和减速至零，复用已有方向和速度倍率。
pub(super) fn decelerate(
    r: &mut CharacterRuntime,
    axis: usize,
    speed: i32,
    acceleration: i32,
) -> Result<()> {
    decelerate_axis(r, axis, speed, speed, acceleration)
}
/// 4C9040 的直行和斜行速度分开传入。70CF3A、70D04D 的后坐只给直行速度。
pub(super) fn decelerate_axis(
    r: &mut CharacterRuntime,
    axis: usize,
    straight_speed: i32,
    diagonal_speed: i32,
    acceleration: i32,
) -> Result<()> {
    r.movement.SetStaticMoveInfo(
        axis,
        MovementAxisControl {
            parameters: MovementAxisParameters {
                straight_speed,
                diagonal_speed,
                acceleration,
            },
            accept_direction_input: false,
            stop_at_zero_velocity: true,
        },
        &mut r.physics,
    )
}
/// 原 +4C4 显式方向请求仍经过公共方向门。
pub(super) fn directions(
    r: &mut CharacterRuntime,
    directions: [MovementDirection; 2],
) -> Result<()> {
    r.movement
        .set_directions(directions, false, &mut r.physics, &mut r.resources)
}
