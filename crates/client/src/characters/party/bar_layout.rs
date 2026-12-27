//! 普通队伍的四个座位共用一组尺寸，绘制和成员菜单命中都按原座位寻址。
use super::{Scene, layout};

// A4C2A8..A4C322 的控件尺寸和相邻席位的起点距离。
pub(super) const SIZE: [i32; 2] = [92, 29];
const STEP: i32 = 95;

/// 先用通知和菜单之间的空位。下移时仍给小地图、性能信息及领取按钮留出右侧区域。
pub(super) fn position(scene: &mut Scene, seat: usize) -> [i32; 2] {
    let seat = seat as i32;
    if !scene.touch_controls {
        return [4 + STEP * seat, 4];
    }
    let [left, right] = scene.touch_header_space();
    let available = right - left;
    let (x, top, columns) = if available >= 2 * STEP {
        let columns = if available >= 4 * STEP { 4 } else { 2 };
        (left + (available - STEP * columns) / 2, 4, columns)
    } else {
        // 106 与怪物血条的右侧留白一致。房间面板按可用画幅扣除，最窄时排成两列。
        let view = scene.screen_view();
        let width = view.width - scene.hud_right_reserve - 106 - 4;
        (view.left + 4, 77, if width >= 4 * STEP { 4 } else { 2 })
    };
    let y = top + 35 * (seat / columns);
    // 怪物条、状态图标和聊天都从已绘制席位下方开始，不因空席额外挤占空间。
    scene.touch_status_top = scene.touch_status_top.max(y + SIZE[1] + 5);
    [x + STEP * (seat % columns), y]
}

/// Font::lines 允许单行文字超出标称宽度 5 像素。触屏预扣这段余量，正文保留全名。
pub(super) fn name_width(scene: &Scene, available: i32) -> u16 {
    if scene.touch_controls {
        (available - 5) as u16
    } else {
        u16::MAX
    }
}

/// A730FB 和 A7433C 按 92 像素限制横坐标。触屏按实际视口放下完整的 100 像素标题及菜单行。
pub(super) fn menu_rect(scene: &Scene, pos: [i32; 2], rows: usize) -> [i32; 4] {
    let mut rect = layout::command_rect(pos, rows);
    if scene.touch_controls {
        let view = scene.screen_view();
        let right = view.left + view.width - scene.hud_right_reserve;
        rect[0] = pos[0].clamp(view.left, right - rect[2]);
    }
    rect
}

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
    for width in crate::town::VIEW_WIDTH..=mobile::WIDTH {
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
