/// 从真实可接表进入每个首任务，校对未交付、交付、觉醒与触屏跳过分支。
#[test]
fn class_change_video_quests() -> Result<()> {
    use crate::{canvas::Canvas, game_ui::WindowKind};
    use dnf_protocol::player::CurrentCharacterInfo;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    ui.install_quest_offers(&assets)?;
    let mut paths = std::collections::BTreeSet::new();
    for job in 0..6 {
        ui.data.current = Some(CurrentCharacterInfo {
            actor_id: 1,
            job,
            growth: 0,
            level: 18,
            expert_job: 0,
            expert_experience: 0,
        });
        let offers = ui
            .quest
            .table
            .values()
            .filter(|q| q.definition.job_change == Some(1) && ui.quest_eligible(q))
            .map(|q| q.id)
            .collect::<Vec<_>>();
        for id in offers {
            ui.open_quest_message(&assets, id, 0, false)?;
            let video = ui.quest.video.as_ref().context("首任务缺少视频")?;
            let grow = ui.quest.table[&id].definition.grow_number.unwrap();
            let index = 4 * i32::from(job) + grow;
            assert_eq!(video.title, if job == 5 { 8 + grow } else { index });
            assert_eq!(video.path, format!("Video/ClassChange{index}.avi"));
            assert!(paths.insert(video.path.clone()));
            ui.key("Enter")?;
            assert!(ui.previewing_class() && !ui.npc_dialog.as_ref().unwrap().complete);
            if id == 5101 {
                use crate::town::mobile;
                mobile::configure(20, 9);
                let mut canvas = Canvas::mobile()?;
                let mut scene = Scene::from_document(
                    "town",
                    dnf_pvf::ui::Document {
                        encoding: "utf-8-bom",
                        controls: vec![],
                    },
                    &mut assets,
                )?;
                scene.enable_wide_preview();
                scene.touch_controls = true;
                let handle = ui.manager.find(WindowKind::Popup(107)).unwrap();
                ui.build_dialog_window(
                    &mut scene,
                    &mut assets,
                    &mut font,
                    ui.manager.window(handle)?,
                )?;
                scene.render(&mut assets, &mut font, &mut canvas)?;
                if let Some(dir) = std::env::var_os("DNF_WINDOW_FRAMES") {
                    std::fs::create_dir_all(&dir)?;
                    canvas.save(&std::path::Path::new(&dir).join("video-touch.png"))?;
                }
                // 左右两侧均有原底纹，且最左侧触摸可跳过，不落到城镇。
                for x in [0, canvas.width - 1] {
                    let mut rows = canvas.pixels.chunks_exact(canvas.width);
                    assert!(rows.any(|line| line[x] != canvas.pixels[x]));
                }
                scene.pointer_move(Some([scene.screen_view().left + 1, 180]), &mut font)?;
                scene.mouse(true, &mut font)?;
                scene.mouse(false, &mut font)?;
                assert!(ui.events(&scene.drain_events(), &scene, &assets)?);
                assert!(!ui.previewing_class());
                assert!(!ui.npc_dialog.as_ref().unwrap().complete);
                mobile::configure_desktop();
            }
            ui.key("Escape")?;
            assert!(ui.quest.video.is_none() && ui.npc_dialog.is_none());
            // 再从导师的实际委托列表进入，跳过后逐段读完并确认，直到产生接取命令。
            let table = ui.quest.table.clone();
            let mut mentor = GameUi::default();
            mentor.quest.table = table.clone();
            mentor.data.current.clone_from(&ui.data.current);
            super::audit::dialog(&mut mentor, &mut assets, &mut font, &table[&id], false)?;
            assert!(mentor.quest.active.contains_key(&id) && mentor.quest.video.is_none());
            ui.quest.active.insert(id, 0);
            ui.prepare_class_change_video(&assets, id, 0);
            assert!(ui.quest.video.is_none());
            ui.quest.active.remove(&id);
        }
    }
    assert_eq!(paths.len(), 23);
    for id in [805, 806, 971, 1059] {
        ui.prepare_class_change_video(&assets, id, 0);
        assert!(ui.quest.video.is_none());
    }
    // 指向不包含清单的测试目录，不修改工作区的任何素材。
    assets.root = root.join("Video");
    ui.data.current.as_mut().unwrap().job = 0;
    ui.open_quest_message(&assets, 804, 0, false)?;
    assert!(ui.quest.video.is_none() && ui.npc_dialog.is_some());
    assert_eq!(ui.quest.notice, Some(46025));
    Ok(())
}
