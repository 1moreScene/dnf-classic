//! HP 公共存储与属性 getter 的原指令比较入口；不创建窗口。
use anyhow::{Result, ensure};
use dnf_game::character::{
    attributes::{AttributeValue, CharacterAttributes, declaration_storage},
    hp::{HpEnvironment, HpState},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Environment {
    maximum: Vec<i32>,
    #[serde(skip)]
    index: usize,
    #[serde(skip)]
    calls: Vec<Value>,
}
impl HpEnvironment for Environment {
    /// 保留原最大值重复查询及调用顺序。
    fn maximum_hp(&mut self) -> i32 {
        self.calls.push(json!(["maximum"]));
        let value = self.maximum[self.index.min(self.maximum.len() - 1)];
        self.index += 1;
        value
    }
    /// 记录钳制前减少量。
    fn hp_decreased(&mut self, amount: i32) {
        self.calls.push(json!(["decreased", amount]));
    }
    /// 原死亡标记首次变化才通知。
    fn became_dead(&mut self) {
        self.calls.push(json!(["dead"]));
    }
    /// 用一个真实槽位回调观察原装备遍历输出。
    fn hp_changed(&mut self, old: i32, new: i32) {
        self.calls
            .push(json!(["changed", old, new, old.wrapping_sub(new)]));
    }
}
#[derive(Deserialize)]
struct Operation {
    value: i32,
    reset_synchronization: bool,
}
#[derive(Deserialize)]
struct Case {
    state: HpState,
    environment: Environment,
    operations: Vec<Operation>,
}
#[derive(Deserialize)]
struct Input {
    #[serde(default)]
    runtime: bool,
    #[serde(default)]
    cases: Vec<Case>,
    #[serde(default)]
    scalars: Vec<f64>,
    #[serde(default)]
    getters: Vec<(i32, f32)>,
    #[serde(default)]
    paths: Vec<String>,
}
/// 同一状态跨次写入，脚本路径直接来自完整 PVF，不在探针中复制属性。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let input: Input = serde_json::from_str(&raw)?;
    let mut cases = Vec::new();
    for mut case in input.cases {
        ensure!(
            !case.environment.maximum.is_empty(),
            "maximum HP context missing"
        );
        let mut trace = Vec::new();
        for operation in case.operations {
            case.state.assign(
                operation.value,
                operation.reset_synchronization,
                &mut case.environment,
            );
            trace.push(
                json!({"state":case.state,"calls":std::mem::take(&mut case.environment.calls)}),
            );
        }
        cases.push(trace);
    }
    let mut sources = Vec::new();
    let mut runtime_trace = Vec::new();
    if input.runtime {
        let archive =
            dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
        let mut actor = dnf_game::jobs::swordman::runtime::SwordmanCharacter::load_initial(
            &archive, [0.0; 3], 0, 0,
        )?;
        runtime_trace.push(runtime_snapshot(&actor)?);
        actor.runtime.assign_hp(93, false);
        actor.runtime.attributes.set_multiplier("[hp max]", 2.0)?;
        actor.refresh_attributes()?;
        runtime_trace.push(runtime_snapshot(&actor)?);
        actor.runtime.attributes.set_multiplier("[hp max]", 0.25)?;
        actor.runtime.attributes.set_multiplier("[mp max]", 0.5)?;
        actor.refresh_attributes()?;
        runtime_trace.push(runtime_snapshot(&actor)?);
        actor.runtime.assign_hp(0, true);
        actor.runtime.assign_hp(45, true);
        actor.reload_initial_attributes(&archive)?;
        runtime_trace.push(runtime_snapshot(&actor)?);
        actor = dnf_game::jobs::swordman::runtime::SwordmanCharacter::load_initial(
            &archive, [0.0; 3], 0, 0,
        )?;
        runtime_trace.push(runtime_snapshot(&actor)?);
    }
    if !input.paths.is_empty() {
        let archive =
            dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
        for path in input.paths {
            let mut attributes = CharacterAttributes::load_initial(&archive, &path)?;
            let hp = dnf_game::character::hp::initial_hp(&attributes)?;
            let initial = attributes.clone();
            attributes.set_multiplier("[hp max]", 2.0)?;
            attributes.reset_values();
            let reset = attributes.clone();
            attributes.reload_initial(&archive, &path)?;
            sources.push(json!({"path":path,"attributes":initial,"hp":hp,"reset":reset,"reloaded":attributes}));
        }
    }
    println!(
        "{}",
        json!({"runtime":runtime_trace,"constructed":HpState::new(),"cases":cases,"scalars":input.scalars.into_iter().map(declaration_storage).collect::<Vec<_>>(),"getters":input.getters.into_iter().map(|(base,multiplier)|AttributeValue{base,multiplier}.integer()).collect::<Vec<_>>(),"sources":sources})
    );
    Ok(())
}

/// 只采样生产对象，常数九十三等属于显式测试刺激，不进入运行游戏默认值。
fn runtime_snapshot(actor: &dnf_game::jobs::swordman::runtime::SwordmanCharacter) -> Result<Value> {
    Ok(
        json!({"hp":actor.runtime.hp,"maximum_hp":actor.runtime.attributes.integer("[hp max]")?,"mp":actor.usage.mp.value,"maximum_mp":actor.skill_environment.maximum_mp,"dead_gate":actor.skill_environment.dead,"move_speed":actor.runtime.resources.attributes.movement_speed}),
    )
}
