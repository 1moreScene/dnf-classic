//! 实际活动角色组合的无窗口输入回放；只有此验证入口使用 JSON，不以动画名称推导状态。
use anyhow::Result;
use dnf_game::jobs::swordman::runtime::SwordmanCharacter;
use dnf_pvf::{Archive, KeyMaterial};
use serde::Deserialize;
use std::io::{self, Read};
#[derive(Deserialize)]
struct Operation {
    now_ms: i32,
    held: Vec<i32>,
}
/// 每步执行真实输入、物理、技能消耗及本地接收边界，导出实际字段供 Python 验证。
fn main() -> Result<()> {
    let archive = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let operations: Vec<Operation> = serde_json::from_str(&raw)?;
    let mut actor = SwordmanCharacter::load_initial(&archive, [474., 234., 0.], 0, 0)?;
    let mut output = Vec::new();
    for operation in operations {
        actor.update(
            operation.now_ms,
            &operation.held.into_iter().collect(),
            None,
        )?;
        actor.apply_local_notifications()?;
        let base = &actor.runtime;
        output.push(serde_json::json!({"now_ms":operation.now_ms,"state":base.action.state.native_code(),"phase":base.action.jump_phase.native_code(),
            "position":base.physics.axes.map(|axis|axis.position),"velocity":base.physics.axes.map(|axis|axis.velocity),"directions":base.movement.directions,
            "facing":base.resources.facing,"motion":base.resources.motions.current_path(),"frame":base.resources.motions.motion_snapshot().map(|motion|motion.frame),
            "attack_index":base.action.attack_index,"jump_attack_count":base.action.jump_attack_count,"attack_state":actor.attack_state_code(),
            "mp":actor.usage.mp.value,"z_cooling":base.skills.skills[&46].is_in_cool_time(operation.now_ms),"z_cool_end":base.skills.skills[&46].cool_time_end_ms,
            "damage":base.resources.motions.attack.damage,"damage_bonus":base.resources.motions.attack.damage_bonus,"lift_up":base.resources.motions.attack.lift_up,
            "upper_effects":actor.effects.animations.iter().map(|effect|serde_json::json!({"attached":effect.attached,"frame":effect.animation.frame,"scale":effect.scale})).collect::<Vec<_>>(),
            "super_armor":actor.runtime.hit_damage_type()==1}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
