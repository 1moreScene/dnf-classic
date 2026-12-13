//! 原自动恢复入口的无窗口比较；记录外部调用并逐位输出两种单精度余额。
use anyhow::Result;
use dnf_game::character::{
    attributes::AttributeValue,
    regeneration::{RegenerationEnvironment, RegenerationState},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Rate {
    base: i32,
    multiplier: f32,
}
impl Rate {
    /// 使用生产属性 getter，不在探针复制属性倍率公式。
    fn integer(&self) -> i32 {
        AttributeValue {
            base: self.base,
            multiplier: self.multiplier,
        }
        .integer()
    }
}
#[derive(Deserialize)]
struct Environment {
    pvp: bool,
    ai: bool,
    match_ms: i32,
    recovery_ms: Vec<i32>,
    mode: i32,
    scale: f64,
    hp_rate: Rate,
    mp_rate: Rate,
    mp_after_hp: Option<i32>,
    #[serde(skip)]
    clock_index: usize,
    #[serde(skip)]
    calls: Vec<Value>,
}
#[derive(Deserialize)]
struct Case {
    state: RegenerationState,
    environment: Environment,
    hp: i32,
    mp: i32,
}
impl RegenerationEnvironment for Case {
    /// 原 PVP 先行门。
    fn is_pvp(&mut self) -> bool {
        self.environment.calls.push(json!(["pvp"]));
        self.environment.pvp
    }
    /// 只在 PVP 查询 AI。
    fn is_ai(&mut self) -> bool {
        self.environment.calls.push(json!(["ai"]));
        self.environment.ai
    }
    /// 原两分钟边界使用比赛时钟。
    fn match_elapsed_ms(&mut self) -> i32 {
        self.environment.calls.push(json!(["match_clock"]));
        self.environment.match_ms
    }
    /// 两次原对象 +80 样本可不同。
    fn recovery_elapsed_ms(&mut self) -> i32 {
        let env = &mut self.environment;
        env.calls.push(json!(["recovery_clock"]));
        let value = env.recovery_ms[env.clock_index.min(env.recovery_ms.len() - 1)];
        env.clock_index += 1;
        value
    }
    /// 原 HP 属性选择一次，内部 getter 继续走生产量化。
    fn hp_regeneration(&mut self) -> Result<i32> {
        self.environment.calls.push(json!(["attributes"]));
        Ok(self.environment.hp_rate.integer())
    }
    /// 原模式四跳过缩放。
    fn game_mode(&mut self) -> i32 {
        self.environment.mode
    }
    /// 原类别二缩放回调。
    fn hp_scale(&mut self) -> Result<f64> {
        self.environment.calls.push(json!(["scale"]));
        Ok(self.environment.scale)
    }
    /// 当前 HP 读取不预先回满。
    fn hp(&mut self) -> i32 {
        self.hp
    }
    /// 用回调修改 MP 属性，验证恢复入口没有提前缓存 MP。
    fn request_hp(&mut self, value: i32) -> Result<()> {
        self.environment.calls.push(json!(["hp_request", value]));
        if let Some(base) = self.environment.mp_after_hp {
            self.environment.mp_rate.base = base;
        }
        Ok(())
    }
    /// 原 HP 请求之后重新查询 MP 属性。
    fn mp_regeneration(&mut self) -> Result<i32> {
        self.environment.calls.push(json!(["attributes"]));
        Ok(self.environment.mp_rate.integer())
    }
    /// 当前 MP 由显式状态提供。
    fn mp(&mut self) -> i32 {
        self.mp
    }
    /// 原延迟请求边界。
    fn request_mp(&mut self, value: i32) -> Result<()> {
        self.environment.calls.push(json!(["mp_request", value]));
        Ok(())
    }
}
/// 同一批输入比较完整原入口与公共生产计算，不启动窗口或系统网络。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output:Result<Vec<_>>=cases.into_iter().map(|mut case| {
        let mut state=case.state;state.update(&mut case)?;
        Ok(json!({"previous_ms":state.previous_ms,"hp_bits":state.hp_fraction.to_bits(),"mp_bits":state.mp_fraction.to_bits(),"calls":case.environment.calls}))
    }).collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
