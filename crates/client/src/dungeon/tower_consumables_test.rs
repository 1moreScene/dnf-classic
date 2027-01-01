//! 真实 STK 和 DGN 驱动的背包、快捷栏、药效与独立冷却检查。
use super::*;
use crate::{
    game_ui::{GameUi, InventoryCommand, item_info::ItemAddress},
    scene::{ControlId, EventKind, UiEvent},
};
use dnf_game::character::{equipment::EquipmentCoolTimes, item_cool_time::StackableCoolTimes};
use dnf_protocol::inventory::Item;

/// 模拟两个输入源。发起命令前不能扣件，服务器同意后才在使用者身上应用效果。
#[test]
fn tower_consumable_inputs() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut scene = Scene::from_document(
        "test",
        dnf_pvf::ui::Document {
            encoding: "UTF-8",
            controls: vec![],
        },
        &mut assets,
    )?;
    let mut ui = GameUi::default();
    let wear = EquipmentCoolTimes::default();
    for dungeon in [11000, 11001] {
        let (mut room, mut actor) = room_fixture_test::setup(&mut assets, 0)?;
        let script = dnf_pvf::town::dungeon::DungeonScript::load(&assets.pvf, dungeon)?;
        let table = dnf_pvf::parameter::TowerEqualization::load(&assets.pvf, &script)?;
        actor
            .player
            .install_tower_skills(&assets.pvf, &table, &[])?;
        for id in std::iter::once(1004).chain(6500..=6525) {
            let allowed = id != 6515 && (id != 1004 || dungeon == 11001);
            for quick in [true, false] {
                let slot = if quick { 3 } else { 57 };
                ui.data.inventory.spaces.entry(0).or_default().insert(
                    slot,
                    Item {
                        id,
                        slot,
                        additional: 2,
                        ..Default::default()
                    },
                );
                let right_click = [UiEvent {
                    control: ControlId(0),
                    name: String::new(),
                    window_generation: None,
                    kind: EventKind::ItemRightClicked(ItemAddress { id, slot, space: 0 }),
                }];
                let command = ui.inventory_events(
                    &assets,
                    if quick { &[] } else { &right_click },
                    &mut scene,
                    &mut actor.player,
                    &mut None,
                    quick.then_some(slot),
                    Some(&wear),
                    0,
                )?;
                assert_eq!(
                    matches!(command, Some(InventoryCommand::Use(c)) if (c.id,c.slot)==(id,slot)),
                    allowed,
                    "{dungeon}/{id}/{slot}"
                );
                assert_eq!(ui.data.inventory.item(0, slot).unwrap().additional, 2);
            }
        }
        // 6516、6517 的类别不同，同帧各用一件。用早于截止点的一帧和截止点检查冷却。
        let mut times = StackableCoolTimes::default();
        let now = actor.player.runtime.resources.now_ms;
        actor.player.runtime.assign_hp(1, true);
        actor.player.usage.mp.value = 1;
        for id in [6516, 6517] {
            room.used_stackable(&mut actor, &assets.pvf, id, 100, &mut times)?;
            let rule = actor.catalog.1.stackables[&id].cool_time;
            assert!(times.cooling(id, rule, 10099));
            assert!(!times.cooling(id, rule, 10100));
        }
        actor
            .effects
            .advance_restores(&mut actor.player, now + 1000)?;
        assert!(actor.player.runtime.hp.value > 1 && actor.player.usage.mp.value > 1);
    }
    Ok(())
}

/// 用六次迅捷与一次圣护交错，验证分类上限、第一件替换及最后一件的精确截止时刻。
#[test]
fn tower_consumable_categories() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut actor) = room_fixture_test::setup(&mut assets, 0)?;
    let mut times = StackableCoolTimes::default();
    let values = |a: &ActiveCharacter| -> Result<[f32; 4]> {
        let stats = &a.player.runtime.attributes;
        Ok([
            stats.get("[move speed]")?.multiplier,
            stats.get("[attack speed]")?.multiplier,
            stats.weapon_attack[0].multiplier,
            stats.equipment_defense[0].multiplier,
        ])
    };
    let initial = values(&actor)?;
    let check = |a: &ActiveCharacter, speed: i32, sacred: i32| -> Result<()> {
        let current = values(a)?;
        for (i, count) in [speed, speed, sacred, sacred].into_iter().enumerate() {
            assert!(
                (current[i] - initial[i] - count as f32 * 0.05).abs() < 0.00001,
                "{current:?}/{initial:?} {i}: {count}"
            );
        }
        Ok(())
    };
    for i in 0..6 {
        let now = i * 10_000;
        actor.player.runtime.resources.now_ms = now;
        room.used_stackable(&mut actor, &assets.pvf, 6518, now, &mut times)?;
        if i == 2 {
            room.used_stackable(&mut actor, &assets.pvf, 6519, now, &mut times)?;
        }
        check(&actor, (i + 1).min(5), i32::from(i >= 2))?;
    }
    for (now, speed, sacred) in [
        (300_000, 5, 1),
        (310_000, 4, 1),
        (320_000, 3, 0),
        (349_999, 1, 0),
        (350_000, 0, 0),
    ] {
        actor
            .projection
            .expire_stats(&mut actor.player.runtime.attributes, now)?;
        check(&actor, speed, sacred)?;
    }
    Ok(())
}
