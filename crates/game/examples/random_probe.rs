//! 公共确定性随机序列和伤害范围插值的无设备入口。
use anyhow::Result;
use dnf_game::random::{SeededRandom, interpolate_range, next_random, next_time_random};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(untagged)]
enum Case {
    TimeRandom {
        explicit: Option<u32>,
        global: u32,
        ticks: Vec<u32>,
        use_explicit: Vec<bool>,
    },
    Random {
        seed: Option<u32>,
        count: usize,
    },
    Interpolate {
        first: f32,
        last: f32,
        index: i32,
        steps: i32,
    },
}
/// 批量输出抽取结果、最终种子与双精度插值位模式，交给独立 x86 夹具逐位比较。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Vec<_> = cases
        .into_iter()
        .map(|case| match case {
            Case::TimeRandom {explicit,global,ticks,use_explicit}=>{
                let mut explicit=explicit.map(|seed|SeededRandom {seed});let mut global=SeededRandom {seed:global};let mut calls=0;
                let values:Vec<_>=use_explicit.into_iter().map(|use_explicit|next_time_random(if use_explicit {explicit.as_mut()} else {None},&mut global,&mut ||{let value=ticks[calls];calls+=1;value})).collect();
                serde_json::json!({"explicit":explicit.map(|value|value.seed),"global":global.seed,"values":values,"clock_calls":calls})
            },
            Case::Random { seed, count } => {
                let mut random = seed.map(|seed| SeededRandom { seed });
                let values: Vec<_> = (0..count).map(|_| next_random(random.as_mut())).collect();
                serde_json::json!({"seed":random.map(|random|random.seed),"values":values})
            }
            Case::Interpolate {
                first,
                last,
                index,
                steps,
            } => serde_json::json!({"bits":interpolate_range(first,last,index,steps).to_bits()}),
        })
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
