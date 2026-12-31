/// 验证窗口横幅从左右边缘均可触发，帧率与延迟不会压进决斗面板。
#[test]
fn wide_banner_and_metrics() -> Result<()> {
    use crate::{assets::Assets, scene::Scene, town::mobile};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = Scene::from_document(
        "window",
        dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: Vec::new() },
        &mut assets,
    )?;
    scene.windowed = true;
    scene.mobile_wide = true;
    for width in [844, 854, 1067] {
        mobile::configure(width, mobile::HEIGHT as u32);
        let mut canvas = Canvas::mobile()?;
        let w = canvas.width;
        for x in [0, w - 1] {
            scene.pointer = Some([x as i32 - mobile::inset(), 1]);
            canvas.begin_frame();
            canvas.clear(0xffffff);
            scene.draw_window_banner(&mut canvas);
            canvas.mask_mobile_edges(true);
            canvas.finish_frame();
            let h = super::BANNER_HEIGHT as usize;
            for row in canvas.pixels[..h*w].chunks_exact(w) {
                assert!(row.iter().all(|&pixel| pixel == row[0] && pixel != 0xffffff));
            }
            assert_eq!(canvas.pixels[h*w], 0xffffff);
        }
        scene.pointer = Some([0, super::BANNER_HEIGHT]);
        assert!(!scene.window_banner());
        for reserved in [0, 271, 274] {
            scene.hud_right_reserve = reserved;
            canvas.begin_frame();
            canvas.clear(0);
            canvas.mask_mobile_edges(true);
            GameMetrics::default().draw(&mut font, &mut canvas, Some(Duration::ZERO), &scene)?;
            canvas.finish_frame();
            let right = w - reserved as usize;
            let last = canvas.pixels.chunks_exact(w)
                .filter_map(|row| row.iter().rposition(|&v| v != 0)).max().unwrap();
            assert!((right - 2 * usize::from(MARGIN)..right).contains(&last));
        }
    }
    Ok(())
}
