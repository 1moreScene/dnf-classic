//! 从设备采样到状态确认，检查保存的发动组和失效时机。
use super::*;
use crate::character::input::CharacterInputBindings;
use dnf_protocol::options::KeyMap;

/// 两排快捷键和改键后的原版指令都只允许本次发动组延长准备。
#[test]
fn swordman_original_hold() -> Result<()> {
    let a = crate::test_archive()?;
    for (id, action, last) in [
        (1, State::Guard, LogicalKey::Attack),
        (65, State::HopSmash, LogicalKey::Skill),
    ] {
        for (bank, command, paused) in [
            (0, false, false),
            (6, false, false),
            (0, true, false),
            (6, false, true),
        ] {
            let mut results = vec![];
            for (held, substitute) in [(false, false), (false, true), (true, false)] {
                let mut p =
                    PlayerCharacter::load_job(&a, 0, [350., 225., 0.], Katana.index(), 0, 60, 1)?;
                p.runtime.network_identity = Some([0x111, 23]);
                p.install_skills(&a, &[[id as u8, 1]])?;
                let mut map = KeyMap::default();
                if command {
                    map.0.swap(4, 6);
                }
                p.skill_environment.bindings = CharacterInputBindings::configured(&map, true);
                let target = Action::for_job(action);
                let list = &mut p.runtime.skill_input.entries;
                let pos = list.iter().position(|entry| *entry == Some(id)).unwrap();
                list.swap(pos, usize::from(dnf_protocol::skill::QUICK_SLOTS[bank]));
                let bindings = &p.skill_environment.bindings;
                let shortcut = bindings.shortcuts[bank];
                let terminal = bindings.keys[&(last as i32)].key;
                let down = bindings.keys[&(LogicalKey::Down as i32)].key;
                let right = bindings.keys[&(LogicalKey::Right as i32)].key;
                let (key, other) = if command {
                    (terminal, shortcut)
                } else {
                    (shortcut, terminal)
                };
                assert_ne!(key, other);
                let mut device = crate::input::BindingInputContext::default();
                let mut started = false;
                let mut transition = None;
                let first = if command { 90 } else { 10 };
                for now in (10..=2000).step_by(10) {
                    // guard.skl 为下、下、攻击。hopsmash.skl 为右、下、技能。
                    device
                        .primary
                        .set_key(down, command && (now == 50 || id == 1 && now == 10));
                    device
                        .primary
                        .set_key(right, command && id == 65 && now == 10);
                    device.primary.set_key(
                        key,
                        now >= first && (now < first + 40 || held && now < 1400),
                    );
                    device
                        .primary
                        .set_key(other, substitute && (first + 40..1400).contains(&now));
                    let keys =
                        p.skill_environment
                            .bindings
                            .sample(&mut device, &mut p.runtime, true);
                    p.update(now, &keys, None)?;
                    if let Some(q) = p.runtime.pending_request() {
                        if started
                            && (id == 1 && q.state == Action::Standing
                                || id == 65 && q.state == target && q.arguments.first() == Some(&1))
                        {
                            transition = Some((now, q.arguments.clone()));
                        }
                        if q.state == target {
                            started = true;
                        }
                    }
                    p.apply_local_notifications()?;
                    if paused && now == first + 10 {
                        p.runtime.pause_for_hit(20)?;
                    }
                    if transition.is_some() {
                        break;
                    }
                }
                assert!(started, "id={id} bank={bank} command={command}");
                assert_eq!(p.usage.counted_skill_uses, 1);
                results.push(transition.context("未收到格挡结束或崩山击起跳")?);
            }
            assert_eq!(
                results[0], results[1],
                "id={id} bank={bank} command={command}"
            );
            assert!(results[0].0 < results[2].0);
            if id == 1 {
                assert!(results[0].0 >= 500);
                assert_eq!(results[2].0, 1400);
            } else {
                assert!(results[0].1[1] < 100);
                assert_eq!(results[2].1, [1, 100]);
                if paused {
                    assert!(results[2].0 > 210);
                }
            }
        }
    }
    Ok(())
}

/// 请求被抢占、手动受击换段、自动受击及观察端不应混用上次按键。
#[test]
fn swordman_hold_interrupted() -> Result<()> {
    let a = crate::test_archive()?;
    let guard = Action::for_job(State::Guard);
    for (interrupted, automatic) in [(false, false), (true, false), (true, true)] {
        let mut p = PlayerCharacter::load_job(&a, 0, [350., 225., 0.], Katana.index(), 0, 60, 1)?;
        p.install_skills(&a, &[[1, 1]])?;
        let list = &mut p.runtime.skill_input.entries;
        let pos = list.iter().position(|entry| *entry == Some(1)).unwrap();
        list.swap(pos, 0);
        let mut device = crate::input::BindingInputContext::default();
        device
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(10, &keys, None)?;
        assert_eq!(p.runtime.queue.getSendState(), Some(guard));
        if interrupted {
            let (state, args) = if automatic {
                (guard, vec![1, 30, 0, 1])
            } else {
                (Action::Standing, vec![])
            };
            assert!(
                p.runtime
                    .queue
                    .addSetStatePacket(state, args, 2, true, false)
            );
        }
        p.apply_local_notifications()?;
        if !interrupted {
            enter(&mut p, guard, &[1, 30, 0, 1])?;
            enter(&mut p, guard, &[0, 0, 0, 1])?;
            assert_eq!(p.swordman_mut()?.techniques.charge_owner, Some(guard));
            enter(&mut p, Action::Standing, &[])?;
        }
        assert!(p.swordman_mut()?.techniques.charge_owner.is_none());
        p.runtime.controlling = false;
        enter(&mut p, guard, &[0, 0, 0, 1])?;
        p.update(700, &BTreeSet::new(), None)?;
        assert!(p.runtime.pending_request().is_none());
    }
    Ok(())
}

/// 组合末键沿用 B47150 的全按语义。未按键、资源不足、队列拒绝均不得登记新的发动组。
#[test]
fn swordman_hold_rejected() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&a, 0, [350., 225., 0.], Katana.index(), 0, 60, 1)?;
    p.install_skills(&a, &[[65, 1]])?;
    let bindings = &p.skill_environment.bindings;
    let [attack, skill] = [LogicalKey::Attack as i32, LogicalKey::Skill as i32];
    let pair = [
        bindings.keys[&attack].clone(),
        bindings.keys[&skill].clone(),
    ];
    let slots = [false; 12];
    assert!(!bindings.all_down(&[], &BTreeSet::from([attack, skill]), &slots));
    assert!(!bindings.all_down(&pair, &BTreeSet::from([attack]), &slots));
    assert!(bindings.all_down(&pair, &BTreeSet::from([attack, skill]), &slots));

    let entries = &mut p.runtime.skill_input.entries;
    let pos = entries.iter().position(|id| *id == Some(65)).unwrap();
    entries.swap(pos, 0);
    let mut device = crate::input::BindingInputContext::default();
    let mp = p.usage.mp.value;
    for now in [10, 20, 30, 40] {
        p.usage.mp.value = if now == 20 { 0 } else { mp };
        p.runtime.queue.setEnableChangeState(now != 40);
        device.primary.set_key(
            p.skill_environment.bindings.shortcuts[0],
            now == 20 || now == 40,
        );
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        assert!(p.swordman_mut()?.techniques.charge_owner.is_none());
        assert!(p.runtime.pending_request().is_none());
    }
    Ok(())
}
