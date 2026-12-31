//! 对照真实塔参数、快捷栏检查和技能详情的用料标色，不改运行时材料映射。
use super::*;
use dnf_game::{character::skill_use::SkillUseEnvironment, jobs::player::PlayerCharacter};

/// 同一技能分别观察只持有普通无色或者只持有塔内材料时的提示与快捷栏资格。
#[test]
fn tower_material_info() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    a.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut a)?;
    a.equipment()?;
    let mut font = Font::new(a.font()?)?;
    for dungeon in [11000, 11001] {
        let script = dnf_pvf::town::dungeon::DungeonScript::load(&a.pvf, dungeon)?;
        let rates = dnf_pvf::parameter::TowerEqualization::load(&a.pvf, &script)?;
        for item in [3037u32, 6515] {
            let mut p = PlayerCharacter::load_job(&a.pvf, 1, [400., 230., 0.], 0, 0, 60, 2)?;
            p.install_skills(&a.pvf, &[[71, 1]])?;
            p.install_tower_skills(&a.pvf, &rates, &[])?;
            p.runtime.network_identity = Some([0x111, 7]);
            let slots = &mut p.runtime.skill_input.entries;
            let i = slots
                .iter()
                .position(|&id| id == Some(71))
                .context("武神强踢没有快捷栏")?;
            slots.swap(i, 0);
            p.skill_environment.network_identity = p.runtime.network_identity;
            p.runtime.controlling = true;
            p.runtime.physics.locally_controlled = true;
            let resolved = p.skill_environment.resolve_item(3037)?;
            assert_eq!(resolved, if dungeon == 11000 { 6515 } else { 3037 });
            let skill = &p.runtime.skills.skills[&71];
            let cost = p.skill_environment.item_requirements(skill)?;
            assert_eq!(cost, [(3037, 5)]);
            let icon = Preview {
                id: 71,
                levels: skill.levels(),
                command_blocked: skill.command_blocked,
                has_command: !skill.command_bindings.commands.is_empty(),
                context: 0,
            };
            let mut win = CNRDSkillInfoWindow::default();
            let raw_name = crate::game_ui::GameUi::item_definition_name(&a, 3037)?;
            let mut data = dnf_protocol::player::PlayerData::default();
            data.inventory.spaces.entry(0).or_default().insert(
                73,
                dnf_protocol::inventory::Item {
                    slot: 73,
                    id: item,
                    additional: 5,
                    ..Default::default()
                },
            );
            p.skill_environment.inventory.sync_items(&data.inventory);
            let status = p.shortcut_status(71, 0);
            win.inventory(&data);
            win.bind(&p.skill_environment, &p.runtime.skills, &p.usage.use_counts);
            let report = win.show(&a, &mut font, (icon, [380, 441]))?;
            let (_, _, color, _) = report
                .page
                .entries()
                .find(|(_, s, _, _)| s.contains(raw_name.as_str()))
                .context("详情未以原始材料编号取名")?;
            let accepted = p.usage.try_use_skill(
                71,
                p.runtime.skills.skills.get(&71),
                dnf_game::character::skill_use::SkillUseOptions::STANDARD,
                &mut p.skill_environment,
            )?;
            let debit = p.skill_environment.inventory.take_request().map(|rows| {
                rows.into_iter()
                    .map(|r| [r.id, r.amount])
                    .collect::<Vec<_>>()
            });
            assert_eq!(report.mode, 10);
            assert_eq!(
                status.reason,
                if item == resolved as u32 {
                    None
                } else {
                    Some("materials")
                }
            );
            assert_eq!(accepted, status.reason.is_none());
            assert_eq!(debit, accepted.then_some(vec![[item, 5]]));
            assert_eq!(color, if item == 3037 { HINT } else { RED });
        }
    }
    Ok(())
}

/// 说明页和快捷栏读取同一个角色、技能和模式，确认增加重火器精通时是否一致。
#[test]
fn phase11_mastery_mp() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    a.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut a)?;
    a.equipment()?;
    let mut font = Font::new(a.font()?)?;
    for job in [2, 5] {
        let mut win = CNRDSkillInfoWindow::default();
        for mastery in [0, 4, 0] {
            let mut p = PlayerCharacter::load_job(&a.pvf, job, [300., 300., 0.], 3, 0, 60, 2)?;
            let mut rows = vec![[36, 10]];
            if mastery > 0 {
                rows.push([21, mastery]);
            }
            p.install_skills(&a.pvf, &rows)?;
            p.runtime.network_identity = Some([0x111, 7]);
            p.skill_environment.network_identity = p.runtime.network_identity;
            p.runtime.controlling = true;
            p.update(0, &Default::default(), None)?;
            let s = &p.runtime.skills.skills[&36];
            let icon = Preview {
                id: 36,
                levels: s.levels(),
                command_blocked: s.command_blocked,
                has_command: !s.command_bindings.commands.is_empty(),
                context: 0,
            };
            assert_eq!(s.mp_cost(-1, None)?, 76);
            let status = p.shortcut_status(36, 0);
            win.bind(&p.skill_environment, &p.runtime.skills, &p.usage.use_counts);
            let report = win.show(&a, &mut font, (icon, [380, 441]))?;
            let text = report
                .page
                .entries()
                .find(|(_, s, _, _)| s.contains("MP "))
                .context("没有 MP 说明")?
                .1;
            let mut cold = CNRDSkillInfoWindow::default();
            cold.bind(&p.skill_environment, &p.runtime.skills, &p.usage.use_counts);
            let fresh = cold.show(&a, &mut font, (icon, [380, 441]))?;
            let cold_text = fresh
                .page
                .entries()
                .find(|(_, s, _, _)| s.contains("MP "))
                .context("新建详情没有 MP 说明")?
                .1;
            assert_eq!(cold_text, text);
            let old = p.usage.mp.value;
            let ok = p.usage.try_use_skill(
                36,
                p.runtime.skills.skills.get(&36),
                dnf_game::character::skill_use::SkillUseOptions::STANDARD,
                &mut p.skill_environment,
            )?;
            let debit = old - p.usage.mp.value;
            assert!(ok);
            assert_eq!(status.mp, debit);
            assert_eq!(debit, if mastery == 0 { 76 } else { 66 });
            assert_eq!(text, format!("MP {debit}"));
        }
    }
    Ok(())
}
