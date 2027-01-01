//! 按死亡之塔本层 MAP 的怪物与 APC 记录建立战场，复核状态附层和装备动作。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::{
    character::{action_entry::ActionMotion, active_status::ActiveStatus::Burn},
    global::animation::GetAnimationFrameIndex,
};
use dnf_protocol::dungeon::{MapCreateInfo, MapMonster, Notification, SelectDungeon};
use dnf_pvf::{monster::MonsterDocument, town::WorldMap};

/// 前置楼层只提交换层通知。目标楼层按原 MAP 的固定出场记录和 AIC 等级安装全部角色。
pub(super) fn tower_room(assets: &mut Assets, target: u16) -> Result<(DungeonScene, ActiveCharacter)> {
    assets.load_chinese_numbered_strings()?;
    let (base, mut active) =
        benchmark_room::setup_level(assets, 0, 0, benchmark_room::LORIEN, 27675, 60)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let gate = WorldMap::load(&assets.pvf, 100)?;
    let mut entry = DungeonEntry::select(
        &assets.pvf,
        &gate,
        60,
        SelectDungeon {
            dungeon_index: 11000,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    entry.notify(&assets.pvf, &maps, &entry.tower_info().unwrap().frame()?)?;
    for n in 1..=target {
        let (floor, map_index, _) = entry.next_tower_map().unwrap();
        assert_eq!(floor, n);
        let mut monsters = Vec::new();
        if n == target {
            assert_eq!(map_index, 30000 + target);
            let map = &maps.maps[&map_index].map.dungeon;
            for (i, row) in map.monsters.iter().enumerate() {
                assert_eq!(row.copy_type, "[fixed]");
                assert_eq!(row.monster_type.kind, "[normal]");
                monsters.push(MapMonster {
                    prefix: 0,
                    list_index: i.try_into()?,
                    monster_unique_id: 10000 + i as u16,
                    monster_index: row.index.try_into()?,
                    monster_level: row.level.try_into()?,
                    monster_type: 0,
                    is_box_monster: 0,
                    box_index: 0,
                });
            }
            let list = "aicharacter/aicharacter.lst";
            let paths = dnf_pvf::appearance::numbered_paths(&assets.pvf.read(list)?)?;
            for (i, row) in map.ai_characters.iter().enumerate() {
                let path = relative(list, &paths[&(row.index as u32)])?;
                let doc = MonsterDocument::parse(&assets.pvf.read(&path)?)?;
                monsters.push(MapMonster {
                    prefix: 0,
                    list_index: i.try_into()?,
                    monster_unique_id: 10000 + monsters.len() as u16,
                    monster_index: row.index.try_into()?,
                    monster_level: doc.field("[minimum info]")?.integer(5)?.try_into()?,
                    monster_type: 5,
                    is_box_monster: 0,
                    box_index: 0,
                });
            }
        }
        let frame = Notification::StartDeathTowerMap {
            floor,
            map_random_seed: u32::from(map_index),
            map: MapCreateInfo {
                map_index,
                monsters,
                items: vec![],
                hell_enabled: 0,
            },
        }
        .frame()?;
        entry.notify(&assets.pvf, &maps, &frame)?;
        if n < target {
            entry.release_loading()?;
        }
    }
    let mut room = DungeonScene::load(
        assets,
        entry,
        &maps,
        &mut active,
        base.view.character.clone(),
        0,
        0,
    )?;
    room.entry.release_loading()?;
    Ok((room, active))
}

/// 原版图包 51111 的最后一张有效帽子是 145。越界时只有当前帧的图像改用管理器登记图。
#[test]
fn mage_avatar_frame() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, active) = tower_room(&mut assets, 14)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let cap = "Character/Mage/Equipment/Avatar/cap/mg_cap0400c.img";
    assert_eq!(assets.sprite_count(cap)?, 146);
    assert!(assets.sprite(cap, 146).is_err());
    let apc = &room.combat.battle.apcs[0];
    assert_eq!(apc.info.monster_index, 15204);
    assert!(apc.appearance().iter().any(|e| e.item == 51111));
    let [x, y, _] = apc.player.runtime.position();
    room.world.follow_world([x, y]);
    let original = "equipment/character/mage/avatar/cap/cap_c/buff.ani";
    let raw = assets.animation(original)?;
    for i in 0..3 {
        let motions = &mut room.combat.battle.apcs[0].player.runtime.resources.motions;
        let key = motions.body_motion(ActionMotion::Buff, 0).unwrap();
        motions.setCurrentAnimation(Some(key))?;
        motions.seek_frame(i as i32, 1)?;
        motions.advance(1)?;
        let delay = motions.getCurrentAnimation().unwrap().1.clip.frames[i].delay_ms as u64;
        let mut scene = room.scene(&mut assets, &mut font, &active)?;
        let layer=scene.document().controls.iter().position(|c| {
            matches!(c.parameters(),Ok(dnf_pvf::ui::Parameters::Animation{path}) if path.contains(original))
        }).context("missing APC cap")?;
        let player = scene.players[layer].as_ref().unwrap();
        assert_eq!(player.state.frame, i);
        let frame = player.visual();
        assert_eq!(frame.position, raw.frames[i].position);
        assert_eq!(frame.delay, delay);
        assert_eq!(
            frame.image,
            Some(if i == 2 {
                ("Interface/Base.img".to_string(), 91)
            } else {
                (cap.to_string(), 144 + i as i32)
            })
        );
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_TOWER_ACTOR_PREVIEW") {
            canvas.save(&std::path::PathBuf::from(dir).join(format!("mage-{i}.png")))?;
        }
    }
    assert_eq!(
        assets.animation(original)?.frames[2]
            .image
            .as_ref()
            .unwrap()
            .1,
        146
    );
    Ok(())
}

/// 检查三只赫拉的独立燃烧时钟、前景 ANI 和实图，跨过一圈再看首帧。
#[test]
fn monster_fire_animation() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut active) = tower_room(&mut assets, 8)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    active.player.runtime.hit_enabled = false;
    active.player.runtime.attack_enabled = false;
    for dt in [0, 50, 150, 250, 350, 450, 550, 650] {
        let now = dt + 1;
        active.player.runtime.resources.now_ms = now;
        room.advance_battle(&mut active, now, &mut assets)?;
        let [x, y, _] = room.combat.battle.monsters[4].position();
        room.world.follow_world([x, y]);
        let mut scene = room.scene(&mut assets, &mut font, &active)?;
        let mut controls = vec![];
        for m in &room.combat.battle.monsters {
            if m.info.monster_index != 50501 {
                continue;
            }
            let states = m.statuses.as_ref().unwrap();
            let slots = &states.get(Burn).instances;
            assert_eq!(slots.len(), 1);
            assert_eq!(slots[0].started, 1);
            assert_eq!(slots[0].elapsed, dt);
            let mut layers = states
                .layers()
                .enumerate()
                .filter(|(_, l)| l.owner == Some(Burn));
            let (n, layer) = layers.next().unwrap();
            assert!(layers.next().is_none() && !layer.back);
            let expected = ((dt / 100) % 6) as usize;
            assert_eq!(GetAnimationFrameIndex(&layer.animation), Some(expected));
            let [owner, uid] = m.identity();
            let control = scene.find(&format!("mob-status-{owner}-{uid}-{n}"))?;
            let player = scene.players[control.index()].as_ref().unwrap();
            assert_eq!(player.state.frame, expected);
            // 52A3AB..52A487 对待机首帧的 47×107 裁剪尺寸写回的两个单精度值。
            assert_eq!(
                player.scaled_visual().scale.map(f32::to_bits),
                [0x3f347ae1, 0x3f800000]
            );
            assert_eq!(player.visual().image.unwrap().1, expected as i32);
            controls.push(control);
        }
        assert_eq!(controls.len(), 3);
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_TOWER_ACTOR_PREVIEW") {
            canvas.save(&std::path::PathBuf::from(dir).join(format!("fire-{dt:03}.png")))?;
        }
        let visible = canvas.pixels.clone();
        for c in controls {
            scene.states[c.index()].visible = false;
        }
        scene.render(&mut assets, &mut font, &mut canvas)?;
        assert!(visible != canvas.pixels, "燃烧附层没有影响画面 {dt} ms");
    }
    Ok(())
}
