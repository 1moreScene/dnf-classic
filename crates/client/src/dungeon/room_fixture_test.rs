//! 共用真实地图、指定角色与攻击框定位，避免让其他用例依赖陨石测试。
use super::*;
use dnf_game::character::{action_entry::ActionEntryEnvironment, motion_player::AttackSelection};
pub(super) use super::benchmark_room::{setup_monsters, swordman_details, LORIEN, ASTRAY_THIEF};

/// 使用真实登记的入口、普通怪物和确定性房间种子，避免以抽取次数作为通过条件。
pub(super) fn setup(assets: &mut Assets, draw: u32) -> Result<(DungeonScene, ActiveCharacter)> {
    setup_monsters(assets, draw, 1, LORIEN)
}

/// 以真实普攻第一段的攻击框对齐受击位置，供怪物和 APC 共用。
pub(super) fn place_attack(assets: &Assets, active: &mut ActiveCharacter, [x, y]: [i32; 2]) -> Result<()> {
    use dnf_game::character::{action_entry::ActionMotion, movement::MovementDirection};
    let r = &mut active.player.runtime;
    let resources = &mut r.resources;
    resources.facing = MovementDirection::Right;
    let handle = resources.load_attack(&assets.pvf, AttackSelection::Normal(0))?;
    resources.install_attack_info(handle)?;
    let motions = &mut resources.motions;
    let key = motions
        .body_motion(ActionMotion::NormalAttack, 0)
        .context("normal motion")?;
    motions.setCurrentAnimation(Some(key))?;
    let frames = motions.getCurrentAnimation().unwrap().1.clip.frames.len();
    let mut placed = false;
    for i in 0..frames {
        motions.seek_frame(i.try_into()?, 0)?;
        motions.advance(0)?;
        if let Some([dx, dy, _, w, d, _]) = motions.current_attack_boxes().first().copied() {
            r.physics.axes[0].position = (x - dx - w / 2) as f32;
            r.physics.axes[1].position = (y - dy - d / 2) as f32;
            placed = true;
            break;
        }
    }
    assert!(placed);
    r.attack_enabled = true;
    Ok(())
}
