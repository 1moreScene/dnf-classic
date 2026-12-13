//! 原防御响应链的无窗口比较入口；附加效果回调是显式输入边界。
use anyhow::Result;
use dnf_game::{
    combat::defense_response::{DefenseAppendage, defense_response},
    jobs::swordman::defense::SwordmanDefense,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{self, Read},
    rc::Rc,
};
#[derive(Deserialize)]
struct Effect {
    active: bool,
    kind: i32,
    addition: i32,
}
#[derive(Deserialize)]
struct Case {
    protected: bool,
    armor: bool,
    swordman: SwordmanDefense,
    state: i32,
    effects: Vec<Option<Effect>>,
}
struct Appendage {
    index: usize,
    effect: Effect,
    calls: Rc<RefCell<Vec<Value>>>,
}
impl DefenseAppendage for Appendage {
    /// 活动查询本身属于可观察的原调用顺序。
    fn active(&self) -> bool {
        self.calls.borrow_mut().push(json!(["active", self.index]));
        self.effect.active
    }
    /// 后续效果必须收到前一效果修改后的同一百分比。
    fn receive_defense(&mut self, attacker: u32, percent: &mut i32) -> Result<i32> {
        self.calls
            .borrow_mut()
            .push(json!(["defense", self.index, attacker, *percent]));
        *percent = percent.wrapping_add(self.effect.addition);
        Ok(self.effect.kind)
    }
}
/// 执行公共链和职业覆盖，不在探针中重写防御优先级。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut result = Vec::new();
    for case in cases {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let mut effects: Vec<Option<Box<dyn DefenseAppendage>>> = case
            .effects
            .into_iter()
            .enumerate()
            .map(|(index, effect)| {
                effect.map(|effect| {
                    Box::new(Appendage {
                        index,
                        effect,
                        calls: calls.clone(),
                    }) as Box<dyn DefenseAppendage>
                })
            })
            .collect();
        let base = defense_response(case.protected, case.armor, 123, &mut effects)?;
        result
            .push(json!({"response":case.swordman.apply(base,case.state),"calls":*calls.borrow()}));
    }
    println!("{}", json!(result));
    Ok(())
}
