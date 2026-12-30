//! 堕落之殿的任务通关、场景物件、攻击帧和召唤来源。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::passive_object::PassiveObject;
use dnf_protocol::{
    dungeon::{
        DIE_MONSTER, DestroyPassiveObject, DungeonInfo, MapCreateInfo, MapInfo, Notification,
        SelectDungeon, StartMap,
    },
    peer::MAP_OBJECT_NETWORK,
};
use dnf_pvf::town::WorldMap;
use std::collections::BTreeSet;

/// 从 DGN 的当前迷宫读取首领位置和封印位置，不依赖其他迷宫的坐标。
fn select(
    assets: &Assets,
    maps: &MapCatalog,
    dungeon: u16,
    maze: u8,
    mode: u8,
) -> Result<DungeonEntry> {
    let a = &assets.pvf;
    let mut entry = DungeonEntry::select(
        a,
        &WorldMap::load(a, 9)?,
        60,
        SelectDungeon {
            dungeon_index: dungeon,
            dungeon_difficulty: 0,
            mode,
        },
    )?;
    let script = &entry.script().mazes[maze as usize];
    let info = DungeonInfo {
        dungeon_index: dungeon,
        dungeon_difficulty: 0,
        maze_index: maze,
        boss_position: script.boss_map[0].map(|v| v as u8),
        seal_door_position: script.seal_door_pos.unwrap_or_default().map(|v| v as u8),
    };
    entry.notify(a, maps, &Notification::DungeonInfo(info).frame()?)?;
    Ok(entry)
}

/// 测试只替换怪物、掉落表，普通、特殊物件由原 MAP 建立。
fn start(position: [u8; 2], map_index: u16, mode: u8) -> StartMap {
    StartMap {
        position,
        map_random_seed: 0,
        dungeon_flags: mode,
        info: MapInfo::Create(MapCreateInfo {
            map_index,
            monsters: vec![],
            items: vec![],
            hell_enabled: mode,
        }),
    }
}

/// 用正式场景入口核查所有候选房间，静态层与动态物件不能重复绘制。
#[test]
fn fallen_map_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (9, 110))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut loaded = BTreeSet::new();
    for (dungeon, maze, mode) in [
        (110, 0, 0),
        (110, 1, 0),
        (110, 2, 0),
        (111, 0, 0),
        (112, 0, 0),
        (110, 0, 1),
        (111, 0, 1),
        (112, 0, 1),
    ] {
        let entry = select(&assets, &maps, dungeon, maze, mode)?;
        let layout = entry.layout().unwrap();
        let (pos, first) = &layout.starts[0];
        scene.entry = select(&assets, &maps, dungeon, maze, mode)?;
        scene.entry.notify(
            &assets.pvf,
            &maps,
            &Notification::StartMap(start(*pos, first[0], mode)).frame()?,
        )?;
        for (pos, id) in layout
            .rooms
            .iter()
            .flat_map(|c| c.maps.iter().map(|&id| (c.position, id)))
            .chain(
                layout
                    .starts
                    .iter()
                    .flat_map(|(p, ids)| ids.iter().map(|&id| (*p, id))),
            )
        {
            if !loaded.insert(id) {
                continue;
            }
            let mut room = layout.room(&assets.pvf, &maps, entry.script(), start(pos, id, mode))?;
            scene.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
            *scene.entry.loading_room()? = room;
            scene.bind_map_contents(&active)?;
            scene
                .world
                .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
            let objects = &scene.world.traps.as_ref().unwrap().world.instances;
            for (row, &[n, x, y, z]) in maps.maps[&id].map.passive_objects.iter().enumerate() {
                if !matches!(n, 814|1008..=1010|1024|8500|8502|8509|8517..=8519|8524..=8527|8532..=8534|8536|8550|8551|8817)
                {
                    continue;
                }
                let mut found = objects
                    .iter()
                    .filter(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row as u16]);
                let o = found
                    .next()
                    .with_context(|| format!("MAP {id} 第 {row} 行缺少 {n}"))?;
                assert!(found.next().is_none());
                assert_eq!((o.definition.index, o.position()), (n as u32, [x, y, z]));
                assert!(
                    !scene
                        .world
                        .objects
                        .iter()
                        .any(|v| v.map_row == Some(row as u16))
                );
            }
            scene
                .world
                .scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
                .render(&mut assets, &mut font, &mut canvas)?;
        }
    }
    assert_eq!(
        loaded,
        (13000..=13038)
            .chain(13058..=13060)
            .chain(60040..=60042)
            .collect()
    );
    Ok(())
}

/// 在指定房间使用本次迷宫的通道、碰撞和特殊物件表。
fn load_room(
    scene: &mut DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    maps: &MapCatalog,
    map: u16,
) -> Result<()> {
    let layout = scene.entry.layout().unwrap();
    let pos = layout
        .rooms
        .iter()
        .find(|r| r.maps.contains(&map))
        .unwrap()
        .position;
    let mut room = layout.room(&assets.pvf, maps, scene.entry.script(), start(pos, map, 0))?;
    scene.world = MapScene::load_dungeon(assets, maps, &mut room)?;
    *scene.entry.loading_room()? = room;
    scene.bind_map_contents(active)?;
    Ok(())
}

/// 从当前房间的实例表查找仍在场的第一件指定物件。
fn object(scene: &mut DungeonScene, id: u32) -> &mut PassiveObject {
    scene
        .world
        .traps
        .as_mut()
        .unwrap()
        .world
        .instances
        .iter_mut()
        .find(|o| !o.dead && o.definition.index == id)
        .unwrap_or_else(|| panic!("缺少物件 {id}"))
}

/// 先在起始房破坏三件，进入指定房后第四件才达标。多余破坏仍递交任务，不能多发 42。
#[test]
fn fallen_bookcase_quest() -> Result<()> {
    use dnf_protocol::dungeon::{MOVE_MAP, MoveMap};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (9, 110))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    scene.entry = select(&assets, &maps, 110, 1, 0)?;
    let (mut guest, _) = super::equipment::tests::party_room(&mut assets, 10, 0)?;
    guest.entry = select(&assets, &maps, 110, 1, 0)?;
    assert!(!guest.combat.battle.is_host());
    assert_eq!(scene.entry.layout().unwrap().starts[0].1, [13000]);
    let mut count = 0;
    for (map, pos, rows) in [(13000, [1, 0], 3), (13059, [0, 0], 2)] {
        let frame = Notification::StartMap(start(pos, map, 0)).frame()?;
        guest.entry.notify(&assets.pvf, &maps, &frame)?;
        guest.world = MapScene::load_dungeon(&mut assets, &maps, guest.entry.loading_room()?)?;
        guest.entry.release_loading()?;
        scene.entry.notify(&assets.pvf, &maps, &frame)?;
        scene.world = MapScene::load_dungeon(&mut assets, &maps, scene.entry.loading_room()?)?;
        scene.bind_map_contents(&active)?;
        scene.entry.release_loading()?;
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        if map == 13059 {
            object(&mut scene, 8502).damage(1000, true, 0)?;
            scene
                .world
                .advance_traps(&assets.pvf, 1, [].into(), false, None)?;
            assert_eq!(scene.destroyed_buildings().unwrap().2, [8502]);
            assert_eq!(scene.entry.destruction_clear(), Some(false));
        }
        for i in 0..rows {
            let now = i * 10 + 2;
            let o = object(&mut scene, 8500);
            assert_eq!(o.hp, Some(5000));
            o.damage(2500, true, now)?;
            scene
                .world
                .advance_traps(&assets.pvf, now + 1, [].into(), false, None)?;
            let o = object(&mut scene, 8500);
            assert_eq!(o.action_pair()?, [10, 0]);
            o.damage(2500, true, now + 2)?;
            scene
                .world
                .advance_traps(&assets.pvf, now + 3, [].into(), false, None)?;
            if map == 13000 && i + 1 == rows {
                // 同帧进门，42 必须排在换图请求 48 前，不能让接收端用下一房校验。
                let movement = MoveMap {
                    position: [0, 0],
                    actor_position: [0; 2],
                    value_490033: 0,
                    values_54: [0; 4],
                    values_6c: [0; 4],
                    random: 0,
                };
                scene.commands.push((MOVE_MAP, movement.body()));
            }
            // 将同一批已确认销毁的模板交给观察席，独立检查本地余量和上报权。
            guest
                .world
                .traps
                .as_mut()
                .unwrap()
                .world
                .destroyed_map_objects = scene
                .world
                .traps
                .as_ref()
                .unwrap()
                .world
                .destroyed_map_objects
                .clone();
            assert_eq!(guest.destroyed_buildings(), Some((110, 0, vec![8500])));
            assert!(guest.commands.iter().all(|(op, _)| *op != DIE_MONSTER));
            assert_eq!(scene.destroyed_buildings(), Some((110, 0, vec![8500])));
            assert!(scene.destroyed_buildings().is_none());
            if map == 13000 && i + 1 == rows {
                assert_eq!(scene.commands.pop().unwrap().0, MOVE_MAP);
            }
            count += 1;
            assert_eq!(scene.entry.destruction_clear(), Some(count >= 4));
            assert_eq!(
                guest.entry.destruction_clear(),
                scene.entry.destruction_clear()
            );
        }
    }
    let reports: Vec<_> = scene
        .commands
        .iter()
        .filter(|(op, _)| *op == DIE_MONSTER)
        .collect();
    assert_eq!(reports.len(), 4);
    for (i, (_, bytes)) in reports.into_iter().enumerate() {
        assert_eq!(DestroyPassiveObject::parse(bytes)?.unwrap().index, 8500);
        if let Some(path) = std::env::var_os("DNF_GBL_TEST_DIR") {
            std::fs::write(
                std::path::PathBuf::from(path).join(format!("{i}.42")),
                bytes,
            )?;
        }
    }
    Ok(())
}

/// 书柜在倾斜过程中不能伤人，落地时检查原框、伤害、接触以及末帧回收。
#[test]
fn fallen_bookcase_trap() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (9, 110))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    load_room(&mut scene, &active, &mut assets, &maps, 13008)?;
    scene.update_auras(&mut active, &assets.pvf, 0)?;
    let trap = object(&mut scene, 8550);
    assert!(!trap.attack_enabled);
    let [x, y, _] = trap.position();
    trap.damage_from(
        dnf_game::action::Key::Character(active.player.runtime.network_identity.unwrap()),
        1,
        true,
        0,
    )?;
    for now in [1, 1199, 1200, 1201, 1301, 1501, 1701, 1781, 1782] {
        active.player.runtime.resources.now_ms = now;
        scene.update_auras(&mut active, &assets.pvf, now)?;
        if now < 1200 {
            let o = object(&mut scene, 8550);
            assert_eq!(o.action_pair()?, [10, 0]);
            assert!(!o.device_attack());
        } else if now == 1201 {
            let o = object(&mut scene, 8550);
            assert_eq!(o.action_pair()?, [10, 1]);
            assert!(o.device_attack());
            assert!(!o.attack_boxes().is_empty());
            let mut found = false;
            for dy in (0..=180).step_by(10) {
                if active
                    .player
                    .runtime
                    .teleport(scene.world.collision_map(), [x, y + dy, 0])
                    && object(&mut scene, 8550)
                        .character_contact(&active.player.runtime)
                        .is_some()
                {
                    found = true;
                    break;
                }
            }
            assert!(found);
            let before = active.player.runtime.hp.value;
            scene.attack_devices_objects(&mut active.player, &mut [], &active.rules)?;
            assert!(active.player.runtime.hp.value < before);
        }
    }
    assert!(
        !scene
            .world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .any(|o| o.definition.index == 8550)
    );
    assert_eq!(scene.destroyed_buildings().unwrap().2, [8550]);
    assert!(scene.commands.iter().all(|(op, _)| *op != DIE_MONSTER));
    Ok(())
}

/// 水道依次过 80% 和 60% 载入下一套主体，水滴则独立等待自身 ANI 播完才可重播。
#[test]
fn fallen_waterway() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (9, 111))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    load_room(&mut scene, &active, &mut assets, &maps, 13014)?;
    scene.update_auras(&mut active, &assets.pvf, 0)?;
    for (time, damage, action) in [
        (1, 999, [0, 0]),
        (3, 1, [10, 0]),
        (5, 999, [10, 0]),
        (7, 1, [10, 1]),
    ] {
        let o = object(&mut scene, 8509);
        o.damage(damage, true, time)?;
        scene
            .world
            .advance_traps(&assets.pvf, time + 1, [].into(), false, None)?;
        let o = object(&mut scene, 8509);
        assert_eq!(o.action_pair()?, action);
        assert!(!o.damage_boxes().is_empty());
    }
    object(&mut scene, 8509).damage(3000, true, 9)?;
    scene
        .world
        .advance_traps(&assets.pvf, 10, [].into(), false, None)?;
    assert_eq!(scene.destroyed_buildings().unwrap().2, [8509]);
    let mut previous = Some(0);
    let mut restarts = vec![];
    for time in (20..=15000).step_by(20) {
        scene
            .world
            .advance_traps(&assets.pvf, time, [].into(), false, None)?;
        let clock = object(&mut scene, 814).animation.as_ref().unwrap();
        if clock.frame == Some(0) && previous != Some(0) {
            restarts.push(time);
        }
        previous = clock.frame;
    }
    assert!(restarts.len() >= 2, "{restarts:?}");
    for (before, after) in std::iter::once(0)
        .chain(restarts.iter().copied())
        .zip(&restarts)
    {
        assert!((1840..=6820).contains(&(*after - before)));
    }
    Ok(())
}

/// 研究所特殊行和孵化场两座祭坛共用受击、行为和 APC 发布入口。
#[test]
fn fallen_altar_apcs() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, map, index, hp, damage, apc, level, team) in [
        (111, 13020, 8612, 250000, 12500, 10609, 48, 100),
        (112, 13026, 8533, 29000, 5800, 409, 51, 0),
        (112, 13027, 8534, 29000, 5800, 5400, 51, 0),
    ] {
        let (mut scene, mut active) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, (9, dungeon))?;
        load_room(&mut scene, &active, &mut assets, &maps, map)?;
        scene.update_auras(&mut active, &assets.pvf, 0)?;
        let o = object(&mut scene, index);
        let pos = o.position();
        let identity = o.local_identity();
        assert_eq!(o.hp, Some(hp));
        assert!(!o.damage_boxes().is_empty());
        o.damage(damage, true, 1)?;
        scene.update_auras(&mut active, &assets.pvf, 2)?;
        scene.apply_object_actions(&mut active, &assets.pvf, 2)?;
        assert_eq!(scene.summons.0.len(), 1, "{index}");
        let s = &scene.summons.0[0];
        assert!(s.map_source);
        assert_eq!(
            (s.index, s.level, s.position, s.team),
            (apc, level, pos, team)
        );
        scene.update_auras(&mut active, &assets.pvf, 3)?;
        scene.apply_object_actions(&mut active, &assets.pvf, 3)?;
        assert_eq!(scene.combat.battle.apcs.len(), 1, "{index}");
        use dnf_protocol::peer::{CREATE_APC, SummonActorPacket};
        let msg = scene
            .outgoing
            .iter()
            .find(|msg| msg.opcode == CREATE_APC)
            .context("未发布 APC")?;
        let packet = SummonActorPacket::decode(CREATE_APC, &msg.body)?;
        assert_eq!(packet.source, identity);
        let gates = scene.entry.room().unwrap().gates.len();
        assert!(
            dnf_game::passive_object::ObjectDefinition::declares_map_apc(
                &assets.pvf,
                &scene.world.map,
                gates,
                &packet
            )?,
            "{index} {packet:?}"
        );
        if let Some(path) = std::env::var_os("DNF_GBL_TEST_DIR") {
            std::fs::write(
                std::path::PathBuf::from(path).join(format!("{index}.2e")),
                &msg.body,
            )?;
        }
        assert_eq!(
            scene.combat.battle.apcs[0].info.monster_index,
            u16::try_from(apc)?
        );
        // 验证 17h 移除先到时仍可按原 MAP 验证来源，重复 2Eh 不会再向战斗表插入角色。
        use super::equipment::tests::{party_room, transfer};
        let (mut guest, mut other) = party_room(&mut assets, 10, 0)?;
        guest.entry = select(&assets, &maps, dungeon, 0, 0)?;
        let (p, first) = &guest.entry.layout().unwrap().starts[0];
        let frame = Notification::StartMap(start(*p, first[0], 0)).frame()?;
        guest.entry.notify(&assets.pvf, &maps, &frame)?;
        load_room(&mut guest, &other, &mut assets, &maps, map)?;
        guest.entry.release_loading()?;
        let now = other.player.runtime.resources.now_ms;
        guest
            .world
            .advance_traps(&assets.pvf, now, [].into(), true, None)?;
        let traps = &mut guest.world.traps.as_mut().unwrap().world;
        traps.instances.retain(|o| o.local_identity() != identity);
        let replay = transfer(0, vec![msg.clone()])?
            .pop()
            .context("缺少召唤报文")?;
        assert!(
            guest.receive(9, replay.clone(), &mut other, &assets.pvf)?,
            "{packet:?}"
        );
        assert!(!guest.receive(9, replay, &mut other, &assets.pvf)?);
        assert_eq!(
            guest
                .combat
                .battle
                .apcs
                .iter()
                .filter(|a| a.identity() == packet.identity)
                .count(),
            1
        );
        assert!(
            !scene
                .world
                .traps
                .as_ref()
                .unwrap()
                .world
                .instances
                .iter()
                .any(|o| o.definition.index == index && o.hp.is_some() && o.position() == pos)
        );
    }
    Ok(())
}

/// 13005 的同一特殊行依次尝试三项，含未抽中分支。破坏后只在控制席创建选中的精灵。
#[test]
fn fallen_special_traps() -> Result<()> {
    use dnf_game::passive_object::fairy::Effect;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (9, 110))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut tested = BTreeSet::new();
    for seed in 0..1024 {
        load_room(&mut scene, &active, &mut assets, &maps, 13005)?;
        scene.entry.loading_room()?.start.map_random_seed = seed;
        scene.world.traps.as_mut().unwrap().bound = false;
        scene.bind_map_contents(&active)?;
        let (&row, binding) = scene
            .world
            .traps
            .as_ref()
            .unwrap()
            .contents
            .first_key_value()
            .unwrap();
        let trap = binding.trap;
        if !tested.insert(trap) {
            continue;
        }
        active.player.objects.instances.clear();
        scene.update_auras(&mut active, &assets.pvf, 0)?;
        let o = scene
            .world
            .traps
            .as_mut()
            .unwrap()
            .world
            .instances
            .iter_mut()
            .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row])
            .context("缺少 779 特殊行")?;
        assert_eq!(o.definition.index, 779);
        o.damage(o.hp.unwrap(), true, 1)?;
        scene.update_auras(&mut active, &assets.pvf, 2)?;
        active.player.advance_particles(&assets.pvf)?;
        let fairies = active
            .player
            .objects
            .instances
            .iter()
            .filter_map(|o| Some((o, o.fairy()?)))
            .collect::<Vec<_>>();
        assert_eq!(fairies.len(), usize::from(trap.is_some()));
        if let Some((index, level)) = trap {
            let (item, fairy) = fairies[0];
            assert_eq!(item.definition.index, index);
            assert_eq!(level, 1);
            assert_eq!(fairy.group, index == 2210);
            let Effect::Restore { hp, mp, divisor } =
                fairy.effect(&item.definition.document.int_data)?
            else {
                panic!("错误的精灵效果")
            };
            assert_eq!((hp, mp, divisor), (index != 2100, index != 2000, 3));
        }
        if tested.len() == 4 {
            break;
        }
    }
    assert_eq!(
        tested,
        [None, Some((2000, 1)), Some((2100, 1)), Some((2210, 1))].into()
    );
    Ok(())
}

/// 用真实按键流、装备层和碰撞结算验证三座地下城的 APC，单独记录受击和命中目标。
#[test]
fn fallen_laboratory_natural_apcs() -> Result<()> {
    use dnf_game::character::input::LogicalKey;
    use dnf_game::{ai_character::Scripts, dungeon::battle::Apc};
    use dnf_protocol::dungeon::MapMonster;
    use std::sync::Arc;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&assets.pvf)?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&assets.pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let paths = dnf_pvf::appearance::numbered_paths(&assets.pvf.read(list)?)?;
    // 章鱼猎人的攻击成功事件有两个互斥的随机区间。每次从完整房间开始，只改变初始随机种子。
    let mut hunter = BTreeSet::new();
    for (dungeon, map, index, level, team, seed) in (0..16)
        .map(|seed| (111, 13015, 20407, 49, 100, seed))
        .chain([
            (111, 13020, 10609, 48, 100, 0),
            (110, 13005, 15403, 48, 100, 0),
            (112, 13038, 20606, 51, 100, 0),
            (112, 13032, 611, 51, 100, 0),
            (112, 13026, 409, 51, 0, 0),
            (112, 13027, 5400, 51, 0, 0),
        ])
    {
        if index == 20407 && hunter.contains(&1) && hunter.contains(&3) {
            continue;
        }
        let (mut scene, mut active) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, (9, dungeon))?;
        load_room(&mut scene, &active, &mut assets, &maps, map)?;
        let room = scene.entry.loading_room()?;
        let MapInfo::Create(create) = &mut room.start.info else {
            unreachable!()
        };
        let apc_row = matches!(index, 20407 | 15403 | 611);
        if apc_row || team == 0 {
            create.monsters.push(MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 10000,
                monster_index: if apc_row {
                    index
                } else {
                    maps.maps[&map]
                        .map
                        .dungeon
                        .placement(0)
                        .unwrap()
                        .index
                        .try_into()?
                },
                monster_level: level,
                monster_type: if apc_row { 5 } else { 0 },
                is_box_monster: 0,
                box_index: 0,
            });
        }
        scene.combat.battle =
            dnf_game::dungeon::battle::Battle::load(&assets.pvf, &maps, room, false, 0)?;
        scene.combat.apc_views.clear();
        scene
            .combat
            .battle
            .install_control(active.actor_id, None, 0);
        let altar = match index {
            10609 => Some((8612, 12500)),
            409 => Some((8533, 5800)),
            5400 => Some((8534, 5800)),
            _ => None,
        };
        if let Some((object_index, damage)) = altar {
            scene.update_auras(&mut active, &assets.pvf, 0)?;
            object(&mut scene, object_index).damage(damage, true, 1)?;
            for now in 2..=3 {
                scene.update_auras(&mut active, &assets.pvf, now)?;
                scene.apply_object_actions(&mut active, &assets.pvf, now)?;
            }
        } else if index == 20606 {
            let path = dnf_pvf::passive_object::relative(list, &paths[&u32::from(index)])?;
            let scripts = Arc::new(Scripts::load(&assets.pvf, &values, &path, 0)?);
            let info = MapMonster {
                prefix: 0,
                list_index: 0,
                monster_unique_id: 10001,
                monster_index: index,
                monster_level: level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            };
            scene.combat.battle.apcs.push(Apc::from_scripts(
                &assets.pvf,
                &catalog,
                &rules,
                scripts,
                info,
                [410, 284, 0],
                team,
                0,
            )?);
        }
        if index == 20606 {
            scene
                .combat
                .battle
                .install_control(active.actor_id, None, 0);
        }
        scene.combat.prepare_apc_views(&mut assets)?;
        let a = &mut scene.combat.battle.apcs[0];
        // 两名祭坛友军都从自己的真实入口出现，再从普通怪身侧开始交战，不指定其 AI 目标或动作。
        if team == 0 {
            let [x, y, _] = scene.combat.battle.monsters[0].position();
            a.player.runtime.physics.axes[0].position = (x - 36) as f32;
            a.player.runtime.physics.axes[1].position = y as f32;
        }
        assert_eq!((a.info.monster_index, a.team), (index, team));
        a.player.runtime.damage.clock = || 1;
        if index == 20407 && seed != 0 {
            a.player.runtime.damage.random.borrow_mut().seed = seed;
        }
        let hp = a.player.runtime.hp.value;
        let mut states = BTreeSet::new();
        let mut objects = BTreeSet::new();
        let mut hits = BTreeSet::new();
        let mut combo = BTreeSet::new();
        let initial = scene.combat.battle.monsters.first().map(|m| m.hp);

        let mut hero_attack = false;
        let mut contact_objects = BTreeSet::new();
        let mut threshold = false;
        let mut summons = false;
        let mut driver = false;
        let mut time = 0;
        for now in (20..=30000).step_by(20) {
            time = now;
            let a = &scene.combat.battle.apcs[0];
            let r = &a.player.runtime;
            let [x, y, _] = r.position();
            let distance = match index {
                15403 => {
                    if now < 12000 {
                        42
                    } else {
                        120
                    }
                }
                10609 => {
                    if !hero_attack {
                        45
                    } else {
                        175
                    }
                }
                20606 => {
                    if a.player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 8062)
                    {
                        140
                    } else {
                        55
                    }
                }
                _ => 40,
            };
            let sign = if matches!(index, 10609 | 611) { -1 } else { 1 };
            let state = r.action.state.native_code();
            let pos = if index == 20606 {
                a.player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 8062 && !o.dead)
                    .map(|o| o.position())
            } else {
                None
            };
            // 玩家移入实际跳击框或落冰位置，攻击者的朝向、跳跃高度和攻击帧由原按键与动画决定。
            let target = if index == 15403
                && state == 7
                && let Some(boxes) = r.resources.motions.current_attack_boxes().first()
            {
                let side = if r.resources.facing
                    == dnf_game::character::movement::MovementDirection::Right
                {
                    1
                } else {
                    -1
                };
                [
                    x + side * (boxes[0] + boxes[3] / 2),
                    y + boxes[1] + boxes[4] / 2,
                    0,
                ]
            } else if index == 10609
                && let Some(o) =
                    a.player.objects.instances.iter().find(|o| {
                        o.definition.index == 8023 && !o.dead && !o.attack_boxes().is_empty()
                    })
            {
                o.position()
            } else {
                pos.unwrap_or([x + sign * distance, y, 0])
            };
            active.player.runtime.physics.axes[0].position = target[0] as f32;
            active.player.runtime.physics.axes[1].position = target[1] as f32;
            let mut keys = BTreeSet::new();
            if ((index == 10609 && !hero_attack) || (index == 611 && r.hp.value > hp * 80 / 100))
                && now % 800 == 100
            {
                keys.insert(LogicalKey::Attack as i32);
            }
            active
                .player
                .update(now, &keys, Some(scene.world.collision_map()))?;
            active.player.apply_local_notifications()?;
            if index == 10609 {
                scene.update_auras(&mut active, &assets.pvf, now)?;
            }
            let previous = active.player.runtime.hp.value;
            scene.attack_apcs(&mut active, now)?;
            let a = &scene.combat.battle.apcs[0];
            if a.player.runtime.hp.value < hp {
                hero_attack = true;
                let limit = if index == 611 { 90 } else { 99 };
                threshold |= a.player.runtime.hp.value * 100 < hp * limit;
            }
            if team == 100 && active.player.runtime.hp.value < previous {
                hits.insert(state);
                for o in &a.player.objects.instances {
                    if !o.history.objects.is_empty() {
                        contact_objects.insert(o.definition.index);
                    }
                }
            }
            let b = &mut scene.combat.battle;
            b.update(&mut active.player, scene.world.collision_map(), now, &[])?;
            b.create_apc_objects(
                &assets.pvf,
                scene.world.collision_map(),
                &mut active.player,
                &[],
                now,
            )?;
            let a = &mut b.apcs[0];
            a.player.advance_particles(&assets.pvf)?;
            let r = &a.player.runtime;
            states.insert(r.action.state.native_code());
            objects.extend(
                a.player
                    .objects
                    .instances
                    .iter()
                    .map(|o| o.definition.index),
            );
            combo.insert(r.attack_buffer);
            driver |= r.action.current_attack_skill == 13 && objects.contains(&24002);
            if index == 611
                && b.monsters
                    .iter()
                    .filter(|m| m.info.monster_index == 1038)
                    .count()
                    >= 6
            {
                summons = b
                    .monsters
                    .iter()
                    .filter(|m| m.info.monster_index == 1038 && m.info.monster_level == 48)
                    .count()
                    == 6;
                break;
            }
            if (index == 15403 && hits.contains(&7) && hits.contains(&8))
                || (index == 20606 && driver && contact_objects.contains(&8062))
                || (index == 20407 && hits.contains(&8) && combo.contains(&3))
                || (index == 10609 && objects.contains(&8021) && contact_objects.contains(&8023))
                || active.player.runtime.hp.dead
                || r.hp.dead
            {
                break;
            }
            if let Some(hp) = initial
                && b.monsters[0].hp < hp
            {
                hits.insert(state);
                break;
            }
        }
        eprintln!(
            "APC {index} 状态 {states:?} 物件 {objects:?} 命中 {hits:?} 命中物件 {contact_objects:?} 连击 {combo:?} 意念驱动 {driver}"
        );
        match index {
            15403 => assert!(hits.contains(&7) && hits.contains(&8)),
            20407 => {
                assert!(hits.contains(&8), "章鱼猎人未命中，种子 {seed}");
                hunter.extend(combo);
            }
            10609 => {
                assert!(
                    threshold
                        && [8020, 8021, 8022, 8023, 8153]
                            .iter()
                            .all(|i| objects.contains(i))
                );
                assert!(contact_objects.contains(&8023));
            }
            20606 => assert!(driver && contact_objects.contains(&8062)),
            611 => assert!(threshold && summons),
            409 | 5400 => assert!(hits.contains(&8), "友方 APC {index} 未命中原地图普通怪"),
            _ => unreachable!(),
        }
        if matches!(index, 10609 | 611) {
            laboratory_thresholds(&mut scene, &mut active, &assets, time, hp, index)?;
        }
    }
    assert!(hunter.contains(&1) && hunter.contains(&3), "章鱼猎人缺少二段或四段连击 {hunter:?}");
    Ok(())
}

/// 近身普通攻击触发第一轮以后，用玩家持有的 40006 原攻击框逐次压低 HP。
/// 只设定测试伤害和双方站位，跨阈值检查由实际命中前后 HP 和原 Event.ai 负责。
fn laboratory_thresholds(
    scene: &mut DungeonScene,
    active: &mut ActiveCharacter,
    assets: &Assets,
    mut now: i32,
    hp: i32,
    index: u16,
) -> Result<()> {
    use dnf_game::{attack::AttackInfo, passive_object::ObjectDefinition};
    use std::sync::Arc;
    active.player.runtime.hit_enabled = false;
    let previous = scene.combat.battle.apcs[0].player.runtime.hp.value;
    assert!(previous * 100 < hp * if index == 611 { 90 } else { 99 });
    let mut next = now + 600;
    let mut count = if index == 611 { 1 } else { 0 };
    let mut managers = BTreeSet::new();
    let mut shots = 0;
    let mut ending = None;
    let mut before = previous;
    let mut reached = BTreeSet::new();
    for _ in 0..1600 {
        now += 20;
        let a = &scene.combat.battle.apcs[0];
        let [x, y, z] = a.player.runtime.position();
        // 扎尔第一枚从 200 处发出，血量不跨任何门槛。其余近身时只允许下穿 10% 的一击产生冰花。
        let far = index == 10609 && shots == 0;
        active.player.runtime.physics.axes[0].position = (x - if far { 200 } else { 40 }) as f32;
        active.player.runtime.physics.axes[1].position = y as f32;
        active
            .player
            .update(now, &Default::default(), Some(scene.world.collision_map()))?;
        active.player.apply_local_notifications()?;
        if now == next && ending.is_none() {
            let mut fire = ObjectDefinition::load(&assets.pvf, 40006)?;
            fire.attack = Some(AttackInfo {
                absolute_damage: hp / 25,
                damage_reaction: 0,
                stuck: -100.,
                critical_hit: -100.,
                ..Default::default()
            });
            active.player.objects.create_stationary(
                Arc::new(fire),
                [x, y, z],
                true,
                7,
                now,
                (
                    dnf_protocol::peer::passive_network(0),
                    Some(now.try_into()?),
                ),
            )?;
            next += 800;
            shots += 1;
        }
        if index == 10609 {
            scene.update_auras(active, &assets.pvf, now)?;
        }
        scene.attack_apcs(active, now)?;
        let b = &mut scene.combat.battle;
        b.update(&mut active.player, scene.world.collision_map(), now, &[])?;
        b.create_apc_objects(
            &assets.pvf,
            scene.world.collision_map(),
            &mut active.player,
            &[],
            now,
        )?;
        let a = &mut b.apcs[0];
        a.player.advance_particles(&assets.pvf)?;
        let current = a.player.runtime.hp.value;
        assert!(current > 0, "APC {index} 测试时已死亡 {before} → {current}");
        for limit in [60, 30, 10] {
            if before * 100 >= hp * limit && current * 100 < hp * limit {
                reached.insert(limit);
            }
        }
        if index == 10609 {
            for o in &a.player.objects.instances {
                if o.definition.index == 8020 && managers.insert(o.id) {
                    count += 1;
                    assert_eq!(
                        reached.contains(&10),
                        count == 2,
                        "扎尔落冰第 {count} 次，HP {current}/{hp}"
                    );
                    if count == 1 {
                        assert!(current < previous && current * 100 > hp * 60);
                    }
                    eprintln!("扎尔追加冰花 {count} HP {current}/{hp} 共 {shots} 发");
                }
            }
        } else {
            let number = b
                .monsters
                .iter()
                .filter(|m| m.info.monster_index == 1038 && m.info.monster_level == 48)
                .count();
            if number / 6 > count {
                assert_eq!(number, (count + 1) * 6);
                assert!(reached.contains(if count == 1 { &60 } else { &30 }));
                eprintln!("巫师迪索克召唤 {number} HP {before} → {current} 共 {shots} 发");
            }
            count = count.max(number / 6);
        }
        if current * 100 < hp * if index == 611 { 30 } else { 10 } {
            let t = ending.get_or_insert(now);
            if now - *t >= 600 {
                break;
            }
        }
        before = current;
    }
    assert!(ending.is_some());
    assert_eq!(count, if index == 611 { 3 } else { 2 }, "APC {index}");
    Ok(())
}
