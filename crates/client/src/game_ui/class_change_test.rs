/// 用当前客户端的 CHR、SKL 和图集实际渲染所有开放路线的首尾两屏。
#[test]
fn class_change_windows() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let mut count = 0;
    for job in 0..6 {
        for grow in 1..=4 {
            if job == 4 && grow == 4 {
                continue;
            }
            for growth in [grow, grow | 0x10] {
                ui.open_class_change(&mut assets, job, growth)
                    .with_context(|| format!("job {job}, growth {growth}"))?;
                let view = ui.class_change.as_ref().unwrap();
                let end = (3 * view.rows() - 18).max(0);
                assert!(!view.groups[0].is_empty(), "{job} {growth}");
                for skill in view.groups.iter().flatten() {
                    assets
                        .sprite(&skill.icon.0, skill.icon.1)
                        .with_context(|| skill.name.clone())?;
                }
                for row in (0..=end).filter(|&i| i == 0 || i == end) {
                    ui.reward_events(&[UiEvent {
                        control: ControlId(0),
                        name: "class-change:scroll".into(),
                        kind: EventKind::ValueChanged(row as _),
                        window_generation: None,
                    }])?;
                    let mut scene = Scene::from_document(
                        "town",
                        dnf_pvf::ui::Document {
                            encoding: "utf-8-bom",
                            controls: vec![],
                        },
                        &mut assets,
                    )?;
                    let w = ui
                        .manager
                        .visible()
                        .find(|w| w.kind == WindowKind::Popup(58))
                        .unwrap();
                    ui.draw_class_change(&mut scene, &mut assets, &mut font, w)?;
                    scene.find("class-change:accept")?;
                    assert_eq!(scene.find("class-change:scroll").is_ok(), end > 0);
                    window::snapshot(
                        &mut scene,
                        &mut assets,
                        &mut font,
                        &format!("class-{job}-{growth}-{row}"),
                    )?;
                }
                assert!(ui.key("Escape")?);
                assert!(ui.manager.find(WindowKind::Popup(58)).is_none());
                count += 1;
            }
        }
    }
    assert_eq!(count, 46);
    Ok(())
}
