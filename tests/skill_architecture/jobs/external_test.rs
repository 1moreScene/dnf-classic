//! 4E238A 真实创建和 11h 的一次性许可，抓取两类身份的原始参数。
use crate::{
    character::state::CharacterState,
    global::network::GetObjectId,
    jobs::{player::PlayerCharacter, swordman::state::SwordmanState},
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;

/// 只信任本席物件和本技能等级。拒绝错席、错加成、错编号和重复 11 后不得再次消耗。
#[test]
fn throw_owner_rejection_and_once() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, THROW_MASTERY, ThrowMasteryPacket};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let item = catalog.1.stackables[&6001]
        .projectile
        .as_deref()
        .context("missing disk")?;
    let mut sender = PlayerCharacter::load_initial(&a, [300., 200., 0.], 0, 0)?;
    let mut receiver = PlayerCharacter::load_initial(&a, [300., 200., 0.], 0, 0)?;
    for (p, control) in [(&mut sender, true), (&mut receiver, false)] {
        p.runtime.level = 60;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.install_skills(&a, &[[177, 1]])?;
        p.runtime.controlling = control;
        p.skill_environment.controlling = control;
        p.objects.remote = !control;
        p.runtime.action.state = CharacterState::NormalAttack;
        p.runtime.common_skills.cancel_requested = true;
        assert!(!p.can_throw_item());
        p.runtime.action.state = CharacterState::Standing;
        assert!(p.can_throw_item());
    }
    let mp = receiver.usage.mp.value;
    sender.use_throw(&a, item, 0, 400, false)?;
    let messages = sender.objects.take_messages();
    let create = messages
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing create")?;
    let packet = messages
        .iter()
        .find(|m| m.opcode == THROW_MASTERY)
        .context("missing mastery")?;
    let bonus = ThrowMasteryPacket::decode_body(&packet.body)?;
    receiver.use_throw(&a, item, 0, 400, true)?;
    assert!(!receiver.receive_throw(&a, &create.body, 1, 400)?);
    assert!(receiver.objects.instances.is_empty());
    assert!(receiver.receive_throw(&a, &create.body, 0, 400)?);
    assert!(!receiver.receive_throw(&a, &create.body, 0, 400)?);
    assert!(!receiver.receive_throw_bonus(ThrowMasteryPacket {
        bonus: bonus.bonus + 1,
        ..bonus
    })?);
    assert!(!receiver.receive_throw_bonus(ThrowMasteryPacket {
        identity: [bonus.identity[0], bonus.identity[1] ^ 1],
        ..bonus
    })?);
    assert!(receiver.receive_throw_bonus(bonus)?);
    assert!(!receiver.receive_throw_bonus(bonus)?);
    assert_eq!(receiver.usage.mp.value, mp);
    assert_eq!(
        sender.objects.instances[0]
            .attack
            .as_ref()
            .unwrap()
            .damage_bonus,
        receiver.objects.instances[0]
            .attack
            .as_ref()
            .unwrap()
            .damage_bonus
    );
    Ok(())
}

/// 05 裂波斩与嗜魂之手的阶段、列数、技能列与组合身份必须同时有效。
#[test]
fn grab_arguments_swordman() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let p = PlayerCharacter::load_initial(&a, [300., 200., 0.], 0, 0)?;
    let target = [0x111, 10000];
    let key = GetObjectId(target) as i32;
    for (state, args) in [
        (SwordmanState::VaneSlash, vec![1, key, 0, 0, 0]),
        (SwordmanState::BloodLust, vec![1, 31, key]),
    ] {
        let state = CharacterState::for_job(state).native_code() as u8;
        assert_eq!(p.peer_grab_request(state, &args), Some(target));
        assert_eq!(p.peer_grab_request(state, &args[1..]), None);
        let mut bad = args;
        bad[0] = 0;
        assert_eq!(p.peer_grab_request(state, &bad), None);
        if bad.len() == 3 {
            bad[0] = 1;
            bad[1] = 0;
            assert_eq!(p.peer_grab_request(state, &bad), None);
        }
    }
    Ok(())
}
