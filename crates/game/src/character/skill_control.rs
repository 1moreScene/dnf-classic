//! 玩家技能输入与公共使用入口的连接；指令、MP、物品和通知仍由既有公共消费者执行。
use super::movement::MovementDirection;
use super::skill_use::{SkillUseEnvironment, SkillUseOptions, SkillUseState};
use crate::{
    command::CNCommandChecker,
    skill::{
        SkillCollection,
        input::{SkillInputCollection, SkillInputEnvironment},
    },
};
use anyhow::Result;

pub trait PlayerSkillInput {
    /// 原技能管理器 56B360；查询可能先修改指令优惠标记，即使后续使用失败也不回滚。
    fn match_skill(&mut self, index: i32) -> Result<Option<MovementDirection>>;
    /// 玩家路径 +78C → 4D12B0 → 4EE9E0；AI 的额外脚本回调不属于此玩家接口。
    fn use_skill(&mut self, index: i32, options: SkillUseOptions) -> Result<bool>;
}

/// 公共动作在技能使用成功后读取参数，保留实际技能修正链和原调用顺序。
pub trait PlayerSkillValues {
    /// 原 562570；读取所属技能的静态参数，不在动作分支内补写数值。
    fn static_skill_data(&mut self, index: i32, column: i32) -> Result<i32>;
}

/// 同一角色实际持有的输入、技能和 MP 状态；没有 JSON 状态副本或探针依赖。
pub struct PlayerSkillControl<'a, E> {
    /// 职业 +78C 可在公共消耗与通知已经提交后取消本次动作。
    pub(crate) after_use: Option<&'a mut dyn FnMut(&SkillCollection, i32, &mut E) -> bool>,
    pub input: &'a mut SkillInputCollection,
    pub skills: &'a mut SkillCollection,
    pub checker: &'a CNCommandChecker,
    pub usage: &'a mut SkillUseState,
    pub environment: &'a mut E,
}
/// 施法类动作在使用成功后另行读取等级对应的施法时间。
pub trait CastingSkillValues: PlayerSkillValues {
    /// 562520 读取当前技能等级的施法时间。
    fn casting_time(&mut self, index: i32) -> Result<i32>;
}

impl<E: SkillInputEnvironment + SkillUseEnvironment + crate::skill::SkillValueModifier>
    CastingSkillValues for PlayerSkillControl<'_, E>
{
    /// 使用同一活动技能和角色装备修正。
    fn casting_time(&mut self, index: i32) -> Result<i32> {
        Ok(self
            .skills
            .skills
            .get(&index)
            .ok_or_else(|| anyhow::anyhow!("missing skill {index}"))?
            .casting_time(self.environment))
    }
}

impl<E: SkillInputEnvironment + SkillUseEnvironment + crate::skill::SkillValueModifier>
    PlayerSkillValues for PlayerSkillControl<'_, E>
{
    /// 已有技能实例经所有者统一修正；缺失实例不能回退到另一个技能。
    fn static_skill_data(&mut self, index: i32, column: i32) -> Result<i32> {
        let skill = self
            .skills
            .skills
            .get(&index)
            .ok_or_else(|| anyhow::anyhow!("skill {index} missing"))?;
        Ok(skill.static_data(column, Some(self.environment)))
    }
}
impl<E: SkillInputEnvironment + SkillUseEnvironment> PlayerSkillInput
    for PlayerSkillControl<'_, E>
{
    /// 查询真正的技能管理器和共同按键检查器，原调用不请求按键输出向量。
    fn match_skill(&mut self, index: i32) -> Result<Option<MovementDirection>> {
        self.input
            .match_skill(index, self.skills, self.checker, None, self.environment)
    }
    /// 执行真正的公共使用函数；此入口不提前启动由接收方负责的冷却时钟。
    fn use_skill(&mut self, index: i32, options: SkillUseOptions) -> Result<bool> {
        let used = self.usage.try_use_skill(
            index,
            self.skills.skills.get(&index),
            options,
            self.environment,
        )?;
        Ok(used && self.after_use.as_mut().is_none_or(|callback|
            callback(self.skills, index, self.environment)))
    }
}
