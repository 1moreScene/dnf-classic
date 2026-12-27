//! 炼狱 23 的 MAP、机关行、封印房和实际席位收发。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::{
    dungeon::{DungeonInfo, MapCreateInfo, MapInfo, Notification, SelectDungeon, StartMap},
    peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HIT, HitPacket, MAP_OBJECT_NETWORK},
};
use dnf_pvf::town::WorldMap;
use std::collections::{BTreeMap, BTreeSet};

/// 用原 29 结构单独检查地图对象。特意选择达不到落石条件的房间种子。
fn start(position: [u8; 2], index: u16, mode: u8) -> StartMap {
    StartMap {
        position,
        map_random_seed: (0..)
            .find(|&s| dnf_game::random::room_random(s, 0x9350, 100) == 30)
            .unwrap(),
        dungeon_flags: mode,
        info: MapInfo::Create(MapCreateInfo {
            map_index: index,
            monsters: vec![],
            items: vec![],
            hell_enabled: mode,
        }),
    }
}

/// 两个起点和领主位、四张指定图、替换任务与深渊。逐图验证背景、障碍与动作对象使用的 MAP 行号。
#[test]
fn purgatory_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 23))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let world = WorldMap::load(&assets.pvf, 4)?;
    let mut loaded = BTreeSet::new();
    let mut counts = BTreeMap::new();
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    for (boss, index, alternate, other) in
        [([0, 2], 3424, [4, 3], 3422), ([4, 3], 3423, [0, 2], 3416)]
    {
        for mode in [0, 1] {
            let mut entry = DungeonEntry::select(
                &assets.pvf,
                &world,
                32,
                SelectDungeon {
                    dungeon_index: 23,
                    dungeon_difficulty: 0,
                    mode,
                },
            )?;
            entry.notify(
                &assets.pvf,
                &maps,
                &Notification::DungeonInfo(DungeonInfo {
                    dungeon_index: 23,
                    dungeon_difficulty: 0,
                    maze_index: 0,
                    boss_position: boss,
                    seal_door_position: [0, 0],
                })
                .frame()?,
            )?;
            let layout = entry.layout().context("layout")?;
            assert_eq!(
                layout.starts.iter().map(|v| v.0).collect::<Vec<_>>(),
                [[2, 2], [2, 3]]
            );
            let choices = |xy| &layout.rooms.iter().find(|r| r.position == xy).unwrap().maps;
            for (pos, map) in [
                (boss, index),
                (alternate, other),
                ([2, 0], 3418),
                ([2, 5], 3420),
            ] {
                assert_eq!(choices(pos), &[map]);
            }
            assert_eq!(choices([0, 0]) == &[60010], mode == 1);
            assert_eq!(
                layout
                    .quest_rooms
                    .iter()
                    .map(|q| (q.quest, q.map, q.position, q.chance))
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from([(26, 3425, alternate, 100), (51, 3425, alternate, 100)])
            );
            for (pos, id) in layout
                .rooms
                .iter()
                .flat_map(|r| r.maps.iter().map(|&i| (r.position, i)))
                .chain(layout.quest_rooms.iter().map(|q| (q.position, q.map)))
            {
                if !loaded.insert(id) {
                    continue;
                }
                let mut room =
                    layout.room(&assets.pvf, &maps, entry.script(), start(pos, id, mode))?;
                dungeon.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
                let doc = &maps.maps[&id].map;
                let offset = doc.passive_objects.len() + room.gates.len();
                *dungeon.entry.loading_room()? = room;
                dungeon.bind_map_contents(&active)?;
                let scene = &mut dungeon.world;
                scene.advance_traps(&assets.pvf, 0, [].into(), false, None)?;
                let extra = doc
                    .dungeon
                    .special_passive_objects
                    .iter()
                    .enumerate()
                    .map(|(i, o)| {
                        let [x, y, z] = o.position;
                        (i + offset, [o.index, x, y, z])
                    });
                for (row, [obj, x, y, z]) in
                    doc.passive_objects.iter().copied().enumerate().chain(extra)
                {
                    *counts.entry(obj).or_insert(0) += 1;
                    if (331..=337).contains(&obj) {
                        let o = scene
                            .objects
                            .iter()
                            .find(|o| o.map_row == Some(row as u16))
                            .context("missing static object")?;
                        assert_eq!((o.id, o.position), (obj as u32, [x, y, z]));
                        if obj <= 332 {
                            let c = o.collision.as_ref().context("missing obstacle")?;
                            assert_eq!(c.pass_type, dnf_game::world::PassType::DoNotPass);
                            assert_eq!(
                                [c.footprint.width, c.footprint.depth],
                                if obj == 331 { [128, 70] } else { [75, 30] }
                            );
                        } else {
                            assert!(o.background_repeat(doc.tiles.len()).is_some());
                            if obj == 337 {
                                assert_eq!(o.animations.len(), 11);
                            }
                        }
                        continue;
                    }
                    if obj == 30518 {
                        assert_eq!(id, 60010);
                        continue;
                    }
                    let world = &scene.traps.as_ref().context("missing objects")?.world;
                    let o = world
                        .instances
                        .iter()
                        .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row as u16])
                        .context("missing dynamic object")?;
                    assert_eq!((o.definition.index, o.position()), (obj as u32, [x, y, z]));
                    match obj {
                        1028 => {
                            assert!(o.target_controlled_field() && o.device_attack());
                            assert_eq!(o.attack_boxes(), [[-68, -51, 0, 138, 100, 260]]);
                        }
                        1023 => (),
                        300 | 774 | 775 | 800 => {
                            assert_eq!(
                                o.hp,
                                Some(match obj {
                                    300 => 300,
                                    774 => 500,
                                    _ => 1,
                                })
                            );
                            assert!(!o.damage_boxes().is_empty());
                        }
                        _ => anyhow::bail!("unchecked {obj} in {id}"),
                    }
                }
                scene
                    .scene(&mut assets)?
                    .render(&mut assets, &mut font, &mut canvas)?;
            }
        }
    }
    assert_eq!(loaded, (3401..=3425).chain([60010]).collect());
    assert_eq!(
        counts,
        BTreeMap::from([
            (331, 26),
            (332, 114),
            (333, 26),
            (334, 26),
            (335, 26),
            (336, 26),
            (337, 52),
            (1023, 42),
            (1028, 64),
            (300, 30),
            (774, 18),
            (775, 106),
            (800, 14),
            (30518, 1)
        ])
    );
    Ok(())
}

/// 3404 由队员触碰、房主抽样，两台机器独立执行 13，在 17 移除机关前收到同一批 15。
#[test]
fn purgatory_party() -> Result<()> {
    use super::equipment::tests::{party_room, transfer};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut source, active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 23))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut guest, mut player) = party_room(&mut assets, 10, 0)?;
    let owner = local.player.runtime.network_identity.context("owner")?;
    local.player.objects.install_scene(owner, false, [].into());
    guest.others[0]
        .active
        .player
        .objects
        .install_scene(owner, true, [].into());
    let t = local.player.runtime.resources.now_ms;
    let now = t + 3001;
    for (scene, remote) in [(&mut host, false), (&mut guest, true)] {
        let layout = source.entry.layout().context("layout")?;
        let pos = layout
            .rooms
            .iter()
            .find(|r| r.maps.contains(&3404))
            .context("3404")?
            .position;
        let mut room = layout.room(
            &assets.pvf,
            &maps,
            source.entry.script(),
            start(pos, 3404, 0),
        )?;
        source.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
        *source.entry.loading_room()? = room;
        source.bind_map_contents(&active)?;
        std::mem::swap(&mut source.world, &mut scene.world);
        scene
            .world
            .advance_traps(&assets.pvf, t, [].into(), remote, None)?;
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    let key = [MAP_OBJECT_NETWORK, 9];
    let trigger = host
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .find(|o| o.local_identity() == key)
        .unwrap();
    assert_eq!(trigger.definition.index, 1028);
    local.player.runtime.resources.now_ms = now;
    for r in [
        &mut host.others[0].active.player.runtime,
        &mut player.player.runtime,
    ] {
        r.resources.now_ms = now;
        r.damage.clock = || 0;
        r.attributes.set_base("[stuck resistance]", -100000)?;
        assert!(r.teleport(host.world.collision_map(), trigger.position()));
        assert!(trigger.character_contact(r).is_some());
    }
    // 先用同一只角色的接触框确定会触发的 13 随机序列，正式发包仍走碰撞入口。
    let contact = trigger.character_contact(&player.player.runtime).unwrap();
    let seed = |p: &HitPacket| {
        let seed = dnf_game::combat::hit_receive::hit_receive_seed(p) as u32;
        dnf_game::random::room_random(seed, 0x9350, 100)
    };
    let random = player.player.runtime.damage.random.clone();
    let mut selected = None;
    for n in 0..=u16::MAX {
        random.borrow_mut().seed = u32::from(n);
        let p = crate::actor_hit::checked_object_hit(
            None,
            &mut player.player,
            trigger,
            contact,
            None,
            &mut -1,
        )?
        .context("missing field contact")?;
        if seed(&p) < 30 {
            selected = Some(u32::from(n));
            break;
        }
    }
    random.borrow_mut().seed = selected.context("missing sample")?;
    guest.attack_dungeon_fields(&mut player)?;
    guest.attack_dungeon_fields(&mut player)?;
    let mut hits = 0;
    for msg in transfer(1, std::mem::take(&mut guest.outgoing))? {
        if msg.opcode == HIT {
            hits += 1;
            let packet = HitPacket::decode_body(&msg.body)?;
            assert_eq!(packet.attacker, key);
            assert!(seed(&packet) < 30);
        }
        assert!(host.receive(10, msg, &mut local, &assets.pvf)?);
    }
    assert_eq!(hits, 1);
    for (scene, member, remote) in [
        (&mut guest, &mut player, true),
        (&mut host, &mut local, false),
    ] {
        member.player.runtime.resources.now_ms = now + 1;
        scene.world.advance_traps(
            &assets.pvf,
            now + 1,
            [].into(),
            remote,
            Some((u8::from(remote), &mut member.player.objects)),
        )?;
        scene.collect_objects(member)?;
    }
    assert!(player.player.objects.instances.is_empty());
    let mut destroyed = false;
    for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
        if msg.opcode == DESTROY_OBJECT {
            destroyed = true;
        }
        if msg.opcode == CREATE_PASSIVE_OBJECT {
            assert!(!destroyed);
        }
        assert!(
            guest.receive(9, msg.clone(), &mut player, &assets.pvf)?,
            "opcode {:x}",
            msg.opcode
        );
        if msg.opcode == CREATE_PASSIVE_OBJECT {
            assert!(!guest.receive(9, msg, &mut player, &assets.pvf)?);
        }
    }
    assert!(destroyed);
    let read = |a: &ActiveCharacter| {
        a.player
            .objects
            .instances
            .iter()
            .map(|o| {
                (
                    o.local_identity(),
                    o.definition.index,
                    o.level,
                    o.position(),
                    o.motion.right,
                )
            })
            .collect::<Vec<_>>()
    };
    let made = read(&local);
    assert!(made.iter().any(|o| o.1 == 1029));
    assert_eq!(read(&guest.others[0].active), made);
    // 预警和落石各自推进。先让观察端走到落地之后，须等房主的 17 才能注销。
    for delta in [500, 1250] {
        let t = now + 1 + delta;
        player.player.runtime.resources.now_ms = t;
        for a in [&mut local, &mut guest.others[0].active] {
            a.player
                .objects
                .advance_on_map(t, [0; 3], true, Some(host.world.collision_map()))?;
        }
        if delta == 500 {
            for (key, _, _, position, _) in made.iter().filter(|v| v.1 == 1029) {
                let stone = local
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == *key)
                    .context("falling stone")?;
                assert_eq!(
                    stone.position(),
                    [position[0], position[1], position[2] - 150]
                );
            }
        }
    }
    assert!(
        local
            .player
            .objects
            .instances
            .iter()
            .all(|o| o.definition.index != 1029)
    );
    assert!(
        guest.others[0]
            .active
            .player
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 1029)
    );
    local.player.objects.publish_removals(&mut host.outgoing)?;
    for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
        assert_eq!(msg.opcode, DESTROY_OBJECT);
        assert!(guest.receive(9, msg, &mut player, &assets.pvf)?);
    }
    assert!(
        guest.others[0]
            .active
            .player
            .objects
            .instances
            .iter()
            .all(|o| o.dead || o.definition.index != 1029)
    );
    Ok(())
}
