//! 561320、561D49 炫纹被动封印使用技能窗口自己的槽位和两帧图标。
use super::*;
use crate::{font::Font, game_ui::GameUi};
use dnf_pvf::ui::Document;

/// 依次封印和解封同一个技能，以去掉标记的正式图标和原图逐像素核对两帧，保留等级数字。
#[test]
fn battle_mage_chaser_seal_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    GameUi::mount(&mut assets)?;
    assets.mount("battle-mage-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut actor = PlayerCharacter::load_job(&assets.pvf, 3, [300., 230., 0.], 0, 0, 60, 3)?;
    actor.install_skills(&assets.pvf, &[[5, 1]])?;
    let slot = u8::try_from(
        actor
            .runtime
            .skill_input
            .entries
            .iter()
            .position(|s| *s == Some(5))
            .context("缺少无属性炫纹槽")?,
    )?;
    let mut scene = Scene::from_document(
        "seal",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    let point = [310, 202];
    scene.panel_skill_slot(&mut assets, slot, point)?;
    let index = *scene.skill_slots.keys().next().context("未登记炫纹图标")?;
    let mut retained = Canvas::desktop()?;
    let mut previous = None;
    for (i, sealed) in [false, true, false].into_iter().enumerate() {
        if i > 0 {
            assert!(scene.toggle_skill_command(&mut actor, slot, 5)?);
        }
        scene.update_skill_slots(&mut actor)?;
        assert_eq!(actor.runtime.skills.skills[&5].sealed, sealed);
        assert!(!actor.runtime.skills.skills[&5].command_blocked);
        let mut full = Canvas::desktop()?;
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        scene.render(&mut assets, &mut font, &mut full)?;
        assert_eq!((full.width, full.height), (854, 480));
        assert!(retained.pixels == full.pixels);
        if let Some(old) = previous {
            assert!(old != full.pixels, "封印前后没有像素变化");
        }
        previous = Some(full.pixels);
        let mut actual = Canvas::desktop()?;
        scene.draw_skill_slot(index, &mut assets, &mut font, &mut actual)?;
        assert_eq!(
            scene
                .skill_slots
                .get_mut(&index)
                .unwrap()
                .icon
                .as_mut()
                .context("缺少炫纹图标")?
                .function_seal
                .take(),
            Some(sealed)
        );
        let mut expected = Canvas::desktop()?;
        scene.draw_skill_slot(index, &mut assets, &mut font, &mut expected)?;
        let marker = assets.sprite("interface/passive_sealing.img", i32::from(sealed))?;
        expected.sprite(&marker, point[0], point[1]);
        assert!(actual.pixels == expected.pixels);
    }
    Ok(())
}
