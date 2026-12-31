/// 以同版本 EXE 回调实测的每一帧为基准，同时覆盖右键单按和双键保持。
#[test]
fn cursor_native_frames() -> Result<()> {
    let evidence: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/resources/evidence/cursor-dispatch.json"
    ))?;
    let modes = evidence["modes"].as_object().unwrap();
    assert_eq!(modes.len(), FRAMES.len());
    let mut cursor = CNRDCursor::new(false);
    for (number, sample) in modes {
        let kind = number.parse::<u8>()?;
        let step = sample["step_ms"].as_u64().unwrap();
        for right in [true, false] {
            cursor.button(false, right, 0);
            for (left, key) in [(false, "idle"), (true, "left")] {
                cursor.button(true, left, 0);
                for (i, expected) in sample[key].as_array().unwrap().iter().enumerate() {
                    let frame = cursor.frame(
                        kind,
                        Some(CursorHover::Quest).filter(|_| kind != 0),
                        i as u64 * step,
                    );
                    assert_eq!(
                        frame,
                        expected.as_i64().unwrap() as i32,
                        "类型 {kind} 第 {i} 帧"
                    );
                }
            }
        }
    }
    Ok(())
}

/// 等待跨同场景重建，恢复时按原顺序取走一次，失焦不回放旧消息。
#[test]
fn cursor_waiting_buttons() {
    let mut old = CNRDCursor::new(false);
    old.queue_button(true, true);
    old.queue_button(false, true);
    old.queue_button(true, false);
    let mut next = CNRDCursor::new(false);
    next.inherit(&old);
    assert_eq!(
        next.take_buttons(),
        [(true, true), (false, true), (true, false)]
    );
    assert!(next.take_buttons().is_empty());
    old.focus(false, 1);
    assert!(old.take_buttons().is_empty());
}

/// BCF950 恢复后只命中新窗口一次，旧窗口和失焦路径都不执行缓存的左右键。
#[test]
fn cursor_waiting_dispatch() -> Result<()> {
    use crate::{
        font::Font,
        game_ui::GameUi,
        layout,
        scene::{EventKind, Scene},
    };
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let make = |assets: &mut Assets, font: &mut Font, name: &str| -> Result<Scene> {
        let mut scene = Scene::from_document(
            "cursor",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            assets,
        )?;
        scene.set_cursor(CNRDCursor::new(true));
        layout::numbered_button(&mut scene, assets, font, name, 44047, [100, 100], 12)?;
        Ok(scene)
    };
    let mut old = make(&mut assets, &mut font, "old")?;
    old.cursor_action = CursorAction::Waiting;
    old.pointer_move(Some([110, 110]), &mut font)?;
    let report = old.render(&mut assets, &mut font, &mut canvas)?;
    assert!((4..=8).contains(&report.cursor.unwrap().frame));
    old.mouse(true, &mut font)?;
    old.mouse(false, &mut font)?;
    old.right_mouse(true);
    old.right_mouse(false);
    assert!(old.drain_events().is_empty());
    let mut new = make(&mut assets, &mut font, "new")?;
    new.inherit_pointer_input(&old);
    new.render(&mut assets, &mut font, &mut canvas)?;
    let events = new.drain_events();
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(events.iter().all(|event| event.name == "new"));
    assert!(matches!(events[0].kind, EventKind::Focus(true)));
    assert!(matches!(events[1].kind, EventKind::Clicked));
    assert!(matches!(events[2].kind, EventKind::RightClicked));
    new.render(&mut assets, &mut font, &mut canvas)?;
    assert!(new.drain_events().is_empty());
    Ok(())
}
