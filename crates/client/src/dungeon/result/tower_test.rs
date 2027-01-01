/// 两塔共享通知、时钟、牌面和按钮。按原 IMG 动作与实际角色穿戴在宽屏画布核对图标和文字。
#[test]
fn apc_tower_result_frames() -> Result<()> {
    use crate::{canvas::Canvas, scene::Scene};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    for manifest in crate::dungeon::combat::COMBAT_RESOURCES {
        assets.mount(manifest)?;
    }
    for manifest in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
        "dungeon-maps-resources.json",
        "dungeon-tower.json",
    ] {
        assets.mount(manifest)?;
    }
    let mut font = Font::new(assets.font()?)?;
    let mut people = vec![];
    for (job, name) in ["冒险家", "格斗家", "神枪手", "魔法师"]
        .into_iter()
        .enumerate()
    {
        people.push(dnf_protocol::Character {
            slot: job as u16,
            name: name.into(),
            job: job as u8,
            growth: 0,
            level: 60,
            pvp_grade: 0,
            appearance: dnf_protocol::default_appearance(job as u8)?,
        });
    }
    let catalog = assets.equipment()?;
    let (&equipment, _) = catalog
        .0
        .iter()
        .find(|(id, e)| e.slot == 9 && e.icon.is_some() && !assets.missing_item_icons.contains(id))
        .context("no weapon icon")?;
    let equ_icon = catalog.icon(equipment)?;
    for (dungeon, slots, members, floor) in [
        (11000, 10, 1, 24),
        (11001, 5, 1, 2),
        (11000, 10, 4, 45),
        (11001, 5, 2, 25),
    ] {
        let script = dnf_pvf::town::dungeon::DungeonScript::load(&assets.pvf, dungeon)?;
        let local = (members - 1) as u8;
        let players = std::array::from_fn(|i| people.get(i).filter(|_| i < members));
        let mut ranking = TowerRanking {
            floor,
            milliseconds: 712345,
            rank: 1,
            new_best: true,
            ..Default::default()
        };
        for (i, r) in ranking.top.iter_mut().enumerate() {
            r.floor = script.tower_maps.len() as u16 - i as u16;
            r.rank = i as u32 + 1;
            r.milliseconds = 712345;
            for (entry, who) in r.members.iter_mut().zip(&people[..members]) {
                *entry = (who.name.clone(), who.job, who.growth);
            }
        }
        ranking.best = Some(ranking.top[0].clone());
        let mut w = TowerWindow::new(ranking, &script)?;
        assert_eq!(w.slots, slots);
        let mut audio = crate::audio::SceneAudio::default();
        w.update(0, &mut audio);
        w.rights(1);
        assert!(w.actions.rights.is_none());
        let mut cards = TowerRewards {
            experience: if members == 1 { 0 } else { 1_100_000 },
            ..Default::default()
        };
        for seat in &mut cards.seats[..members] {
            *seat = vec![(0, 4774), (equipment, 500), (u32::MAX, 0), (1004, 3)];
            if members > 1 {
                seat.resize(slots, (0, 4059));
            }
        }
        let issued = cards.seats[0].len();
        w.reward(&mut assets, cards, players.map(|p| p.is_some()))?;
        w.rights(0);
        w.rights(1);
        w.reward(&mut assets, TowerRewards::default(), [false; 4])?;
        assert_eq!(w.actions.rights, Some(false));
        let total = w.flip_start() + (issued as i32 - 1) * 100 + 1100;
        let mut now = 0;
        let mut canvas = Canvas::desktop()?;
        for (ms, stage, frame) in [
            (500, Stage::Ranking, ""),
            (800, Stage::Ranking, ""),
            (1200, Stage::Ranking, ""),
            (500, Stage::Ranking, "rank"),
            (2500, Stage::Ranking, ""),
            (1499, Stage::Title, "title"),
            (800, Stage::Seats, ""),
            (500, Stage::Seats, "seats"),
            (500, Stage::Cards, ""),
            (180, Stage::Cards, "back"),
            (w.flip_start() - 180, Stage::Cards, ""),
            (25, Stage::Cards, "flip"),
            (total - w.flip_start() - 1025, Stage::Cards, ""),
            (1, Stage::Cards, ""),
            (998, Stage::Cards, "cards"),
            (1, Stage::Experience, ""),
            (239, Stage::Experience, "before"),
            (1, Stage::Experience, "flash"),
            (560, Stage::Experience, "exp"),
            (1200, Stage::Fade, ""),
            (500, Stage::Fade, ""),
            (16, Stage::Fade, "fade"),
            (683, Stage::Fade, ""),
            (1, Stage::Menu, "menu"),
        ] {
            now += ms;
            assert_eq!(w.update(now, &mut audio), stage == Stage::Menu);
            assert_eq!(w.stage, stage);
            assert_eq!(w.menu_actions().is_some(), stage == Stage::Menu);
            if frame.is_empty() {
                continue;
            }
            let mut scene = Scene::from_document(
                "tower",
                dnf_pvf::ui::Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            let mut panel = Panel {
                scene: &mut scene,
                assets: &mut assets,
                opacity: 255,
            };
            if w.menu() {
                panel.eplp(&w.actions, true)?;
            } else {
                panel.tower(&w, &mut font, players, local)?;
            }
            if frame == "exp" {
                let x = 326 - 152 * members as i32 / 2;
                let sprites = |path: &str, index: i32| {
                    scene
                        .specs
                        .iter()
                        .enumerate()
                        .filter_map(|(i, p)| match p {
                            Parameters::Image(img)
                                if img.sprite.path == path && img.sprite.frame == index =>
                            {
                                Some(scene.states[i].position)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                };
                assert_eq!(sprites(PRIZE_IMG, 7).len(), (slots - issued) * members);
                assert_eq!(sprites(PRIZE_IMG, 6).len(), members);
                assert_eq!(sprites(PRIZE_IMG, 4).len(), issued * members);
                assert_eq!(sprites(PRIZE_IMG, 5).len(), (issued - 1) * members);
                assert!(sprites("interface/clearreward.img", 10).contains(&[x + 5, 85]));
                assert!(sprites(&equ_icon.path, equ_icon.frame).contains(&[x + 5, 116]));
                assert!(
                    scene
                        .document()
                        .controls
                        .iter()
                        .any(|c| c.name.starts_with("tower-party:"))
                );
                for (text, pos) in [("冒险家", [x - 17, 53]), ("金币 4774", [x - 16, 93])] {
                    let i = scene
                        .states
                        .iter()
                        .position(|s| s.text.as_deref() == Some(text))
                        .context("missing reward text")?;
                    assert_eq!(scene.states[i].position, pos);
                    assert!(
                        matches!(&scene.specs[i], Parameters::Text(t) if t.alignment==1 && t.outline && t.width==200)
                    );
                }
            }
            if matches!(frame, "before" | "flash" | "exp") {
                assert_eq!(scene.find("tower-experience").is_ok(), frame != "before");
            }
            scene.render(&mut assets, &mut font, &mut canvas)?;
            if let Some(dir) = std::env::var_os("DNF_TOWER_FRAMES") {
                canvas.save(
                    &std::path::PathBuf::from(dir)
                        .join(format!("tower-{dungeon}-{members}-{frame}.png")),
                )?;
            }
            if frame == "exp" && members == 1 {
                // 关闭头像和两件物品的图像层再画一次。按实际宽屏行距比较，排除只有空框的回归。
                let drawn = canvas.pixels.clone();
                for (i, control) in scene.document().controls.iter().enumerate() {
                    if control.name.starts_with("tower-party:") {
                        let [dx, dy, width, height] = scene.visual_clips[&i];
                        assert_eq!(
                            [
                                control.position[0] + dx,
                                control.position[1] + dy,
                                width,
                                height
                            ],
                            [261, 50, 16, 16]
                        );
                    }
                }
                for (i, state) in scene.states.iter_mut().enumerate() {
                    if scene.visual_clips.contains_key(&i)
                        && matches!(scene.specs[i], Parameters::Animation { .. })
                    {
                        state.visible = false;
                    } else if matches!(state.position, [255, 85] | [255, 116]) {
                        assert_eq!(state.image_transform.unwrap().1, [0.71; 2]);
                        state.visible = false;
                    }
                }
                scene.render(&mut assets, &mut font, &mut canvas)?;
                for (left, top, side) in [(261, 50, 16), (259, 89, 20), (259, 120, 20)] {
                    let x = (canvas.ime_origin_x() + left) as usize;
                    assert!(
                        (top..top + side).any(|y| {
                            let start = y * canvas.width + x;
                            drawn[start..start + side] != canvas.pixels[start..start + side]
                        }),
                        "头像或奖励图标没有产生可见像素 {left} {top}"
                    );
                }
            }
        }
        assert!(!w.update(now + 1, &mut audio));
        let events = serde_json::to_string(&audio)?;
        for tag in ["M_RESULT", "EVILTOWER_UI_NEW", "EVILTOWER_UI_FLASH"] {
            assert_eq!(events.matches(tag).count(), 1);
        }
        assert_eq!(
            events.matches("R_EVILTOWER_UI_OPEN").count(),
            members * issued
        );
    }
    Ok(())
}

/// ACC0F0 长名截断与同字相邻的边界，数量不计入截断长度。
#[test]
fn tower_reward_names() {
    assert_eq!(
        reward::reward_name("一二三四五六七八九十甲"),
        "一二三四五六七八九十甲"
    );
    assert_eq!(
        reward::reward_name("一二三四五六七八九十甲乙"),
        "一二三四五六七八九十.."
    );
    assert_eq!(
        reward::reward_name("一二三四五六七八九十十乙"),
        "一二三四五六七八九.."
    );
}
