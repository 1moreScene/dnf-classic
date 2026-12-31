//! 原 CNSwordman 的职业机制组件；公共输入、物理、状态请求和命中消费者不放在此处。

use crate::jobs::constants::swordman as skill_id;
use crate::passive_object::kalla::{KALLA_GROUND, KALLA_AIR};
use crate::global::object::GetState;
pub mod defense;
pub(super) mod buff;
pub(crate) use buff::passive_defense;
pub(super) mod techniques;
pub mod runtime;
pub mod state;
mod callbacks;
mod attack;
pub use attack::Swordman;
pub mod common;
pub use common::upper_slash;
use super::{CharacterJob, JumpFrames};
use crate::character::skill_availability::{
    BasicCommand, SkillAvailabilityAccess, SkillAvailabilityState,
};
use crate::character::state::{CastingPhase, CastingStyle, CharacterState, JumpMode, JumpPhase};
use crate::character::{
    StateRequestQueue, actions::CommonActionControl,
    player_skill_environment::PlayerSkillEnvironment, skill_control::PlayerSkillControl,
};
use anyhow::Result;
use crate::character::weapon::SwordmanWeapon;
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};
use state::{
    IllusionSlashPhase, MomentarySlashPhase, MoonlightSlashPhase, StandAloneWavePhase,
    SwordmanAttackState, SwordmanState,
};

/// 鬼剑士通过 4FA610 创建的技能投射物。78A9F8 的卡洛地面和空中两段同样带有 PTL。
pub fn moving_mastery_object(index: u16) -> bool {
    matches!(index, 20008 | 20019 | 20028 | 20032 | 20037 | KALLA_GROUND | KALLA_AIR)
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SwordmanComboContext {
    pub attack_skill: SwordmanAttackState,
    pub weapon_kind: SwordmanWeapon,
    /// 原 793EDE 在血之狂暴生效且普通攻击子状态为 -1 时置 +3924。
    pub alternate_combo: bool,
}

/// 职业状态消费者提供的上下文；这些字段不移入公共角色，也不根据资源名猜测技能效果。
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SwordmanInputState {
    pub weapon_kind: SwordmanWeapon,
    /// 原 781ED0 的查询结果：+3910 效果有效、状态 16 计数达到技能 62 静态列 14。
    pub skill_62_ready: bool,
    /// 原 77D710：+36D4 的附加效果存在且其虚接口 +68 为真。
    pub air_attack_override_active: bool,
    pub momentary_slash_phase: MomentarySlashPhase,
    pub stand_alone_wave_phase: StandAloneWavePhase,
    pub illusion_slash_phase: IllusionSlashPhase,
    pub moonlight_slash_phase: MoonlightSlashPhase,
}

/// 名称由同版本 RTTI 确认；Rust 组合中的本组件只持有已接入的职业字段。
#[derive(Clone, Debug)]
pub struct CNSwordman {
    combo_accept_frames: super::basic::AttackCancelFrames,
    pub input_state: SwordmanInputState,
}
impl Swordman {
    /// 77EA80 普攻段、实际武器与血之狂暴共同决定本帧的取消表。
    pub(in crate::jobs) fn combo_context(&self) -> SwordmanComboContext {
        SwordmanComboContext {
            attack_skill: self.attack_state,
            weapon_kind: self.job.input_state.weapon_kind,
            alternate_combo: self.techniques.frenzy_combo,
        }
    }

    /// 78C38D…790063 先处理职业续段，再查普通鬼斩和上挑。只有未接管时才继续匹配。
    pub(in crate::jobs) fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &std::collections::BTreeSet<i32>,
        resources: &mut crate::character::runtime_resources::CharacterResources,
        effects: &mut super::player::PlayerEffects,
        attack: bool,
        hp: i32,
        hp_scale: f64,
        max_hp: i32,
        common: &super::common::CommonSkills,
    ) -> Result<()> {
        if !self.techniques.process(
            control, self.attack_state, self.job.input_state.weapon_kind, input, queue, held,
            resources, effects, attack, hp, hp_scale, max_hp, common,
        )? && !common::hard_attack::checkExecutableSkill_HardAttack(control, input, queue)? {
            self.job.checkExecutableSkill_UpperSlash(control, self.attack_state, input, queue)?;
        }
        Ok(())
    }
}

impl CNSwordman {
    /// 784232..7842ED 的初始起跳、下落和落地帧。
    const JUMP_FRAMES: JumpFrames = JumpFrames { start: 1, fall: 8, landing: 15 };

    /// 7842ED..784426 的职业动作与声音字段交给公共装载入口。
    pub(super) fn action_table() -> super::basic::ActionTable {
        super::basic::ActionTable {
            jump: Self::JUMP_FRAMES,
            combo: crate::jobs::basic::AttackCancelFrames(&[]),
            dash: 4,
            release: [100, -300],
            forward: [200, -300],
            death: "SM_DIE",
            sounds: crate::character::runtime_resources::CharacterSounds {
                attack: "R_SM_ATK",
                jump: "SM_JUMP",
                back_step: "SM_BACKSTEP",
                jump_attack: "R_SM_JUMP_ATK",
                dash_attack: "SM_THRUST",
                damage: "R_SM_DMG",
                no_mana: "SM_NOMANA",
                cool_time: "SM_NOMANA",
            },
        }
    }

    /// 原 784232..7842ED 初始化跳跃 1/8/15 及普通连段接受帧 5/4。
    pub fn new() -> Self {
        Self {
            input_state: SwordmanInputState::default(),
            combo_accept_frames: super::basic::AttackCancelFrames(&[5, 4]),
        }
    }
    /// 原 77EA80：返回后续转换数，不能把这个值误当作整套攻击动作数。
    fn combo_frames(&self, context: SwordmanComboContext) -> super::basic::AttackCancelFrames {
        use super::basic::AttackCancelFrames;
        // 原 DEA088 的六行四列与 DEA0E8 的各行长度，原 781950 按武器索引选取。
        const SKILL_FRAMES: [[i32; 4]; 6] = [
            [4, 5, -1, -1],
            [3, 4, 4, -1],
            [4, 5, 5, -1],
            [5, -1, -1, -1],
            [-1, -1, -1, -1],
            [3, 3, -1, -1],
        ];
        const SKILL_LENGTHS: [usize; 6] = [2, 3, 3, 1, 0, 2];
        if context.attack_skill == SwordmanAttackState::WeaponCombo {
            let index = context.weapon_kind.index();
            AttackCancelFrames(&SKILL_FRAMES[index][..SKILL_LENGTHS[index]])
        } else if context.attack_skill == SwordmanAttackState::UpperSlash {
            AttackCancelFrames(&[])
        } else if context.alternate_combo {
            // 原 78198F 读取 DEA120 的三帧表。
            AttackCancelFrames(&[5, 3, 4])
        } else {
            self.combo_accept_frames
        }
    }
}
impl Default for CNSwordman {
    /// 复用同一原职业初始化，避免两处维护不同的默认连段。
    fn default() -> Self {
        Self::new()
    }
}
impl CharacterJob for CNSwordman {
    type State = SwordmanState;
    type AttackContext = SwordmanComboContext;
    /// 原 77D0D0 的完整取消表；上挑只在允许取消且强制上挑等级大于零时开放。
    fn set_cancel_availability(
        &self,
        state: &mut SkillAvailabilityState,
        requested: bool,
        access: &mut impl SkillAvailabilityAccess,
    ) -> Result<()> {
        if !state.controlling {
            return Ok(());
        }
        let requested = requested && state.skill_input_allowed;
        state.set_common_cancel(requested, access)?;
        for (skill, passive) in [
            (skill_id::NORMAL_WAVE, skill_id::CANCEL_WAVE),
            (skill_id::FIRE_WAVE, skill_id::CANCEL_WAVE),
            (skill_id::ICE_WAVE, skill_id::CANCEL_WAVE),
            (skill_id::TRIPLE_SLASH, skill_id::CANCEL_TRIPLE_SLASH),
            (skill_id::HARD_ATTACK, skill_id::CANCEL_HARD_ATTACK),
            (skill_id::GUARD_SKILL, skill_id::CANCEL_GUARD),
            (upper_slash::SKILL, upper_slash::CANCEL),
            (skill_id::GRAB_BLAST_BLOOD, skill_id::CANCEL_GRAB_BLAST_BLOOD),
            (skill_id::VANE_SLASH, skill_id::CANCEL_VANE_SLASH),
            (skill_id::HOP_SMASH, skill_id::CANCEL_HOP_SMASH),
            (skill_id::CHARGE_CRASH, skill_id::CANCEL_CHARGE_CRASH),
            (skill_id::BLOOD_BLAST, skill_id::CANCEL_BLOOD_BLAST),
            (skill_id::REFLECT_GUARD, skill_id::CANCEL_REFLECT_GUARD),
            (skill_id::GORE_CROSS, skill_id::CANCEL_GORE_CROSS),
            (skill_id::MOONLIGHT_SLASH, skill_id::CANCEL_MOONLIGHT_SLASH),
        ] {
            let enabled = requested && access.skill_level(passive)? > 0;
            access.set_skill_enabled(skill, enabled)?;
        }
        Ok(())
    }
    /// 原 782170 的职业刷新；公共规则先执行，所有未列入的状态保持公共结果。
    fn refresh_skill_availability(
        &self,
        state: &SkillAvailabilityState,
        access: &mut impl SkillAvailabilityAccess,
    ) -> Result<()> {
        if !state.controlling || !state.skill_input_allowed {
            return Ok(());
        }
        let context = &self.input_state;
        match state.state {
            CharacterState::Standing | CharacterState::Running => {
                for index in [
                    skill_id::GUARD_SKILL,
                    skill_id::HARD_ATTACK,
                    skill_id::TRIPLE_SLASH,
                    skill_id::MOMENTARY_SLASH,
                    skill_id::NORMAL_WAVE,
                    skill_id::ICE_WAVE,
                    skill_id::FIRE_WAVE,
                    skill_id::SACRIFICE,
                    skill_id::BLOOD_BLAST,
                    skill_id::KHAZAN,
                    skill_id::DARK_MOON,
                    skill_id::SAYA,
                    skill_id::OVERDRIVE,
                    skill_id::RECKLESS,
                    skill_id::GHOST_STEP,
                    skill_id::BREMEN,
                    skill_id::TOMBSTONE_RAIN,
                    upper_slash::SKILL,
                    skill_id::GRAB_BLAST_BLOOD,
                    skill_id::RELEASE_WAVE,
                    skill_id::GRAND_WAVE,
                    skill_id::DOT_AREA,
                    skill_id::SHOCK_WAVE_AREA,
                    skill_id::VANE_SLASH,
                    skill_id::GORE_CROSS,
                    skill_id::HOP_SMASH,
                    skill_id::AUTO_GUARD,
                    skill_id::WEAPON_COMBO,
                    skill_id::WAVE_MARK,
                    skill_id::CHARGE_CRASH,
                    skill_id::REFLECT_GUARD,
                    skill_id::RAPID_MOVE_SLASH,
                    skill_id::ILLUSION_SLASH,
                    skill_id::WAVE_SPIN_AREA,
                    skill_id::FRENZY,
                    skill_id::EPIDEMIC_RASA,
                    skill_id::MOONLIGHT_SLASH,
                    skill_id::BLOODY_RAVE,
                    skill_id::OUTRAGE_BREAK,
                    skill_id::KALLA,
                ] {
                    access.set_skill_enabled(index, true)?;
                }
                if context.skill_62_ready {
                    access.set_skill_enabled(skill_id::STAND_ALONE_WAVE, true)?;
                }
                for index in [
                    skill_id::KEIGA,
                    skill_id::HELLBENTER,
                    skill_id::HUNDRED_SWORD,
                    skill_id::BLACHE,
                    skill_id::WAVE_EYE,
                ] {
                    access.set_skill_enabled(index, true)?;
                }
            }
            CharacterState::Knockback if context.skill_62_ready => {
                access.set_skill_enabled(skill_id::STAND_ALONE_WAVE, true)?
            }
            CharacterState::Jump if state.jump_phase == JumpPhase::Airborne => {
                access.set_skill_enabled(skill_id::ASHEN_FORK, true)?;
                // 原此处读 +2044（已经攻击次数），并非 +204C（攻击次数上限）。
                if state.jump_attack_count > 0 && state.jump_mode == JumpMode::Normal {
                    let skip = if context.weapon_kind == SwordmanWeapon::Blunt && access.skill_level(skill_id::WEAPON_MASTERY)? > 0 {
                        access.skill_static_data(skill_id::BLUNT_MASTERY, 2)? <= access.skill_level(skill_id::BLUNT_MASTERY)?
                    } else {
                        false
                    };
                    if !skip && !context.air_attack_override_active {
                        access.set_skill_enabled(techniques::AIR_CHAIN_SLASH, true)?;
                    }
                }
                if context.air_attack_override_active {
                    access.set_basic_enabled(BasicCommand::Attack, true)?;
                }
                if state.jump_mode != JumpMode::Normal {
                    access.set_skill_enabled(skill_id::BACKSTEP_CUTTER, true)?;
                }
            }
            CharacterState::Casting
                if state.casting_style == CastingStyle::Normal
                    && state.casting_skill == skill_id::WAVE_SPIN_AREA
                    && state.casting_phase == CastingPhase::Casting =>
            {
                access.set_skill_enabled(skill_id::WAVE_SPIN_AREA, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::MomentarySlash)
                && context.momentary_slash_phase == MomentarySlashPhase::InputWindow =>
            {
                access.set_skill_enabled(skill_id::MOMENTARY_SLASH, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::StandAloneWave)
                && context.stand_alone_wave_phase == StandAloneWavePhase::InputWindow =>
            {
                access.set_skill_enabled(skill_id::STAND_ALONE_WAVE, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::ChargeCrash)
                && access.skill_level(skill_id::WEAPON_MASTERY)? > 0 =>
            {
                let first = access.skill_static_data(skill_id::HEAVY_SWORD_MASTERY, 2)? <= access.skill_level(skill_id::HEAVY_SWORD_MASTERY)?
                    && context.weapon_kind == SwordmanWeapon::GreatSword;
                let second = if first {
                    false
                } else {
                    access.skill_static_data(skill_id::BLUNT_MASTERY, 1)? <= access.skill_level(skill_id::BLUNT_MASTERY)?
                        && context.weapon_kind == SwordmanWeapon::Blunt
                };
                if first || second {
                    access.set_skill_enabled(skill_id::CHARGE_CRASH, true)?;
                    access.set_basic_enabled(BasicCommand::Attack, true)?;
                }
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::IllusionSlash)
                && context.illusion_slash_phase == IllusionSlashPhase::InputWindow =>
            {
                access.set_skill_enabled(skill_id::ILLUSION_SLASH, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::MoonlightSlash)
                && matches!(
                    context.moonlight_slash_phase,
                    MoonlightSlashPhase::FirstInputWindow | MoonlightSlashPhase::SecondInputWindow
                ) =>
            {
                access.set_skill_enabled(skill_id::MOONLIGHT_SLASH, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            _ => {}
        }
        Ok(())
    }
    /// 原职业虚接口直接读取初始化的阶段帧编号。
    fn jump_frames(&self) -> JumpFrames {
        Self::JUMP_FRAMES
    }
    /// 原调用者先检查 +698 的转换数，再通过 +69C 取得当前段输入窗口。
    fn combo_accept_frame(
        &self,
        context: SwordmanComboContext,
        attack_index: i32,
    ) -> Result<Option<i32>> {
        Ok(self.combo_frames(context).GetAttackCancelStartFrame(attack_index))
    }
}

/// 79CFAE、79D09A、79D2AE、79D9D1 和 79D9FA。上挑也会继续走武器声音安装。
pub(super) fn attack_sounds(r: &mut crate::character::runtime::CharacterRuntime, upper: bool) {
    if upper {
        r.resources.play("UPPER_SLASH_01");
    }
    match GetState(&r.action) {
        CharacterState::NormalAttack | CharacterState::JumpAttack => {
            r.resources.weapon_attack(0, 2)
        }
        CharacterState::DashAttack => r.resources.weapon_attack(1, 3),
        _ => {}
    }
}
