use super::*;
use crate::canvas::Canvas;

/// 854×480 下按实际两侧边缘检查原名字和箭头；从左缘切到右缘再撤销，逐帧与全重绘比较。
#[test]
fn launcher_satellite_radar_edges() -> Result<()> {
    mobile::configure_desktop();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("character-language.json")?;
    assets.mount("skill-quickslot-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let (room, active) = super::super::room_fixture_test::setup(&mut assets, 0)?;
    let mut retained = Canvas::desktop()?;
    assert_eq!((retained.width, retained.height), (854, 480));
    let mut pixels = Vec::new();
    for n in 0..3 {
        let mut scene = room.scene(&mut assets, &mut font, &active)?;
        scene.mobile_wide = true;
        let view = scene.screen_view();
        let end = view.left + view.width;
        assert_eq!(view.width, 854);
        for point in [
            [view.left - 20, 280],
            [end + 19, 280],
            [view.left - 30, -1],
            [end + 25, 480],
        ] {
            assert!(edge(&scene, point).is_none());
        }
        let (x, at) = if n == 0 {
            (view.left - 21, view.left + 12)
        } else {
            (end + 20, end - 21)
        };
        if n != 2 {
            draw_edge(
                &mut scene,
                &mut assets,
                &mut font,
                "edge",
                [x, 280],
                false,
                &room.view.character.name,
                [0, 0, 255, 255],
            )?;
            assert_eq!(scene.state(scene.find("edge-arrow")?)?.position, [at, 210]);
        }
        let mut full = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut full)?;
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        assert!(full.pixels == retained.pixels);
        pixels.push(full.pixels);
    }
    assert!(pixels[0] != pixels[2] && pixels[1] != pixels[2] && pixels[0] != pixels[1]);
    Ok(())
}
