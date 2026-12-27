//! 陌路者要塞 MAP 的静态通行、ACT 耐久阶段与特殊行绑定。
use super::*;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket};

/// 绘制地图层，避开角色和怪物自己的待机动画。
pub(super) fn map_pixels(scene: &DungeonScene, assets: &mut Assets) -> Result<Vec<u32>> {
    let mut canvas = Canvas::new(640, 480)?;
    let mut font = Font::new(assets.font()?)?;
    scene
        .world
        .scene_with_objects(assets, &[], |_, _, _| Ok(()))?
        .render(assets, &mut font, &mut canvas)?;
    Ok(canvas.pixels)
}

/// 两张副本逐行核对原房间的坐标、通行框及动作，混合行的同号模板必须分别发 2 和 3。
#[test]
fn fortress_objects_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, rooms, hell, count) in [
        (60, 11100..=11123, 60044, [64, 33]),
        (61, 11201..=11232, 60043, [124, 6]),
    ] {
        let (mut scene, active) =
            benchmark_room::setup_level(&mut assets, 0, 1, (10, dungeon), 27675, 60)?;
        let mut total = [0; 2];
        for map in rooms.chain([hell]) {
            if let MapInfo::Create(data) = &mut scene.entry.loading_room()?.start.info {
                data.items.clear();
                // 模拟通知 29 已经抽中地下城物品表 0 的第一个物品。11118 保留空绑定。
                if map == 11103 {
                    data.items.push(dnf_protocol::dungeon::MapItem {
                        script_line_num: 0,
                        item_unique_id: 3,
                        item_index: 3230,
                        data: 1,
                        durability: 0,
                        amplify_type: 0,
                        amplify_value: 0,
                    });
                }
            }
            load_object_room(&mut scene, &active, &mut assets, &maps, map)
                .with_context(|| format!("MAP {map}"))?;
            scene
                .world
                .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
            let doc = &maps.maps[&map].map;
            let offset = doc.passive_objects.len() + scene.entry.room().unwrap().gates.len();
            let additional =
                doc.dungeon
                    .special_passive_objects
                    .iter()
                    .enumerate()
                    .map(|(i, o)| {
                        (
                            i + offset,
                            [o.index, o.position[0], o.position[1], o.position[2]],
                        )
                    });
            let before = scene.world.collision_map().passive_objects.len();
            let mut expected = std::collections::BTreeMap::new();
            for (row, [id, x, y, z]) in doc
                .passive_objects
                .iter()
                .copied()
                .enumerate()
                .chain(additional)
            {
                let special = row >= offset;
                total[usize::from(special)] += 1;
                let row = row as u16;
                if matches!(id, 8049..=8053 | 8055 | 8056 | 8328 | 8329) {
                    let o = scene
                        .world
                        .objects
                        .iter()
                        .find(|o| o.map_row == Some(row))
                        .with_context(|| format!("{map} missing {row}:{id}"))?;
                    assert_eq!((o.id, o.position), (id as u32, [x, y, z]));
                    let c = o.collision.as_ref().context("missing static collision")?;
                    let size = match id {
                        8055 | 8056 => [80, 40],
                        8328 => [10, 10],
                        8329 => [140, 60],
                        _ => [40, 20],
                    };
                    assert_eq!(c.pass_type, dnf_game::world::PassType::DoNotPass);
                    assert_eq!([c.footprint.width, c.footprint.depth], size, "{map} {id}");
                    assert!(
                        scene
                            .world
                            .collision_map()
                            .passive_objects
                            .iter()
                            .any(|other| other.footprint.position == c.footprint.position
                                && other.blocks_character(&c.footprint, 0))
                    );
                    continue;
                }
                let traps = scene
                    .world
                    .traps
                    .as_mut()
                    .context("missing fortress objects")?;
                let o = traps
                    .world
                    .instances
                    .iter_mut()
                    .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row])
                    .with_context(|| format!("{map} missing {row}:{id}"))?;
                assert_eq!((o.definition.index, o.position()), (id as u32, [x, y, z]));
                let hp = match id {
                    8058 => 1000,
                    8324 => 5000,
                    8326 => 500,
                    8331 => 2500,
                    800 => {
                        assert_eq!(o.hp, Some(1));
                        continue;
                    }
                    30528 => {
                        assert_eq!(o.hp, Some(traps.reference_hp * 5));
                        continue;
                    }
                    _ => anyhow::bail!("unexpected {map} {id}"),
                };
                assert_eq!(o.hp, Some(hp));
                assert_eq!(o.action_pair()?, [0, 0]);
                assert!(!o.damage_boxes().is_empty());
                if id == 8324 {
                    assert!(
                        o.object_layers().iter().any(|layer| layer
                            .path
                            .to_ascii_lowercase()
                            .ends_with("stone_glow.ani"))
                    );
                }
                expected.insert(row, if special { 3 } else { 2 });
                o.damage(hp / 2 - 1, true, 10)?;
            }
            if map == 11203 {
                scene.world.follow_world([67, 218]);
                for id in [8050, 8051] {
                    let before = map_pixels(&scene, &mut assets)?;
                    scene.world.objects.retain(|o| o.id != id);
                    assert!(before != map_pixels(&scene, &mut assets)?, "invisible {id}");
                }
            }
            if expected.is_empty() {
                continue;
            }
            scene
                .world
                .advance_traps(&assets.pvf, 10, [].into(), false, None)?;
            let traps = scene.world.traps.as_mut().unwrap();
            for o in traps
                .world
                .instances
                .iter_mut()
                .filter(|o| expected.contains_key(&o.local_identity()[1]))
            {
                assert_eq!(o.action_pair()?, [0, 0], "{map} {}", o.definition.index);
                o.damage(1, true, 20)?;
            }
            scene
                .world
                .advance_traps(&assets.pvf, 20, [].into(), false, None)?;
            let traps = scene.world.traps.as_mut().unwrap();
            let mut states = std::collections::BTreeMap::new();
            for msg in traps
                .world
                .take_messages()
                .into_iter()
                .filter(|m| m.opcode == SET_STATE)
            {
                let p = SetStatePacket::decode_body(&msg.body)?;
                if p.state > 1 {
                    assert_eq!(p.network_id, MAP_OBJECT_NETWORK);
                    assert!(states.insert(p.object_id, p.state).is_none());
                }
            }
            assert_eq!(states, expected, "{map}");
            for o in traps
                .world
                .instances
                .iter_mut()
                .filter(|o| expected.contains_key(&o.local_identity()[1]))
            {
                assert_eq!(o.action_pair()?, [10, 0]);
                assert!(!o.damage_boxes().is_empty());
                assert!(
                    !o.object_layers()
                        .iter()
                        .any(|a| a.path.to_ascii_lowercase().ends_with("stone_glow.ani"))
                );
                o.damage(o.hp.unwrap(), true, 30)?;
            }
            for _ in 0..2 {
                scene.release_map_contents(&assets, 30)?;
            }
            if map == 11103 {
                let drops = scene.combat.inspect()["ground"].clone();
                assert_eq!(drops.as_array().unwrap().len(), 1);
                assert_eq!(drops[0][0]["uid"], 3);
                assert_eq!(drops[0][0]["index"], 3230);
            }
            scene
                .world
                .advance_traps(&assets.pvf, 30, [].into(), false, None)?;
            assert_eq!(
                scene.world.collision_map().passive_objects.len() + expected.len(),
                before,
                "{map}"
            );
            let traps = scene.world.traps.as_ref().unwrap();
            assert!(
                traps
                    .world
                    .instances
                    .iter()
                    .all(|o| !expected.contains_key(&o.local_identity()[1]))
            );
            assert!(
                !traps.particles.particles.is_empty(),
                "no particles in {map}"
            );
        }
        assert_eq!(total, count);
    }
    Ok(())
}

/// 让两席分别依据同一房间随机种子选择 HP 精灵。普通 05 破损只能触发 ACT，致死时才由房主创建。
#[test]
fn fortress_objects_party() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, PassiveObjectHeader,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, map, index, odds) in [
        (60, 11115, 2000, 3),
        (61, 11220, 2010, 3),
        (61, 11221, 2000, 1),
    ] {
        let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
        let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
        let (mut source, actor) =
            benchmark_room::setup_level(&mut assets, 0, 1, (10, dungeon), 27675, 60)?;
        let rows = &maps.maps[&map].map.dungeon.special_passive_objects;
        assert!(rows.iter().all(|r| r.contents.iter().any(|c| matches!(c,
            dnf_pvf::town::dungeon_map::SpecialObjectContent::Entry{kind,parameters:[id,1,p,10,_]}
            if kind=="[trap]" && *id==index && *p==odds))));
        let start = &source.entry.room().unwrap().start;
        let cell = source.entry.script().mazes
            [usize::from(source.entry.layout().unwrap().info.maze_index)]
        .cell(start.position.map(i32::from))?;
        let add = u32::from(map) + u32::from(cell) + u32::from(actor.actor_id) + 1;
        let seed = (0..1000)
            .find(|seed| {
                dnf_game::dungeon::buildings::Contents::bind(rows, start, seed + add).unwrap()[0]
                    .trap
                    == Some((index as u32, 1))
            })
            .context("no fairy")?;
        source.entry.loading_room()?.start.map_random_seed = seed;
        let now = local.player.runtime.resources.now_ms;
        for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
            load_object_room(&mut source, &actor, &mut assets, &maps, map)?;
            std::mem::swap(&mut scene.world, &mut source.world);
            scene
                .world
                .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
            scene.outgoing.clear();
        }
        let traps = host.world.traps.as_ref().unwrap();
        let (&row, binding) = traps.contents.iter().min_by_key(|(k, _)| *k).unwrap();
        assert_eq!(binding.trap, Some((index as u32, 1)));
        let key = [MAP_OBJECT_NETWORK, row];
        let [x, y, _] = binding.position;
        for lethal in [false, true] {
            let time = now + if lethal { 20 } else { 10 };
            local.player.runtime.resources.now_ms = time;
            other.player.runtime.resources.now_ms = time;
            let o = host
                .world
                .traps
                .as_mut()
                .unwrap()
                .world
                .instances
                .iter_mut()
                .find(|o| o.local_identity() == key)
                .unwrap();
            if lethal && map == 11221 {
                // 直接移除也必须经过 +170 的绑定释放。重复调用不能多出一个 15 或 17。
                o.destroy()?;
                o.destroy()?;
            } else {
                o.damage(o.hp.unwrap() / if lethal { 1 } else { 2 }, true, time)?;
            }
            host.world.advance_traps(
                &assets.pvf,
                time,
                [].into(),
                false,
                Some((0, &mut local.player.objects)),
            )?;
            local
                .player
                .particles
                .advance(&assets.pvf, &mut local.player.objects, time)?;
            host.collect_objects(&mut local)?;
            let mut packets = [0; 3];
            for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
                match msg.opcode {
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&msg.body)?;
                        if p.state > 1 {
                            assert_eq!(
                                (p.network_id, p.object_id, p.state),
                                (MAP_OBJECT_NETWORK, row, 3)
                            );
                            packets[0] += 1;
                        }
                    }
                    DESTROY_OBJECT => {
                        assert_eq!(DestroyObjectPacket::decode_body(&msg.body)?.0, key);
                        packets[1] += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let p = PassiveObjectHeader::decode(&msg.body)?;
                        assert_eq!(p.owner, Some(key));
                        assert_eq!((p.index, p.parameter, p.moving), (index as u16, 1, false));
                        packets[2] += 1;
                    }
                    _ => {}
                }
                let op = msg.opcode;
                assert!(
                    peer.receive(9, msg, &mut other, &assets.pvf)?,
                    "rejected {map} {op}"
                );
            }
            assert_eq!(packets, if lethal { [0, 1, 1] } else { [1, 0, 0] });
            peer.world
                .advance_traps(&assets.pvf, time, [].into(), true, None)?;
            for scene in [&mut host, &mut peer] {
                scene.release_map_contents(&assets, time)?;
                let traps = scene.world.traps.as_ref().unwrap();
                let o = traps
                    .world
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == key);
                if lethal {
                    assert!(o.is_none());
                    assert!(!traps.contents.contains_key(&row));
                } else {
                    assert_eq!(o.unwrap().action_pair()?, [10, 0]);
                    assert!(traps.contents.contains_key(&row));
                }
            }
            for objects in [&local.player.objects, &peer.others[0].active.player.objects] {
                let fairies = objects
                    .instances
                    .iter()
                    .filter(|o| o.fairy().is_some())
                    .collect::<Vec<_>>();
                assert_eq!(fairies.len(), usize::from(lethal));
                if lethal {
                    let o = fairies[0];
                    assert_eq!(o.definition.index, index as u32);
                    assert_eq!(o.position(), [x, y, 50]);
                    assert_eq!(o.fairy().unwrap().group, index == 2010);
                }
            }
        }
    }
    Ok(())
}
