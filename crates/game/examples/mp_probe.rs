//! 原 MP 请求、实际写入和通知顺序的无窗口比较入口。
use anyhow::Result;
use dnf_game::combat::mp::{MpEnvironment, MpState};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Environment {
    controlled: bool,
    dead: bool,
    maximum_mp: Vec<i32>,
    timer_active: bool,
    timer_elapsed_ms: Vec<i32>,
    actor_elapsed_ms: i32,
    timer_active_after_send: Option<bool>,
    #[serde(skip)]
    max_index: usize,
    #[serde(skip)]
    clock_index: usize,
    #[serde(skip)]
    calls: Vec<serde_json::Value>,
}
impl MpEnvironment for Environment {
    /// 保留控制权短路。
    fn is_controlled(&mut self) -> bool {
        self.calls.push(serde_json::json!(["controlled"]));
        self.controlled
    }
    /// 死亡查询只在控制对象路径执行。
    fn is_dead(&mut self) -> bool {
        self.calls.push(serde_json::json!(["dead"]));
        self.dead
    }
    /// 最大值每次读取均记录，不将原第二次读取优化成旧快照。
    fn getMpMax(&mut self) -> i32 {
        self.calls.push(serde_json::json!(["maximum"]));
        let value = self.maximum_mp[self.max_index.min(self.maximum_mp.len() - 1)];
        self.max_index += 1;
        value
    }
    /// 原实际写入会再次查询活动位。
    fn decrease_timer_active(&mut self) -> bool {
        self.calls.push(serde_json::json!(["timer_active"]));
        self.timer_active
    }
    /// 保留两次保护检查之间的原时钟读取位置。
    fn decrease_timer_elapsed_ms(&mut self) -> i32 {
        self.calls.push(serde_json::json!(["timer_elapsed"]));
        let value = self.timer_elapsed_ms[self.clock_index.min(self.timer_elapsed_ms.len() - 1)];
        self.clock_index += 1;
        value
    }
    /// 首次修改才读取对象时钟。
    fn actor_elapsed_ms(&mut self) -> i32 {
        self.calls.push(serde_json::json!(["actor_elapsed"]));
        self.actor_elapsed_ms
    }
    /// 测试回调可改变实时活动位以验证通知发生在实际写入之前。
    fn send_mp(&mut self, value: i32) -> Result<()> {
        self.calls.push(serde_json::json!(["send", value]));
        if let Some(active) = self.timer_active_after_send {
            self.timer_active = active;
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Request {
        value: i32,
        immediate: bool,
    },
    Assign {
        value: i32,
        reset_synchronization: bool,
    },
    Flush {
        now_ms: i32,
    },
}
#[derive(Deserialize)]
struct Case {
    state: MpState,
    environment: Environment,
    operations: Vec<Operation>,
}
/// 同一 MP 状态跨多次请求，直接输出实际值、同步时间及有序外部调用。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output:Result<Vec<_>>=cases.into_iter().map(|mut case| {
        let mut trace=Vec::new();
        for operation in case.operations {
            match operation {
                Operation::Request{value,immediate}=>{case.state.sendSetMpPacket(value,immediate,&mut case.environment)?;},
                Operation::Assign{value,reset_synchronization}=>{case.state.assign(value,reset_synchronization,&mut case.environment);},
                Operation::Flush{now_ms}=>{case.environment.actor_elapsed_ms=now_ms;case.state.flush(&mut case.environment)?;},
            }
            trace.push(serde_json::json!({"state":case.state,"calls":std::mem::take(&mut case.environment.calls)}));
        }
        Ok(trace)
    }).collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
