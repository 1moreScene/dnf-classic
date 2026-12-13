//! 原控制端 HP 请求的无窗口比较入口，输入只提供外部控制权、最大值和时钟。
use anyhow::Result;
use dnf_game::character::hp::{HpEnvironment, HpRequestEnvironment, HpState};
use dnf_protocol::peer::HpPacket;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Environment {
    maximum: Vec<i32>,
    controlling: bool,
    overkill_eligible: bool,
    now_ms: i32,
    #[serde(skip)]
    index: usize,
    #[serde(skip)]
    calls: Vec<Value>,
}
impl HpEnvironment for Environment {
    /// 保留原最大值重复查询。
    fn maximum_hp(&mut self) -> i32 {
        self.calls.push(json!(["maximum"]));
        let value = self.maximum[self.index.min(self.maximum.len() - 1)];
        self.index += 1;
        value
    }
    /// 原减少通知使用钳制前差值。
    fn hp_decreased(&mut self, amount: i32) {
        self.calls.push(json!(["decreased", amount]));
    }
    /// 重复死亡不会重复触发。
    fn became_dead(&mut self) {
        self.calls.push(json!(["dead"]));
    }
    /// 一个明确装备槽位观察前后值。
    fn hp_changed(&mut self, old: i32, new: i32) {
        self.calls
            .push(json!(["changed", old, new, old.wrapping_sub(new)]));
    }
}
impl HpRequestEnvironment for Environment {
    /// 显式控制权门。
    fn controlling(&mut self) -> bool {
        self.controlling
    }
    /// 原独立保护门。
    fn overkill_protection_eligible(&mut self) -> bool {
        self.overkill_eligible
    }
    /// 观察原保护写入位置。
    fn fatal_overkill(&mut self) {
        self.calls.push(json!(["fatal_overkill"]));
    }
    /// 显式对象时钟。
    fn elapsed_ms(&mut self) -> i32 {
        self.now_ms
    }
    /// 此身份仅为隔离比较刺激。
    fn identity(&mut self) -> [u16; 2] {
        [37, 501]
    }
    /// 同时验证真实正文编码的可逆性。
    fn synchronize_hp(&mut self, packet: HpPacket) {
        assert_eq!(
            packet,
            HpPacket::decode_body(&packet.encode_body()).expect("encoded HP packet")
        );
        self.calls.push(json!([
            "synchronize",
            packet.identity[0],
            packet.identity[1],
            packet.requested,
            packet.decrease
        ]));
    }
}
#[derive(Deserialize)]
struct Operation {
    value: i32,
    immediate: bool,
    #[serde(default)]
    now_ms: Option<i32>,
    #[serde(default)]
    flush: bool,
}
#[derive(Deserialize)]
struct Case {
    state: HpState,
    environment: Environment,
    operations: Vec<Operation>,
}
/// 每条用例连续执行原请求，保持死亡门和等待同步字段。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut result = Vec::new();
    for mut case in cases {
        let mut trace = Vec::new();
        for operation in case.operations {
            if let Some(now) = operation.now_ms {
                case.environment.now_ms = now;
            }
            let accepted = if operation.flush {
                case.state.flush(&mut case.environment)
            } else {
                case.state
                    .request(operation.value, operation.immediate, &mut case.environment)
            };
            trace.push(json!({"accepted":accepted,"state":case.state,"calls":std::mem::take(&mut case.environment.calls)}));
        }
        result.push(trace);
    }
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
