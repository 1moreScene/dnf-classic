/// 同一组满员小血条在不同画幅下，右上角要么容纳完整三键，要么整组退到下一行。
#[test]
fn duel_toolbar_widths() -> Result<()> {
    use crate::town::mobile;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut scene = Scene::from_document("pvp", dnf_pvf::ui::Document {
        encoding: "utf-8-bom",
        controls: Vec::new(),
    }, &mut assets)?;
    scene.mobile_wide = true;
    let old = mobile::width();
    for width in 640..=mobile::WIDTH {
        mobile::configure(width as u32, mobile::HEIGHT as u32);
        let view = scene.screen_view();
        let right = view.left + width;
        let bars = view.left + 640;
        scene.place_classic_duel_toolbar(bars, 74, Some([222, 37]))?;
        assert_eq!(scene.touch_pvp_menu.is_some(), width >= 640 + 4 + 40 + 2 * 46);
        let [x, y, w, h] = scene.touch_pvp_counter.unwrap();
        assert!(y >= 74 && scene.touch_status_top >= y + h);
        if let Some([menu, center]) = scene.touch_pvp_menu {
            assert!(menu - 2 * 46 - 20 >= bars && menu + 20 <= right);
            assert_eq!(center, 40);
        } else {
            let center = scene.touch_pvp_toolbar_y.unwrap();
            assert!(center - 20 >= 74);
            assert!(x + w <= right - 224 - 20 || y >= center + 20);
        }
    }
    mobile::configure(old as u32, mobile::HEIGHT as u32);
    Ok(())
}
