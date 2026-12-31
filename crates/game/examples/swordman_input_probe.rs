//! 鬼剑士玩家上挑指令块的独立边界探针；生产实现通过 PlayerSkillControl 接入实际技能和 MP。
use anyhow::Result;
use dnf_game::{
    character::{
        StateRequestQueue, actions::CommonActionControl, movement::MovementDirection,
        skill_control::PlayerSkillInput, skill_use::SkillUseOptions,
    },
    jobs::swordman::{CNSwordman, state::SwordmanAttackState},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    control: CommonActionControl,
    attack_state: SwordmanAttackState,
    direction: Option<MovementDirection>,
    allowed: bool,
    queue: StateRequestQueue,
}
struct Input {
    direction: Option<MovementDirection>,
    allowed: bool,
    calls: Vec<Value>,
}
impl PlayerSkillInput for Input {
    /// 只替代已独立全函数验证的技能管理器边界，职业门控和请求参数由实际代码执行。
    fn match_skill(&mut self, index: i32) -> Result<Option<MovementDirection>> {
        self.calls.push(json!(["match", index]));
        Ok(self.direction)
    }
    /// 记录原使用入口的全部三个选项，不在探针中判断职业分支。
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
/// 批量比较实际入队状态、优先级覆盖及调用顺序，不把此边界比较当作 MP/冷却端到端验收。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let job = CNSwordman::new();
    let mut output = Vec::new();
    for mut case in cases {
        let mut input = Input {
            direction: case.direction,
            allowed: case.allowed,
            calls: Vec::new(),
        };
        job.checkExecutableSkill_UpperSlash(
            &case.control,
            case.attack_state,
            &mut input,
            &mut case.queue,
        )?;
        output.push(json!({"queue":case.queue,"calls":input.calls}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
