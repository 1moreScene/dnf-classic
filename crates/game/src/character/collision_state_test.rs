//! 使用正式职业初始化核对状态查询和命中框的职责分界。
use super::*;
use crate::jobs::player::PlayerCharacter;

/// 待机位在非状态零时无效。攻击和受击框互不覆盖，开关不改变普攻段号。
#[test]
fn attack_index_collision() -> Result<()> {
    let archive = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut player = PlayerCharacter::load_job(&archive, 0, [300., 300., 0.], 0, 0, 60, 0)?;
    let actor = &mut player.runtime;
    actor.action.waiting = true;
    actor.action.state = CharacterState::Standing;
    assert!(actor.action.isStay());
    actor.action.waiting = false;
    assert!(!actor.action.isStay());
    actor.action.waiting = true;
    actor.action.state = CharacterState::NormalAttack;
    assert!(!actor.action.isStay());
    actor.action.attack_index = 2;
    for (attack, damage) in [(true, false), (false, true), (false, false), (true, true)] {
        actor.setEnableAttackBox(attack);
        actor.setEnableDamageBox(damage);
        assert_eq!(actor.attack_enabled, attack);
        assert_eq!(actor.damage_box_active(), damage);
        assert_eq!(actor.action.getAttackIndex(), 2);
    }
    Ok(())
}

/// 身高覆盖不改变粒子宽度，失效后重取待机首帧。技能通知号与普攻段号分开读取。
#[test]
fn skill_index_and_waiting_height() -> Result<()> {
    let archive = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut player = PlayerCharacter::load_job(&archive, 0, [300., 300., 0.], 0, 0, 60, 0)?;
    let r = &mut player.runtime;
    let bounds = crate::passive_object::visibility::FrameBounds {
        left: 18, right: 22, top: 84, bottom: 0,
    };
    r.install_waiting_bounds(bounds);
    let width = r.idle_half_width;
    r.setObjectHeight(134);
    assert_eq!(crate::global::object::GetObjectHeight(r), 134);
    assert_eq!(r.idle_half_width, width);
    r.replace_bodies([]);
    assert_eq!(crate::global::object::GetObjectHeight(r), 134);
    r.install_waiting_bounds(bounds);
    assert_eq!(r.height, 84);
    r.action.attack_index = 2;
    assert_eq!(r.action.getCurrentSkillIndex(), -1);
    r.action.current_attack_skill = 67;
    assert_eq!(r.action.getCurrentSkillIndex(), 67);
    assert_eq!(r.action.getAttackIndex(), 2);
    Ok(())
}
