//! 用真实 PVF、UI、IMG、ANI 构建 854×480 宠物物品栏与两个模态窗口。
use super::*;
use crate::{canvas::Canvas, game_ui::WindowKind};
use dnf_protocol::{
    Character,
    inventory::Item,
    player::{CharacterDetails, CharacterStats, EquippedItem},
};
use std::path::Path;

/// 两只相同模板的实例保留独立 UID。19 号穿戴槽的等级以实例表为准。
fn player(assets: &Assets) -> Result<GameUi> {
    let mut ui = GameUi::default();
    ui.data.actor_id = Some(1);
    ui.data.details = vec![CharacterDetails {
        actor_id: 1,
        experience: 0,
        stats: CharacterStats { raw: vec![0; 83] },
        equipment: vec![EquippedItem {
            slot: 19,
            id: 63001,
            durability: 1,
            look: 63001,
            additional: 123,
            attribute: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }],
        skills: vec![],
        creature_level: 1,
        extensions: [0; 3],
    }];
    let growth = CreatureGrowth::load(&assets.pvf)?;
    let info = definition(assets, 63001)?.context("missing creature 63001")?;
    let name = assets.script_text(info.name.as_ref().context("missing creature name")?)?;
    for (uid, level, stomach) in [(123, 30, 45), (124, info.start.try_into()?, 100)] {
        let index = usize::from(level - 1_u8);
        ui.data.creatures.insert(
            uid,
            Record {
                uid,
                stomach,
                level,
                name: name.clone(),
                no_charge: false,
                experience: (growth.thresholds[index] + growth.thresholds[index + 1]) / 2,
            },
        );
    }
    for (slot, id, additional) in [
        (0, 63006, 1),
        (1, 63001, 124),
        (140, 63501, 1),
        (141, 64000, 1),
        (142, 64501, 1),
        (189, 24, 2),
        (190, 25, 2),
        (191, 26, 2),
    ] {
        ui.data.inventory.spaces.entry(7).or_default().insert(
            slot,
            Item {
                slot,
                id,
                additional,
                durability: 1,
                ..Default::default()
            },
        );
    }
    Ok(ui)
}

/// 桌面和触屏在同一宽屏原点建立空白测试场景。
fn blank(assets: &mut Assets) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "creature",
        dnf_pvf::ui::Document {
            encoding: "UTF-8",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    Ok(scene)
}

/// 宠物和物品详情共用同一个角色等级。
fn owner() -> Character {
    Character {
        slot: 0,
        name: "测试".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    }
}

/// 为各个物品页和模态窗重新创建场景，便于检查控件重建时的数据绑定。
fn inventory(ui: &mut GameUi, assets: &mut Assets, font: &mut Font) -> Result<Scene> {
    let mut scene = blank(assets)?;
    let character = owner();
    let h = ui.manager.open(WindowKind::Resident(2), [334, 40])?;
    scene.items.bind(ui, &character, None);
    scene.items.window = Some(ui.item_info.clone());
    ui.scroll_inventory_window(
        &mut scene,
        assets,
        font,
        ui.manager.window(h)?,
        &character,
        None,
    )?;
    Ok(scene)
}

/// 桌面统一为 854×480，触屏按测试指定的横屏比例生成离屏画面。
fn render(scene: &mut Scene, assets: &mut Assets, font: &mut Font, name: &str) -> Result<()> {
    scene.enable_wide_preview();
    let mut canvas = if scene.touch_controls {
        Canvas::mobile()?
    } else {
        Canvas::desktop()?
    };
    scene.render(assets, font, &mut canvas)?;
    if let Some(dir) = std::env::var_os("DNF_CREATURE_UI_SCREEN_DIR") {
        canvas.save(&Path::new(&dir).join(format!("{name}.png")))?;
    }
    Ok(())
}

/// 用完整底栏、球形槽和窗口管理器验证缩放，确保 19 像素头像完整落入投影后的右边界。
fn check_hud(assets: &mut Assets, font: &mut Font) -> Result<()> {
    use crate::game_ui::{PlayerStatus, options::HudScale};
    use dnf_game::{combat::damage::DamageRules, jobs::player::PlayerCharacter};
    let mut ui = player(assets)?;
    let actor = PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let status = PlayerStatus::from_player(1, &actor, &rules);
    ui.hud.update_gauges(0, status.gauges()?, None)?;
    for percent in [50, 100, 125] {
        ui.options.hud_scale = HudScale::restored(Some(percent));
        let mut scene = blank(assets)?;
        ui.build(&mut scene, assets, font, &owner(), Some(&status))?;
        assert_eq!(i32::from(scene.hud_layout.percent), percent);
        for key in [
            "background",
            "creature-frame",
            "creature-icon",
            "creature-exp",
        ] {
            let id = scene.find(&format!("hud:{key}"))?;
            assert!(scene.hud_layout.contains(id.index()));
        }
        let icon = scene.find("hud:creature-icon")?;
        let offset = scene.states[icon.index()].position;
        assert_eq!(offset, [620, 395]);
        let [x, y, w, h] = scene.hud_rect(icon.index(), [offset[0], offset[1], 19, 19]);
        assert_eq!(
            [x, y],
            [
                320 + 3 * percent,
                480 + (-85 * percent + 50).div_euclid(100)
            ]
        );
        let [left, _, width, _] =
            scene
                .hud_layout
                .rect([0, 0, crate::town::VIEW_WIDTH, crate::town::mobile::HEIGHT]);
        assert!(x + w <= left + width && y + h < 480 && w > 0 && h > 0);
        let exp = scene.find("hud:creature-exp")?;
        assert_eq!(scene.visual_clips[&exp.index()][2], 32);
        render(&mut scene, assets, font, &format!("hud-{percent}"))?;
    }
    let mut scene = blank(assets)?;
    for (x, times) in [(120, [1000, 1000]), (200, [2000, 0]), (280, [0, 2000])] {
        draw_creature_charge(assets, &mut scene, [x, 168], 30, 1500, times, true)?;
    }
    render(&mut scene, assets, font, "charge")
}

/// 测试真实触区中央像素，标签的文字高度不能限制可点击区域。
fn button_center(scene: &Scene, id: crate::scene::ControlId) -> [i32; 2] {
    let [x, y, w, h] = scene.activation_rects[&id.index()];
    let point = [x + w / 2, y + h / 2];
    assert!(h >= 40);
    assert_eq!(
        scene.hit_record_at(point).map(|hit| hit.control),
        Some(id.index())
    );
    point
}

/// 实际进入触屏宠物页，沿用登记到格子的触摸操作，确认模态区域阻断底层物品。
fn check_touch(assets: &mut Assets, font: &mut Font) -> Result<()> {
    use crate::town::mobile;
    let mut ui = player(assets)?;
    let handle = ui.manager.open(WindowKind::Resident(2), [334, 40])?;
    for (ratio, page, slot, expected, image) in [
        (16, 0, 19, 63001, "mobile-pet"),
        (20, 0, 0, 63006, "mobile-egg"),
        (20, 1, 140, 63501, "mobile-artifacts"),
        (20, 2, 189, 24, "mobile-feed"),
        (20, 2, 190, 25, "mobile-card"),
        (20, 2, 191, 26, "mobile-permission"),
    ] {
        ui.data.creatures.get_mut(&123).unwrap().no_charge = expected == 26;
        mobile::configure(ratio, 9);
        let mut scene = blank(assets)?;
        scene.touch_controls = true;
        let address = ItemAddress {
            space: if slot == 19 { 3 } else { 7 },
            slot,
            id: expected,
        };
        ui.inventory.creature_page = page;
        ui.inventory.touch_selection = (slot != 19).then_some((handle.generation, address));
        scene.items.bind(&ui, &owner(), None);
        ui.touch_inventory(
            &mut scene,
            assets,
            font,
            ui.manager.window(handle)?,
            None,
            true,
        )?;
        if slot == 19 {
            scene.find("inventory:detail:creature-preview:123:0")?;
            scene.find("inventory:detail:creature-stomach")?;
        }
        if CREATURE_CONSUMABLE_SLOTS.contains(&slot) {
            let label = item_info::creature_text(assets, expected, "name")?.unwrap();
            let title = scene.find("inventory:detail:name")?;
            assert_eq!(scene.state(title)?.text.as_deref(), Some(label.as_str()));
            let pages = scene.touch_item_pages(assets, font, address)?;
            let body = pages
                .iter()
                .flat_map(|p| p.entries())
                .map(|(_, text, _, _)| text)
                .collect::<String>();
            assert!(body.contains(&label) && body.contains("宠物"));
        }
        let use_id = scene.find("inventory:touch-use")?;
        render(&mut scene, assets, font, image)?;
        let point = button_center(&scene, use_id);
        scene.pointer_move(Some(point), font)?;
        scene.mouse(true, font)?;
        scene.mouse(false, font)?;
        assert!(
            scene
                .events
                .iter()
                .any(|e| matches!(e.kind,EventKind::ItemRightClicked(a) if a == address))
        );
        let result = ui.creature_item(assets, &scene, address, true)?;
        if expected == 26 {
            assert!(matches!(&result, Some(InventoryCommand::Creature(
                Command::UseStackable { slot: 191 }
            ))));
        }
        if let Some((action, h)) = ui.creature_popup() {
            let (prefix, screen) = if action.hatch() {
                ui.inventory_confirmation(&mut scene, assets, font, ui.manager.window(h)?)?;
                ("seal", "mobile-hatch")
            } else {
                ui.creature_rename_window(&mut scene, assets, font, ui.manager.window(h)?)?;
                let input = scene.find("creature-rename:edit")?;
                scene.set_text(input, "新名字", font)?;
                ("creature-rename", "mobile-rename")
            };
            assert!(use_id.index() < scene.modal_start);
            render(&mut scene, assets, font, screen)?;
            assert!(scene.hit_record_at(point).is_none());
            button_center(&scene, scene.find(&format!("{prefix}:cancel"))?);
            let accept = button_center(&scene, scene.find(&format!("{prefix}:accept"))?);
            scene.pointer_move(Some(accept), font)?;
            scene.mouse(true, font)?;
            scene.mouse(false, font)?;
            let events = scene.drain_events();
            assert!(
                ui.creature_confirmation(assets, &scene, &events, action, h, true)?
                    .is_some()
            );
        } else {
            assert!(result.is_some());
        }
    }
    mobile::configure_desktop();
    Ok(())
}

/// 点击时使用实际窗口的代际。
fn confirm(
    ui: &mut GameUi,
    assets: &Assets,
    scene: &Scene,
    control: &str,
) -> Result<Option<InventoryCommand>> {
    let (action, handle) = ui.creature_popup().context("missing popup")?;
    let event = UiEvent {
        control: scene.find(control)?,
        name: control.to_owned(),
        kind: EventKind::Clicked,
        window_generation: Some(handle.generation),
    };
    ui.creature_confirmation(assets, scene, &[event], action, handle, true)
}

/// 检查同模板、宠物蛋、饲料、改名、取消、覆盖旧槽和装备三类结果。
#[test]
fn inventory_windows_and_commands() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = player(&assets)?;
    let mut scene = inventory(&mut ui, &mut assets, &mut font)?;
    scene.find("creature:creature-preview:123:0")?;
    scene.find("creature:creature-stomach")?;
    assert!((499..=500).contains(&experience_tenths(
        ui.data.active_creature().unwrap(),
        &CreatureGrowth::load(&assets.pvf)?
    )));
    render(&mut scene, &mut assets, &mut font, "pet")?;
    check_hud(&mut assets, &mut font)?;
    check_touch(&mut assets, &mut font)?;
    check_dungeon_moves(&mut ui, &assets, &mut scene)?;
    for (space, slot, id) in [(7, 1, 63001), (3, 19, 63001)] {
        let cmd = ui.creature_item(&assets, &scene, ItemAddress { space, slot, id }, true)?;
        assert!(matches!(
            cmd,
            Some(InventoryCommand::Move(Move::Move {
                equipped: Cell { slot: 19, .. },
                ..
            }))
        ));
    }
    for accept in [false, true] {
        let mut scene = inventory(&mut ui, &mut assets, &mut font)?;
        let egg = ItemAddress {
            space: 7,
            slot: 0,
            id: 63006,
        };
        assert!(ui.creature_item(&assets, &scene, egg, true)?.is_none());
        let (action, h) = ui.creature_popup().context("missing egg popup")?;
        assert!(action.hatch());
        ui.inventory_confirmation(&mut scene, &mut assets, &mut font, ui.manager.window(h)?)?;
        let image = if accept { "hatch" } else { "hatch-cancel" };
        render(&mut scene, &mut assets, &mut font, image)?;
        let cmd = confirm(
            &mut ui,
            &assets,
            &scene,
            if accept { "seal:accept" } else { "seal:cancel" },
        )?;
        assert_eq!(
            matches!(
                cmd,
                Some(InventoryCommand::Creature(Command::Hatch { slot: 0 }))
            ),
            accept
        );
        assert!(ui.creature_popup().is_none());
    }
    ui.inventory.creature_page = 1;
    for (slot, id, target) in [(140, 63501, 20), (141, 64000, 21), (142, 64501, 22)] {
        let cmd = ui.creature_item(&assets, &scene, ItemAddress { space: 7, slot, id }, true)?;
        assert!(
            matches!(cmd,Some(InventoryCommand::Move(Move::Move{bag,equipped})) if bag.id==id && equipped.slot==target)
        );
        let mut equipped = ui.data.details[0].equipment[0].clone();
        equipped.slot = target as u8;
        equipped.id = id;
        equipped.look = id;
        equipped.additional = 1;
        ui.data.details[0].equipment.push(equipped);
    }
    let mut scene = inventory(&mut ui, &mut assets, &mut font)?;
    for slot in 20..=22 {
        scene.find(&format!("creature:creature-link:{slot}"))?;
    }
    render(&mut scene, &mut assets, &mut font, "artifacts")?;
    scene.pointer = Some([346, 99]);
    render(&mut scene, &mut assets, &mut font, "skills")?;
    ui.inventory.creature_page = 2;
    let mut scene = inventory(&mut ui, &mut assets, &mut font)?;
    let feed = ItemAddress {
        space: 7,
        slot: 189,
        id: 24,
    };
    assert!(matches!(
        ui.creature_item(&assets, &scene, feed, false)?,
        Some(InventoryCommand::Creature(Command::UseStackable { slot: 189 }))
    ));
    let permission = ItemAddress { space: 7, slot: 191, id: 26 };
    assert!(!usable(&assets, &ui.data, 26, true)?);
    assert!(ui.creature_item(&assets, &scene, permission, true)?.is_none());
    ui.data.creatures.get_mut(&124).unwrap().no_charge = true;
    assert!(!usable(&assets, &ui.data, 26, true)?);
    ui.data.creatures.get_mut(&123).unwrap().no_charge = true;
    assert!(matches!(
        ui.creature_item(&assets, &scene, permission, true)?,
        Some(InventoryCommand::Creature(Command::UseStackable { slot: 191 }))
    ));
    assert!(ui.creature_popup().is_none());
    ui.data.creatures.get_mut(&123).unwrap().no_charge = false;
    ui.data.creatures.get_mut(&124).unwrap().no_charge = false;
    let card = ItemAddress {
        space: 7,
        slot: 190,
        id: 25,
    };
    assert!(ui.creature_item(&assets, &scene, card, false)?.is_none());
    assert!(ui.creature_popup().is_none());
    assert!(ui.creature_item(&assets, &scene, card, true)?.is_none());
    let (_, h) = ui.creature_popup().context("missing rename popup")?;
    ui.creature_rename_window(&mut scene, &mut assets, &mut font, ui.manager.window(h)?)?;
    let edit = scene.find("creature-rename:edit")?;
    let rules = name_rules(&assets)?;
    assert_eq!(rules.prohibited.len(), 77);
    assert_eq!(rules.slang.entries.len(), 430);
    assert!(!rules.accepts("As\te\nxZ"));
    assert!(rules.accepts("SEX"));
    for name in ["", rules.prohibited.first().unwrap().as_str(), "Ase xZ"] {
        assert!(!rules.accepts(name));
        scene.set_text(edit, name, &mut font)?;
        assert!(confirm(&mut ui, &assets, &scene, "creature-rename:accept")?.is_none());
        assert!(ui.creature_popup().is_some());
    }
    scene.set_text(edit, "新名字", &mut font)?;
    render(&mut scene, &mut assets, &mut font, "rename")?;
    let cmd = confirm(&mut ui, &assets, &scene, "creature-rename:accept")?;
    assert!(
        matches!(cmd,Some(InventoryCommand::Creature(Command::Rename{slot:190,name})) if name=="新名字")
    );
    let mut scene = inventory(&mut ui, &mut assets, &mut font)?;
    assert!(ui.creature_item(&assets, &scene, card, true)?.is_none());
    let (_, h) = ui.creature_popup().context("missing rename popup")?;
    ui.creature_rename_window(&mut scene, &mut assets, &mut font, ui.manager.window(h)?)?;
    ui.data.details[0].equipment[0].additional = 124;
    assert!(confirm(&mut ui, &assets, &scene, "creature-rename:accept")?.is_none());
    assert!(ui.creature_popup().is_none());
    ui.data.details[0].equipment.clear();
    assert!(ui.creature_item(&assets, &scene, feed, true)?.is_none());
    check_claim(&mut ui, &mut assets, &mut font, &scene)?;
    check_previews(&mut assets, &mut font)?;
    Ok(())
}

/// 通过副本实际事件入口检查穿戴与同页拖动，跨页移动和死亡穿戴均不能生成请求。
fn check_dungeon_moves(ui: &mut GameUi, assets: &Assets, scene: &mut Scene) -> Result<()> {
    use dnf_game::{character::equipment::EquipmentCoolTimes, jobs::player::PlayerCharacter};
    let mut player = PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let times = EquipmentCoolTimes::default();
    let event = UiEvent {
        control: scene.find("inventory:creature-item:1")?,
        name: "inventory:creature-item:1".into(),
        kind: EventKind::Clicked,
        window_generation: ui
            .manager
            .find(WindowKind::Resident(2))
            .map(|h| h.generation),
    };
    let source = ItemAddress {
        space: 7,
        slot: 1,
        id: 63001,
    };
    let mut modal = None;
    for (space, slot, id, dead) in [
        (7, 2, 0, false),
        (7, 143, 0, false),
        (3, 19, 63001, false),
        (3, 19, 63001, true),
    ] {
        let event = UiEvent {
            kind: EventKind::ItemDropped {
                source,
                destination: ItemAddress { space, slot, id },
            },
            ..event.clone()
        };
        player.runtime.hp.dead = dead;
        let command = ui.inventory_events(
            assets,
            &[event],
            scene,
            &mut player,
            &mut modal,
            None,
            Some(&times),
            0,
        )?;
        if dead || slot == 143 {
            assert!(command.is_none());
        } else if space == 3 {
            assert!(matches!(
                command,
                Some(InventoryCommand::Move(Move::Move { .. }))
            ));
        } else {
            assert!(matches!(
                command,
                Some(InventoryCommand::Move(Move::Swap { space: 7, .. }))
            ));
        }
    }
    Ok(())
}

/// 领取窗按真实类别决定单件领取或选择数量，预览不借用同 UID 宠物实例。
fn check_claim(
    ui: &mut GameUi,
    assets: &mut Assets,
    font: &mut Font,
    previous: &Scene,
) -> Result<()> {
    let mut event = UiEvent {
        control: previous.id(0)?,
        name: "claim:open".to_string(),
        kind: EventKind::Clicked,
        window_generation: None,
    };
    ui.claim_event(&event, previous, assets)?;
    event.name = "claim:tab:6".into();
    ui.claim_event(&event, previous, assets)?;
    let h = ui.manager.find(WindowKind::ItemClaim).unwrap();
    for id in [63001, 63006, 63501, 24] {
        event.name = "claim:search".into();
        event.kind = EventKind::TextChanged(id.to_string());
        ui.claim_event(&event, previous, assets)?;
        let mut scene = Scene::from_document(
            "claim",
            dnf_pvf::ui::Document {
                encoding: "UTF-8",
                controls: vec![],
            },
            assets,
        )?;
        ui.item_claim
            .build(&mut scene, assets, font, ui.manager.window(h)?, true)?;
        event.name = format!("claim:take:{id}");
        event.kind = EventKind::Clicked;
        event.control = scene.find(&event.name)?;
        if id == 24 {
            render(&mut scene, assets, font, "claim")?
        }
        ui.claim_event(&event, &scene, assets)?;
        assert_eq!(ui.take_claim().is_some(), id != 24);
        assert_eq!(ui.inventory.stack_number.is_some(), id == 24);
    }
    Ok(())
}

/// 逐个穿戴本版本所有宠物本体，使用实际 ANI 及其附层绘制，验证每个模板的技能说明。
fn check_previews(assets: &mut Assets, font: &mut Font) -> Result<()> {
    let mut ui = player(assets)?;
    let bodies: Vec<_> = assets
        .equipped_catalog()?
        .0
        .iter()
        .filter(|(_, e)| e.slot == 19 && e.parameters.as_ref().and_then(|v| v.sub_type) == Some(0))
        .map(|(&id, _)| id)
        .collect();
    assert_eq!(bodies.len(), 40);
    let mut canvas = Canvas::desktop()?;
    for id in bodies {
        let trial = id == 63001;
        ui.data.creatures.get_mut(&123).unwrap().no_charge = trial;
        let active = &mut ui.data.details[0].equipment[0];
        active.id = id;
        active.look = id;
        let mut scene =
            inventory(&mut ui, assets, font).with_context(|| format!("preview {id}"))?;
        scene.enable_wide_preview();
        scene.find("creature:creature-preview:123:0")?;
        hud(&mut scene, assets, &ui.data, &Default::default())?;
        scene.find("hud:creature-icon")?;
        scene.items.touch_bag = Some(0);
        let pages = scene.touch_item_pages(
            assets,
            font,
            ItemAddress {
                space: 3,
                slot: 19,
                id,
            },
        )?;
        assert!(
            pages
                .iter()
                .flat_map(|p| p.entries())
                .any(|(_, text, _, _)| text.contains("45/100")),
            "{id}"
        );
        let label = assets.strings.getStr(2246)?;
        assert_eq!(
            pages.iter().flat_map(|p| p.entries()).any(|(_, text, _, _)| text.contains(label)),
            trial,
            "{id}"
        );
        scene
            .render(assets, font, &mut canvas)
            .with_context(|| format!("draw {id}"))?;
    }
    Ok(())
}

/// 5338D5、5338E9 分别把普通、额外蓄气映射到 0..40 和 40..64，满蓄气后隐藏。
#[test]
fn charge_phases() {
    let both = [1000, 2000];
    assert_eq!(charge(0, both, true), Some((36, 0)));
    assert_eq!(charge(500, both, true), Some((36, 20)));
    assert_eq!(charge(1000, both, true), Some((36, 40)));
    assert_eq!(charge(2000, both, true), Some((36, 52)));
    assert_eq!(charge(3000, both, true), None);
    assert_eq!(charge(500, both, false), Some((57, 32)));
    assert_eq!(charge(1000, both, false), None);
    assert_eq!(charge(1000, [0, 2000], true), Some((58, 32)));
    assert_eq!(charge(1000, [0, 2000], false), None);
}

/// 535250 进食边界、角色冷却和当前实例效果，验证切换同种宠物也不迁移加速。
#[test]
fn creature_auto_feed() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.equipment()?;
    let mut ui = player(&assets)?;
    for (stomach, slot) in [(11, None), (0, None), (10, Some(189))] {
        ui.data.creatures.get_mut(&123).unwrap().stomach = stomach;
        assert_eq!(ui.creature_feed_slot(&assets, 0)?, slot);
    }
    for (opcode, duration) in [(185, 10_i32), (188, 300)] {
        let mut body = vec![1, 24, 0, 0, 0];
        body.extend(duration.to_le_bytes());
        ui.restore_item_cool_times(
            &mut assets,
            &dnf_protocol::Frame {
                kind: 0,
                opcode,
                body,
            },
            0,
        )?;
    }
    assert_eq!(ui.creature_feed_slot(&assets, 9000)?, None);
    assert_eq!(ui.creature_feed_slot(&assets, 10001)?, Some(189));
    assert_eq!(ui.data.creature_feed_rate(), -20);
    ui.data.details[0].equipment[0].additional = 124;
    assert_eq!(ui.data.creature_feed_rate(), 0);
    Ok(())
}
