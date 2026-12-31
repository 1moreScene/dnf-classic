//! 城主宫殿全部普通、指定及封印房的 MAP 物件和场地判交。
use super::*;
use dnf_protocol::peer::{HIT, HP_DAMAGE, HitPacket, MAP_OBJECT_NETWORK};

/// 保留原始行号。静态场景与动态世界只能有一处持有该行，开关及水晶柱含实例回调。
#[test]
fn palace_object_rows() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (3, 15))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut counts = std::collections::BTreeMap::new();
    let mut special = std::collections::BTreeMap::new();
    for map in (2401..=2421).chain([60005]) {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        scene.world.advance_traps(
            &assets.pvf,
            0,
            [].into(),
            false,
            Some((0, &mut active.player.objects)),
        )?;
        let doc = &maps.maps[&map].map;
        let offset = doc.passive_objects.len() + scene.entry.room().unwrap().gates.len();
        let extra = doc
            .dungeon
            .special_passive_objects
            .iter()
            .enumerate()
            .map(|(i, o)| {
                (
                    offset + i,
                    [o.index, o.position[0], o.position[1], o.position[2]],
                )
            });
        for (row, [id, x, y, z]) in doc.passive_objects.iter().copied().enumerate().chain(extra) {
            // 封印物件只在深渊模式激活，普通入图不创建深渊波次。
            if id == 30507 {
                continue;
            }
            let table = if row < offset {
                &mut counts
            } else {
                &mut special
            };
            *table.entry(id).or_insert(0) += 1;
            let key = [MAP_OBJECT_NETWORK, row as u16];
            let instance = scene.world.traps.as_ref().and_then(|traps| {
                traps
                    .world
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == key)
            });
            let model = scene
                .world
                .objects
                .iter()
                .find(|o| o.map_row == Some(row as u16));
            assert_ne!(
                instance.is_some(),
                model.is_some(),
                "MAP {map} row {row} OBJ {id}"
            );
            if let Some(o) = model {
                assert_eq!(o.id, id as u32);
                assert_eq!(o.position, [x, y, z]);
                assert!(!matches!(
                    id,
                    258 | 270 | 889 | 890 | 1014 | 1035 | 1036 | 1044 | 1045
                ));
                if matches!(id, 14..=18 | 1053) {
                    assert!(!o.particles.is_empty());
                }
            } else if let Some(o) = instance {
                assert_eq!(o.definition.index, id as u32);
                assert_eq!(
                    o.position(),
                    [x, y, if id == 270 { 50 } else { z }],
                    "MAP {map} OBJ {id}"
                );
                if matches!(id, 270 | 1014 | 1045) {
                    assert!(o.target_controlled_field());
                    assert_eq!(o.device_attack(), id != 1045);
                }
                if matches!(id, 258 | 1035) {
                    assert_eq!(o.attached.len(), 1);
                    assert_eq!(o.attached[0].layer, 100);
                }
            }
        }
        if map == 2403 {
            let traps = scene.world.traps.as_mut().unwrap();
            // 这两份 PTL 都会在首帧回收随机到地面以下的粒子。固定时钟和种子使两批均可见。
            let random = dnf_game::particle_scene::ParticleRandom {
                clock: || 0,
                ..Default::default()
            };
            random.state.borrow_mut().seed = 1;
            traps.particles.configure(Default::default(), &random);
            traps.particles.set_effect_rate(2);
            assert_eq!(traps.dungeon_index, Some(15));
            let o = traps
                .world
                .instances
                .iter()
                .find(|o| o.definition.index == 270)
                .unwrap();
            let [x, y, _] = o.position();
            let mut target = o.candidate();
            target.key = dnf_game::action::Key::Character([0x111, 11]);
            target.kind = dnf_game::action::Kind::Character(0);
            target.team = Some(0);
            target.position = [x + 60, y, 0];
            for now in [500, 501] {
                scene.world.advance_traps(
                    &assets.pvf,
                    now,
                    [target.clone()].into(),
                    false,
                    Some((0, &mut active.player.objects)),
                )?;
                let particles = &scene.world.traps.as_ref().unwrap().particles.particles;
                for suffix in ["seagrassbubble", "spinerbubble"] {
                    assert_eq!(particles.iter().any(|p|matches!(&p.visual,
                        dnf_game::particle_scene::Visual::Animation(path,_) if path.contains(suffix))),
                        now == 501, "{now} {suffix}");
                }
            }
            // 比较同一帧的实际绘制，确保重打包图像和 PTL 层次已交给地图绘制器。
            scene.world.follow_world([x, y]);
            let mut font = Font::new(assets.font()?)?;
            let mut with = Canvas::mobile()?;
            let mut without = Canvas::mobile()?;
            scene
                .world
                .scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
                .render(&mut assets, &mut font, &mut with)?;
            scene
                .world
                .traps
                .as_mut()
                .unwrap()
                .particles
                .particles
                .clear();
            scene
                .world
                .scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?
                .render(&mut assets, &mut font, &mut without)?;
            assert!(with.pixels != without.pixels);
        }
    }
    assert_eq!(
        counts,
        std::collections::BTreeMap::from([
            (14, 139),
            (15, 63),
            (16, 53),
            (17, 52),
            (18, 30),
            (235, 1),
            (258, 7),
            (270, 2),
            (311, 38),
            (312, 12),
            (339, 4),
            (801, 14),
            (809, 10),
            (889, 3),
            (890, 20),
            (923, 2),
            (926, 4),
            (928, 2),
            (931, 2),
            (932, 4),
            (938, 4),
            (1014, 63),
            (1033, 76),
            (1035, 32),
            (1036, 2),
            (1044, 9),
            (1045, 3),
            (1053, 8),
        ])
    );
    assert_eq!(
        special,
        std::collections::BTreeMap::from([
            (235, 7),
            (238, 2),
            (239, 1),
            (860, 2),
            (1021, 22),
            (1035, 33)
        ])
    );
    Ok(())
}

/// 2402 的 63 行地刺以受体为键共用时钟，换一根也不能在第 2000 毫秒重复伤害。
#[test]
fn palace_object_needle_party() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut source, actor) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (3, 15))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut guest, mut player) = party_room(&mut assets, 10, 0)?;
    let start = local.player.runtime.resources.now_ms;
    for (scene, remote) in [(&mut host, false), (&mut guest, true)] {
        load_object_room(&mut source, &actor, &mut assets, &maps, 2402)?;
        std::mem::swap(&mut scene.world, &mut source.world);
        scene
            .world
            .advance_traps(&assets.pvf, start, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    let needles = host
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .filter(|o| o.definition.index == 1014)
        .map(|o| (o.local_identity(), o.position()))
        .collect::<Vec<_>>();
    assert_eq!(needles.len(), 63);
    let mut sources = Vec::new();
    for (elapsed, needle, hit) in [(0, 0, true), (2000, 62, false), (2001, 62, true)] {
        let now = start + elapsed;
        local.player.runtime.resources.now_ms = now;
        for r in [
            &mut host.others[0].active.player.runtime,
            &mut player.player.runtime,
        ] {
            r.resources.now_ms = now;
            r.damage.clock = || 0;
            r.attributes.set_base("[stuck resistance]", -100000)?;
            assert!(r.teleport(host.world.collision_map(), needles[needle].1));
        }
        let before = player.player.runtime.hp.value;
        host.attack_members(&mut local, &assets.pvf)?;
        assert!(!host.outgoing.iter().any(|m| m.opcode == HIT));
        guest.attack_members(&mut player, &assets.pvf)?;
        let after = player.player.runtime.hp.value;
        assert_eq!(after < before, hit, "{elapsed}: {before} → {after}");
        let mut seen = Vec::new();
        for msg in transfer(1, std::mem::take(&mut guest.outgoing))? {
            if msg.opcode == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert!(needles.iter().any(|(key, _)| *key == p.attacker));
                assert_eq!(Some(p.target), player.player.runtime.network_identity);
                assert!(!p.stuck);
                sources.push(p.attacker);
            }
            seen.push(msg.opcode);
            assert!(host.receive(10, msg, &mut local, &assets.pvf)?);
        }
        if hit {
            assert_eq!(seen, [HIT, HP_DAMAGE]);
        } else {
            assert!(seen.is_empty());
        }
        assert_eq!(host.others[0].active.player.runtime.hp.value, after);
    }
    assert_ne!(sources[0], sources[1]);
    Ok(())
}

/// 四个特殊箱各自只抽一次。用完整分母空间核对命中率，并检查从破坏到 15h 生成精灵。
#[test]
fn palace_object_fairy_boxes() -> Result<()> {
    use dnf_game::{
        dungeon::buildings::Contents, passive_object::ObjectWorld, random::SeededRandom,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (3, 15))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (map, index, chance) in [
        (2401, 2211, 3),
        (2408, 2211, 2),
        (2411, 2000, 3),
        (2414, 2211, 3),
    ] {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        let room = scene.entry.room().unwrap();
        let doc = &maps.maps[&map].map;
        let row = (doc.passive_objects.len() + room.gates.len()) as u16;
        for draw in 0..4 {
            let seed = (0..1000)
                .find(|&seed| SeededRandom { seed }.next_value() % 4 == draw)
                .unwrap();
            let bindings = Contents::bind(&doc.dungeon.special_passive_objects, &room.start, seed)?;
            assert_eq!(bindings[0].trap, (draw < chance).then_some((index, 1)));
            assert!(bindings.iter().skip(1).all(|b| b.trap.is_none()));
        }
        let traps = scene.world.traps.as_mut().unwrap();
        traps.contents.get_mut(&row).unwrap().trap = Some((index, 1));
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        let traps = scene.world.traps.as_mut().unwrap();
        let key = [MAP_OBJECT_NETWORK, row];
        let box_object = traps
            .world
            .instances
            .iter_mut()
            .find(|o| o.local_identity() == key)
            .unwrap();
        let hp = box_object.hp.context("missing palace box HP")?;
        box_object.damage(hp, true, 1)?;
        assert!(box_object.dead);
        assert_eq!(traps.world.take_map_releases(), [key]);
        assert!(traps.world.take_map_releases().is_empty());
        let mut actor = ObjectWorld::default();
        actor.install_scene([0x111, 11], false, [].into());
        traps.world.route_map_children(0, &mut actor);
        dnf_game::particle_scene::ParticleScene::default().advance(&assets.pvf, &mut actor, 1)?;
        assert_eq!(actor.instances.len(), 1);
        assert_eq!(actor.instances[0].definition.index, index);
        assert_eq!(actor.instances[0].fairy().unwrap().group, index == 2211);
    }
    Ok(())
}
