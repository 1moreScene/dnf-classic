//! 公共后跳指令块的独立比较边界，游戏实现仍使用实际技能/MP 所有者。
use anyhow::Result;
use dnf_game::character::{
    StateRequestQueue,
    actions::CommonActionControl,
    movement::MovementDirection,
    skill_control::{PlayerSkillInput, PlayerSkillValues},
    skill_use::SkillUseOptions,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    control: CommonActionControl,
    direction: Option<MovementDirection>,
    allowed: bool,
    power: i32,
    queue: StateRequestQueue,
}
struct Input {
    direction: Option<MovementDirection>,
    allowed: bool,
    power: i32,
    calls: Vec<Value>,
}
impl PlayerSkillInput for Input {
    /// 记录外部已验证的技能匹配边界，门控和参数组装由公共实现执行。
    fn match_skill(&mut self, index: i32) -> Result<Option<MovementDirection>> {
        self.calls.push(json!(["match", index]));
        Ok(self.direction)
    }
    /// 记录原使用入口的三个选项及其返回，不替代公共分派。
    fn use_skill(&mut self, index: i32, options: SkillUseOptions) -> Result<bool> {
        self.calls.push(json!([
            "use",
            index,
            options.show_alerts,
            options.consume_mp,
            options.consume_items
        ]));
        Ok(self.allowed)
    }
}
impl PlayerSkillValues for Input {
    /// 参数边界返回测试所给修正值，并验证发生在消耗成功之后。
    fn static_skill_data(&mut self, index: i32, column: i32) -> Result<i32> {
        self.calls.push(json!(["static", index, column]));
        Ok(self.power)
    }
}
/// 批量输出真实请求队列和接口顺序，只有验证程序读取 JSON。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for mut case in cases {
        let mut input = Input {
            direction: case.direction,
            allowed: case.allowed,
            power: case.power,
            calls: Vec::new(),
        };
        case.control
            .process_back_step(&mut input, &mut case.queue)?;
        output.push(json!({"queue":case.queue,"calls":input.calls}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
