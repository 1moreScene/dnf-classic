//! 天界三座地下城的原 MAP 行、ACT 状态与角色受击。
use super::*;
use dnf_protocol::peer::MAP_OBJECT_NETWORK;

/// 核对普通、特殊和深渊房。包含已登记但当前 DGN 未选用的南门地图。
#[test]
fn antberr_objects() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, seal, expected) in [(80, 60034, 212), (81, 60033, 182), (82, 60035, 409)] {
        let (mut scene, mut active) =
            benchmark_room::setup_level(&mut assets, 0, 1, (12, dungeon), 27675, 60)?;
        let mut count = 0;
        for (&map, entry) in &maps.maps {
            let doc = &entry.map;
            if map != seal && !doc.dungeon.dungeons.contains(&i32::from(dungeon)) {
                continue;
            }
            load_object_room(&mut scene, &active, &mut assets, &maps, map)
                .with_context(|| format!("MAP {map}"))?;
            scene
                .world
                .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
            if matches!(
                map,
                10053 | 10004 | 10017 | 10021 | 10037 | 60033 | 60034 | 60035
            ) {
                let pixels = super::fortress_objects::map_pixels(&scene, &mut assets)?;
                assert!(pixels.iter().any(|pixel| *pixel != pixels[0]), "MAP {map}");
            }
            let offset = doc.passive_objects.len() + scene.entry.room().unwrap().gates.len();
            let special = doc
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
            for (row, [index, x, y, z]) in doc
                .passive_objects
                .iter()
                .copied()
                .enumerate()
                .chain(special)
            {
                count += 1;
                let row = row as u16;
                if matches!(index,8184..=8190|8825..=8831) {
                    let o = scene
                        .world
                        .objects
                        .iter()
                        .find(|o| o.map_row == Some(row))
                        .with_context(|| format!("{map}/{row} {index}"))?;
                    assert_eq!((o.id, o.position), (index as u32, [x, y, z]));
                    let c = o.collision.as_ref().context("缺少沙袋障碍")?;
                    assert_eq!(c.pass_type, dnf_game::world::PassType::DoNotPass);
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
                let traps = scene.world.traps.as_mut().context("缺少地下城机关")?;
                let o = traps
                    .world
                    .instances
                    .iter_mut()
                    .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row])
                    .with_context(|| format!("{map}/{row} {index}"))?;
                assert_eq!(
                    (o.definition.index, o.position()),
                    (index as u32, [x, y, z])
                );
                let max = match index {
                    8180..=8183 | 8818..=8822 => 1000,
                    8032 => 10,
                    8033 => 5000,
                    8333 => 7000,
                    8824 => 80000,
                    30519 | 30528 => continue,
                    _ => anyhow::bail!("未知物件 {index}"),
                };
                assert_eq!(o.hp, Some(max));
                if matches!(index, 8180..=8182) {
                    assert_eq!(
                        o.object_layers().len(),
                        usize::from(index != 8181),
                        "{map} {index}"
                    );
                }
                if index != 8032 {
                    assert!(!o.damage_boxes().is_empty(), "{map} {index}");
                    o.damage(max, true, 10)?;
                }
            }
            scene
                .world
                .advance_traps(
                    &assets.pvf,
                    10,
                    [].into(),
                    false,
                    Some((0, &mut active.player.objects)),
                )
                .with_context(|| format!("击毁物件 MAP {map}"))?;
            if let Some(traps) = &scene.world.traps {
                assert!(
                    traps
                        .world
                        .instances
                        .iter()
                        .all(|o| matches!(o.definition.index, 8032 | 30519 | 30528)),
                    "{map}"
                );
            }
        }
        assert_eq!(count, expected);
    }
    Ok(())
}

/// 控制席触发地图 ACT，由真实收包入口验证一次性救援和地图爆炸的来源、命中及回收。
#[test]
fn antberr_traps_party() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    use dnf_game::action::{Candidate, Key, Kind};
    use dnf_protocol::peer::{
        CREATE_APC, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DO_BEHAVIOR, SummonActorPacket,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, map, index, damage, child) in [
        (80, 10053, 8824, 8000, 0),
        (82, 10017, 8333, 2100, 0),
        (80, 10057, 8033, 2500, 8847),
        (81, 10004, 8032, 0, 8064),
    ] {
        let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
        let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
        let (mut source, actor) =
            benchmark_room::setup_level(&mut assets, 0, 1, (12, dungeon), 27675, 60)?;
        let now = local.player.runtime.resources.now_ms;
        let (row, &[_, x, y, z]) = maps.maps[&map]
            .map
            .passive_objects
            .iter()
            .enumerate()
            .find(|(_, p)| p[0] == index)
            .unwrap();
        let key = [MAP_OBJECT_NETWORK, row as u16];
        for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
            load_object_room(&mut source, &actor, &mut assets, &maps, map)?;
            std::mem::swap(&mut scene.world, &mut source.world);
            scene
                .world
                .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
            scene.outgoing.clear();
        }
        let id = local.player.runtime.network_identity.unwrap();
        let victim = Candidate {
            key: Key::Character(id),
            network: Some(id),
            kind: Kind::Character(0),
            team: Some(0),
            position: [x, y, z],
            right: true,
            level: 60,
            hp: Some(100),
            max: Some(100),
            mp: Some(100),
            alive: true,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        };
        let mut apc = None;
        let mut created = None;
        let mut removed = false;
        let mut delayed = Vec::new();
        for dt in (10..=5000).step_by(10) {
            let t = now + dt;
            local.player.runtime.resources.now_ms = t;
            other.player.runtime.resources.now_ms = t;
            if damage > 0 && dt <= 20 {
                let o = host
                    .world
                    .traps
                    .as_mut()
                    .unwrap()
                    .world
                    .instances
                    .iter_mut()
                    .find(|o| o.local_identity() == key)
                    .context("阈值前过早消失")?;
                o.damage(if dt == 10 { damage - 1 } else { 1 }, true, t)?;
            }
            let targets: std::sync::Arc<[Candidate]> = if dt < 1500 {
                [].into()
            } else {
                [victim].into()
            };
            host.world.advance_traps(
                &assets.pvf,
                t,
                targets.clone(),
                false,
                Some((0, &mut local.player.objects)),
            )?;
            host.apply_object_actions(&mut local, &assets.pvf, t)?;
            local
                .player
                .particles
                .advance(&assets.pvf, &mut local.player.objects, t)?;
            host.collect_objects(&mut local)?;
            if child == 0 {
                host.update_auras(&mut local, &assets.pvf, t)?;
            }
            let mut messages = transfer(0, std::mem::take(&mut host.outgoing))?;
            // 分开回放两种收包顺序。通讯器的 2E 先于 17，牢笼的 33 最迟到达。
            if index == 8333 {
                messages.sort_by_key(|m| m.opcode == DESTROY_OBJECT);
            }
            for msg in messages {
                let op = msg.opcode;
                if index == 8824
                    && op == DO_BEHAVIOR
                    && dnf_protocol::peer::BehaviorPacket::decode_body(&msg.body)?.source == key
                {
                    delayed.push(msg);
                    continue;
                }
                if op == CREATE_APC {
                    let p = SummonActorPacket::decode(op, &msg.body)?;
                    assert_eq!(p.source, key);
                    assert!(apc.replace(p).is_none());
                    assert_eq!(p.team, 0);
                    if index == 8824 {
                        assert!(matches!(p.index, 5004 | 600));
                        assert_eq!(p.level, 35);
                    } else {
                        assert_eq!((p.index, p.level), (10401, 60));
                    }
                }
                if op == DESTROY_OBJECT
                    && dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0 == key
                {
                    removed = true;
                }
                if op == CREATE_PASSIVE_OBJECT
                    && dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?.owner
                        == Some(key)
                {
                    assert!(
                        created
                            .replace(
                                dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?
                                    .identity
                            )
                            .is_none()
                    );
                }
                assert!(
                    peer.receive(9, msg.clone(), &mut other, &assets.pvf)?,
                    "{index} at {dt} opcode={op:x}"
                );
                if op == CREATE_APC || op == CREATE_PASSIVE_OBJECT {
                    assert!(!peer.receive(9, msg, &mut other, &assets.pvf)?);
                }
            }
            peer.world
                .advance_traps(&assets.pvf, t, targets, true, None)?;
            if dt == 10 || index == 8032 && dt < 1500 {
                assert!(
                    !removed && apc.is_none() && created.is_none(),
                    "{index} {dt}"
                );
            }
            if removed && (apc.is_some() || created.is_some()) {
                break;
            }
        }
        assert!(removed, "{map}/{index} 未销毁");
        if child == 0 {
            let p = apc.context("缺少 2E")?;
            for late in delayed {
                assert!(!peer.receive(9, late, &mut other, &assets.pvf)?);
            }
            for (scene, controlled) in [(&host, true), (&peer, false)] {
                let a = scene
                    .combat
                    .battle
                    .apcs
                    .iter()
                    .find(|a| a.identity() == p.identity)
                    .context("缺少战斗 APC")?;
                assert_eq!(a.player.runtime.controlling, controlled);
                assert_eq!(a.candidate()?.master, None);
                assert!(!a.hostile());
                assert_eq!(a.info.monster_index, p.index);
                assert!(!scene.combat.battle.accepts_map_apc(&p));
            }
            // 房主退队后接管存活角色，来源仍是原 MAP 行。
            assert!(peer.combat.battle.retain_control(None));
            let a = peer
                .combat
                .battle
                .apcs
                .iter()
                .find(|a| a.identity() == p.identity)
                .unwrap();
            assert!(a.player.runtime.controlling);
            assert_eq!(a.candidate()?.master, None);
            assert_eq!(p.options.flags[0], 0);
        } else {
            let id = created.context("缺少 15")?;
            let t = local.player.runtime.resources.now_ms;
            for (active, controlled) in [(&mut local, true), (&mut peer.others[0].active, false)] {
                let o = active
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.network_identity() == Some(id))
                    .context("未生成爆炸")?;
                assert_eq!(o.definition.index, child);
                assert!(
                    o.target_controlled_field() && o.attacks_field_target(0),
                    "{index} {controlled} {:?}",
                    o.team
                );
                assert_eq!(o.position(), [x, y, z]);
            }
            for (a, v) in other.player.runtime.physics.axes.iter_mut().zip([x, y, z]) {
                a.position = v as f32;
            }
            other.player.runtime.hit_enabled = true;
            peer.outgoing.clear();
            for delta in (0..=400).step_by(10) {
                let clock = t + delta;
                other.player.runtime.resources.now_ms = clock;
                peer.others[0].active.player.objects.advance_on_map(
                    clock,
                    [0; 3],
                    true,
                    Some(peer.world.collision_map()),
                )?;
                peer.attack_dungeon_fields(&mut other)?;
                if !peer.outgoing.is_empty() {
                    break;
                }
            }
            assert!(
                peer.outgoing.iter().any(|m| m.opcode == 0x13),
                "{index} 未在受击席判交"
            );
        }
    }
    Ok(())
}

/// 每个特殊行分别命中每个原候选和不出现精灵的分支。绑定和销毁仍由实际房间处理。
#[test]
fn antberr_fairies() -> Result<()> {
    use dnf_game::dungeon::buildings::Contents;
    use dnf_pvf::town::dungeon_map::SpecialObjectContent;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (dungeon, ids) in [
        (80, &[10061, 10062][..]),
        (81, &[10004, 10005, 10008]),
        (82, &[10022, 10023, 10032]),
    ] {
        let (mut scene, mut actor) =
            benchmark_room::setup_level(&mut assets, 0, 1, (12, dungeon), 27675, 60)?;
        for &map in ids {
            let rows = &maps.maps[&map].map.dungeon.special_passive_objects;
            let mut cases = vec![None];
            for command in &rows[0].contents {
                if let SpecialObjectContent::Entry {
                    kind,
                    parameters: [index, level, n, d, _],
                } = command
                    && kind == "[trap]"
                {
                    assert_eq!((*level, *n, *d), (1, 1, if dungeon == 82 { 2 } else { 5 }));
                    cases.push(Some((*index as u32, *level)));
                }
            }
            assert_eq!(cases.len(), if dungeon == 82 { 2 } else { 3 });
            for expected in cases {
                let start = &scene.entry.room().unwrap().start;
                let cell = scene.entry.script().mazes
                    [scene.entry.layout().unwrap().info.maze_index as usize]
                    .cell(start.position.map(i32::from))?;
                let add = u32::from(map) + u32::from(cell) + u32::from(actor.actor_id) + 1;
                let seed = (0..2000)
                    .find(|s| Contents::bind(rows, start, s + add).unwrap()[0].trap == expected)
                    .unwrap();
                scene.entry.loading_room()?.start.map_random_seed = seed;
                load_object_room(&mut scene, &actor, &mut assets, &maps, map)?;
                let now = actor.player.runtime.resources.now_ms;
                scene
                    .world
                    .advance_traps(&assets.pvf, now, [].into(), false, None)?;
                let traps = scene.world.traps.as_mut().unwrap();
                let (&row, b) = traps.contents.iter().next().unwrap();
                assert_eq!(b.trap, expected);
                let [x, y, _] = b.position;
                let o = traps
                    .world
                    .instances
                    .iter_mut()
                    .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row])
                    .unwrap();
                let before = actor.player.objects.instances.len();
                o.damage(o.hp.unwrap(), true, now + 1)?;
                scene.world.advance_traps(
                    &assets.pvf,
                    now + 1,
                    [].into(),
                    false,
                    Some((0, &mut actor.player.objects)),
                )?;
                actor
                    .player
                    .particles
                    .advance(&assets.pvf, &mut actor.player.objects, now + 1)?;
                let created = &actor.player.objects.instances[before..];
                assert_eq!(
                    created.len(),
                    usize::from(expected.is_some()),
                    "{map} {expected:?}"
                );
                if let Some((index, _)) = expected {
                    let o = &created[0];
                    assert_eq!(o.definition.index, index);
                    assert_eq!(o.position(), [x, y, 50]);
                    let fairy = o.fairy().unwrap();
                    assert_eq!(fairy.group, index == 2210);
                    assert_eq!(fairy.scale(), if index == 2201 { 1. } else { 0.7 });
                }
            }
        }
    }
    Ok(())
}
