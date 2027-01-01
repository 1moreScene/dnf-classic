//! 雪域地图在客户端装载后逐行检查，动态物件由网络号定位，静态物件由原行定位。
use super::*;
use dnf_protocol::{dungeon::MapCreateInfo, peer::MAP_OBJECT_NETWORK};

#[path = "charnak_totem_test.rs"]
mod totem;

/// 核对普通、任务和封印房，特殊行要从通道后起算，场景绘制表与动态对象不能同时持有同一行。
#[test]
fn charnak_map_rows() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut counts = [0usize; 2];
    let mut seen = std::collections::BTreeSet::new();
    for (dungeon, range, seal) in [
        (40, 5601..=5611, Some(60028)),
        (41, 5801..=5803, None),
        (42, 9000..=9011, Some(60030)),
        (43, 9200..=9211, Some(60032)),
        (44, 9100..=9108, Some(60029)),
        (45, 9300..=9310, Some(60031)),
        (141, 16010..=16024, Some(60027)),
    ] {
        let (mut scene, active) =
            benchmark_room::setup_level(&mut assets, 0, 0, (6, dungeon), 27675, 60)?;
        for map in range.chain(seal) {
            seen.insert(map);
            scene.entry.loading_room()?.start.info = MapInfo::Create(MapCreateInfo {
                map_index: map,
                items: vec![],
                hell_enabled: 0,
                monsters: vec![],
            });
            load_object_room(&mut scene, &active, &mut assets, &maps, map)
                .with_context(|| format!("DGN {dungeon} MAP {map}"))?;
            // 4FA519 将子对象放在控制席的网络域。传入独立角色对象表，避免子物件冒用 MAP 行。
            let mut actors = dnf_game::passive_object::ObjectWorld::default();
            scene
                .world
                .advance_traps(&assets.pvf, 0, [].into(), false, Some((0, &mut actors)))
                .with_context(|| format!("MAP {map}"))?;
            let doc = &maps.maps[&map].map;
            let start = doc.passive_objects.len() + scene.entry.room().unwrap().gates.len();
            let extra = doc
                .dungeon
                .special_passive_objects
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    (
                        i + start,
                        [o.index, o.position[0], o.position[1], o.position[2]],
                    )
                });
            for (row, [id, x, y, z]) in doc.passive_objects.iter().copied().enumerate().chain(extra)
            {
                let key = [MAP_OBJECT_NETWORK, row as u16];
                let dynamic = scene
                    .world
                    .traps
                    .iter()
                    .flat_map(|t| &t.world.instances)
                    .filter(|o| o.network_identity() == Some(key))
                    .map(|o| (o.definition.index, o.position()));
                let fixed = scene
                    .world
                    .objects
                    .iter()
                    .filter(|o| o.map_row == Some(row as u16))
                    .map(|o| (o.id, o.position));
                assert_eq!(
                    dynamic.chain(fixed).collect::<Vec<_>>(),
                    [(id as u32, [x, y, z])],
                    "MAP {map} row {row} OBJ {id}"
                );
                counts[usize::from(row >= start)] += 1;
            }
        }
    }
    assert_eq!(seen.len(), 79);
    assert_eq!(counts, [1238, 15]);
    Ok(())
}

/// 用房主名下的实际派生物检查光环三层、计时物、半血和销毁后离场，避免手工放置替身。
#[test]
fn charnak_totem_room() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    for (map, id) in [(16013, 8440), (16010, 8442)] {
        let (mut scene, mut active) =
            benchmark_room::setup_level(&mut assets, 0, 0, (6, 141), 27675, 60)?;
        scene.entry.loading_room()?.start.info = MapInfo::Create(MapCreateInfo {
            map_index: map,
            items: vec![],
            hell_enabled: 0,
            monsters: vec![],
        });
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        scene.combat =
            combat::RoomCombat::load(&mut assets, &maps, scene.entry.loading_room()?, false, 0)?;
        scene
            .combat
            .battle
            .install_control(active.actor_id, None, 0);
        let &[_, x, y, _] = maps.maps[&map]
            .map
            .passive_objects
            .iter()
            .find(|o| o[0] == id as i32)
            .unwrap();
        for (axis, v) in active
            .player
            .runtime
            .physics
            .axes
            .iter_mut()
            .zip([x + 80, y, 0])
        {
            axis.position = v as f32;
        }
        scene.world.follow_world([x, y]);
        let mut pulse = None;
        let mut layers = false;
        for now in (0..=4100).step_by(20) {
            if matches!(now, 3200 | 4000) {
                let object = scene
                    .world
                    .traps
                    .as_mut()
                    .unwrap()
                    .world
                    .instances
                    .iter_mut()
                    .find(|o| o.definition.index == id)
                    .unwrap();
                object.damage(4000, true, now)?;
            }
            super::ice_palace::tick(&mut scene, &mut active, &mut assets, now)?;
            let objects = &active.player.objects.instances;
            if objects.iter().any(|o| o.definition.index == 8444) {
                pulse.get_or_insert(now);
            }
            if let Some(o) = objects
                .iter()
                .find(|o| o.definition.index == id + 1 && !o.dead)
            {
                layers |= o.object_layers().len() == 3;
                assert_eq!(&o.position()[..2], &[x, y]);
            }
            if matches!(now, 200 | 2500 | 3100 | 3300 | 4100) {
                scene.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut canvas,
                )?;
            }
        }
        assert!(layers, "OBJ {id}");
        assert!(
            active
                .player
                .objects
                .instances
                .iter()
                .all(|o| o.definition.index != id + 1 || o.dead),
            "OBJ {id} residual aura"
        );
        if id == 8442 {
            assert!(
                pulse.is_some_and(|t| (3000..=3040).contains(&t)),
                "{pulse:?}"
            );
        } else {
            assert!(pulse.is_none());
        }
    }
    Ok(())
}

/// 九个特殊宝箱按实际分母逐个检验抽取。命中后由房主创建单个队伍精灵，破坏上报只消费一次。
#[test]
fn charnak_fairy_boxes() -> Result<()> {
    use dnf_game::{
        dungeon::buildings::Contents, passive_object::ObjectWorld, random::SeededRandom,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut scene, active) = benchmark_room::setup_level(&mut assets, 0, 0, (6, 141), 27675, 60)?;
    for map in [5605, 9000, 9103, 9210, 9211, 9308, 16012, 16014, 16016] {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        let doc = &maps.maps[&map].map;
        let room = scene.entry.room().unwrap();
        let row = (doc.passive_objects.len() + room.gates.len()) as u16;
        let (num, den) = if map == 5605 { (1, 2) } else { (3, 4) };
        for draw in 0..den {
            let seed = (0..1000)
                .find(|&seed| SeededRandom { seed }.next_value() % den == draw)
                .unwrap();
            let result = Contents::bind(&doc.dungeon.special_passive_objects, &room.start, seed)?;
            assert_eq!(
                result[0].trap,
                (draw < num).then_some((2211, 1)),
                "MAP {map} draw {draw}"
            );
            if draw == 0 {
                scene
                    .world
                    .traps
                    .as_mut()
                    .unwrap()
                    .contents
                    .get_mut(&row)
                    .unwrap()
                    .trap = result[0].trap;
            }
        }
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        let w = &mut scene.world.traps.as_mut().unwrap().world;
        let key = [MAP_OBJECT_NETWORK, row];
        let object = w
            .instances
            .iter_mut()
            .find(|o| o.local_identity() == key)
            .unwrap();
        assert_eq!(object.definition.index, 849);
        object.damage(object.hp.unwrap(), true, 1)?;
        assert!(object.dead);
        assert_eq!(w.take_map_releases(), [key]);
        assert!(w.take_map_releases().is_empty());
        let mut actor = ObjectWorld::default();
        actor.install_scene([0x111, 11], false, [].into());
        w.route_map_children(0, &mut actor);
        dnf_game::particle_scene::ParticleScene::default().advance(&assets.pvf, &mut actor, 1)?;
        let spawned = actor
            .instances
            .iter()
            .filter(|o| o.definition.index == 2211)
            .collect::<Vec<_>>();
        assert_eq!(spawned.len(), 1);
        assert!(spawned[0].fairy().unwrap().group);
    }
    Ok(())
}
