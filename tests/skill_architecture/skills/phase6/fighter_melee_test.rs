//! 强制取消与单段打击，使用正式状态、角色命中与通知消费者。
use crate::{
    character::{StateRequest, movement::MovementDirection, state::CharacterState},
    collision::CollisionBox,
    combat::{character_hit::HitCharacter, hit_receive::HitCallback, target_kind::TargetKind},
    jobs::{fighter::FighterState, player::PlayerCharacter},
};
use anyhow::{Context, Result};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;

const OWNER: [u16; 2] = [0x111, 7];
const VICTIM: [u16; 2] = [0x112, 8];

/// 真实技能表和 CHR。控制与观察席只能在各自已有的角色上应用通知。
fn actor(a: &Archive, growth: u8, learned: &[[u8; 2]], local: bool) -> Result<PlayerCharacter> {
    let mut actor = PlayerCharacter::load_job(a, 1, [400., 300., 0.], 0, 0, 60, growth)?;
    actor.runtime.network_identity = Some(OWNER);
    actor.runtime.controlling = local;
    actor.runtime.physics.locally_controlled = local;
    actor.skill_environment.controlling = local;
    actor.runtime.resources.facing = MovementDirection::Right;
    actor.objects.install_scene(OWNER, !local, [].into());
    actor.install_skills(a, learned)?;
    actor.update(0, &Default::default(), None)?;
    Ok(actor)
}

/// 仅提交状态，技能消耗另从实际快捷键采样。
fn enter(actor: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    actor.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 格斗家主动技能按配对被动单独开放。受理上勾拳时前踢不能再扣费。
#[test]
fn fighter_melee_command_priority() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    // sample_devices 同帧只识别最靠前的按下沿。首格不可用不会改选次格。
    for (upper, kick, slots, expected) in [
        (0, 0, [46, 5], None),
        (0, 1, [46, 5], Some(FighterState::SingleKick)),
        (1, 0, [46, 5], None),
        (1, 1, [46, 5], Some(FighterState::SingleKick)),
        (1, 0, [5, 46], Some(FighterState::LiftUpper)),
        (0, 1, [5, 46], None),
        (1, 1, [5, 46], Some(FighterState::LiftUpper)),
    ] {
        let mut p = actor(&a, 0, &[[5, 1], [23, upper], [46, 1], [47, kick]], true)?;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[..2].copy_from_slice(&slots.map(Some));
        enter(&mut p, CharacterState::NormalAttack, &[0])?;
        assert_eq!(p.runtime.skills.skills[&5].enabled_for_state, upper > 0);
        assert_eq!(p.runtime.skills.skills[&46].enabled_for_state, kick > 0);
        let initial = p.usage.mp.value;
        let mut input = crate::input::BindingInputContext::default();
        for &key in &p.skill_environment.bindings.shortcuts[..2] {
            input.primary.set_key(key, true);
        }
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(10, &keys, None)?;
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state.job::<FighterState>(), expected);
        assert_eq!(p.usage.mp.value < initial, expected.is_some());
        for (id, state) in [(5, FighterState::LiftUpper), (46, FighterState::SingleKick)] {
            assert_eq!(
                p.runtime.skills.skills[&id].isInCoolTime(10),
                expected == Some(state)
            );
        }
    }
    Ok(())
}

/// 6DF654 比较打空、命中、多次命中和中途重入，命中反馈不得重复启动。
#[test]
fn fighter_melee_dash_layers_and_stuck() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let state = CharacterState::for_job(FighterState::DashPunch);
    for local in [true, false] {
        let mut p = actor(&a, 2, &[[80, 5]], local)?;
        assert!(enter(&mut p, state, &[80]).is_err());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        for start in [0, 20] {
            enter(&mut p, state, &[])?;
            assert_eq!(
                p.effects.animations.iter().filter(|e| e.attached).count(),
                2
            );
            p.hit_notification(HitCallback::Attacker, true)?;
            assert_eq!(
                p.effects.animations.iter().filter(|e| e.attached).count(),
                2
            );
            p.hit_notification(HitCallback::Attacker, false)?;
            assert_eq!(
                p.effects.animations.iter().filter(|e| e.attached).count(),
                3
            );
            p.update(start + 20, &Default::default(), None)?;
            let index = p
                .effects
                .animations
                .iter()
                .position(|e| e.attached && e.path.ends_with("dashpunchsub.ani"))
                .context("未挂接崩拳命中附层")?;
            let layer = &p.effects.animations[index].animation;
            let clock = layer.frame_start_ms + layer.frame_elapsed_ms();
            assert!(clock > 0);
            p.hit_notification(HitCallback::Attacker, false)?;
            let layer = &p.effects.animations[index].animation;
            assert_eq!(layer.frame_start_ms + layer.frame_elapsed_ms(), clock);
        }
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(p.effects.animations.iter().all(|e| !e.attached));
    }
    Ok(())
}

/// 6E0699 只有寸拳检查接触受体的防御，打空与重复目标都不能复制第一套图形。
#[test]
fn fighter_melee_close_defense_and_overlays() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = actor(&a, 2, &[[1, 1], [19, 1]], true)?;
    for state in [FighterState::ShoulderCharge, FighterState::ClosePunch] {
        enter(&mut p, CharacterState::for_job(state), &[])?;
        assert_eq!(p.body_checks_defense(), state == FighterState::ClosePunch);
    }
    for (stuck, count) in [(true, 0), (false, 1), (false, 1)] {
        p.body_hit_callback(
            HitCallback::Attacker,
            VICTIM,
            [410, 300, 0],
            CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]),
            stuck,
            Some(VICTIM[1]),
            false,
        )?;
        assert_eq!(p.body_contact_overlays().count(), count);
        assert_eq!(p.objects.effects.len(), count);
    }
    enter(&mut p, CharacterState::Standing, &[])?;
    assert!(!p.body_checks_defense());
    assert_eq!(p.body_contact_overlays().count(), 0);
    Ok(())
}

/// 6E2796 观察端先确认本次命中，手动更改来源、目标或持续时间不应污染有效通知。
#[test]
fn fighter_melee_neck_owner_and_late() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut local = actor(&a, 4, &[[81, 1]], true)?;
    let mut remote = actor(&a, 4, &[[81, 1]], false)?;
    let mut victim = actor(&a, 0, &[[5, 1]], false)?;
    let state = CharacterState::for_job(FighterState::PunchAfterReturn);
    let contact = |p: &mut PlayerCharacter, v: &mut PlayerCharacter| {
        p.neck_contact(
            VICTIM,
            [445, 300, 0],
            100,
            TargetKind::Boss,
            false,
            false,
            MovementDirection::Left,
            &mut v.runtime.damage,
        )
    };
    enter(&mut local, state, &[])?;
    contact(&mut local, &mut victim)?;
    let packet = SkillEffectPacket::<10>::decode_body(&local.objects.contact_messages[0].body)?;
    assert!(!local.receive_neck(packet));
    enter(&mut remote, state, &[])?;
    assert!(!remote.receive_neck(packet));
    contact(&mut remote, &mut victim)?;
    let mut wrong = packet;
    wrong.identity[1] += 1;
    assert!(!remote.receive_neck(wrong));
    for i in [0, 2, 7, 8] {
        let mut bad = packet;
        bad.data[i] ^= 1;
        assert!(!remote.receive_neck(bad));
    }
    assert!(remote.body_hold(VICTIM).is_none());
    assert!(remote.receive_neck(packet));
    assert!(!remote.receive_neck(packet));
    let until = u16::from_le_bytes([packet.data[8], packet.data[9]]);
    remote.update(i32::from(until), &Default::default(), None)?;
    assert!(!remote.receive_neck(packet));
    assert!(remote.body_hold(VICTIM).is_none());
    assert_eq!(victim.runtime.damage.physical_vulnerability(0), 0.);
    Ok(())
}
