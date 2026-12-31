/// 以实际帧表压力测试分页，与真实来源是否会同时生效无关。逐页验证命中、清除选择和聊天避让。
#[test]
fn touch_status_pages() -> Result<()> {
    use crate::{canvas::Canvas, touch_pad::Pad, town::mobile};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("active-status-hud-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for (width, top) in [(854, 79), (mobile::WIDTH, 124)] {
        mobile::configure(width as u32, HEIGHT as u32);
        let mut canvas = Canvas::mobile()?;
        let hud = CNRDBaseInterface::default();
        let mut pad = Pad::default();
        let mut seen = std::collections::BTreeSet::new();
        for step in 0..=116 {
            let mut scene = Scene::from_document(
                "hud",
                dnf_pvf::ui::Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.enable_wide_preview();
            scene.touch_controls = true;
            scene.touch_status_top = top;
            scene.touch_chat_top = top + 45 + CHAT_INSET;
            let first = if step == 2 { 2 } else { 1 };
            scene.touch_statuses = (first..0x74)
                .map(|frame| TouchStatus {
                    frame,
                    alpha: 255,
                    abnormal: false,
                    message: (1..=24)
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                })
                .collect();
            pad.reserve_status_space(&mut scene);
            let left = scene.screen_view().left;
            // 模拟左手摇杆上移并在说明侧拆出独立按键。
            scene
                .touch_status_controls
                .extend([[left + 80, top + 98, 120], [left + 320, top + 108, 80]]);
            if step == 0 {
                hud.touch_status_click("hud:status-select:1")?;
            } else if step == 1 {
                hud.touch_status_click("hud:status-lines")?;
            }
            hud.touch_statuses(&mut scene, &mut assets, &mut font, &BTreeMap::new())?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            let mut selected = Vec::new();
            for (i, c) in scene.document().controls.iter().enumerate() {
                let id = c.name.strip_prefix("hud:status-select:");
                if let Some(id) = id {
                    selected.push(id.parse::<i32>()?);
                } else if !matches!(c.name.as_str(), "hud:status-more" | "hud:status-lines") {
                    continue;
                }
                let [x, y] = scene.states[i].position;
                let [w, h] = scene.states[i].size.unwrap();
                assert!(x >= left && x + w <= left + width);
                assert!(y >= top && y + h <= HEIGHT / 2);
                assert!(y + h <= scene.touch_chat_top - CHAT_INSET);
                assert!(scene.touch_clear_of_controls([x, y, w, h]));
                assert_eq!(
                    scene.hit_record_at([x + w / 2, y + h / 2]).unwrap().control,
                    i
                );
            }
            if step < 2 {
                assert_eq!(hud.status_detail.get(), Some((1, step)));
                assert!(scene.find("hud:status-lines").is_ok());
                continue;
            }
            assert_eq!(hud.status_detail.get(), None);
            assert!(scene.find("hud:status-detail").is_err());
            if step > 3 && hud.status_page.get() == 0 {
                assert_eq!(selected, [1, 2, 3, 4, 5]);
                break;
            }
            if step > 2 {
                for frame in selected {
                    assert!(seen.insert(frame));
                }
            }
            hud.touch_status_click("hud:status-more")?;
        }
        assert_eq!(seen, (1..0x74).collect());
    }
    Ok(())
}
