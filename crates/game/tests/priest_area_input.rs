//! 从真实角色快捷栏和指令进入恶魔之手与升天阵，覆盖取消窗口及出手前死亡。
use anyhow::{Context, Result};
use dnf_game::{
    character::{
        StateRequest, input::LogicalKey, movement::MovementDirection, state::CharacterState,
    },
    input::BindingInputContext,
    jobs::{player::PlayerCharacter, priest::CNPriest},
};
use dnf_pvf::Archive;

/// 从现用资源建立圣职者，不绕过状态允许或角色仲裁。
fn actor(a: &Archive, id: u8, growth: u8, cancel: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], 0, 0, 60, growth)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.objects.install_scene(owner, false, [].into());
    let mut skills = vec![[id, 5]];
    if cancel {
        let key = CNPriest::cancel_passive(i32::from(id)).context("遗漏强制")?;
        skills.push([key.try_into()?, 1]);
    }
    p.install_skills(a, &skills)?;
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries
        .iter()
        .position(|s| *s == Some(i32::from(id)))
        .context("未登记主动技能")?;
    entries.swap(0, slot);
    p.runtime.resources.facing = MovementDirection::Right;
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 采样逻辑键和第一格快捷键。每帧都走本机输入和通知，保留按键的先后顺序。
fn step(
    p: &mut PlayerCharacter,
    d: &mut BindingInputContext,
    now: i32,
    key: Option<LogicalKey>,
    shortcut: bool,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    d.primary.current_scan_codes.clear();
    if let Some(k) = key {
        d.primary.set_key(b.keys[&(k as i32)].key, true);
    }
    d.primary.set_key(b.shortcuts[0], shortcut);
    let held = b.sample(d, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 下右 Z 和下上 Z 分别命中两个技能，准备中死亡不能再产生 15h。
#[test]
fn priest_area_commands_and_death() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, second) in [(64, LogicalKey::Right), (99, LogicalKey::Up)] {
        let mut p = actor(&a, id, 0, false)?;
        let mut d = BindingInputContext::default();
        let before = p.usage.mp.value;
        for (i, k) in [LogicalKey::Down, second, LogicalKey::Skill]
            .into_iter()
            .enumerate()
        {
            step(&mut p, &mut d, 20 + 40 * i as i32, Some(k), false)?;
            step(&mut p, &mut d, 40 + 40 * i as i32, None, false)?;
        }
        assert_eq!(
            p.runtime.casting.context("指令未进入施法")?.skill,
            i32::from(id)
        );
        assert!(p.usage.mp.value < before);
        assert!(p.runtime.skills.skills[&i32::from(id)].is_in_cool_time(120));
        p.receive_state(&StateRequest {
            state: CharacterState::Dead,
            arguments: vec![0],
            priority: 3,
            sent: true,
        })?;
        step(&mut p, &mut d, 1000, None, false)?;
        assert!(p.objects.instances.is_empty());
        assert!(p.runtime.casting.is_none());
    }
    Ok(())
}

/// 正常未转职恶魔之手不取消普攻。驱魔师学习 102 前后对同一按键的处理不同。
#[test]
fn priest_area_normal_attack_cancel() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, growth, learned) in [(64, 0, false), (99, 3, false), (99, 3, true)] {
        let mut p = actor(&a, id, growth, learned)?;
        let mut d = BindingInputContext::default();
        step(&mut p, &mut d, 1, Some(LogicalKey::Attack), false)?;
        step(&mut p, &mut d, 11, None, false)?;
        assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        step(&mut p, &mut d, 21, None, true)?;
        if learned {
            assert_eq!(
                p.runtime.casting.context("强制未衔接升天阵")?.skill,
                i32::from(id)
            );
        } else {
            assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
            assert!(!p.runtime.skills.skills[&i32::from(id)].is_in_cool_time(21));
        }
    }
    Ok(())
}

/// 同一 24003 的前后两段攻击交给角色异常入口。提高 L2 覆盖成功分支，控制端独占判定，远端仅消费 0E。
#[test]
fn priest_area_hold_status() -> Result<()> {
    use dnf_game::{
        character::active_status::{ActiveStatus, ActiveStatusSource},
        skill::{SkillDataSource, SkillModification},
    };
    use dnf_protocol::peer::ActiveStatusPacket;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = actor(&a, 64, 0, false)?;
    p.skill_environment.modifier.slots[9]
        .appendage
        .push(SkillModification {
            job: 4,
            skill: 64,
            index: 2,
            operation: 0,
            amount: 1000,
            source: SkillDataSource::LevelInfo,
            mode: 3,
        });
    let mut d = BindingInputContext::default();
    step(&mut p, &mut d, 10, None, true)?;
    for now in (20..2000).step_by(10) {
        step(&mut p, &mut d, now, None, false)?;
        if !p.objects.instances.is_empty() {
            break;
        }
    }
    p.objects.publish_creations(0, &mut vec![])?;
    let o = p.objects.instances.first().context("恶魔之手未出手")?;
    let source = ActiveStatusSource {
        identity: Some(o.network_identity().context("缺少创建编号")?),
        parent: p.runtime.network_identity,
        ..ActiveStatusSource::character(&p.runtime)?
    };
    let now = p.runtime.resources.now_ms;
    let age = o.animation.as_ref().context("缺少主体")?.frame_time_ms(5);
    let level = p.runtime.skills.skills[&64]
        .level_data(3, 5, None)
        .try_into()?;
    let mut local = PlayerCharacter::load_job(&a, 0, [400., 300., 0.], 0, 0, level, 0)?;
    let mut remote = PlayerCharacter::load_job(&a, 0, [400., 300., 0.], 0, 0, level, 0)?;
    for (target, control) in [(&mut local, true), (&mut remote, false)] {
        target.runtime.network_identity = Some([0x111, 22]);
        target.runtime.controlling = control;
        target.runtime.physics.locally_controlled = control;
        target.update(0, &Default::default(), None)?;
        target
            .runtime
            .apply_attack_statuses(o.attack.as_ref().unwrap(), source)?;
        assert!(!target.runtime.has_active_status(ActiveStatus::Hold));
        assert!(target.runtime.resources.statuses.outgoing.is_empty());
    }
    p.objects.advance(now + age, p.runtime.position(), true)?;
    let impact = p.objects.instances[0].attack.as_ref().unwrap();
    local.runtime.apply_attack_statuses(impact, source)?;
    remote.runtime.apply_attack_statuses(impact, source)?;
    assert!(local.runtime.has_active_status(ActiveStatus::Hold));
    assert!(!remote.runtime.has_active_status(ActiveStatus::Hold));
    assert!(local.runtime.movement.direction_request_blocked);
    let out = &local.runtime.resources.statuses.outgoing;
    assert_eq!(out.len(), 1);
    let packet = ActiveStatusPacket::decode_body(&out[0].message()?.body)?;
    assert_eq!(packet.status, ActiveStatus::Hold as u8);
    assert_eq!(packet.parent, source.parent);
    assert_eq!(packet.source, source.identity);
    assert!(remote.runtime.receive_active_status(&packet, source)?);
    assert!(remote.runtime.movement.direction_request_blocked);
    assert!(remote.runtime.resources.statuses.outgoing.is_empty());
    local
        .runtime
        .remove_active_status(ActiveStatus::Hold, true)?;
    let end = &local.runtime.resources.statuses.outgoing[1];
    let end = ActiveStatusPacket::decode_body(&end.message()?.body)?;
    assert!(
        remote
            .runtime
            .receive_active_status(&end, Default::default())?
    );
    assert!(!local.runtime.movement.direction_request_blocked);
    assert!(!remote.runtime.movement.direction_request_blocked);
    Ok(())
}
