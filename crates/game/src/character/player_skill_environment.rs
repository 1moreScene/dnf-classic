//! 本地玩家技能所有者；技能消耗、冷却与输入继续调用公共消费者，输出由传输和界面接入。
use super::{
    input::CharacterInputBindings,
    movement::MovementDirection,
    skill_use::{
        SkillItemStack, SkillUseEnvironment, SkillUseFailure, SkillUseNotification, SkillUseState,
    },
};
use crate::{
    combat::mp::MpEnvironment,
    input::KeyBinding,
    skill::{
        CNRDSkill, SkillModifierChain, SkillOwner,
        input::{SkillInputEnvironment, SkillShortcutBank},
    },
};
use anyhow::{Context, Result};
use dnf_protocol::peer::MpPacket;

#[derive(Clone, Debug)]
pub enum PlayerSkillOutput {
    Mp(MpPacket),
    Used(SkillUseNotification),
    Failed(SkillUseFailure),
    Alert,
    CoolTimeFailure,
    ResourceFailure,
    MpGuide,
    Channel {
        skill: u8,
        cool_time: u16,
        time: u16,
    },
}
pub struct PlayerSkillEnvironment {
    pub now_ms: i32,
    pub actor_elapsed_ms: i32,
    pub limit_control_start: Option<i32>,
    /// 场景注册的两段原对象标识，未注册时不能发送 MP 通知。
    pub network_identity: Option<[u16; 2]>,
    pub maximum_mp: i32,
    pub job: i32,
    pub controlling: bool,
    pub dead: bool,
    pub input_direction: MovementDirection,
    pub facing: MovementDirection,
    pub bindings: CharacterInputBindings,
    pub modifier: SkillModifierChain,
    pub weapon_multipliers: [f32; 4],
    pub skill_mp_multiplier: f32,
    pub cool_time_multiplier: f32,
    pub skill_maximum_levels: std::collections::BTreeMap<i32, i32>,
    pub consumed_mp: i32,
    pub outputs: Vec<PlayerSkillOutput>,
}
impl PlayerSkillEnvironment {
    /// 建立已求值的所有者参数引用，技能本身不能假定当前武器倍率。
    pub fn owner(&mut self) -> SkillOwner<'_> {
        SkillOwner {
            skill_mp_multiplier: self.skill_mp_multiplier,
            weapon_multipliers: self.weapon_multipliers,
            cool_time_multiplier: self.cool_time_multiplier,
            modifier: &mut self.modifier,
        }
    }
    /// 接收路径与界面消费者取得实际通知；发送成功不在此提前替代状态应用。
    pub fn drain_outputs(&mut self) -> Vec<PlayerSkillOutput> {
        std::mem::take(&mut self.outputs)
    }
}
impl crate::skill::SkillValueModifier for PlayerSkillEnvironment {
    /// 技能参数查询复用同一个所有者的完整修正链，不另建中性参数副本。
    fn modify(
        &mut self,
        value: i32,
        index: i32,
        source: crate::skill::SkillDataSource,
        skill: i32,
    ) -> i32 {
        self.modifier.modify(value, index, source, skill)
    }
}
impl MpEnvironment for PlayerSkillEnvironment {
    /// 保留当前角色控制权。
    fn is_controlled(&mut self) -> bool {
        self.controlling
    }
    /// 死亡门由实际角色状态提供。
    fn is_dead(&mut self) -> bool {
        self.dead
    }
    /// 最大 MP 来自角色属性。
    fn maximum_mp(&mut self) -> i32 {
        self.maximum_mp
    }
    /// 无 MP 减少保护效果的基础玩家上下文。
    fn decrease_timer_active(&mut self) -> bool {
        false
    }
    /// 保护计时器未激活时不会读取此值。
    fn decrease_timer_elapsed_ms(&mut self) -> i32 {
        0
    }
    /// 保存真实对象毫秒时钟。
    fn actor_elapsed_ms(&mut self) -> i32 {
        self.actor_elapsed_ms
    }
    /// 网络/本地接收层消费同一实际 MP 通知。
    fn send_mp(&mut self, value: i32) -> Result<()> {
        let identity = self
            .network_identity
            .context("MP request actor is not registered in scene")?;
        self.outputs
            .push(PlayerSkillOutput::Mp(MpPacket { identity, value }));
        Ok(())
    }
}
impl SkillUseEnvironment for PlayerSkillEnvironment {
    /// 基础动作验证采用普通 PvE 所有者，不开启联赛声明限制。
    fn league_restrictions_apply(&mut self) -> bool {
        false
    }
    /// 该环境只用于本地玩家，AI 脚本入口由独立所有者实现。
    fn is_ai(&mut self) -> bool {
        false
    }
    /// 模式来自同一公共技能修正上下文。
    fn game_mode(&mut self) -> i32 {
        self.modifier.mode
    }
    /// 当前环境没有模式四子场景。
    fn mode_four_submode(&mut self) -> i32 {
        0
    }
    /// 对象与本地角色身份在本环境一致。
    fn is_local_player(&mut self) -> bool {
        true
    }
    /// 职业编号由构造者读取所属 CHR 后提供。
    fn job(&mut self) -> i32 {
        self.job
    }
    /// 查询真正技能实例的冷却截止时刻。
    fn is_in_cool_time(&mut self, skill: &CNRDSkill) -> bool {
        skill.is_in_cool_time(self.now_ms)
    }
    /// MP 检查和实际扣除分别进入同一数值消费者。
    fn mp_cost(&mut self, skill: &CNRDSkill) -> Result<i32> {
        skill.mp_cost(-1, Some(&mut self.owner()))
    }
    /// 4EEC60 查询 4DD390 启动的 +30A0，不能把它合并进 MP 保护。
    fn item_timer_started(&mut self) -> bool {
        self.limit_control_start.is_some()
    }
    /// 未开启计时器时不把绝对时钟冒充已用时间。
    fn item_timer_elapsed_ms(&mut self) -> i32 {
        self.limit_control_start
            .map_or(0, |start| self.now_ms.wrapping_sub(start))
    }
    /// 从真实 SKL 参数求值物品需求，上挑原声明为空。
    fn item_requirements(&mut self, skill: &CNRDSkill) -> Result<Vec<(i32, i32)>> {
        let maximum = *self
            .skill_maximum_levels
            .get(&skill.index)
            .context("skill maximum level missing")?;
        skill.consume_items(skill.level, maximum, Some(&mut self.modifier))
    }
    /// 无物品需求的基础动作不经过库存物品解析。
    fn resolve_item(&mut self, _item: i32) -> Result<i32> {
        anyhow::bail!("item-requiring skills need an inventory owner")
    }
    /// 当前基础动作环境没有库存容器。
    fn find_item(&mut self, _item: i32) -> Option<SkillItemStack> {
        None
    }
    /// 不把未接入的库存事务伪装为消耗成功。
    fn consume_item_stacks(&mut self, _stacks: &[(i32, u32)]) -> Result<bool> {
        anyhow::bail!("inventory owner missing")
    }
    /// 失败类型交 UI 输出，不在执行器里补造本地化文本。
    fn show_failure_message(&mut self, failure: SkillUseFailure) {
        self.outputs.push(PlayerSkillOutput::Failed(failure));
    }
    /// 统一警告音请求。
    fn play_alert(&mut self) {
        self.outputs.push(PlayerSkillOutput::Alert);
    }
    /// 保留冷却失败反馈。
    fn signal_cool_time_failure(&mut self) {
        self.outputs.push(PlayerSkillOutput::CoolTimeFailure);
    }
    /// 保留 MP 或物品失败反馈。
    fn signal_mp_or_item_failure(&mut self) {
        self.outputs.push(PlayerSkillOutput::ResourceFailure);
    }
    /// 本环境没有低 MP 引导对象，沿用原不显示分支。
    fn low_mp_guide_stage(&mut self) -> i32 {
        -1
    }
    /// 保留显式引导通知接口。
    fn show_low_mp_guide(&mut self) {
        self.outputs.push(PlayerSkillOutput::MpGuide);
    }
    /// 未注册失败附加反馈的基础玩家不增加额外业务。
    fn finish_failed_use(&mut self) {}
    /// 非 AI 的 MP 消耗统计保存真实扣除值。
    fn record_mp_consumption(&mut self, cost: i32) {
        self.consumed_mp = self.consumed_mp.wrapping_add(cost);
    }
    /// 当前无技能使用观察者，后续装备及附加效果在自身容器注册。
    fn skill_use_event(
        &mut self,
        _slot: usize,
        _skill: i32,
        _level: i32,
        _state: &mut SkillUseState,
    ) {
    }
    /// 保留真实公共使用入口发出的最终等级、MP 和标志。
    fn send_skill_use(&mut self, notification: SkillUseNotification) -> Result<()> {
        self.outputs.push(PlayerSkillOutput::Used(notification));
        Ok(())
    }
    /// 发送及日志分别调用共同冷却求值，不能缓存第一次结果。
    fn local_skill_cool_time(&mut self, skill: &CNRDSkill) -> Result<i32> {
        skill.cool_time(-1, Some(&mut self.owner()))
    }
    /// 频道时间使用对象当前毫秒时钟的原截断边界。
    fn channel_time(&mut self) -> i32 {
        self.now_ms
    }
    /// 频道正文与对等技能通知分别保存，交各自传输消费者处理。
    fn send_channel_skill_use(&mut self, skill: u8, cool_time: u16, time: u16) -> Result<()> {
        self.outputs.push(PlayerSkillOutput::Channel {
            skill,
            cool_time,
            time,
        });
        Ok(())
    }
    /// 完整数值已由共同消费者求值，基础环境没有额外日志订阅者。
    fn trace_channel_skill_use(&mut self, _skill: i32, _cool_time: i32) {}
}
impl SkillInputEnvironment for PlayerSkillEnvironment {
    /// 当前管理器的玩家所有者存在。
    fn owner_present(&self) -> bool {
        true
    }
    /// 中性方向转换读取同一共享输入。
    fn owner_input_direction(&mut self) -> MovementDirection {
        self.input_direction
    }
    /// 当前真实水平朝向。
    fn owner_facing(&mut self) -> Result<MovementDirection> {
        Ok(self.facing)
    }
    /// 本环境不使用 AI 快捷键表。
    fn owner_is_ai(&mut self) -> bool {
        false
    }
    /// 逻辑键对应角色共同绑定，不把扫描码当作逻辑键。
    fn binding(&mut self, key: i32) -> Result<KeyBinding> {
        self.bindings
            .keys
            .get(&key)
            .cloned()
            .context("skill logical binding missing")
    }
    /// 与 HUD 共用原两排设置。玩家环境不读取 AI 的 FB5B50。
    fn shortcut_binding(&mut self, bank: SkillShortcutBank, index: usize) -> Result<KeyBinding> {
        let keys = &crate::skill::slots::SHORTCUT_KEYS;
        let row = match bank {
            SkillShortcutBank::Player => &keys[..6],
            SkillShortcutBank::Extended => &keys[6..],
            SkillShortcutBank::Ai => anyhow::bail!("AI binding on player"),
        };
        Ok(KeyBinding::keyboard(
            *row.get(index).context("invalid shortcut column")?,
        ))
    }
}
