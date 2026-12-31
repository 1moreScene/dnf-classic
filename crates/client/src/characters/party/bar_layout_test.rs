/// 逐列验证两种房间面板、四个原座位、左右边缘弹出的菜单和后续状态栏的净空。
#[test]
fn party_touch_bounds() -> anyhow::Result<()> {
    use super::Assets;
    use crate::town::mobile;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut scene = Scene::from_document(
        "party",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.touch_controls = false;
    assert_eq!(position(&mut scene, 3), [289, 4]);
    assert_eq!(menu_rect(&scene, [639, 479], 3), [548, 396, 100, 84]);
    assert_eq!(name_width(&scene, 92 - 31), u16::MAX);
    scene.touch_controls = true;
    scene.mobile_wide = true;
    assert_eq!(name_width(&scene, 92 - 31), 56);
    assert_eq!(name_width(&scene, 100 - 20), 75);
    for width in 844..=mobile::WIDTH {
        mobile::configure(width as u32, mobile::HEIGHT as u32);
        let view = scene.screen_view();
        for reserve in [0, 271, 274] {
            scene.hud_right_reserve = reserve;
            scene.touch_status_top = 79;
            let right = view.left + width - reserve;
            let [start, end] = scene.touch_header_space();
            let mut previous = Vec::<[i32; 2]>::new();
            for seat in 0..4 {
                let [x, y] = position(&mut scene, seat);
                assert!(y + 29 <= scene.touch_status_top);
                if y < 74 {
                    assert!(x >= start && x + 92 <= end);
                } else {
                    assert!(x >= view.left && x + 92 <= right - 106);
                }
                for &[u, v] in &previous {
                    assert!(y >= v + 35 || (y == v && x >= u + 95));
                }
                previous.push([x, y]);
            }
            assert_eq!(menu_rect(&scene, [view.left, 4], 1)[0], view.left);
            assert_eq!(menu_rect(&scene, [right - 1, 4], 1)[0], right - 100);
        }
    }
    Ok(())
}
