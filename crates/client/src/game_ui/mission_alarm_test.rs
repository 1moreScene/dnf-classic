use super::*;

/// 核对原版计时边界和标题、说明两行的普通与高亮帧均能通过素材表解析。
#[test]
fn cold_boy_mission_window() -> Result<()> {
    let mut assets = Assets::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"),
    )?;
    assets.mount("dungeon-charnak-resources.json")?;
    assets.mount("dungeon-finale-resources.json")?;
    let mut ui = GameUi::default();
    for i in 0..2 {
        ui.open_mission_alarm(0, i)?;
        let handle = ui.manager.find(WindowKind::Popup(109)).unwrap();
        assert!(ui.manager.focused(handle) && ui.manager.accepts_gameplay_input());
        for (age, alpha) in [
            (0, Some(0)),
            (500, Some(127)),
            (1000, Some(255)),
            (6000, Some(255)),
            (6500, Some(127)),
            (7000, None),
        ] {
            assert_eq!(CNRDMissionAlarmWindow::alpha(age), alpha);
            let mut scene = Scene::from_document(
                "mission",
                dnf_pvf::ui::Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.elapsed_ms = age;
            ui.update_mission_alarm(age, true)?;
            ui.mission_alarm.draw(&mut scene, &mut assets)?;
            assert_eq!(ui.mission_alarm.current.is_some(), age < 7000);
            assert_eq!(
                scene.states.len(),
                if alpha.unwrap_or(0) == 0 { 0 } else { 5 }
            );
        }
    }
    Ok(())
}
