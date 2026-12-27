//! 72DEF0 变身派生图标不占用普通快捷槽。普通和隐藏底栏分别按原坐标检查整帧与局部重画。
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
    for hidden in [false, true] {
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
        if !hidden {
            scene.build_skill_slots(&mut assets, true)?;
            scene.hud_layout.end = scene.states.len();
        }
        scene.bellatrix_commands = Some(BellatrixCommands::new(scene.states.len(), hidden));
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
            (standing, vec![], Some([222, 224])),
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
            assert_eq!(commands.map(|c| c.map(|r| r[0])), frames);
            if state == upper {
                assert_eq!(commands.unwrap()[0][2], 2000);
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
            let old = scene.bellatrix_commands.take();
            let mut baseline = Canvas::desktop()?;
            baseline.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut baseline)?;
            if let Some(icons) = commands {
                let y = if hidden { 445 } else { 389 };
                baseline.sprite(
                    &assets.sprite("character/mage/effect/bellatrix/ui.img", 0)?,
                    404,
                    y,
                );
                for (x, [frame, duration, remaining]) in [412, 443].into_iter().zip(icons) {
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
