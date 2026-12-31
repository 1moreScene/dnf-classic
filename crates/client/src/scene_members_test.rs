//! 控件可见性、禁用极性和区域命中共用场景状态。
use super::*;

/// 以原客户端动画控件作容器。滚动区有独立局部偏移，显隐与禁用需分别拦截。
#[test]
fn region_visibility_and_enable() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut scene = Scene::from_document(
        "control",
        Document {
            encoding: "utf-8-bom",
            controls: vec![Control::new(
                "layer",
                [20, 12],
                Parameters::Animation { path: crate::dungeon::pvp::COUNT_PATH.into() },
            )?],
        },
        &mut assets,
    )?;
    let id = scene.id(0)?;
    scene.scroll_regions.insert(0, [10, 8, 30, 40]);
    scene.set_visible(id, true)?;
    scene.set_disabled(id, false)?;
    assert_eq!(scene.scroll_region_at([30, 20]), Some(0));
    assert_eq!(scene.scroll_region_at([29, 20]), None);
    scene.set_disabled(id, true)?;
    assert_eq!(scene.scroll_region_at([30, 20]), None);
    scene.set_visible(id, false)?;
    scene.set_disabled(id, false)?;
    assert_eq!(scene.scroll_region_at([30, 20]), None);
    scene.set_visible(id, true)?;
    scene.set_position(id, [31, 12])?;
    assert_eq!(scene.scroll_region_at([30, 20]), None);
    assert_eq!(scene.scroll_region_at([41, 20]), Some(0));
    Ok(())
}

/// 持续按键不依赖控件命中。失焦必须同时撤销两键状态和等待消息。
#[test]
fn held_buttons_are_not_clicks() {
    let mut cursor = crate::cursor::CNRDCursor::new(false);
    cursor.button(true, true, 1);
    assert!(cursor.IsLBDown() && !cursor.IsRBDown());
    cursor.button(false, true, 2);
    cursor.button(true, false, 3);
    assert!(!cursor.IsLBDown() && cursor.IsRBDown());
    cursor.queue_button(false, true);
    cursor.focus(false, 4);
    assert!(!cursor.IsLBDown() && !cursor.IsRBDown());
    assert!(cursor.take_buttons().is_empty());
}

/// 重叠控件按末次绘制命中。捕获可与悬停分离，禁用时释放，模态后底层不接收点击。
#[test]
fn hover_drag_and_modal_boundaries() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut controls = Vec::new();
    for name in ["lower", "upper"] {
        controls.push(Control::new(
            name,
            [20, 12],
            Parameters::Animation { path: crate::dungeon::pvp::COUNT_PATH.into() },
        )?);
    }
    let mut scene = Scene::from_document(
        "control",
        Document { encoding: "utf-8-bom", controls },
        &mut assets,
    )?;
    let rect = [20, 12, 12, 20];
    let lower = scene.id(0)?;
    let upper = scene.id(1)?;
    for id in [lower, upper] {
        scene.set_visible(id, true)?;
        scene.set_disabled(id, false)?;
        scene.hits.push(Hit { control: id.index(), part: 1, rect, action: Action::Thumb });
    }
    scene.pointer = Some([20, 12]);
    assert!(upper.IsOver(&scene) && !lower.IsOver(&scene));
    scene.drag = Some((upper.index(), rect, 0));
    scene.pointer = Some([32, 12]);
    assert!(!upper.IsOver(&scene) && upper.IsDrag(&scene));
    scene.set_disabled(upper, true)?;
    assert!(!upper.IsDrag(&scene));
    scene.pointer = Some([20, 12]);
    assert!(lower.IsOver(&scene));
    scene.begin_modal();
    assert!(!lower.IsOver(&scene));
    Ok(())
}
