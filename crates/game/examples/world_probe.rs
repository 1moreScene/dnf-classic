//! Python 对照原地图通行消费者的无窗口入口。
use anyhow::Result;
use dnf_game::world::{CNRDMap, CollisionFootprint};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    map: CNRDMap,
    object: CollisionFootprint,
    other: Option<CollisionFootprint>,
}
/// 批量返回地图通行结果与可选的公共地面足迹相交结果。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let results: Vec<_> = cases
        .iter()
        .map(|case| {
            json!({
                "can_place": case.map.can_place(&case.object),
                "overlap": case.other.map(|other| case.object.overlaps(&other)),
            })
        })
        .collect();
    println!("{}", serde_json::to_string(&results)?);
    Ok(())
}
