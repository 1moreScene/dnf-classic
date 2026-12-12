//! 原公共命中方向和背击检查的无窗口探针。
use anyhow::Result;
use dnf_game::{
    attack::AttackInfo, character::movement::MovementDirection,
    combat::hit_direction::HitDirectionContext,
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};
#[derive(Deserialize)]
struct Case {
    direction: HitDirectionContext,
    target_facing: MovementDirection,
    weapon: bool,
    damage_bits: u32,
    absolute: i32,
    bonus: i32,
}
/// 使用真实攻击信息；浮点位模式允许检查 NaN 比较分支，不把其变成普通正伤害。
fn main() -> Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let cases: Vec<Case> = serde_json::from_str(&text)?;
    let out:Vec<_>=cases.into_iter().map(|case|{
        let attack=AttackInfo {weapon_damage_apply:case.weapon,damage:f32::from_bits(case.damage_bits),absolute_damage:case.absolute,damage_bonus:case.bonus,..AttackInfo::default()};
        json!({"direction":case.direction.direction(),"back":case.direction.is_back_attack(&attack,case.target_facing)})
    }).collect();
    println!("{}", serde_json::to_string(&out)?);
    Ok(())
}
