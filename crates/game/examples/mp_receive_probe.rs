//! 原 MP 接收公共消费者比较：读取完整正文，校验实际对象身份，写入技能共用 MP。
use anyhow::Result;
use dnf_game::{
    combat::mp::{MpEnvironment, MpState},
    jobs::swordman::runtime::SwordmanCharacter,
};
use dnf_protocol::peer::MpPacket;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Environment {
    controlled: bool,
    dead: bool,
    maximum_mp: Vec<i32>,
    timer_active: bool,
    timer_elapsed_ms: Vec<i32>,
    actor_elapsed_ms: i32,
    #[serde(skip)]
    index: usize,
    #[serde(skip)]
    calls: Vec<Value>,
}
impl MpEnvironment for Environment {
    /// 原接收不读取控制权，若误接请求路径则会出现在轨迹中。
    fn is_controlled(&mut self) -> bool {
        self.calls.push(json!(["controlled"]));
        self.controlled
    }
    /// 原接收不读取死亡门。
    fn is_dead(&mut self) -> bool {
        self.calls.push(json!(["dead"]));
        self.dead
    }
    /// 原接收不钳制最大值。
    fn maximum_mp(&mut self) -> i32 {
        self.calls.push(json!(["maximum"]));
        self.maximum_mp[0]
    }
    /// 实际写入保留 MP 减少保护。
    fn decrease_timer_active(&mut self) -> bool {
        self.calls.push(json!(["timer_active"]));
        self.timer_active
    }
    /// 相同/增加值也保留原计时器查询次序。
    fn decrease_timer_elapsed_ms(&mut self) -> i32 {
        self.calls.push(json!(["timer_elapsed"]));
        let value = self.timer_elapsed_ms[self.index.min(self.timer_elapsed_ms.len() - 1)];
        self.index += 1;
        value
    }
    /// 原接收不创建新的待同步起点。
    fn actor_elapsed_ms(&mut self) -> i32 {
        self.calls.push(json!(["actor_elapsed"]));
        self.actor_elapsed_ms
    }
    /// 原接收不会回送通知。
    fn send_mp(&mut self, value: i32) -> Result<()> {
        self.calls.push(json!(["send", value]));
        Ok(())
    }
}
#[derive(Deserialize)]
struct Case {
    identity: [u16; 2],
    packet: MpPacket,
    state: MpState,
    environment: Environment,
}
/// 多用例复用真实对象，公共接收写入其 SkillUseState.mp，而非独立测试状态副本。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let archive =
        dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
    let mut actor = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 0)?;
    let result: Vec<_> = cases
        .into_iter()
        .map(|mut case| {
            actor.runtime.network_identity = Some(case.identity);
            actor.runtime.controlling = case.environment.controlled;
            actor.runtime.hp.dead = case.environment.dead;
            actor.usage.mp = case.state;
            let packet =
                MpPacket::decode_body(&case.packet.encode_body()).expect("encoded MP body");
            let handled = actor
                .runtime
                .receive_mp(&packet, &mut actor.usage.mp, &mut case.environment)
                .is_ok();
            json!({"state":actor.usage.mp,"calls":case.environment.calls,"handled":handled})
        })
        .collect();
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
