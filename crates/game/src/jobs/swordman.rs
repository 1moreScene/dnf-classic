//! 原 CNSwordman 的职业机制组件；公共输入、物理、状态请求和命中消费者不放在此处。
pub mod defense;
pub(super) mod buff;
pub(crate) use buff::passive_defense;
pub(super) mod techniques;
pub mod runtime;
pub mod state;
pub mod upper_slash;
pub(super) const HARD_ATTACK: i32 = 5;
use super::{CharacterJob, JumpFrames};
use crate::character::skill_availability::{
    BasicCommand, SkillAvailabilityAccess, SkillAvailabilityState,
};
use crate::character::state::{CastingPhase, CastingStyle, CharacterState, JumpMode, JumpPhase};
use crate::character::{
    StateRequestQueue, actions::CommonActionControl,
    player_skill_environment::PlayerSkillEnvironment, skill_control::PlayerSkillControl,
    skill_control::PlayerSkillInput,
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
    matches!(index, 20008 | 20019 | 20028 | 20032 | 20037 | 20045 | 20046)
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
    jump_frames: JumpFrames,
    combo_accept_frames: Vec<i32>,
    pub input_state: SwordmanInputState,
}
impl CNSwordman {
    /// 7842ED..784426 的职业动作与声音字段交给公共装载入口。
    pub(super) fn action_table(&self) -> super::basic::ActionTable {
        super::basic::ActionTable {
            jump: self.jump_frames(),
            combo: &[],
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

    /// 78C38D..78C44E 先查鬼斩。初始未学技能 6，只请求无蓄力阶段。
    pub(super) fn process(
        &self,
        control: &CommonActionControl,
        attack_state: SwordmanAttackState,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<()> {
        if super::basic::ground_skill_allowed(control)
            && input
                .skills
                .skills
                .get(&6)
                .is_none_or(|skill| skill.level == 0)
            && super::basic::request_skill(
                input,
                queue,
                HARD_ATTACK,
                CharacterState::for_job(SwordmanState::HardAttack),
                &[0, 0],
            )?
        {
            return Ok(());
        }
        self.process_upper_slash(control, attack_state, input, queue)?;
        Ok(())
    }
    /// 原 78FF63..790063，处于上挑期间不再次查询；成功使用后才请求职业状态入口。
    pub fn process_upper_slash(
        &self,
        control: &CommonActionControl,
        attack_state: SwordmanAttackState,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !super::basic::ground_skill_allowed(control)
            || attack_state == SwordmanAttackState::UpperSlash
        {
            return Ok(false);
        }
        // 编号由同版本 swordmanskill.lst 的 Swordman/UpperSlash.skl 声明确认。
        const UPPER_SLASH_SKILL: i32 = 46;
        super::basic::request_skill(
            input,
            queue,
            UPPER_SLASH_SKILL,
            CharacterState::for_job(SwordmanState::NormalAttackSkill),
            &SwordmanAttackState::UpperSlash.arguments(2),
        )
    }
    /// 原 784232..7842ED 初始化跳跃 1/8/15 及普通连段接受帧 5/4。
    pub fn new() -> Self {
        Self {
            input_state: SwordmanInputState::default(),
            jump_frames: JumpFrames {
                start: 1,
                fall: 8,
                landing: 15,
            },
            combo_accept_frames: vec![5, 4],
        }
    }
    /// 原 77EA80：返回后续转换数，不能把这个值误当作整套攻击动作数。
    fn combo_frames(&self, context: SwordmanComboContext) -> Result<&[i32]> {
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
            Ok(&SKILL_FRAMES[index][..SKILL_LENGTHS[index]])
        } else if context.attack_skill == SwordmanAttackState::UpperSlash {
            Ok(&[])
        } else if context.alternate_combo {
            // 原 78198F 读取 DEA120 的三帧表。
            Ok(&[5, 3, 4])
        } else {
            Ok(&self.combo_accept_frames)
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
            (20, 10),
            (22, 10),
            (21, 10),
            (8, 26),
            (5, 28),
            (1, 45),
            (46, 48),
            (31, 54),
            (58, 59),
            (65, 66),
            (68, 69),
            (24, 70),
            (2, 71),
            (64, 78),
            (77, 83),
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
                    1, 5, 8, 9, 20, 21, 22, 23, 24, 25, 30, 36, 38, 40, 18, 41, 44, 46, 31, 32, 50,
                    52, 57, 58, 64, 65, 3, 67, 47, 68, 2, 72, 73, 74, 76, 75, 77, 79, 81, 82,
                ] {
                    access.set_skill_enabled(index, true)?;
                }
                if context.skill_62_ready {
                    access.set_skill_enabled(62, true)?;
                }
                for index in [84, 85, 86, 87, 88] {
                    access.set_skill_enabled(index, true)?;
                }
            }
            CharacterState::Knockback if context.skill_62_ready => {
                access.set_skill_enabled(62, true)?
            }
            CharacterState::Jump if state.jump_phase == JumpPhase::Airborne => {
                access.set_skill_enabled(16, true)?;
                // 原此处读 +2044（已经攻击次数），并非 +204C（攻击次数上限）。
                if state.jump_attack_count > 0 && state.jump_mode == JumpMode::Normal {
                    let skip = if context.weapon_kind == SwordmanWeapon::Blunt && access.skill_level(27)? > 0 {
                        access.skill_static_data(15, 2)? <= access.skill_level(15)?
                    } else {
                        false
                    };
                    if !skip && !context.air_attack_override_active {
                        access.set_skill_enabled(17, true)?;
                    }
                }
                if context.air_attack_override_active {
                    access.set_basic_enabled(BasicCommand::Attack, true)?;
                }
                if state.jump_mode != JumpMode::Normal {
                    access.set_skill_enabled(49, true)?;
                }
            }
            CharacterState::Casting
                if state.casting_style == CastingStyle::Normal
                    && state.casting_skill == 74
                    && state.casting_phase == CastingPhase::Casting =>
            {
                access.set_skill_enabled(74, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::MomentarySlash)
                && context.momentary_slash_phase == MomentarySlashPhase::InputWindow =>
            {
                access.set_skill_enabled(9, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::StandAloneWave)
                && context.stand_alone_wave_phase == StandAloneWavePhase::InputWindow =>
            {
                access.set_skill_enabled(62, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::ChargeCrash)
                && access.skill_level(27)? > 0 =>
            {
                let first = access.skill_static_data(14, 2)? <= access.skill_level(14)?
                    && context.weapon_kind == SwordmanWeapon::GreatSword;
                let second = if first {
                    false
                } else {
                    access.skill_static_data(15, 1)? <= access.skill_level(15)?
                        && context.weapon_kind == SwordmanWeapon::Blunt
                };
                if first || second {
                    access.set_skill_enabled(68, true)?;
                    access.set_basic_enabled(BasicCommand::Attack, true)?;
                }
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::IllusionSlash)
                && context.illusion_slash_phase == IllusionSlashPhase::InputWindow =>
            {
                access.set_skill_enabled(73, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            job if job.job::<SwordmanState>() == Some(SwordmanState::MoonlightSlash)
                && matches!(
                    context.moonlight_slash_phase,
                    MoonlightSlashPhase::FirstInputWindow | MoonlightSlashPhase::SecondInputWindow
                ) =>
            {
                access.set_skill_enabled(77, true)?;
                access.set_basic_enabled(BasicCommand::Attack, true)?;
            }
            _ => {}
        }
        Ok(())
    }
    /// 原职业虚接口直接读取初始化的阶段帧编号。
    fn jump_frames(&self) -> JumpFrames {
        self.jump_frames
    }
    /// 原调用者先检查 +698 的转换数，再通过 +69C 取得当前段输入窗口。
    fn combo_accept_frame(
        &self,
        context: SwordmanComboContext,
        attack_index: i32,
    ) -> Result<Option<i32>> {
        let frames = self.combo_frames(context)?;
        Ok(usize::try_from(attack_index)
            .ok()
            .and_then(|index| frames.get(index))
            .copied())
    }
}

/// 79CFAE、79D09A、79D2AE、79D9D1 和 79D9FA。上挑也会继续走武器声音安装。
pub(super) fn attack_sounds(r: &mut crate::character::runtime::CharacterRuntime, upper: bool) {
    if upper {
        r.resources.play("UPPER_SLASH_01");
    }
    match r.action.state {
        CharacterState::NormalAttack | CharacterState::JumpAttack => {
            r.resources.weapon_attack(0, 2)
        }
        CharacterState::DashAttack => r.resources.weapon_attack(1, 3),
        _ => {}
    }
}
