//! 格斗家 [command] 含 (BUFF) 的 16 项，逐一用真实快捷键经过技能使用与本地通知。
use crate::{
    character::state::CharacterState, input::BindingInputContext, jobs::player::PlayerCharacter,
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;
use std::collections::BTreeSet;

/// 首次按键和需要方向选人时的再次按键均走角色已绑定的技能栏。
fn frame(p: &mut PlayerCharacter, now: i32, press: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let bindings = &mut p.skill_environment.bindings;
    keys.primary.set_key(bindings.shortcuts[0], press);
    let held = bindings.sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 核对 05 请求类型、准备段、出手结果、头顶帧和下栏登记行，包括没有本人属性行的技能。
#[test]
fn fighter_status_buff_shortcuts() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let owner = [0x111, 7];
    let cases: &[(u8, i32, Option<i32>, &[i32])] = &[
        (0, 8, None, &[]),
        (2, 20, None, &[]),
        (1, 30, Some(2), &[]),
        (1, 31, Some(3), &[10, 30, 12]),
        (1, 36, Some(11), &[32]),
        (2, 37, Some(6), &[10, 0, 30]),
        (3, 38, Some(8), &[]),
        (2, 39, Some(10), &[15, 33]),
        (1, 40, None, &[]),
        (1, 42, None, &[]),
        (3, 43, Some(22), &[]),
        (3, 44, None, &[]),
        (4, 50, Some(25), &[]),
        (1, 69, None, &[]),
        (1, 79, None, &[]),
        (2, 91, Some(49), &[]),
    ];
    for &(growth, id, icon, rows) in cases {
        let mut p = PlayerCharacter::load_job(&archive, 1, [400., 230., 0.], 0, 0, 60, growth)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.objects.install_scene(owner, false, [].into());
        let mut learned = vec![[id as u8, 1]];
        if id == 69 {
            learned.push([8, 9]);
        }
        p.install_skills(&archive, &learned)?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 2,
                ..Default::default()
            });
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries
            .iter()
            .position(|e| *e == Some(id))
            .context("技能未登记")?;
        entries.swap(slot, 0);
        frame(&mut p, 0, false)?;
        frame(&mut p, 10, true)?;
        let state = if matches!(id, 8 | 30 | 31 | 36 | 40 | 42 | 69) {
            CharacterState::Casting
        } else {
            CharacterState::Buff
        };
        assert_eq!(p.runtime.action.state, state, "skill {id}");
        assert_eq!(p.runtime.status_changes(10).count(), 0, "skill {id}");
        let mut icons = BTreeSet::new();
        for now in (20..=3000).step_by(20) {
            let select = p.runtime.personal_cast().is_some();
            frame(&mut p, now, select)?;
            icons.extend(p.runtime.common_skills.visuals().filter_map(|v| v.icon));
        }
        assert_eq!(icons, icon.into_iter().collect(), "skill {id}");
        let actual = p
            .runtime
            .status_changes(3000)
            .map(|(row, left, skill)| {
                assert_eq!(skill, Some(id));
                assert!(left.is_some_and(|ms| ms > 0));
                row.kind
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, rows, "skill {id}");
        let c = &p.runtime.common_skills;
        match id {
            8 | 69 => assert!(p.fighter_illusions.cast.get().is_some()),
            30 => assert_eq!(p.runtime.resources.enchantments.len(), 1),
            31 | 36 => assert!(c.changes().count() >= rows.len()),
            40 | 42 => assert_eq!(p.objects.instances.len(), 1),
            44 => assert!(c.taunt.is_some()),
            91 => assert_eq!(p.muscle_shift_gauge().unwrap().stock, 1),
            _ => assert!(c.active(id), "skill {id}"),
        }
    }
    Ok(())
}
