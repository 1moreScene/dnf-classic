//! 72DEF0 变身派生图标不占用普通快捷槽。单排、双排和隐藏底栏分别检查整帧与局部重画。
use super::*;
use crate::{font::Font, game_ui::GameUi};
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::mage::MageState,
};
use dnf_pvf::ui::Document;

/// 先使用实际变身动作生成允许位与冷却，再对去掉派生栏的同一场景手工叠原始 IMG 和公共冷却。
#[test]
fn battle_mage_teana_slot_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    GameUi::mount(&mut assets)?;
    assets.mount("battle-mage-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let plate = assets.sprite("character/mage/effect/bellatrix/ui.img", 0)?;
    assert_eq!(plate.canvas, [75, 35]);
    assert_eq!(plate.trim, [0, 0]);
    for (hidden, extended, y) in [(false, false, 389), (false, true, 370), (true, true, 445)] {
        let mut p = PlayerCharacter::load_job(&assets.pvf, 3, [300., 230., 0.], 0, 0, 60, 3)?;
        p.install_skills(&assets.pvf, &[[5, 1], [12, 5], [13, 5], [83, 1], [84, 1]])?;
        let mut scene = Scene::from_document(
            "battle-mage-teana",
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.mobile_wide = true;
        if !hidden {
            layout::image(
                &mut scene,
                &mut assets,
                "hud:background",
                "interface/mainhud.img",
                0,
                [0, crate::game_ui::CNRDBaseInterface::BACKGROUND_TOP],
            )?;
            scene.build_skill_slots(&mut assets, extended)?;
            scene.hud_layout.end = scene.states.len();
        }
        scene.bellatrix_commands = Some(BellatrixCommands::new(&scene, hidden));
        let mut retained = Canvas::desktop()?;
        let change = CharacterState::for_job(MageState::ChangeBellatrix);
        let upper = CharacterState::for_job(MageState::BellatrixUpper);
        let back = CharacterState::for_job(MageState::ReturnBellatrix);
        let standing = CharacterState::Standing;
        for (state, arguments, frames) in [
            (change, vec![0], None),
            (change, vec![1], None),
            (change, vec![2], Some([223, 225])),
            (standing, vec![], Some([222, 224])),
            (upper, vec![], Some([223, 225])),
            (standing, vec![], Some([223, 224])),
            (back, vec![0], Some([223, 225])),
            (back, vec![1], None),
            (standing, vec![], None),
        ] {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 0,
                sent: true,
            })?;
            scene.update_skill_slots(&mut p)?;
            let commands = p.bellatrix_commands();
            assert_eq!(commands.map(|c| c.map(|r| r.frame)), frames);
            if state == upper {
                assert_eq!(commands.unwrap()[0].remaining_ms, 2000);
            }
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert_eq!((full.width, full.height), (854, 480));
            assert!(
                full.pixels == retained.pixels,
                "局部刷新不一致 {state:?} {hidden}"
            );
            let mut old = scene.bellatrix_commands.take();
            let mut baseline = Canvas::desktop()?;
            if !hidden && frames == Some([222, 224]) {
                // 用实际底栏合成路径比对缩放边界，包含最上排技能槽的整行都不得改变。
                for percent in [50, 75, 99, 100, 101, 110, 125] {
                    scene.hud_layout.percent = percent;
                    let mut plain = Canvas::desktop()?;
                    scene.render(&mut assets, &mut font, &mut plain)?;
                    scene.bellatrix_commands = old;
                    let mut shown = Canvas::desktop()?;
                    scene.render(&mut assets, &mut font, &mut shown)?;
                    let top = scene
                        .skill_slots
                        .keys()
                        .map(|&index| scene.hud_point(index, scene.states[index].position)[1])
                        .min()
                        .unwrap() as usize;
                    let start = top * shown.width;
                    if extended {
                        assert!(
                            shown.pixels[start - shown.width..start]
                                != plain.pixels[start - shown.width..start],
                            "底板未贴齐上排 {percent}"
                        );
                    }
                    assert!(
                        shown.pixels[..start] != plain.pixels[..start],
                        "缺少派生栏 {percent}"
                    );
                    assert!(
                        shown.pixels[start..] == plain.pixels[start..],
                        "遮挡技能槽 {percent}"
                    );
                    old = scene.bellatrix_commands.take();
                }
                scene.hud_layout.percent = 100;
            }
            baseline.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut baseline)?;
            if let Some(icons) = commands {
                baseline.sprite(&plate, 404, y);
                for (x, command) in [412, 443].into_iter().zip(icons) {
                    let (frame, duration, remaining) =
                        (command.frame, command.duration_ms, command.remaining_ms);
                    baseline.sprite(
                        &assets.sprite("character/mage/effect/skillicon.img", frame)?,
                        x,
                        y + 5,
                    );
                    draw_cool_time(
                        &mut assets,
                        &mut baseline,
                        [x, y + 5],
                        [duration, remaining],
                    )?;
                    if duration > 0 {
                        draw_countdown(
                            &mut assets,
                            &mut baseline,
                            &mut font,
                            [x + 14, y + 19],
                            remaining,
                            255,
                        )?;
                    }
                }
            }
            baseline.finish_frame();
            assert!(
                full.pixels == baseline.pixels,
                "原派生位置不一致 {state:?} {hidden}"
            );
            scene.bellatrix_commands = old;
        }
    }
    Ok(())
}
