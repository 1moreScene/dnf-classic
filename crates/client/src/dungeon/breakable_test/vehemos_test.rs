//! 天帷禁地机关使用实际 MAP 行和场地攻击分派。离屏图和双席收发互相独立。
use super::*;
use dnf_protocol::peer::{HIT, HP_DAMAGE, HitPacket, MAP_OBJECT_NETWORK};

/// 普通、领主、封印房各行均须保留原 MAP 身份，并从静态绘制列表撤下。
#[test]
fn vehemos_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (4, 27))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut count = [0; 4];
    let mut ordinary = std::collections::BTreeMap::new();
    let mut special = std::collections::BTreeMap::new();
    for map in (6001..=6020).chain([60025]) {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        assert!(
            !scene
                .world
                .objects
                .iter()
                .any(|o| (1057..=1060).contains(&o.id))
        );
        let doc = &maps.maps[&map].map;
        let offset = doc.passive_objects.len() + scene.entry.room().unwrap().gates.len();
        let additional = doc
            .dungeon
            .special_passive_objects
            .iter()
            .enumerate()
            .map(|(i, o)| {
                (
                    i + offset,
                    [o.index, o.position[0], o.position[1], o.position[2]],
                )
            });
        for (row, [id, x, y, z]) in doc
            .passive_objects
            .iter()
            .copied()
            .enumerate()
            .chain(additional)
        {
            if id == 30518 {
                continue;
            }
            if row < offset {
                *ordinary.entry(id).or_insert(0) += 1;
            } else {
                *special.entry(id).or_insert(0) += 1;
            }
            if matches!(id, 331 | 332) {
                let o = scene
                    .world
                    .objects
                    .iter()
                    .find(|o| o.map_row == Some(row as u16))
                    .context("missing DarkHell obstacle")?;
                assert_eq!(o.id, id as u32);
                assert_eq!(o.position, [x, y, z]);
                let c = o.collision.as_ref().unwrap();
                assert_eq!(c.pass_type, dnf_game::world::PassType::DoNotPass);
                assert_eq!(
                    [c.footprint.width, c.footprint.depth],
                    if id == 331 { [128, 70] } else { [75, 30] }
                );
                continue;
            }
            let traps = scene
                .world
                .traps
                .as_ref()
                .context("missing Vehemos traps")?;
            let key = [MAP_OBJECT_NETWORK, row as u16];
            let o = traps
                .world
                .instances
                .iter()
                .find(|o| o.local_identity() == key)
                .context("missing Vehemos object")?;
            assert_eq!(o.position(), [x, y, z]);
            assert_eq!(o.definition.index, id as u32);
            if !(1057..=1060).contains(&id) {
                let (hp, boxes) = match id {
                    300 => (300, 2),
                    774 => (500, 3),
                    775 => (1, 2),
                    800 | 827 | 828 => (1, 1),
                    _ => anyhow::bail!("unexamined object {id}"),
                };
                assert_eq!(o.hp, Some(hp));
                assert_eq!(o.damage_boxes().len(), boxes);
                continue;
            }
            assert!(o.target_controlled_field() && o.device_attack());
            if id == 1057 {
                assert!(traps.field_movement);
            }
            count[(id - 1057) as usize] += 1;
        }
    }
    assert_eq!(count, [47, 15, 4, 19]);
    assert_eq!(ordinary.values().sum::<i32>(), 280);
    assert_eq!(
        special,
        std::collections::BTreeMap::from([(300, 9), (775, 10), (800, 1)])
    );
    // 6009 同时摆放三种滴落。与只去掉烟雾的同帧对照，验证 PTL 确实画在机关旁。
    load_object_room(&mut scene, &active, &mut assets, &maps, 6009)?;
    for now in [0, 600, 700, 1100] {
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), false, None)?;
    }
    let traps = scene.world.traps.as_ref().unwrap();
    let point = traps
        .world
        .instances
        .iter()
        .find(|o| o.definition.index == 1058)
        .unwrap()
        .position();
    assert_eq!(traps.particles.particles.len(), 6);
    scene.world.follow_world([point[0], point[1]]);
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
    Ok(())
}

/// 同一 MAP 上让房主和队员都能看到接触，只由实际受击席发 13、14，再用 NUDP 双投递检查回放。
#[test]
fn vehemos_party() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut source, actor) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (4, 27))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (index, elapsed) in [(1057, 0), (1058, 800), (1059, 800), (1060, 800)] {
        let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
        let (mut guest, mut player) = party_room(&mut assets, 10, 0)?;
        let start = local.player.runtime.resources.now_ms;
        for (scene, remote) in [(&mut host, false), (&mut guest, true)] {
            load_object_room(&mut source, &actor, &mut assets, &maps, 6009)?;
            std::mem::swap(&mut scene.world, &mut source.world);
            for now in [start, start + elapsed] {
                scene
                    .world
                    .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
            }
            scene.outgoing.clear();
        }
        let o = host
            .world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .find(|o| o.definition.index == index)
            .unwrap();
        let key = o.local_identity();
        let pos = o.position();
        let now = start + elapsed;
        local.player.runtime.resources.now_ms = now;
        for r in [
            &mut host.others[0].active.player.runtime,
            &mut player.player.runtime,
        ] {
            r.resources.now_ms = now;
            r.damage.clock = || 0;
            r.attributes.set_base("[stuck resistance]", -100000)?;
            assert!(r.teleport(host.world.collision_map(), pos));
            assert!(o.character_contact(r).is_some());
        }
        let initial = player.player.runtime.hp.value;
        host.attack_members(&mut local, &assets.pvf)?;
        assert!(!host.outgoing.iter().any(|p| p.opcode == HIT));
        guest.attack_members(&mut player, &assets.pvf)?;
        let after = player.player.runtime.hp.value;
        assert!(after < initial, "{index}: {initial} → {after}");
        guest.attack_members(&mut player, &assets.pvf)?;
        assert_eq!(player.player.runtime.hp.value, after);
        let mut seen = Vec::new();
        for msg in transfer(1, std::mem::take(&mut guest.outgoing))? {
            if msg.opcode == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert_eq!(p.attacker, key);
                assert_eq!(Some(p.target), player.player.runtime.network_identity);
                assert!(!p.stuck);
            }
            seen.push(msg.opcode);
            assert!(host.receive(10, msg, &mut local, &assets.pvf)?);
        }
        assert_eq!(seen, [HIT, HP_DAMAGE]);
        assert_eq!(host.others[0].active.player.runtime.hp.value, after);
    }
    Ok(())
}

/// 在 6009 两个相隔很远的池子之间移动，检查实际角色属性的撤销与再次挂接、伤害间隔及换房清理。
#[test]
fn vehemos_movement() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (4, 27))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    load_object_room(&mut scene, &active, &mut assets, &maps, 6009)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let traps = scene.world.traps.as_ref().unwrap();
    let pools = traps
        .world
        .instances
        .iter()
        .filter(|o| o.definition.index == 1057)
        .map(|o| o.position())
        .collect::<Vec<_>>();
    let dry = traps
        .world
        .instances
        .iter()
        .find(|o| o.definition.index == 1058)
        .unwrap()
        .position();
    let movement = |a: &ActiveCharacter| -> Result<[i32; 2]> {
        let stats = &a.player.runtime.attributes;
        Ok([
            stats.integer("[move speed]")?,
            stats.integer("[jump power]")?,
        ])
    };
    active
        .player
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    let mut normal = [0; 2];
    for (now, pos, hit) in [
        (0, dry, false),
        (50, pools[0], true),
        (100, dry, false),
        (3050, pools[1], false),
        (3051, pools[1], true),
    ] {
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), false, None)?;
        active.player.runtime.resources.now_ms = now;
        assert!(
            active
                .player
                .runtime
                .teleport(scene.world.collision_map(), pos)
        );
        scene.update_auras(&mut active, &assets.pvf, now)?;
        let stats = movement(&active)?;
        if now == 0 {
            normal = stats;
        }
        if pos == dry {
            assert_eq!(stats, normal);
        } else {
            assert!(
                stats[0] < normal[0] && stats[1] < normal[1],
                "{stats:?}, {normal:?}"
            );
        }
        let before = active.player.runtime.hp.value;
        scene.attack_members(&mut active, &assets.pvf)?;
        assert_eq!(active.player.runtime.hp.value < before, hit, "at {now} ms");
    }
    load_object_room(&mut scene, &active, &mut assets, &maps, 6013)?;
    active.player.runtime.resources.now_ms = 3100;
    scene.update_auras(&mut active, &assets.pvf, 3100)?;
    assert_eq!(movement(&active)?, normal);
    Ok(())
}

/// 550C45 把角色从旧场景撤下。通知 29 折返沿用原地图，旧角色的受击间隔已经失效。
#[test]
fn vehemos_return() -> Result<()> {
    use dnf_protocol::dungeon::{MapCreateInfo, Notification, StartMap};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture_test::setup_monsters(&mut assets, 0, 0, (4, 27))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    scene.entry.release_loading()?;
    let old = scene.combat.position;
    let next = scene
        .entry
        .layout()
        .unwrap()
        .rooms
        .iter()
        .find(|r| r.exits.contains(&old))
        .unwrap();
    let outbound = StartMap {
        position: next.position,
        map_random_seed: 1,
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index: next.maps[0],
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        }),
    };
    let inbound = StartMap {
        position: old,
        map_random_seed: 2,
        dungeon_flags: 0,
        info: MapInfo::Reuse,
    };
    active
        .player
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    for (now, frame) in [(0, None), (200, Some(inbound))] {
        if let Some(start) = frame {
            scene.change_room(
                &mut assets,
                &maps,
                &Notification::StartMap(start).frame()?,
                &mut active,
                &mut Default::default(),
                now,
            )?;
        }
        scene.bind_map_contents(&active)?;
        scene
            .world
            .advance_traps(&assets.pvf, now, [].into(), false, None)?;
        let traps = scene.world.traps.as_ref().unwrap();
        let pool = traps
            .world
            .instances
            .iter()
            .find(|o| o.definition.index == 1057)
            .unwrap();
        let r = &mut active.player.runtime;
        r.resources.now_ms = now;
        assert!(r.teleport(scene.world.collision_map(), pool.position()));
        let before = r.hp.value;
        scene.attack_members(&mut active, &assets.pvf)?;
        assert!(
            active.player.runtime.hp.value < before,
            "pool contact on entry {now}"
        );
        if now == 0 {
            scene.change_room(
                &mut assets,
                &maps,
                &Notification::StartMap(outbound.clone()).frame()?,
                &mut active,
                &mut Default::default(),
                100,
            )?;
            assert!(scene.saved_objects[&old].egg_fields.is_empty());
            scene.entry.release_loading()?;
        }
    }
    Ok(())
}

/// 6010 两个 [item] 同时绑定，倒序破坏验证编号指向、耐久和地面 UID 的一次性释放。
#[test]
fn vehemos_boxes() -> Result<()> {
    use dnf_protocol::dungeon::MapItem;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = room_fixture_test::setup_monsters(&mut assets, 0, 0, (4, 27))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let MapInfo::Create(data) = &mut scene.entry.loading_room()?.start.info else {
        unreachable!()
    };
    data.items = [(0, 1068), (0, 1069), (1, 1072)]
        .into_iter()
        .enumerate()
        .map(|(n, (script_line_num, item_index))| MapItem {
            script_line_num,
            item_index,
            item_unique_id: 1 + n as u16,
            data: 1,
            durability: 0,
            amplify_type: 0,
            amplify_value: 0,
        })
        .collect();
    load_object_room(&mut scene, &active, &mut assets, &maps, 6010)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let blockers = scene.world.collision_map().passive_objects.len();
    let offset = scene.world.map.passive_objects.len() + scene.entry.room().unwrap().gates.len();
    for row in [1, 0] {
        let traps = scene.world.traps.as_mut().unwrap();
        let chest = traps
            .world
            .instances
            .iter_mut()
            .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, (offset + row) as u16])
            .unwrap();
        assert_eq!(chest.definition.index, 300);
        chest.damage(299, true, 1)?;
        assert_eq!(chest.hp, Some(1));
        assert!(!chest.dead);
        chest.damage(1, true, 2)?;
        assert!(chest.dead);
        for _ in 0..2 {
            scene.release_map_contents(&assets, 2)?;
            scene.bind_map_contents(&active)?;
            let drops = scene.combat.inspect();
            let mut ids = drops["ground"]
                .as_array()
                .unwrap()
                .iter()
                .map(|o| o[0]["uid"].as_u64().unwrap())
                .collect::<Vec<_>>();
            ids.sort_unstable();
            assert_eq!(ids, if row == 1 { vec![3] } else { vec![1, 2, 3] });
            assert_eq!(
                scene.world.collision_map().passive_objects.len(),
                blockers - (2 - row)
            );
        }
    }
    Ok(())
}

/// 6009 两个预警陷阱、6014 即时精灵。用真实房间种子筛出绑定结果，不改写陷阱模板或等级。
#[test]
fn vehemos_traps() -> Result<()> {
    use dnf_game::character::active_status::ActiveStatus;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let warning = assets
        .game_animation("common/commoneffect/animation/trapexclamation.ani")?
        .duration_ms();
    for (map, choices) in [
        (6009, &[(48003, 8), (48021, 23)][..]),
        (6014, &[(2210, 1)][..]),
    ] {
        let (mut scene, mut active) = room_fixture_test::setup_monsters(&mut assets, 0, 0, (4, 27))?;
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        let mut selected = vec![];
        for seed in 0..4096 {
            scene.entry.loading_room()?.start.map_random_seed = seed;
            scene.world.traps.as_mut().unwrap().bound = false;
            scene.bind_map_contents(&active)?;
            selected = scene
                .world
                .traps
                .as_ref()
                .unwrap()
                .contents
                .iter()
                .filter_map(|(&k, c)| Some((k, c.trap?, c.position)))
                .collect::<Vec<_>>();
            if selected.len() == choices.len() {
                break;
            }
        }
        selected.sort_by_key(|r| r.0);
        assert_eq!(selected.iter().map(|v| v.1).collect::<Vec<_>>(), choices);
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        for &(row, _, _) in &selected {
            let o = scene
                .world
                .traps
                .as_mut()
                .unwrap()
                .world
                .instances
                .iter_mut()
                .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row])
                .unwrap();
            assert_eq!(o.definition.index, 775);
            o.damage(1, true, 0)?;
            assert_eq!(o.dead, map == 6014);
        }
        let elapsed = if map == 6009 { warning } else { 0 };
        for now in [elapsed.saturating_sub(1).max(0), elapsed] {
            active.player.runtime.resources.now_ms = now;
            scene.world.advance_traps(
                &assets.pvf,
                now,
                [].into(),
                false,
                Some((0, &mut active.player.objects)),
            )?;
            active
                .player
                .particles
                .advance(&assets.pvf, &mut active.player.objects, now)?;
            let children = &active.player.objects.instances;
            assert_eq!(
                children.len(),
                if now == elapsed { choices.len() } else { 0 }
            );
        }
        for (_, (index, level), [x, y, z]) in selected {
            let o = active
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == index)
                .unwrap();
            if index != 2210 {
                assert!(o.device_attack() && o.target_controlled_field());
                assert_eq!(o.position(), [x, y, z]);
                let slot = &o.attack.as_ref().unwrap().active_status[0];
                let (kind, rate) = if index == 48003 {
                    (ActiveStatus::Poison, 40.)
                } else {
                    (ActiveStatus::Confuse, 65.)
                };
                assert_eq!(
                    (slot.status, slot.level, slot.probability),
                    (kind as i32, level + 1, rate)
                );
                continue;
            }
            let fairy = o.fairy().unwrap();
            assert!(fairy.group && fairy.scale() == 0.7);
            assert_eq!(o.position(), [x, y, 50]);
            assert!(
                active
                    .player
                    .runtime
                    .teleport(scene.world.collision_map(), [x, y, z])
            );
            active.player.runtime.hp.value = 1;
            active.player.usage.mp.value = 0;
            for _ in 0..2 {
                scene.attack_fairies(&mut active, &assets.pvf)?;
            }
            assert!(active.player.objects.instances[0].dead);
            active
                .effects
                .advance_restores(&mut active.player, elapsed + 1000)?;
            assert_eq!(
                active.player.runtime.hp.value,
                1 + active.player.runtime.attributes.integer("[hp max]")? / 3
            );
            assert_eq!(
                active.player.usage.mp.value,
                active.player.skill_environment.maximum_mp / 3
            );
        }
    }
    Ok(())
}
