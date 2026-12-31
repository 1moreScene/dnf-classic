/// 城镇头像上缘与窗口横幅重叠。按下时应留给实际可用的控件，禁用后该处才能拖窗。
#[test]
fn review_banner_hit() -> Result<()> {
    use dnf_pvf::ui::{Control, Document, Parameters, TextStyle};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = crate::assets::Assets::open(&root)?;
    let mut scene = Scene::from_document(
        "window",
        Document {
            encoding: "utf-8-bom",
            controls: vec![Control::new(
                "member",
                [35, 4],
                Parameters::Text(TextStyle {
                    string_id: 0,
                    width: u16::MAX,
                    alignment: 0,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: [255; 4],
                }),
            )?],
        },
        &mut assets,
    )?;
    let member = scene.find("member")?;
    scene.add_hit(
        member.index(),
        0,
        [4, 4, 92, 29],
        crate::scene::Action::Activate,
    );
    scene.windowed = true;
    scene.pointer = Some([12, 7]);
    let mut drag = Drag {
        cursor: Some(winit::dpi::PhysicalPosition::new(12, 7)),
        anchor: None,
    };
    assert!(!scene.window_banner());
    assert!(!drag.button(true, &mut scene));
    scene.set_disabled(member, true)?;
    assert!(scene.window_banner());
    assert!(drag.button(true, &mut scene));
    Ok(())
}

/// 进入副本时尚未松开左键也应停拖，返回后必须重新按下。
#[test]
fn drag_stops_on_scene_change() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = crate::assets::Assets::open(&root)?;
    let mut scene = Scene::from_document(
        "window",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: Vec::new(),
        },
        &mut assets,
    )?;
    scene.windowed = true;
    scene.pointer = Some([374, 7]);
    scene.set_cursor(crate::cursor::CNRDCursor::new(true));
    let mut drag = Drag {
        cursor: Some(winit::dpi::PhysicalPosition::new(374, 7)),
        anchor: None,
    };
    assert!(drag.button(true, &mut scene));
    scene.allow_window_drag = false;
    drag.sync_scene(&mut scene);
    assert!(drag.anchor.is_none());
    assert_eq!(
        scene
            .cursor
            .as_ref()
            .unwrap()
            .report(true, true, 0, crate::cursor::CursorAction::Normal, None)
            .frame,
        62
    );
    assert!(!drag.button(true, &mut scene));
    scene.allow_window_drag = true;
    drag.sync_scene(&mut scene);
    assert!(drag.anchor.is_none());
    assert!(drag.button(true, &mut scene));
    Ok(())
}
