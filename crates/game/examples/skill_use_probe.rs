//! 公共技能入口无窗口探针；环境只提供库存、时钟、通知及附加效果接口。
use anyhow::Result;
use dnf_game::{
    character::skill_use::{
        SkillItemStack, SkillUseEnvironment, SkillUseFailure, SkillUseNotification,
        SkillUseOptions, SkillUseState,
    },
    combat::mp::MpEnvironment,
    skill::{CNRDSkill, SkillDataTables},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Skill {
    data: SkillDataTables,
    level: i32,
    command_advantage: bool,
}
#[derive(Deserialize)]
struct Case {
    index: i32,
    skill: Option<Skill>,
    state: SkillUseState,
    options: SkillUseOptions,
    environment: Value,
}
struct Environment {
    data: Value,
    calls: Vec<Value>,
    cost_index: usize,
    cool_index: usize,
}
impl Environment {
    /// 缺省值仅用于探针环境，不定义游戏运行时参数。
    fn flag(&self, key: &str) -> bool {
        self.data[key].as_bool().unwrap_or(false)
    }
    /// 读取测试环境明确给出的整数。
    fn integer(&self, key: &str) -> i32 {
        self.data[key].as_i64().unwrap_or(0) as i32
    }
    /// 测试回调可在两次读取之间改变成本或冷却，最后值继续保持。
    fn next(&self, key: &str, index: usize) -> i32 {
        let values = self.data[key].as_array().expect("probe sequence");
        values[index.min(values.len() - 1)]
            .as_i64()
            .expect("probe integer") as i32
    }
}
impl MpEnvironment for Environment {
    /// 原控制权接口。
    fn is_controlled(&mut self) -> bool {
        self.calls.push(json!(["controlled"]));
        self.flag("controlled")
    }
    /// 探针入口不会发起控制端 MP 请求。
    fn is_dead(&mut self) -> bool {
        unreachable!("skill use does not request MP")
    }
    /// 探针入口不会重新钳制 MP 上限。
    fn getMpMax(&mut self) -> i32 {
        unreachable!("skill use does not clamp MP")
    }
    /// 实际 MP 写入仍通过减少保护门。
    fn decrease_timer_active(&mut self) -> bool {
        self.calls.push(json!(["timer_active"]));
        self.flag("mp_timer_active")
    }
    /// 原 MP 减少计时器。
    fn decrease_timer_elapsed_ms(&mut self) -> i32 {
        self.calls.push(json!(["timer_elapsed"]));
        self.integer("mp_timer_elapsed")
    }
    /// 此入口不会启动延迟同步。
    fn actor_elapsed_ms(&mut self) -> i32 {
        unreachable!("skill use resets MP synchronization")
    }
    /// 此入口使用技能消息携带 MP。
    fn send_mp(&mut self, _: i32) -> Result<()> {
        unreachable!("skill use sends USE_SKILL")
    }
}
impl SkillUseEnvironment for Environment {
    /// 原联赛环境门。
    fn league_restrictions_apply(&mut self) -> bool {
        self.calls.push(json!(["league"]));
        self.flag("league")
    }
    /// 原 AI 虚接口，保留重复查询。
    fn is_ai(&mut self) -> bool {
        self.calls.push(json!(["ai"]));
        self.flag("ai")
    }
    /// 原模式保护整数。
    fn game_mode(&mut self) -> i32 {
        self.calls.push(json!(["mode"]));
        self.integer("mode")
    }
    /// 原场景子编号是字段读取。
    fn mode_four_submode(&mut self) -> i32 {
        self.integer("submode")
    }
    /// 原本地对象比较是全局指针读取。
    fn is_local_player(&mut self) -> bool {
        self.flag("local")
    }
    /// 原职业虚接口。
    fn job(&mut self) -> i32 {
        self.calls.push(json!(["job"]));
        self.integer("job")
    }
    /// 时钟消费者另有原完整函数测试，此处提供其可变环境结果。
    fn is_in_cool_time(&mut self, _: &CNRDSkill) -> bool {
        self.calls.push(json!(["cooling"]));
        self.flag("cooling")
    }
    /// 数值消费者另有原完整函数测试，此处检查入口是否重新计算。
    fn mp_cost(&mut self, _: &CNRDSkill) -> Result<i32> {
        let value = self.next("costs", self.cost_index);
        self.cost_index += 1;
        self.calls.push(json!(["cost", value]));
        Ok(value)
    }
    /// 原库存减少保护已启动门。
    fn item_timer_started(&mut self) -> bool {
        self.calls.push(json!(["item_started"]));
        self.flag("item_timer_started")
    }
    /// 原库存减少计时器。
    fn item_timer_elapsed_ms(&mut self) -> i32 {
        self.calls.push(json!(["item_elapsed"]));
        self.integer("item_timer_elapsed")
    }
    /// 原技能物品需求接口边界。
    fn item_requirements(&mut self, _: &CNRDSkill) -> Result<Vec<(i32, i32)>> {
        self.calls.push(json!(["requirements"]));
        Ok(serde_json::from_value(self.data["requirements"].clone())?)
    }
    /// 物品解析保持调用顺序，测试身份编号与脚本编号一致。
    fn resolve_item(&mut self, item: i32) -> Result<i32> {
        self.calls.push(json!(["resolve", item]));
        Ok(item)
    }
    /// 提供原首个栈的数量，保留无栈与数量不足两种情况。
    fn find_item(&mut self, item: i32) -> Option<SkillItemStack> {
        self.calls.push(json!(["find", item]));
        serde_json::from_value(self.data["inventory"][item.to_string()].clone()).ok()
    }
    /// 原库存批量提交接口。
    fn consume_item_stacks(&mut self, stacks: &[(i32, u32)]) -> Result<bool> {
        self.calls.push(json!(["consume", stacks]));
        Ok(self.flag("transaction"))
    }
    /// 只记录原提示类型，不在测试写入翻译文本。
    fn show_failure_message(&mut self, failure: SkillUseFailure) {
        self.calls.push(json!(["message", failure]));
    }
    /// 原 ALERT_1 声音消费者。
    fn play_alert(&mut self) {
        self.calls.push(json!(["alert"]));
    }
    /// 原冷却失败虚接口。
    fn signal_cool_time_failure(&mut self) {
        self.calls.push(json!(["cool_fail"]));
    }
    /// 原 MP/物品失败虚接口。
    fn signal_mp_or_item_failure(&mut self) {
        self.calls.push(json!(["mp_fail"]));
    }
    /// 原引导对象查询。
    fn low_mp_guide_stage(&mut self) -> i32 {
        self.calls.push(json!(["guide_stage"]));
        self.integer("guide_stage")
    }
    /// 原 MP 引导消费者。
    fn show_low_mp_guide(&mut self) {
        self.calls.push(json!(["guide"]));
    }
    /// 原失败反馈消费者。
    fn startCantUseSkillWarning(&mut self) {
        self.calls.push(json!(["failed"]));
    }
    /// 原消耗统计。
    fn record_mp_consumption(&mut self, cost: i32) {
        self.calls.push(json!(["mp_used", cost]));
    }
    /// 事件可改变 MP，验证后续消息读取实时值。
    fn skill_use_event(&mut self, slot: usize, skill: i32, level: i32, state: &mut SkillUseState) {
        if self.data["event_slots"]
            .as_array()
            .is_some_and(|slots| slots.contains(&json!(slot)))
        {
            self.calls.push(json!(["event", slot, skill, level]));
            state.mp.value = state.mp.value.wrapping_add(self.integer("event_mp_delta"));
        }
    }
    /// 原对等消息按发送时的实际状态记录。
    fn send_skill_use(&mut self, notification: SkillUseNotification) -> Result<()> {
        self.calls.push(json!(["peer", notification]));
        Ok(())
    }
    /// 原频道冷却读取，发送前后可不同。
    fn local_skill_cool_time(&mut self, _: &CNRDSkill) -> Result<i32> {
        let value = self.next("cool_times", self.cool_index);
        self.cool_index += 1;
        self.calls.push(json!(["cool_time", value]));
        Ok(value)
    }
    /// 原频道时钟。
    fn channel_time(&mut self) -> i32 {
        self.calls.push(json!(["channel_time"]));
        self.integer("channel_time")
    }
    /// 原频道消息只保留低位字段。
    fn send_channel_skill_use(&mut self, skill: u8, cool_time: u16, time: u16) -> Result<()> {
        self.calls.push(json!(["channel", skill, cool_time, time]));
        Ok(())
    }
    /// 原发送后的诊断读取。
    fn trace_channel_skill_use(&mut self, skill: i32, cool_time: i32) {
        self.calls.push(json!(["trace", skill, cool_time]));
    }
}
/// 批量驱动实际公共入口，返回最终状态与所有环境调用的实际顺序。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for mut case in cases {
        let skill = case.skill.map(|input| {
            let mut skill = CNRDSkill::new(case.index, input.data);
            skill.level = input.level;
            skill.command_advantage = input.command_advantage;
            skill
        });
        let mut environment = Environment {
            data: case.environment,
            calls: Vec::new(),
            cost_index: 0,
            cool_index: 0,
        };
        let accepted =
            case.state
                .try_use_skill(case.index, skill.as_ref(), case.options, &mut environment)?;
        output.push(json!({"accepted": accepted, "state": case.state, "calls": environment.calls}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
