/// 回放原始林纳斯、赛丽亚对白，验证同窗连续发言、换人、切回、入场和模态回收。
#[test]
fn common_skill_dialog_windows() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let raw = assets
        .chinese_strings("Strings/npc.txt")?
        .remove("dialog_Lin_MDL_1")
        .context("missing NPC dialogue")?;
    assert!(ui.open_dialog_lines(&assets, &raw, 1, 0, None)?);
    let first = ui.manager.find(KIND).unwrap();
    let render = |ui: &mut GameUi,
                  assets: &mut Assets,
                  font: &mut Font,
                  ms: u64,
                  name: &str|
     -> Result<Scene> {
        let mut scene = Scene::from_document(
            "dialog",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            assets,
        )?;
        scene.enable_wide_preview();
        scene.elapsed_ms = ms;
        for w in ui.manager.visible() {
            ui.build_dialog_window(&mut scene, assets, font, w)?;
        }
        ui.update_dialog(&mut scene, font)?;
        super::window::snapshot(&mut scene, assets, font, name)?;
        Ok(scene)
    };
    ui.advance_dialog(false)?;
    render(&mut ui, &mut assets, &mut font, 0, "speaker-one")?;
    ui.advance_dialog(false)?;
    let second = ui.manager.find(KIND).unwrap();
    assert_ne!(first, second);
    assert_eq!(ui.manager.window(first)?.position, [13, 297]);
    assert_eq!(ui.manager.window(second)?.position, [13, 40]);
    let mut last = i32::MAX;
    for ms in [0, 250, 500] {
        let mut scene = render(
            &mut ui,
            &mut assets,
            &mut font,
            ms,
            &format!("speaker-{ms}"),
        )?;
        let bg = scene.find("npc-dialog:background")?;
        let left = scene.state(bg)?.position[0];
        assert!(left < last);
        last = left;
        assert_eq!(
            scene.state(scene.find("npc-dialog:body")?)?.position,
            [left + 19, 90]
        );
        assert!(scene.find("npc-listener:body")?.index() < scene.modal_start);
        assert!(scene.find("npc-listener:advance").is_err());
        ui.update_dialog(&mut scene, &mut font)?;
        assert_eq!(scene.state(bg)?.position[0], left);
        if ms == 0 {
            crate::town::mobile::configure(1067, 480);
            ui.update_dialog(&mut scene, &mut font)?;
            assert_eq!(scene.state(bg)?.position[0], left + 214 - 107);
            crate::town::mobile::configure(16, 9);
            ui.update_dialog(&mut scene, &mut font)?;
            assert_eq!(scene.state(bg)?.position[0], left);
        }
        assert_eq!(
            scene
                .audio
                .drain()
                .iter()
                .filter(|c| matches!(c,crate::audio::Command::Play{tag,..} if tag=="OTHER_PAGE"))
                .count(),
            usize::from(ms == 0)
        );
    }
    assert_eq!(last, 13);
    let mut switched = 0;
    while let Some(next) = ui.dialog_queue.front() {
        let current = ui.npc_dialog.as_ref().unwrap();
        let different = current.speaker != next.speaker;
        if !current.complete {
            ui.advance_dialog(false)?;
        }
        let old = ui.manager.find(KIND);
        ui.advance_dialog(false)?;
        assert_eq!(ui.manager.visible().count(), 2);
        assert_eq!(ui.manager.find(KIND) != old, different);
        if switched == 0 {
            assert_eq!(ui.manager.find(KIND), Some(first));
            let mut scene = render(&mut ui, &mut assets, &mut font, 1000, "speaker-return")?;
            assert!(scene.audio.drain().iter().any(
                |c| matches!(c,crate::audio::Command::Play{tag,..} if tag=="NEXT_PAGE_BUTTON")
            ));
        }
        switched += 1;
    }
    ui.advance_dialog(true)?;
    assert!(ui.manager.find(KIND).is_none() && ui.dialog_listener.is_none());
    // 原包没有启用的三类标记组合。只在内存中构造测试输入，不向游戏词条写入文字。
    let line = "<npc::1>林纳斯林纳斯<color::RGB(255,0,0)::林纳斯><speed::640::林纳斯><sound::OTHER_PAGE::林纳斯>";
    ui.open_dialog_lines(&assets, line, 1, 0, None)?;
    let d = ui.npc_dialog.as_ref().unwrap();
    assert_eq!(d.message, "林纳斯林纳斯");
    assert_eq!(d.duration(), 730);
    assert_eq!(d.effects.sounds, [("OTHER_PAGE".into(), "林纳斯".into())]);
    assert_eq!(d.effects.colors, [("林纳斯".into(), [255, 0, 0, 255])]);
    let half = render(&mut ui, &mut assets, &mut font, 365, "inline-half")?;
    assert_eq!(
        half.state(half.find("npc-dialog:body")?)?.text.as_deref(),
        Some("林纳斯")
    );
    render(&mut ui, &mut assets, &mut font, 730, "inline-end")?;
    assert!(ui.npc_dialog.as_ref().unwrap().complete);
    Ok(())
}
