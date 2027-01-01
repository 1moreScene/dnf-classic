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
        ("npc:donate-power", 0xA71625),
        ("npc:create-agit", 0xA716CD), ("npc:delete-agit", 0xA71775),
        ("npc:upgrade-agit", 0xA7194F),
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
        if index == 18 {
            // 博肯两个扩展行也通过正式菜单分派，权限在显示时和点击时分别判断。
            use dnf_protocol::guild::{Command, GuildInfo, storage::Action};
            for grade in [0, 4, 3, 2, 1] {
                let mut member = GameUi::default();
                member.data.guild = Some(GuildInfo {
                    name: "同盟".into(), agit: true, master: grade == 1, ..Default::default()
                });
                member.data.guild_agit_stage = Some(1);
                member.data.guild_grade = Some(grade);
                let doc = Document { encoding: "utf-8-bom", controls: vec![] };
                let mut scene = Scene::from_document(&path, doc, &mut assets)?;
                scene.enable_wide_preview();
                let mut menu = Menu::load(&assets, index, [320,100], 1, &mut scene, &member)?
                    .context("missing Birken guild menu")?;
                menu.guild_permissions(&member, &assets)?;
                menu.draw(&mut scene, &mut assets, &mut font)?;
                member.npc.menu = Some(menu);
                assert_eq!(scene.find("npc:upgrade-agit").is_ok(), grade == 1);
                assert_eq!(scene.find("npc:donate-power").is_ok(), grade == 1);
                assert_eq!(scene.find("npc:guild-storage").is_ok(), (1..=3).contains(&grade));
                if (1..=3).contains(&grade) {
                    // 与正式场景一样，先渲染并登记按钮的命中矩形，再向该角色发送鼠标事件。
                    let mut canvas = crate::canvas::Canvas::desktop()?;
                    scene.render(&mut assets, &mut font, &mut canvas)?;
                    if grade == 1 && let Some(folder) = std::env::var_os("DNF_GUILD_FRAMES") {
                        canvas.save(&std::path::Path::new(&folder).join("birken.png"))?;
                    }
                    let key = if grade == 1 { "npc:upgrade-agit" } else { "npc:guild-storage" };
                    let id = scene.find(key)?;
                    let [x,y] = scene.state(id)?.position;
                    scene.pointer_move(Some([x+48,y+10]), &mut font)?;
                    assert_eq!(scene.hit().map(|hit| hit.0), Some(id.index()), "{grade} {key}");
                    scene.mouse(true, &mut font)?;
                    scene.mouse(false, &mut font)?;
                    let events = scene.drain_events();
                    let mut modal = None;
                    let (handled, request) = member.popup_menu_events(&assets, &mut scene, &events, &mut modal)?;
                    assert!(handled && modal.is_none());
                    assert_eq!(matches!(request, Some(Command::Storage(Action::Open))), grade != 1);
                    assert_eq!(member.service_open(), grade == 1);
                }
            }
        }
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
                menu.agit[2] &= agit == Some(true);
                menu.guild_storage &= agit == Some(true);
                menu.donate_power &= agit.is_some();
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
                    if control.name == "npc:guild-storage" {
                        assert_eq!(index, 18);
                        assert_eq!(scene.state(id)?.text.as_deref(), Some(assets.strings.getStr(21590)?));
                        rows.push("npc:guild-storage");
                        assert_eq!(scene.state(id)?.position, [320, 100 + 21 * rows.len() as i32]);
                        continue;
                    }
                    if control.name == "npc:donate-power" {
                        assert_eq!(scene.state(id)?.text.as_deref(), Some("捐赠"));
                    }
                    if !matches!(scene.parameters(id)?, Parameters::Button(_))
                        && !matches!(control.name.as_str(), "npc:upgrade-agit" | "npc:donate-power") {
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

/// 用博肯的实际 SHP 进入战点报价，检验权限、等级、点数、订单数量和确认时的二次检查。
#[test]
fn guild_ui_book_quote() -> Result<()> {
    use dnf_protocol::guild::GuildInfo;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut ui = GameUi::default();
    let mut modal = None;
    let mut scene = Scene::from_document(
        "town",
        dnf_pvf::ui::Document { encoding: "utf-8-bom", controls: vec![] },
        &mut assets,
    )?;
    scene.enable_wide_preview();
    let menu = Menu::load(&assets, 18, [320, 100], 1, &mut scene, &ui)?.context("missing Birken")?;
    assert_eq!(menu.shop, Some(37));
    ui.select_npc(&assets, &mut scene, menu, "npc:shop")?;
    let shop = ui.npc.shop.as_ref().context("missing Birken shop")?;
    let slot = shop.script.items.iter().position(|&id| id == 1200).context("missing book")?;
    let event = UiEvent {
        control: ControlId(0),
        name: "shop".into(),
        kind: EventKind::ShopItem(slot.try_into()?, 1200),
        window_generation: None,
    };
    let trade = Trade::Buy { shop: 37, id: 1200, count: 1 };
    let catalog = assets.equipped_catalog()?;
    let quote = price(catalog, &assets.pvf, &ui.data.inventory, trade)?;
    assert_eq!((quote.guild_points, quote.gold, quote.points), (500, 0, 0));
    assert!(price(catalog, &assets.pvf, &ui.data.inventory, Trade::Buy { shop: 37, id: 1200, count: 2 }).is_err());
    let rules = assets.guild_rules()?;
    let mut g = GuildInfo { master: true, level: rules.book_level.try_into()?, points: 499, ..Default::default() };
    assert!(!quote.can_buy(rules, None));
    assert!(!quote.can_buy(rules, Some(&g)));
    ui.data.guild = Some(g.clone());
    ui.trade_events(&assets, &mut scene, std::slice::from_ref(&event), &mut modal)?;
    let Some(Modal::Notice { message }) = modal.take() else { panic!("missing power shortage") };
    assert!(message.contains(&assets.strings.getStr(21606)?.replace("%d","1")));
    g.points += 1;
    g.master = false;
    assert!(!quote.can_buy(rules, Some(&g)));
    g.master = true;
    g.level -= 1;
    assert!(!quote.can_buy(rules, Some(&g)));
    g.level += 1;
    assert!(quote.can_buy(rules, Some(&g)));
    ui.data.guild = Some(g);
    ui.trade_events(&assets, &mut scene, &[event], &mut modal)?;
    assert!(ui.trade_message(&assets)?.contains(&assets.strings.getStr(21606)?.replace("%d", "500")));
    let accept = UiEvent {
        control: ControlId(0),
        name: "trade:accept".into(),
        kind: EventKind::Clicked,
        window_generation: Some(ui.manager.find(trade_window(trade)).unwrap().generation),
    };
    ui.data.guild.as_mut().unwrap().points = 0;
    let (handled, request) = ui.trade_events(&assets, &mut scene, &[accept], &mut modal)?;
    assert!(handled && request.is_none() && ui.npc.trade.is_none());
    Ok(())
}
