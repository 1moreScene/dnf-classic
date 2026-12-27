//! 神殿外围。用 WDM 入口、原始迷宫和房间通行表回放地图物件。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::dungeon::{
    DungeonInfo, MapCreateInfo, MapInfo, MapItem, MapMonster, Notification, SelectDungeon, StartMap,
};
use dnf_pvf::town::{Map, WorldMap};
use std::collections::BTreeSet;

/// 使用原 MAP 锚点和 61D8C0 的实测附层位置，用普通的独立 MAP 动画重建对照图。
fn reference_map(assets: &Assets, original: &Map, sky: i32, clouds: i32) -> Result<Map> {
    let mut map = original.clone();
    let paths =
        dnf_pvf::appearance::numbered_paths(&assets.pvf.read("passiveobject/passiveobject.lst")?)?;
    for [id, x, y, z] in std::mem::take(&mut map.passive_objects) {
        let (owner, doc) =
            PassiveObjectDocument::load_indexed(&assets.pvf, id.try_into()?, &paths)?;
        let layer = Layer::parse(doc.layer.as_deref().unwrap())?;
        let height = if id == 319 { sky } else { clouds };
        let step = doc.int_data[0];
        for motion in doc.basic_motion.iter().chain(&doc.motions) {
            let path = format!("../../{}", relative(&owner, motion)?);
            let mut dx = 0;
            while dx < 224 * map.tiles.len() as i32 + 2 * step {
                map.animations.push(MapAnimation {
                    layer,
                    position: [x + dx, y, z + height],
                    path: path.clone(),
                });
                dx += step;
            }
        }
    }
    Ok(map)
}

/// 摄像机移动时重排控件，保留同一时钟。比较原图、全部附层与重复列合成后的实际像素。
fn background_pixels(assets: &mut Assets, maps: &MapCatalog, font: &mut Font) -> Result<()> {
    let entry = &maps.maps[&3006];
    let mut map = entry.map.clone();
    map.passive_objects
        .retain(|row| (319..=323).contains(&row[0]));
    let mut world = MapScene::load(assets, entry.path.clone(), map.clone(), vec![], None)?;
    world.enable_mobile_view(assets)?;
    let mut view = world.scene(assets)?;
    let mut actual = Canvas::mobile()?;
    let mut expected = Canvas::mobile()?;
    let mut previous = 0;
    // tests/test_temple_map.py 执行两种高度的原版 +14，下面为扣除原始 Z 后的值。
    for (time, camera, sky, clouds) in [
        (0, 0, 451, 2400),
        (625, 0, 451, 2396),
        (2500, 411, 443, 2356),
        (4999, 928, 451, 2400),
        (7500, 0, 435, 2314),
        (17500, 928, 419, 2230),
        (22500, 283, 419, 2230),
        (40000, 0, 451, 2400),
    ] {
        world.camera[0] = camera;
        let mut next = world.scene(assets)?;
        next.inherit_animations(&view)?;
        view = next;
        assert_eq!(view.background_periods.len(), 26);
        view.advance(time - previous);
        previous = time;
        actual.begin_frame();
        view.render_frame(assets, font, &mut actual)?;
        actual.finish_frame();
        let reference = reference_map(assets, &map, sky, clouds)?;
        let mut independent = MapScene::load(assets, entry.path.clone(), reference, vec![], None)?;
        independent.enable_mobile_view(assets)?;
        independent.camera[0] = camera;
        let mut controls = independent.scene(assets)?;
        assert!(controls.background_periods.is_empty());
        controls.render(assets, font, &mut expected)?;
        controls.advance(time);
        controls.render(assets, font, &mut expected)?;
        if let Some(pixel) = actual
            .pixels
            .iter()
            .zip(&expected.pixels)
            .position(|(a, b)| a != b)
        {
            anyhow::bail!(
                "CNGravityChangeBack t={time} camera={camera} pixel=({}, {})",
                pixel % actual.width,
                pixel / actual.width
            );
        }
    }
    Ok(())
}

/// 在 3006 的两只特殊罐内同时登记全部四个候选，供箱的 [item] 行号从零单独计数。
fn box_contents(data: &mut MapCreateInfo) {
    for (row, index) in [(0, 250), (1, 250), (1, 250), (1, 260)] {
        let ordinal = data.monsters.len() as u8;
        data.monsters.push(MapMonster {
            prefix: 0,
            list_index: ordinal,
            monster_unique_id: 10000 + u16::from(ordinal),
            monster_index: index,
            monster_level: 30,
            monster_type: 0,
            is_box_monster: 1,
            box_index: row,
        });
    }
    for (uid, index) in [(1, 1068), (2, 1069)] {
        data.items.push(MapItem {
            script_line_num: 0,
            item_unique_id: uid,
            item_index: index,
            data: 1,
            durability: 0,
            amplify_type: 0,
            amplify_value: 0,
        });
    }
}

/// 耐久、受击框、通行、移除和 UID 回收使用普通区与特殊区间的原 MAP 行号。
fn break_objects(
    scene: &mut DungeonScene,
    active: &ActiveCharacter,
    assets: &Assets,
) -> Result<()> {
    let before = scene.world.collision_map.passive_objects.len();
    let traps = scene.world.traps.as_mut().context("missing traps")?;
    let mut removed = 0;
    for object in &mut traps.world.instances {
        let hp = match object.definition.index {
            770 => 500,
            771 => 1,
            300 => 300,
            _ => continue,
        };
        assert_eq!(object.hp, Some(hp));
        assert!(!object.damage_boxes().is_empty());
        if hp > 1 {
            object.damage(hp - 1, true, 1)?;
            assert_eq!(object.hp, Some(1));
            assert!(!object.dead);
        }
        object.damage(1, true, 2)?;
        assert!(object.dead);
        removed += 1;
    }
    assert_eq!(removed, 6);
    for _ in 0..2 {
        scene.release_map_contents(assets, 2)?;
        scene.bind_map_contents(active)?;
        assert_eq!(
            scene.world.collision_map.passive_objects.len() + removed,
            before
        );
        assert_eq!(
            scene.combat.inspect()["ground"].as_array().unwrap().len(),
            2
        );
        let monsters: Vec<_> = scene
            .combat
            .battle
            .monsters
            .iter()
            .map(|m| {
                (
                    m.info.monster_index,
                    m.info.monster_level,
                    m.info.monster_unique_id,
                )
            })
            .collect();
        assert_eq!(
            monsters,
            [
                (250, 30, 10000),
                (250, 30, 10001),
                (250, 30, 10002),
                (260, 30, 10003)
            ]
        );
    }
    Ok(())
}

/// 以 04 靠近大祭司、以条件通知启动冰盾。在正式场景中只隐藏对应附层，比较两朝向下的像素。
fn aura_pixels(
    assets: &mut Assets,
    maps: &MapCatalog,
    mut room: Room,
    font: &mut Font,
) -> Result<()> {
    use dnf_protocol::{
        party::Party,
        peer::{MonsterAICondition, MotionPacket, ObjectMessage},
    };
    let index = room.map_index;
    let (mut scene, mut active) = benchmark_room::setup_monsters(assets, 0, 0, (4, 21))?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    let slots: &[u8] = if index == 3022 { &[3, 0] } else { &[5] };
    for &row in slots {
        let id = maps.maps[&index].map.dungeon.placement(row).unwrap().index;
        data.monsters.push(MapMonster {
            prefix: 0,
            list_index: row,
            monster_unique_id: 10000 + u16::from(row),
            monster_index: id.try_into()?,
            monster_level: if id == 260 { 30 } else { 32 },
            monster_type: if id == 265 { 3 } else { 0 },
            is_box_monster: 0,
            box_index: 0,
        });
    }
    scene.world = MapScene::load_dungeon(assets, maps, &mut room)?;
    scene.combat = combat::RoomCombat::load(assets, maps, &room, false, 0)?;
    *scene.entry.loading_room()? = room;
    scene.bind_map_contents(&active)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    scene.combat.battle.install_control(
        active.actor_id,
        Some(Party {
            id: 1,
            title: 0,
            capacity: 2,
            members: [Some(22), Some(active.actor_id), None, None],
            leader: 0,
        }),
        0,
    );
    let ids = scene
        .combat
        .battle
        .monsters
        .iter()
        .map(|m| m.identity())
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), slots.len());
    let [x, y] = scene.world.ground_position([480, 280]);
    scene.world.follow_world([x, y]);
    for (now, right) in [(0, true), (650, false)] {
        let b = &mut scene.combat.battle;
        for (n, &object) in ids.iter().enumerate() {
            assert!(b.receive_object(
                22,
                ObjectMessage::Motion(MotionPacket {
                    object,
                    owner: [0x111, 22],
                    room: [0; 2],
                    position: [(x + 100 * n as i32) as f32, y as f32, 0.],
                    velocity: [0.; 3],
                    acceleration: [0; 3],
                    remaining: [-1; 3],
                    direction: right.into()
                }),
                scene.world.collision_map()
            )?);
        }
        if index == 3025 && now == 0 {
            assert!(b.receive_monster_ai_condition(
                22,
                &[MonsterAICondition {
                    object: ids[0],
                    hp: 2,
                    allies: 0
                }]
            ));
        }
        for t in [now, now + 160] {
            active.player.runtime.resources.now_ms = t;
            b.update(&mut active.player, scene.world.collision_map(), t, &[])?;
        }
        for m in &b.monsters {
            assert!(m.act_layers().next().is_some(), "{}", m.info.monster_index);
        }
        let mut frame = scene.scene(assets, font, &active)?;
        let mut original = Canvas::mobile()?;
        frame.render(assets, font, &mut original)?;
        for id in &ids {
            let prefix = format!("mob-act-{}-", id[1]);
            let mut visible = vec![];
            for (n, c) in frame.document.controls.iter().enumerate() {
                if frame.states[n].visible && c.name.starts_with(&prefix) {
                    visible.push(n);
                    frame.states[n].visible = false;
                }
            }
            assert!(!visible.is_empty(), "{index} {prefix}");
            let mut hidden = Canvas::mobile()?;
            frame.render(assets, font, &mut hidden)?;
            assert!(hidden.pixels != original.pixels, "{index} {prefix} {now}");
            for n in visible {
                frame.states[n].visible = true;
            }
        }
    }
    Ok(())
}

/// 三处领主、任务 23 与封印 60008 均通过通知 28 展开，普通房只加载一次。
#[test]
fn temple_map_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 21))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let world = WorldMap::load(&assets.pvf, 4)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut loaded = BTreeSet::new();
    for (boss, boss_map, quest) in [
        ([2, 0], 3023, [5, 2]),
        ([5, 2], 3022, [5, 0]),
        ([5, 0], 3024, [5, 2]),
    ] {
        for mode in [0, 1] {
            let mut entry = DungeonEntry::select(
                &assets.pvf,
                &world,
                30,
                SelectDungeon {
                    dungeon_index: 21,
                    dungeon_difficulty: 0,
                    mode,
                },
            )?;
            entry.notify(
                &assets.pvf,
                &maps,
                &Notification::DungeonInfo(DungeonInfo {
                    dungeon_index: 21,
                    dungeon_difficulty: 0,
                    maze_index: 0,
                    boss_position: boss,
                    seal_door_position: [4, 2],
                })
                .frame()?,
            )?;
            let layout = entry.layout().context("layout")?;
            assert_eq!(layout.starts.len(), 2);
            let choices = |xy| &layout.rooms.iter().find(|r| r.position == xy).unwrap().maps;
            assert_eq!(choices(boss), &[boss_map]);
            assert_eq!(choices([4, 2]), &[if mode == 0 { 3016 } else { 60008 }]);
            assert_eq!(layout.quest_rooms.len(), 1);
            let q = layout.quest_rooms[0];
            assert_eq!(
                (q.quest, q.position, q.map, q.chance),
                (23, quest, 3025, 100)
            );
            for (position, index) in layout
                .rooms
                .iter()
                .flat_map(|r| r.maps.iter().map(|&index| (r.position, index)))
                .chain([(q.position, q.map)])
            {
                if !loaded.insert(index) {
                    continue;
                }
                let mut data = MapCreateInfo {
                    map_index: index,
                    monsters: vec![],
                    items: vec![],
                    hell_enabled: mode,
                };
                if index == 3006 {
                    box_contents(&mut data);
                }
                let mut room = layout.room(
                    &assets.pvf,
                    &maps,
                    entry.script(),
                    StartMap {
                        position,
                        map_random_seed: 0,
                        dungeon_flags: mode,
                        info: MapInfo::Create(data),
                    },
                )?;
                if matches!(index, 3022 | 3025) {
                    let copy =
                        layout.room(&assets.pvf, &maps, entry.script(), room.start.clone())?;
                    aura_pixels(&mut assets, &maps, copy, &mut font)?;
                }
                scene.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
                // 622650 用同一组 OBJ 的模式 1、2 切换闭门和开门，墙壁及 TIL 保持不变。
                let opened = pathgates(&mut assets, &mut room, true)?;
                let closed = &scene.world.objects[scene.world.objects.len() - opened.len()..];
                for ((gate, before), after) in room.gates.iter().zip(closed).zip(opened) {
                    let counts = match gate.object {
                        431..=434 => (4, 6),
                        435..=438 => (2, 4),
                        439..=440 => (1, 1),
                        _ => anyhow::bail!("unknown gate {}", gate.object),
                    };
                    assert_eq!(before.id, after.id);
                    assert_eq!((before.animations.len(), after.animations.len()), counts);
                    assert_eq!(gate.destination.is_some(), counts.0 != counts.1);
                }
                *scene.entry.loading_room()? = room;
                scene.bind_map_contents(&active)?;
                scene
                    .world
                    .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
                let mut view = scene.world.scene(&mut assets)?;
                assert_eq!(view.background_periods.len(), 26, "MAP {index}");
                view.render(&mut assets, &mut font, &mut canvas)?;
                if index == 3006 {
                    break_objects(&mut scene, &active, &assets)?;
                }
            }
        }
    }
    assert_eq!(
        loaded,
        (3001..=3025)
            .filter(|&i| i != 3007)
            .chain([60008])
            .collect()
    );
    background_pixels(&mut assets, &maps, &mut font)
}

/// 用 3009 第一只罐自己的候选和原随机数选中陷阱，双方各自装入同一张地图。
fn pot_room(
    assets: &mut Assets,
    maps: &MapCatalog,
    entry: &DungeonEntry,
    requested: (u32, i32),
) -> Result<MapScene> {
    use dnf_game::dungeon::buildings::Contents;
    let layout = entry.layout().context("layout")?;
    let position = layout
        .rooms
        .iter()
        .find(|r| r.maps.contains(&3009))
        .context("missing 3009")?
        .position;
    let start = StartMap {
        position,
        map_random_seed: 0,
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index: 3009,
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        }),
    };
    let rows = &maps.maps[&3009].map.dungeon.special_passive_objects;
    let contents = (0..1000)
        .find_map(|seed| {
            let bindings = Contents::bind(rows, &start, seed).ok()?;
            (bindings[0].trap == Some(requested)).then_some(bindings)
        })
        .context("trap not selected")?;
    let mut room = layout.room(&assets.pvf, maps, entry.script(), start)?;
    let mut world = MapScene::load_dungeon(assets, maps, &mut room)?;
    let offset = world.map.passive_objects.len() + room.gates.len();
    let traps = world.traps.as_mut().context("no traps")?;
    for (i, binding) in contents.into_iter().enumerate() {
        traps.contents.insert((i + offset).try_into()?, binding);
    }
    Ok(world)
}

/// 61FD66 由房主创建，受体端从实际 15h 的身份发 13h。NUDP 重复投递不能重复受击。
#[test]
fn temple_map_pots() -> Result<()> {
    use super::equipment::tests::{party_room, transfer};
    use dnf_protocol::peer::{HIT, HitPacket, MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (source, _) = benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 21))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let warning = assets
        .game_animation("common/commoneffect/animation/trapexclamation.ani")?
        .duration_ms();
    for (index, level) in [(48003, 6), (40002, 320)] {
        let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
        let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
        let now = local.player.runtime.resources.now_ms;
        for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
            scene.world = pot_room(&mut assets, &maps, &source.entry, (index, level))?;
            scene
                .world
                .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
            scene.outgoing.clear();
        }
        let pot = host
            .world
            .traps
            .as_mut()
            .unwrap()
            .world
            .instances
            .iter_mut()
            .find(|o| o.definition.index == 771)
            .context("no pot")?;
        let parent = pot.local_identity();
        assert_eq!(parent[0], MAP_OBJECT_NETWORK);
        let position = pot.position();
        pot.damage(1, true, now)?;
        host.collect_objects(&mut local)?;
        let mut states = vec![];
        for m in transfer(0, std::mem::take(&mut host.outgoing))? {
            if m.opcode == SET_STATE {
                states.push(SetStatePacket::decode_body(&m.body)?.state);
            }
            assert!(peer.receive(9, m, &mut other, &assets.pvf)?);
        }
        assert_eq!(states, [1, 2]);
        let until = now + warning;
        for t in [until - 1, until] {
            other.player.runtime.resources.now_ms = t;
            local.player.runtime.resources.now_ms = t;
            host.world.advance_traps(
                &assets.pvf,
                t,
                [].into(),
                false,
                Some((0, &mut local.player.objects)),
            )?;
            local
                .player
                .particles
                .advance(&assets.pvf, &mut local.player.objects, t)?;
            host.collect_objects(&mut local)?;
            for m in transfer(0, std::mem::take(&mut host.outgoing))? {
                let opcode = m.opcode;
                assert!(
                    peer.receive(9, m, &mut other, &assets.pvf)?,
                    "create {index}, opcode {opcode:x}"
                );
            }
            for actor in [&local, &peer.others[0].active] {
                assert_eq!(
                    actor
                        .player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == index),
                    t == until
                );
            }
        }
        let id = local
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == index)
            .unwrap()
            .local_identity();
        for actor in [&local, &peer.others[0].active] {
            let o = actor
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == index)
                .unwrap();
            assert_eq!(o.local_identity(), id);
            assert!(o.device_attack() && o.target_controlled_field());
            assert_eq!(o.position(), position);
            let a = o.attack.as_ref().unwrap();
            if index == 48003 {
                assert_eq!(a.damage, 0.);
                assert_eq!(a.active_status[0].status, 2);
                assert_eq!(a.active_status[0].probability, 40.);
                assert_eq!(a.active_status[0].level, 7);
            } else {
                assert_eq!(a.damage, 320.);
            }
        }
        for actor in [&mut other, &mut host.others[0].active] {
            let r = &mut actor.player.runtime;
            r.resources.now_ms = until;
            r.damage.clock = || 0;
            assert!(r.teleport(peer.world.collision_map(), position));
        }
        let initial = other.player.runtime.hp.value;
        host.attack_members(&mut local, &assets.pvf)?;
        assert!(!host.outgoing.iter().any(|m| m.opcode == HIT));
        peer.attack_members(&mut other, &assets.pvf)?;
        let after = other.player.runtime.hp.value;
        if index == 40002 {
            assert!(after < initial);
        }
        peer.attack_members(&mut other, &assets.pvf)?;
        assert_eq!(other.player.runtime.hp.value, after);
        let mut hits = 0;
        for m in transfer(1, std::mem::take(&mut peer.outgoing))? {
            if m.opcode == HIT {
                let hit = HitPacket::decode_body(&m.body)?;
                assert_eq!(hit.attacker, id);
                assert_eq!(Some(hit.target), other.player.runtime.network_identity);
                assert!(!hit.stuck);
                hits += 1;
            }
            let opcode = m.opcode;
            assert!(
                host.receive(10, m, &mut local, &assets.pvf)?,
                "hit {index}, opcode {opcode:x}"
            );
        }
        assert_eq!(hits, 1, "{index}");
        assert_eq!(host.others[0].active.player.runtime.hp.value, after);
    }
    Ok(())
}
