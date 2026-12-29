//! 从桌面按键映射经过角色逐帧仲裁到本机通知，不直接指定技能状态。
use super::*;
use crate::character::input::CharacterInputBindings;
use dnf_protocol::options::KeyMap;

/// 三段斩按住方向重按技能键，猛龙每次重新输入完整方向序列，交替左右转向。
fn replay(a: &Archive, kind: SwordmanWeapon, id: i32, mode: &str, count: usize) -> Result<()> {
    let mut p = player(a, kind, 7)?;
    let rapid = id == 72;
    let action = Action::for_job(if rapid {
        State::RapidMoveSlash
    } else {
        State::TripleSlash
    });
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 1,
            ..Default::default()
        });
    let mut map = KeyMap::default();
    if mode == "remap" {
        map.0.swap(4, 6);
    }
    let b = CharacterInputBindings::configured(&map, true);
    let key = |k: LogicalKey| b.keys[&(k as i32)].key;
    let [up, right, left, skill] = [
        LogicalKey::Up,
        LogicalKey::Right,
        LogicalKey::Left,
        LogicalKey::Skill,
    ]
    .map(key);
    let slot = if mode == "extended" { 216 } else { 0 };
    let shortcut = b.shortcuts[if slot == 216 { 6 } else { 0 }];
    p.skill_environment.bindings = b;
    let entries = &mut p.runtime.skill_input.entries;
    let pos = entries.iter().position(|i| *i == Some(id)).unwrap();
    entries.swap(pos, slot);
    let locked = matches!(mode, "locked" | "extended");
    if locked {
        assert_eq!(p.runtime.toggle_skill_command(slot as u8, id)?, Some(true));
    }
    let mut device = crate::input::BindingInputContext::default();
    let mut stages = vec![];
    let mut moves = 0;
    let mut materials = 0;
    let compare = std::env::var_os("DNF_MASTERY_COMPARE").is_some();
    for tick in 0..600 {
        let now = (tick + 1) * 10;
        let phase = tick % 8;
        let first = stages.is_empty();
        let use_slot = mode == "extended" || mode == "locked" && first;
        let forward = stages.len() % 2 == 0;
        let horizontal = !use_slot && if rapid { matches!(phase, 2 | 4) } else { true };
        let down = if mode == "hold" {
            tick >= 6
        } else {
            phase == 6
        };
        for (key, pressed) in [
            (up, !use_slot && rapid && phase == 0),
            (right, horizontal && forward),
            (left, horizontal && !forward),
            (skill, !use_slot && down),
            (shortcut, use_slot && down),
        ] {
            device.primary.set_key(key, pressed);
        }
        let held = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        let before = p.usage.mp.value;
        p.update(now, &held, None)?;
        if p.runtime.action.state == action {
            let r = &p.runtime;
            let s = &r.skills.skills[&id];
            for &handle in &s.command_bindings.commands {
                assert_eq!(
                    r.checker.commands[handle].enabled,
                    s.enabled_for_state && !locked
                );
            }
            if rapid && moves != stages.len() {
                assert!(!s.enabled_for_state);
            } else if compare && matches!(mode, "command" | "remap") {
                let frame = r.command_context(None).animation_frame;
                println!(
                    "follow_frame {:?}",
                    [
                        id,
                        stages.len() as i32 - 1,
                        count as i32,
                        frame,
                        i32::from(s.enabled_for_state)
                    ]
                );
            }
        }
        if let Some(q) = p.runtime.pending_request().filter(|q| q.state == action) {
            if rapid && q.arguments[0] == 1 {
                moves += 1;
                assert_eq!(before, p.usage.mp.value);
            } else {
                assert_eq!(q.arguments[0], if rapid { 0 } else { stages.len() as i32 });
                if !use_slot {
                    assert_eq!(q.arguments[1], i32::from(forward));
                }
                assert!(p.usage.mp.value < before);
                stages.push(now);
            }
        }
        if let Some(items) = p.skill_environment.inventory.take_request() {
            assert_eq!(items[0].id, 3037);
            materials += 1;
        }
        p.apply_local_notifications()?;
        if !stages.is_empty() && p.runtime.action.state != action {
            assert_eq!(p.runtime.action.state, Action::Standing);
            assert!(p.runtime.skills.skills[&id].is_in_cool_time(now));
            break;
        }
        assert!(!p.runtime.skills.skills[&id].is_in_cool_time(now));
    }
    assert_eq!(
        stages.len(),
        count,
        "{kind:?} skill={id} mode={mode} stages={stages:?}"
    );
    assert_eq!(moves, if rapid { count } else { 0 });
    assert_eq!(materials, usize::from(rapid));
    assert_eq!(p.runtime.action.state, Action::Standing);
    Ok(())
}

/// 78C706、78EEDE 允许接续时，镜像指令与快捷栏均可逐次发动，封印和长按不产生新指令。
#[test]
fn mastery_actions_triple_command() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (kind, mode, count) in [
        (ShortSword, "command", 3),
        (Katana, "remap", 5),
        (LightSword, "extended", 5),
        (ShortSword, "hold", 1),
        (ShortSword, "locked", 1),
    ] {
        replay(&a, kind, 8, mode, count)?;
    }
    Ok(())
}

/// 猛龙的每段准备只扣一次 MP，所有移动结束才冷却，短剑精通增加一段。
#[test]
fn mastery_actions_rapid_command() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (kind, mode, count) in [
        (Katana, "command", 4),
        (ShortSword, "remap", 5),
        (LightSword, "extended", 4),
        (ShortSword, "locked", 1),
    ] {
        replay(&a, kind, 72, mode, count)?;
    }
    Ok(())
}
