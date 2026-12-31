//! 原 4DC850/4DAB60 的状态允许与取消门控；职业只补充自己的技能表和状态条件。
use crate::jobs::constants::common as skill_id;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::input::SetKeyxEnable;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetSkill, GetSkillLevel};
use super::input::CharacterCommandBindings;
use super::state::{CastingPhase, CastingStyle, CharacterState, DamagePhase, JumpMode, JumpPhase};
use crate::{command::CNCommandChecker, jobs::CharacterJob, skill::SkillCollection};
use anyhow::{Result, anyhow};
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

/// 状态来自活动角色；不能仅凭按键或技能资源存在就允许施放。
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SkillAvailabilityState {
    pub controlling: bool,
    /// 原 +2C7F 的输入允许字节；来源由角色生命周期提供，不推断成已学习技能标志。
    pub skill_input_allowed: bool,
    pub state: CharacterState,
    /// 只读取已经接收的 05 参数，不提前采样请求队列里的下一动作。
    #[cfg_attr(feature = "probe", serde(default, skip_serializing_if = "Option::is_none"))]
    pub first_state_argument: Option<i32>,
    /// 75C3BE 从意念驱动物件实际落地或回收后的武器状态刷新。
    #[cfg_attr(feature = "probe", serde(default))]
    pub priest_13: bool,
    pub damage_phase: DamagePhase,
    pub jump_phase: JumpPhase,
    pub jump_attack_count: i32,
    pub jump_attack_limit: i32,
    /// 7029C1 的本跳余次和三种装填记录。仅女枪的职业允许表读取。
    #[cfg_attr(feature = "probe", serde(default))]
    pub air_grenades: [bool; 3],
    pub jump_mode: JumpMode,
    pub casting_phase: CastingPhase,
    pub casting_style: CastingStyle,
    pub casting_skill: i32,
    pub cancel_requested: bool,
}

/// 允许规则使用所有者现有技能与修正值；查找接口可以按原 +6A0 延迟装入技能实例。
pub trait SkillAvailabilityAccess {
    /// 原 56ABE0 按技能管理器记录顺序禁用已有记录，空记录跳过。
    fn disable_collection(&mut self) -> Result<()>;
    /// 原 5619D0；不能直接写指令标记代替其仅在状态变化时更新的行为。
    fn set_skill_enabled(&mut self, index: i32, enabled: bool) -> Result<()>;
    /// 原施法分支检查 +6A0 的空返回；找不到资源时跳过，不能与必需技能查找混为一谈。
    fn set_optional_skill_enabled(&mut self, index: i32, enabled: bool) -> Result<()>;
    /// 原 +670：没有实例时等级为零，不为读等级而新建实例。
    fn skill_level(&mut self, index: i32) -> Result<i32>;
    /// 原 562570，经所有者修正链读取静态数据。
    fn skill_static_data(&mut self, index: i32, column: i32) -> Result<i32>;
    /// 写入公共检查器中唯一的实际命令。
    fn set_basic_enabled(&mut self, command: BasicCommand, enabled: bool) -> Result<()>;
}

#[derive(Clone, Copy, Debug)]
pub enum BasicCommand {
    Attack,
    Jump,
    DashRight,
    DashLeft,
    Buff,
    Skill,
    Creature,
}

impl SkillAvailabilityState {
    /// A212 4DC850 控制席先关闭原表及基本指令，独立的宠物键依死亡状态初始化。
    #[allow(non_snake_case)]
    fn flushCommandEnable(&self, access: &mut impl SkillAvailabilityAccess) -> Result<()> {
        access.disable_collection()?;
        for command in [
            BasicCommand::Attack,
            BasicCommand::Jump,
            BasicCommand::DashRight,
            BasicCommand::DashLeft,
            BasicCommand::Buff,
            BasicCommand::Skill,
        ] {
            access.set_basic_enabled(command, false)?;
        }
        access.set_basic_enabled(BasicCommand::Creature, self.state != CharacterState::Dead)
    }

    /// 原完整公共刷新，先禁用已有技能及基本动作，再按状态和职业取消接口逐项开启。
    pub fn refresh(
        &mut self,
        job: &impl CharacterJob,
        access: &mut impl SkillAvailabilityAccess,
    ) -> Result<()> {
        if !self.controlling {
            return Ok(());
        }
        self.flushCommandEnable(access)?;
        if !self.skill_input_allowed {
            access.set_basic_enabled(BasicCommand::Creature, false)?;
            if self.state == CharacterState::Standing {
                access.set_basic_enabled(BasicCommand::Jump, true)?;
                access.set_basic_enabled(BasicCommand::DashRight, true)?;
                access.set_basic_enabled(BasicCommand::DashLeft, true)?;
                access.set_basic_enabled(BasicCommand::Jump, true)?;
            } else if self.state == CharacterState::Running {
                access.set_basic_enabled(BasicCommand::Jump, true)?;
            }
            return Ok(());
        }
        match self.state {
            CharacterState::Standing | CharacterState::Running => {
                if self.state == CharacterState::Standing {
                    access.set_basic_enabled(BasicCommand::DashRight, true)?;
                    access.set_basic_enabled(BasicCommand::DashLeft, true)?;
                }
                access.set_basic_enabled(BasicCommand::Attack, true)?;
                access.set_basic_enabled(BasicCommand::Jump, true)?;
                for index in [
                    skill_id::BACK_STEP,
                    skill_id::JUMP_POWER_UP,
                    skill_id::MAGICAL_ATTACK_UP,
                    skill_id::SUPER_ARMOR_ON_CAST,
                ] {
                    access.set_skill_enabled(index, true)?;
                }
            }
            CharacterState::Damage if self.damage_phase == DamagePhase::Recovery => {
                access.set_skill_enabled(skill_id::QUICK_STANDING, true)?
            }
            CharacterState::Jump
                if self.jump_phase == JumpPhase::Airborne
                    && self.jump_attack_count < self.jump_attack_limit
                    && self.jump_mode == JumpMode::Normal =>
            {
                access.set_basic_enabled(BasicCommand::Attack, true)?;
                access.set_basic_enabled(BasicCommand::Buff, true)?;
            }
            CharacterState::NormalAttack => {
                access.set_basic_enabled(BasicCommand::Attack, true)?;
                access.set_basic_enabled(BasicCommand::Jump, true)?;
                job.set_cancel_availability(self, true, access)?;
            }
            CharacterState::Casting if self.casting_phase == CastingPhase::Recovery => {
                access.set_basic_enabled(BasicCommand::Attack, true)?;
                access.set_basic_enabled(BasicCommand::Buff, true)?;
                if self.casting_style == CastingStyle::Normal {
                    access.set_optional_skill_enabled(self.casting_skill, true)?;
                }
            }
            _ => {}
        }
        job.refresh_skill_availability(self, access)
    }
    /// 原 4DAB60：取消请求字节与后跳允许状态不同，未学习取消后跳仍保留请求字节。
    pub fn set_common_cancel(
        &mut self,
        requested: bool,
        access: &mut impl SkillAvailabilityAccess,
    ) -> Result<()> {
        if !self.controlling {
            return Ok(());
        }
        let requested = requested && self.skill_input_allowed;
        let enabled = requested && access.skill_level(skill_id::CANCEL_BACK_STEP)? > 0;
        access.set_skill_enabled(skill_id::BACK_STEP, enabled)?;
        self.cancel_requested = requested;
        Ok(())
    }
}

impl super::runtime::CharacterRuntime {
    /// 借用同一套技能、原顺序的输入表和真实指令。职业取消检查另传本次属性修正链。
    pub(crate) fn availability_access<'a>(
        &'a mut self,
        modifier: Option<&'a mut dyn crate::skill::SkillValueModifier>,
    ) -> SkillAvailabilityContext<'a> {
        SkillAvailabilityContext {
            skills: &mut self.skills,
            entries: &self.skill_input.entries,
            checker: &mut self.checker,
            bindings: &mut self.bindings,
            modifier,
        }
    }

    /// 在本帧公共指令仲裁前，通过 5619D0 同步技能和所有方向的指令。
    /// 职业提供本段的起始帧，不能接续时传 None。封印、按住锁存及优先级仍由公共检查器处理。
    pub(crate) fn set_follow_up_frame(&mut self, index: i32, start: Option<i32>) -> Result<()> {
        if IsMyControlObject(self)
            && let Some(skill) = self.skills.skills.get_mut(&index)
        {
            let open = skill.level > 0
                && start.is_some_and(|frame| {
                    self.resources
                        .motions
                        .motion_snapshot()
                        .is_some_and(|m| GetCurrentFrameIndex(&m) >= frame)
                });
            skill.setCommandEnable(open, &mut self.checker)?;
        }
        Ok(())
    }

    /// 702A7B、702C07 与接枪窗口：仲裁前按当前动作帧同时开放技能指令及对应基本键。
    /// 只改允许位，按住、松开和方向指令优先级仍由同一个 CNCommandChecker 处理。
    pub(crate) fn set_follow_up_commands(
        &mut self,
        index: i32,
        start: i32,
        commands: &[BasicCommand],
    ) -> Result<()> {
        if !IsMyControlObject(self) {
            return Ok(());
        }
        self.set_follow_up_frame(index, Some(start))?;
        let open = GetSkill(&self.skills, index).is_some_and(|s| s.IsCommandEnable());
        let mut access = self.availability_access(None);
        for &command in commands {
            access.set_basic_enabled(command, open)?;
        }
        Ok(())
    }
}

/// 对已有技能集合与公共检查器的实际写入适配；延迟资源装入必须在调用前由对象层完成。
pub struct SkillAvailabilityContext<'a> {
    pub skills: &'a mut SkillCollection,
    /// 原管理器有序引用，允许重复项与空项，不能改为遍历技能编号表。
    pub entries: &'a [Option<i32>],
    pub checker: &'a mut CNCommandChecker,
    pub bindings: &'a mut CharacterCommandBindings,
    pub modifier: Option<&'a mut dyn crate::skill::SkillValueModifier>,
}
impl SkillAvailabilityContext<'_> {
    /// A190 4DAB88 按技能号查实例，允许位和指令同步由 A251 处理。调用方决定缺失是否报错。
    #[allow(non_snake_case)]
    fn setSkillCommandEnable(&mut self, index: i32, enabled: bool) -> Result<bool> {
        let Some(skill) = self.skills.skills.get_mut(&index) else {
            return Ok(false);
        };
        skill.setCommandEnable(enabled, self.checker)?;
        Ok(true)
    }
}

impl SkillAvailabilityAccess for SkillAvailabilityContext<'_> {
    /// 原管理器只触及其记录中非空的现有实例。
    fn disable_collection(&mut self) -> Result<()> {
        crate::global::input::SetAllCommandEnable(self, false)
    }
    /// 使用真正 CNRDSkill 的允许状态消费者，不复制技能或命令状态。
    fn set_skill_enabled(&mut self, index: i32, enabled: bool) -> Result<()> {
        if !self.setSkillCommandEnable(index, enabled)? {
            return Err(anyhow!("skill {index} not loaded for availability"));
        }
        Ok(())
    }
    /// 对原允许空返回的施法分支保留缺失实例跳过行为。
    fn set_optional_skill_enabled(&mut self, index: i32, enabled: bool) -> Result<()> {
        self.setSkillCommandEnable(index, enabled)?;
        Ok(())
    }
    /// 原等级查询不会装入缺失技能。
    fn skill_level(&mut self, index: i32) -> Result<i32> {
        Ok(GetSkillLevel(self.skills, index))
    }
    /// 静态数值读取必须保留装备和附加效果修正。
    fn skill_static_data(&mut self, index: i32, column: i32) -> Result<i32> {
        let skill = GetSkill(self.skills, index)
            .ok_or_else(|| anyhow!("skill {index} not loaded for static data"))?;
        Ok(if let Some(modifier) = &mut self.modifier {
            GetIntData(skill, column, Some(*modifier))
        } else {
            GetIntData(skill, column, None)
        })
    }
    /// Creature 是原初始化中未注册的独立指令，其它标记指向公共检查器实际记录。
    fn set_basic_enabled(&mut self, command: BasicCommand, enabled: bool) -> Result<()> {
        let index = match command {
            BasicCommand::Attack => self.bindings.attack,
            BasicCommand::Jump => self.bindings.jump,
            BasicCommand::DashRight => self.bindings.dash[0],
            BasicCommand::DashLeft => self.bindings.dash[1],
            BasicCommand::Buff => self.bindings.buff,
            BasicCommand::Skill => self.bindings.skill,
            BasicCommand::Creature => {
                SetKeyxEnable(&mut self.bindings.creature, enabled);
                return Ok(());
            }
        };
        let command = self.checker
            .commands
            .get_mut(index)
            .ok_or_else(|| anyhow!("basic command binding outside checker"))?;
        SetKeyxEnable(command, enabled);
        Ok(())
    }
}
