use super::*;
use crate::{
    character::{input::LogicalKey, state::CharacterState},
    input::BindingInputContext,
    jobs::{
        constants::{fighter, job},
        fighter::FighterState,
    },
};

/// 用本机角色的致死倒地进入状态 5，等到允许上报死亡才接收复活。
fn revived(a: &Archive, blast: &RevivalBlast, id: i32, divisor: i32) -> Result<PlayerCharacter> {
    let grow = if id == job::FIGHTER { 4 } else { 0 };
    let mut p = PlayerCharacter::load_job(a, id.try_into()?, [400., 300., 0.], 0, 0, 60, grow)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.objects.install_scene(owner, false, [].into());
    if id == job::FIGHTER {
        p.install_skills(a, &[[fighter::THROW.try_into()?, 1]])?;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[0] = Some(fighter::THROW);
    }
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    p.runtime.assign_hp(0, true);
    let mut fell = false;
    for now in (16..=4000).step_by(16) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        fell |= p.runtime.action.state == CharacterState::Damage;
        if p.runtime.death_report_due() {
            break;
        }
    }
    assert!(fell && p.runtime.death_report_due(), "job {id}");
    assert_eq!(p.runtime.action.state, CharacterState::Dead);
    assert!(!p.runtime.hit_enabled && !p.runtime.attack_enabled);
    p.revive(divisor)?;
    p.revival_blast(blast, 0, p.runtime.resources.now_ms)?;
    p.protect_mp(0x9c4)?; // 42B931 的复活保护
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(p.runtime.pending_request().is_none());
    assert!(!p.runtime.hp.dead && !p.skill_environment.dead);
    assert!(p.runtime.hit_enabled && p.runtime.attack_enabled);
    assert_eq!(
        p.runtime.hp.value,
        p.runtime.attributes.integer("[hp max]")? / divisor
    );
    assert_eq!(p.usage.mp.value, p.skill_environment.maximum_mp / divisor);
    Ok(p)
}

/// 逐帧采样实际绑定，走普通指令仲裁及本地状态通知。
fn input_frame(p: &mut PlayerCharacter, code: i32, down: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    keys.primary.set_key(code, down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(p.runtime.resources.now_ms + 16, &held, None)?;
    p.apply_local_notifications()
}

/// 复活保护期仍能立刻普攻、跳跃和双击方向跑步，不能依赖下一次受击重开指令。
#[test]
fn revival_first_basic_input() -> Result<()> {
    let a = crate::test_archive()?;
    let blast = RevivalBlast::load(&a)?;
    for (id, key, expected) in [
        (
            job::FIGHTER,
            LogicalKey::Attack,
            CharacterState::NormalAttack,
        ),
        (job::FIGHTER, LogicalKey::Jump, CharacterState::Jump),
        (job::FIGHTER, LogicalKey::Right, CharacterState::Running),
        (
            job::SWORDMAN,
            LogicalKey::Attack,
            CharacterState::NormalAttack,
        ),
        (job::GUNNER, LogicalKey::Jump, CharacterState::Jump),
        (job::MAGE, LogicalKey::Attack, CharacterState::NormalAttack),
        (job::PRIEST, LogicalKey::Jump, CharacterState::Jump),
        (
            job::AT_GUNNER,
            LogicalKey::Attack,
            CharacterState::NormalAttack,
        ),
    ] {
        for divisor in [1, 3] {
            let mut p = revived(&a, &blast, id, divisor)?;
            let code = p.skill_environment.bindings.keys[&(key as i32)].key;
            input_frame(&mut p, code, true)?;
            if expected == CharacterState::Running {
                input_frame(&mut p, code, false)?;
                input_frame(&mut p, code, true)?;
            }
            assert_eq!(
                p.runtime.action.state, expected,
                "job {id} divisor {divisor}"
            );
        }
    }
    Ok(())
}

/// 柔道家复活首帧直接按抛投快捷键，职业允许表也必须已经恢复。
#[test]
fn revival_first_grappler_shortcut() -> Result<()> {
    let a = crate::test_archive()?;
    let blast = RevivalBlast::load(&a)?;
    for divisor in [1, 3] {
        let mut p = revived(&a, &blast, job::FIGHTER, divisor)?;
        let code = p.skill_environment.bindings.shortcuts[0];
        input_frame(&mut p, code, true)?;
        assert_eq!(
            p.runtime.action.state,
            CharacterState::for_job(FighterState::TryGrab)
        );
    }
    Ok(())
}

/// 控制席发一次 15h，观察席收到 32 后才能按直接来源接受一次。两边的冲击波均跟随复活者。
#[test]
fn status_icon_revival_blast() -> Result<()> {
    let a = crate::test_archive()?;
    let blast = RevivalBlast::load(&a)?;
    let owner = [0x111, 11];
    let create = |remote| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&a, 0, [300., 300., 0.], 0, 0, 60, 0)?;
        p.runtime.network_identity = Some(owner);
        p.objects.install_scene(owner, remote, [].into());
        p.runtime.controlling = !remote;
        p.update(0, &Default::default(), None)?;
        p.runtime.physics.axes[2].position = 48.;
        Ok(p)
    };
    let mut local = create(false)?;
    let mut remote = create(true)?;
    local.revival_blast(&blast, 1, 0)?;
    let messages = local.objects.take_messages();
    assert_eq!(messages.len(), 1);
    let packet = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
    assert_eq!(
        (packet.owner, packet.index, packet.parameter),
        (Some(owner), 48001, 1)
    );
    assert_eq!(packet.position, [300, 300, 0]);
    assert_eq!(
        remote.receive_revival_blast(&blast, &packet, 1, 0)?,
        Some(false)
    );
    remote.revival_blast(&blast, 1, 0)?;
    assert!(remote.objects.instances.is_empty() && remote.objects.take_messages().is_empty());
    assert_eq!(
        remote.receive_revival_blast(&blast, &packet, 0, 0)?,
        Some(false)
    );
    assert_eq!(
        remote.receive_revival_blast(&blast, &packet, 1, 0)?,
        Some(true)
    );
    assert!(std::sync::Arc::ptr_eq(
        &local.objects.instances[0].definition,
        &remote.objects.instances[0].definition,
    ));
    assert_eq!(
        remote.receive_revival_blast(&blast, &packet, 1, 0)?,
        Some(false)
    );
    for p in [&mut local, &mut remote] {
        assert_eq!(p.runtime.position()[2], 0);
        p.objects.advance(10, [340, 330, 10], true)?;
        let wave = &p.objects.instances[0];
        assert_eq!(wave.network_identity(), Some(packet.identity));
        assert_eq!(wave.position(), [340, 330, 0]);
        assert_eq!(wave.attached.len(), 2);
        assert!(
            blast
                .animations()
                .eq(wave.attached.iter().map(|layer| layer.path.as_str()))
        );
        assert!(wave.attack_enabled);
        for t in [1999, 2000] {
            p.runtime.resources.now_ms = t;
            p.runtime.advance_defense_events(false)?;
            assert_eq!(p.runtime.damage_box_enabled, t == 2000);
        }
    }
    remote.revival_blast(&blast, 1, 2000)?;
    remote.leave_room_objects(2000)?;
    // dungeon/entry.rs 的换房顺序先退出职业动作，再在新房放置时重建物件表。
    remote.objects.reset_for_room();
    assert!(!remote.objects.awaiting_revival_blast);
    Ok(())
}
