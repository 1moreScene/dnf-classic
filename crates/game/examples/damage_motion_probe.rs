//! 原受击时间累计、规则与两个数值消费者的无窗口探针。
use anyhow::Result;
use dnf_game::combat::damage_motion::{
    DamageMotionBonusRules, DamageMotionBonusState, DamageMotionCategory, DamageMotionContext,
};
use dnf_pvf::{Archive, KeyMaterial, parameter::EtcParameterDocument};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::PathBuf,
};

#[derive(Deserialize)]
struct Operation {
    context: DamageMotionContext,
    current_motion: Option<DamageMotionCategory>,
    clocks: [i32; 3],
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Case {
    Archive {
        archive: PathBuf,
    },
    Rules {
        parameters: Vec<u8>,
    },
    State {
        state: DamageMotionBonusState,
        rules: DamageMotionBonusRules,
        operations: Vec<Operation>,
    },
}
/// 按位报告累计值与双精度 STUCK 返回，避免 JSON 十进制或 NaN 掩盖原写回点。
fn snapshot(
    state: &DamageMotionBonusState,
    context: DamageMotionContext,
    rules: &DamageMotionBonusRules,
    clock_calls: usize,
) -> Value {
    json!({"previous_category":state.previous_category,"previous_time_bits":state.previous_time_ms.to_bits(),
        "weighted_bits":state.weighted_time_ms.map(f32::to_bits),"idle_bits":state.idle_time_ms.map(f32::to_bits),
        "stuck_bits":state.stuck_bonus(context,&rules.stuck).to_bits(),"hit_recovery":state.hit_recovery_bonus(context,&rules.hit_recovery),"clock_calls":clock_calls})
}
/// 文件声明与纯运行时用例共用生产模块，环境只提供原本体计时器的有序读值。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Result<Vec<Value>> = cases
        .into_iter()
        .map(|case| match case {
            Case::Archive { archive } => Ok(serde_json::to_value(DamageMotionBonusRules::load(
                &Archive::open(archive, &KeyMaterial::default())?,
            )?)?),
            Case::Rules { parameters } => Ok(serde_json::to_value(
                DamageMotionBonusRules::from_document(&EtcParameterDocument::parse(&parameters)?)?,
            )?),
            Case::State {
                mut state,
                rules,
                operations,
            } => {
                let mut output = Vec::new();
                for operation in operations {
                    let mut clock_calls = 0;
                    state.update(operation.current_motion, operation.context, &rules, || {
                        let value = operation.clocks[clock_calls];
                        clock_calls += 1;
                        value
                    })?;
                    output.push(snapshot(&state, operation.context, &rules, clock_calls));
                }
                Ok(Value::Array(output))
            }
        })
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
