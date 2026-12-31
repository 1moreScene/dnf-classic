//! 职业机制接口；公共角色只消费职业提供的帧与连段，不按职业编号内联分支。
pub mod at_gunner;
mod basic;
pub(crate) use basic::BasicJob;
mod camera;
pub mod common;
pub mod constants;
pub mod fighter;
pub mod gunner;
pub mod mage;
mod melee;
mod passives;
pub mod priest;

pub mod player;
pub mod swordman;

/// 578F40 按附加对象类别限制同一目标上的有效数量，各层有自己的期限。
pub(crate) struct SkillStatusChange {
    pub kind: i32,
    pub limit: i32,
    pub duration: i32,
    pub dispellable: bool,
    pub change: dnf_pvf::equipment::ChangeStatus,
}

use crate::character::skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct JumpFrames {
    pub start: i32,
    pub fall: i32,
    pub landing: i32,
}
#[allow(non_snake_case)]
impl JumpFrames {
    /// 7A6AC0 取当前职业动作的起跳起帧。
    pub(crate) fn getJumpUpStartFrame(self) -> i32 {
        self.start
    }
    /// 7A6AD0 取当前职业动作的下落起帧。
    pub(crate) fn getJumpDownStartFrame(self) -> i32 {
        self.fall
    }
    /// 7A6AE0 取当前职业动作的落地起帧。
    pub(crate) fn getJumpLandStartFrame(self) -> i32 {
        self.landing
    }
}
pub trait CharacterJob {
    /// 每个职业必须声明专属状态枚举，禁止把职业状态编号写入公共分派。
    type State: crate::character::state::JobState;
    /// 各职业提供自己的攻击子状态及上下文，公共层不能解释某职业的私有字段。
    type AttackContext: Copy;
    /// 原 +798 的公共默认实现；职业可以在公共取消门控后追加自己的被动技能条件。
    fn set_cancel_availability(
        &self,
        state: &mut SkillAvailabilityState,
        requested: bool,
        access: &mut impl SkillAvailabilityAccess,
    ) -> Result<()> {
        state.set_common_cancel(requested, access)
    }
    /// 原 +680 在公共状态刷新后进入职业分支；没有额外规则的职业保持公共结果。
    fn refresh_skill_availability(
        &self,
        _state: &SkillAvailabilityState,
        _access: &mut impl SkillAvailabilityAccess,
    ) -> Result<()> {
        Ok(())
    }
    /// 对应原职业虚接口 +4E0/+4E4/+4E8，返回跳跃各阶段的主体帧。
    fn jump_frames(&self) -> JumpFrames;
    /// 对应原职业 +698/+69C，当前攻击可以继续时返回接受下一段输入的帧。
    fn combo_accept_frame(
        &self,
        context: Self::AttackContext,
        attack_index: i32,
    ) -> Result<Option<i32>>;
}

#[cfg(test)]
#[path = "../../../../tests/skill_architecture/jobs/mod.rs"]
mod phase6_jobs;
