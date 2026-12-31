/// 逐个登记项使用实际客户端的动画解码、菜单和商品图标消费者，避开桌面与账号。
#[test]
fn registered_npc_windows() -> Result<()> {
    use dnf_pvf::{
        appearance::numbered_paths,
        ui::{Control, Document},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.mount("item-summon-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut count = 0;
    let mut menus = Vec::new();
    let mut giveup_menus = Vec::new();
    let favor = dnf_pvf::npc::favor::FavorSettings::load(&assets.pvf)?;
    let mut gifts = 0;
    let mut missing = std::collections::BTreeSet::new();
    for (index, path) in numbered_paths(&assets.pvf.read("npc/npc.lst")?)? {
        if assets.pvf.read(&format!("npc/{path}")).is_err() {
            continue;
        }
        let npc = Npc::load(&assets.pvf, index)?;
        let mut scene = Scene::from_document(
            &path,
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        let id = scene.add_control(
            Control::new(
                "npc",
                [320, 240],
                Parameters::Animation {
                    path: npc.animation.clone(),
                },
            )?,
            &mut assets,
        )?;
        scene
            .register_npc(&mut assets, &mut font, id, index, &npc, "npc")
            .with_context(|| path.clone())?;
        if favor.ids.contains(&(index as u16)) {
            let m = Menu::load(&assets, index, [320, 240], favor.begin.into(), &mut scene, &GameUi::default())?
                .with_context(|| path.clone())?;
            assert_eq!(m.gift, Some(index as u16));
            let (face, n, _) = m
                .dialog
                .with_context(|| format!("missing gift dialog {path}"))?;
            assets.sprite(&face, n)?;
            gifts += 1;
        }
        if index == 1 {
            // 林纳斯的多发言者台词列出了两个完成编号，任意一项都可激活。
            let row=npc.dialogs.iter().find(|r|r.quests==[1,219]).context("missing Lin dialogue")?;
            let mut ui=GameUi::default();
            assert!(!Menu::eligible_dialog(row,1,&ui));
            for id in [1,219] {
                ui.completed_quests.insert(id);
                assert!(Menu::eligible_dialog(row,1,&ui));
                assert!(!Menu::eligible_dialog(row,0,&ui));
                ui.completed_quests.clear();
            }
            // 对照 test_native_npc，最上方命中的一个像素走主体指针。
            let target = scene.town_npcs.last().context("missing teacher")?;
            let top = target.rect[1];
            assert!(!target.teaches(0, top));
            assert!(target.teaches(0, top + 1));
            assert!(target.teaches(0, target.head - 1));
            assert!(!target.teaches(0, target.head));
        }
        for frame in &assets.animation(&npc.animation)?.frames {
            if let Some((image, frame)) = &frame.image {
                assets
                    .sprite(image, *frame)
                    .with_context(|| format!("{path} {image} {frame}"))?;
            }
        }
        count += 1;
        if let Some(menu) =
            Menu::load(&assets, index, [320, 240], 1, &mut scene, &GameUi::default()).with_context(|| path.clone())?
        {
            if let Some(machine) = menu.machine {
                dnf_pvf::npc::vending::VendingGroup::load(&assets.pvf, machine, 1)?;
                continue;
            }
            menu.draw(&mut scene, &mut assets, &mut font)
                .with_context(|| path.clone())?;
            // 直接检查建好的控件，覆盖登录角色不一定有资格显示的副职业和公会操作。
            for (i, control) in scene.document().controls.iter().enumerate().skip(scene.modal_start) {
                let Parameters::Button(button) = scene.parameters(scene.id(i)?)? else {
                    continue;
                };
                for frame in button.frames {
                    let sprite = assets.sprite(&button.path, frame)?;
                    assert_eq!(
                        (sprite.width, sprite.height), (100, 21),
                        "{path} {} {} [{frame}]", control.name, button.path
                    );
                }
                if control.name == "npc:giveup" {
                    assert_eq!(button.path, "interface/popup02.img");
                    assert_eq!(button.frames, [145, 146, 147, 145]);
                    giveup_menus.push(index);
                }
            }
            menus.push(index);
            for key in [menu.shop, menu.product].into_iter().flatten() {
                let shop = ItemShop::load(&assets.pvf, key.try_into()?)?;
                for item in shop.items.into_iter().filter_map(|n| u32::try_from(n).ok()) {
                    if assets.equipment()?.icon(item).is_err()
                        || assets.missing_item_icons.contains(&item)
                    {
                        missing.insert(item);
                        continue;
                    }
                    item_icon(
                        &mut scene,
                        &mut assets,
                        &format!("item:{item}"),
                        item,
                        [0, 0],
                    )?;
                }
            }
        }
    }
    assert!(missing.is_empty(), "missing items {missing:?}");
    assert_eq!(menus.len(), 51);
    giveup_menus.sort_unstable();
    assert_eq!(giveup_menus, [10, 12, 13, 28]);
    assert_eq!(count, 64);
    assert_eq!(gifts, favor.ids.len());
    assert!(menus.contains(&1000) && menus.contains(&1001) && menus.contains(&1005));
    Ok(())
}

/// 逐个登记号和职业检查最终按钮坐标。以 EXE 中定位控件的调用地址独立核对顺序。
#[test]
fn registered_npc_command_order() -> Result<()> {
    use dnf_pvf::{appearance::numbered_paths, ui::Document};
    use std::collections::BTreeSet;

    // A70EB0 的 NPC 分支每追加一行都先调用 BC9630。同一命令的互斥分支取首个调用点。
    let calls = [
        ("npc:talk", 0xA71018), ("npc:shop", 0xA7108E), ("npc:learn", 0xA71160),
        ("npc:quest", 0xA71256), ("npc:stamina", 0xA712CA), ("npc:cash", 0xA7133E),
        ("npc:guild", 0xA713DA), ("npc:upgrade", 0xA71520), ("npc:amplify", 0xA71590),
        ("npc:create-agit", 0xA716CD), ("npc:delete-agit", 0xA71775),
        ("npc:disjoint", 0xA71A67), ("npc:convert", 0xA71AD7), ("npc:production", 0xA71B4B),
        ("npc:power", 0xA71C26), ("npc:power-war", 0xA71D10), ("npc:travel", 0xA71E91),
        ("npc:repair-machine", 0xA72072), ("npc:upgrade-machine", 0xA72123),
        ("npc:giveup", 0xA72213),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut seen = BTreeSet::new();
    let mut menus = BTreeSet::new();
    let ui = GameUi::default();
    for (index, path) in numbered_paths(&assets.pvf.read("npc/npc.lst")?)? {
        if index == 16 {
            continue; // 本版归档缺少 board_pub.npc。
        }
        for job in 0..dnf_pvf::equipment::JOBS.len() {
            for (quests, agit) in [(false, None), (true, Some(false)), (true, Some(true))] {
                let doc = Document { encoding: "utf-8-bom", controls: vec![] };
                let mut scene = Scene::from_document(&path, doc, &mut assets)?;
                scene.npc_job = job as u8;
                let Some(mut menu) = Menu::load(&assets, index, [320, 100], 1, &mut scene, &ui)? else {
                    continue;
                };
                if menu.machine.is_some() {
                    continue;
                }
                // 只测试排列。分别插入任务及管理命令，不把这些测试条件当成实际角色资格。
                menu.quests = quests;
                menu.guild = menu.guild.map(|_| agit.is_some());
                menu.agit[0] &= agit == Some(false);
                menu.agit[1] &= agit == Some(true);
                menu.power_manager = agit.is_some();
                if agit.is_some() {
                    menu.power_state = match menu.power {
                        Some(2 | 4) => 1,
                        Some(3 | 5) => 2,
                        _ => 0,
                    };
                } else {
                    menu.manage = [false; 2];
                    menu.giveup = None;
                }
                menu.draw(&mut scene, &mut assets, &mut font).with_context(|| path.clone())?;
                let mut previous = 0;
                let mut rows = Vec::new();
                for (i, control) in scene.document().controls.iter().enumerate().skip(scene.modal_start) {
                    let id = scene.id(i)?;
                    if !matches!(scene.parameters(id)?, Parameters::Button(_)) {
                        continue;
                    }
                    let &(name, address) = calls.iter().find(|(name, _)| *name == control.name)
                        .with_context(|| format!("{path} {}", control.name))?;
                    assert!(previous < address, "{path} {job} {rows:?} -> {name}");
                    previous = address;
                    seen.insert(name);
                    rows.push(name);
                    assert_eq!(scene.state(id)?.position, [320, 100 + 21 * rows.len() as i32],
                               "{path} {job} {name}");
                }
                assert!(!rows.is_empty(), "{path} {job}");
                menus.insert(index);
                println!("{index}\t{path}\t{job}\t{agit:?}\t{}", rows.join(" "));
            }
        }
    }
    assert_eq!(menus.len(), 51, "{menus:?}");
    assert_eq!(seen.len(), calls.len(), "{seen:?}");
    Ok(())
}
