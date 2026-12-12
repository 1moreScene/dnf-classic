//! Python 驱动同一公共 ANI 命中消费者，独立比较原三维框算法。
use anyhow::Result;
use dnf_game::collision::{CollisionBox, intersect_animation_boxes};
use serde::Deserialize;
use std::io::{self, Read};
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Case {
    Boxes {
        left: CollisionBox,
        right: CollisionBox,
    },
    Animation {
        attack: Vec<[i32; 6]>,
        attacker_position: [i32; 3],
        attacker_facing_right: bool,
        damage: Vec<[i32; 6]>,
        target_position: [i32; 3],
        target_facing_right: bool,
    },
}
/// 批量输出首个交集或无命中，不加载窗口、动画贴图或网络。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Vec<_> = cases
        .into_iter()
        .map(|case| match case {
            Case::Boxes { left, right } => left.intersection(right),
            Case::Animation {
                attack,
                attacker_position,
                attacker_facing_right,
                damage,
                target_position,
                target_facing_right,
            } => intersect_animation_boxes(
                &attack,
                attacker_position,
                attacker_facing_right,
                &damage,
                target_position,
                target_facing_right,
            ),
        })
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
