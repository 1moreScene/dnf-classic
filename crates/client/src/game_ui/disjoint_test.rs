/// 摊位控制与角色输入分离，重绘继承动画时钟，收摊撤销访客的未提交操作。
#[test]
fn common_skill_disjoint_booth() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let info = StoreInfo {
        owner: 42,
        title: assets.strings.getStr(44049)?.into(),
        town: 1,
        area: 0,
        position: [785, 158],
    };
    ui.store_notice(DISJOINT_STORE_INFO, &info.body()?)?;
    let mut scene = Scene::from_document(
        "disjoint",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    GameUi::draw_booth(
        &mut scene,
        &mut assets,
        &mut font,
        &info,
        [320, 280],
        Some(0),
    )?;
    let id = scene.find("disjoint:machine:42")?;
    scene.enable_wide_preview();
    let mut canvas = crate::canvas::Canvas::mobile()?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(
        scene.states[id.index()].animation.as_ref().unwrap().frame,
        0
    );
    scene.advance(120);
    scene.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(
        scene.states[id.index()].animation.as_ref().unwrap().frame,
        1
    );
    let hit = scene.find("disjoint:enter:42")?;
    let idle = super::window::snapshot(&mut scene, &mut assets, &mut font, "booth")?;
    scene.pointer_move(Some([320, 279]), &mut font)?;
    let hover = super::window::snapshot(&mut scene, &mut assets, &mut font, "booth-hover")?;
    assert_ne!(idle, hover);
    assert_eq!(scene.hit(), Some((hit.index(), 0)));
    ui.disjoint.visit = Some((42, 1, 500, 300));
    let mut visitor = Scene::from_document(
        "visitor",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    ui.tick_store(0);
    assert!(ui.tick_store(300));
    ui.draw_store(&mut visitor, &mut assets, &mut font)?;
    super::window::snapshot(&mut visitor, &mut assets, &mut font, "visitor")?;
    assert!(visitor.states[visitor.find("disjoint:use")?.index()].disabled);
    let item = Item {
        slot: 9,
        id: 1,
        ..Default::default()
    };
    let request = Command::Use {
        owner: 42,
        space: 0,
        slot: 9,
    };
    let bag = ui.data.inventory.spaces.entry(0).or_default();
    bag.insert(
        0,
        Item {
            additional: 500,
            ..Default::default()
        },
    );
    bag.insert(item.slot, item.clone());
    let click = UiEvent {
        control: crate::scene::ControlId(0),
        name: "disjoint:ok".into(),
        kind: EventKind::Clicked,
        window_generation: None,
    };
    let mut modal = None;
    for (i, mode) in ["replace", "funds", "success", "closed"]
        .into_iter()
        .enumerate()
    {
        let now = 3000 * i as u64;
        let bag = ui.data.inventory.spaces.get_mut(&0).unwrap();
        bag.insert(item.slot, item.clone());
        bag.get_mut(&0).unwrap().additional = 500;
        ui.disjoint.item = Some(item.clone());
        ui.disjoint.confirm = Some((Some(request.clone()), String::new()));
        assert!(
            ui.store_events(
                &assets,
                std::slice::from_ref(&click),
                None,
                now,
                &mut modal
            )?
            .1
            .is_none()
        );
        assert!(ui.disjoint.modal() && ui.disjoint.work.is_some());
        for dt in [0, 100, 200] {
            ui.tick_store(now + dt);
            assert_eq!(ui.disjoint.animation.phase, (dt / 100) as i32);
            if i == 0 {
                let mut work = Scene::from_document(
                    "visitor",
                    dnf_pvf::ui::Document {
                        encoding: "utf-8-bom",
                        controls: vec![],
                    },
                    &mut assets,
                )?;
                ui.draw_store(&mut work, &mut assets, &mut font)?;
                work.find("disjoint:work")?;
                super::window::snapshot(&mut work, &mut assets, &mut font, &format!("work-{dt}"))?;
            }
        }
        assert!(
            ui.submit_store(&assets, now + 2000, &mut modal, &mut false)?
                .is_none()
        );
        match mode {
            "replace" => {
                ui.data
                    .inventory
                    .spaces
                    .get_mut(&0)
                    .unwrap()
                    .get_mut(&9)
                    .unwrap()
                    .id += 1
            }
            "funds" => {
                ui.data
                    .inventory
                    .spaces
                    .get_mut(&0)
                    .unwrap()
                    .get_mut(&0)
                    .unwrap()
                    .additional -= 1
            }
            "closed" => {
                ui.store_notice(DISJOINT_STORE_CLOSED, &42u16.to_le_bytes())?;
            }
            _ => {}
        }
        let sent = ui.submit_store(&assets, now + 2001, &mut modal, &mut false)?;
        assert_eq!(sent.is_some(), mode == "success");
        assert!(
            ui.submit_store(&assets, now + 2100, &mut modal, &mut false)?
                .is_none()
        );
        if let Some(cmd) = sent {
            ui.store_result(&assets, cmd, Ok(Some((1, 500, 299))), &mut modal)?;
        }
        assert!(ui.disjoint.work.is_none());
        modal = None;
    }
    assert!(!ui.disjoint.visiting() && ui.disjoint.shops.is_empty());
    Ok(())
}
