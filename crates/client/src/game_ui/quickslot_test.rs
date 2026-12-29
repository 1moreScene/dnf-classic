//! 使用真实的技能与底栏，对照耗蓝阈值、技能时钟和保留画布重绘。
use super::*;
use crate::game_ui::GameUi;
use dnf_game::character::skill_use::SkillUseEnvironment;
use dnf_pvf::ui::Document;

/// 封印只影响指令。按本次实际 MP 需求检查临界值，再从无限冷却切换到有限冷却。
#[test]
fn shortcut_mp_and_clock() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut player = PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 1)?;
    player.install_skills(&assets.pvf, &[[46, 1]])?;
    let entries = &mut player.runtime.skill_input.entries;
    let index = entries
        .iter()
        .position(|&s| s == Some(46))
        .context("上挑未安装")?;
    entries.swap(index, 0);
    player.runtime.toggle_skill_command(0, 46)?;
    let mut scene = Scene::from_document(
        "quickslot",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.build_skill_slots(&mut assets, true)?;
    player.skill_environment.skill_mp_multiplier = 2.;
    let cost = player
        .skill_environment
        .mp_cost(&player.runtime.skills.skills[&46])?;
    assert!(cost > 0);
    let mut retained = Canvas::desktop()?;
    for (mp, duration, now, disabled, text) in [
        (cost - 1, 0, 0, true, None),
        (cost, 0, 0, false, None),
        (cost, -1, 0, true, None),
        (cost, 180000, 0, true, Some("180")),
        (cost, 180000, 179001, true, Some("0.9")),
        (cost, 180000, 179999, true, Some("0.1")),
        (cost - 1, 180000, 180000, true, None),
        (cost, 180000, 180450, false, None),
    ] {
        player.usage.mp.value = mp;
        player.runtime.resources.now_ms = now;
        player
            .runtime
            .skills
            .skills
            .get_mut(&46)
            .unwrap()
            .set_cool_time(duration, 0);
        scene.update_skill_slots(&mut player)?;
        let icon = scene
            .skill_slots
            .values()
            .next()
            .unwrap()
            .icon
            .as_ref()
            .unwrap();
        assert!(icon.command_blocked);
        assert_eq!(icon.disabled.is_some(), disabled);
        assert_eq!(countdown(icon.remaining_ms).as_deref(), text);
        assert_eq!(player.usage.mp.value, mp);
        assert!(player.skill_environment.outputs.is_empty());
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        let mut full = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut full)?;
        assert!(full.pixels == retained.pixels, "读秒残留 {duration} {now}");
    }
    Ok(())
}
