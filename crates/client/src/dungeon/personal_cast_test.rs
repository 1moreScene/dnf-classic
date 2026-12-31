use super::*;
use crate::{canvas::Canvas, font::Font};
/// 两个屏幕边界下绘制四个方向，并切换可选择状态。局部重绘必须清掉消失的头像。
#[test]
fn berserker_render_personal_cast() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("character-language.json")?;
    assert!(assets.strings.getStr(0xe02)?.contains("%s"));
    assets.mount("skill-quickslot-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let (room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    active.player.install_skills(&assets.pvf, &[[23, 1]])?;
    let skill = &active.player.runtime.skills.skills[&23];
    let icon = &skill.data.icons.as_ref().unwrap()[0];
    let mut retained = Canvas::mobile()?;
    let mut last = None;
    let view = room.world.screen_view();
    for (point, d) in [
        ([view.left, 0], 350),
        ([view.left, 0], 351),
        ([view.left + view.width, crate::town::mobile::HEIGHT], 349),
        ([view.left + view.width, crate::town::mobile::HEIGHT], -1),
    ] {
        let mut scene = room.scene(&mut assets, &mut font, &active)?;
        let cast = PersonalCast {
            skill: 23,
            targets: std::array::from_fn(|i| (d >= 0).then_some(([1, i as u16], d))),
            range: 350,
        };
        if d >= 0 {
            draw(&mut scene, &mut assets, point, &cast, Some(icon), |_| {
                Some(&room.view.character)
            })?;
        }
        let mut canvas = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        assert!(canvas.pixels == retained.pixels);
        if let Some(prev) = last {
            assert!(canvas.pixels != prev);
        }
        last = Some(canvas.pixels);
    }
    // 方向键与头像的限制区一起外移；居中留边的场景仍沿用原边界。
    for width in [854, 1067] {
        crate::town::mobile::configure(width, 480);
        let left = -crate::town::mobile::inset();
        let end = left + width as i32;
        for (x, expected) in [(left, left + 80), (320, 320), (end, end - 80)] {
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            scene.mobile_wide = true;
            let cast = PersonalCast {
                skill: 23,
                targets: [Some(([1, 0], 100)); 4],
                range: 350,
            };
            draw(&mut scene, &mut assets, [x, 180], &cast, Some(icon), |_| {
                Some(&room.view.character)
            })?;
            for (i, [dx, dy]) in KEY.into_iter().enumerate() {
                let key = scene.find(&format!("personal-cast-key-{i}"))?;
                assert_eq!(scene.state(key)?.position, [expected + dx, 110 + dy]);
            }
            scene.render(&mut assets, &mut font, &mut Canvas::mobile()?)?;
        }
    }
    Ok(())
}
