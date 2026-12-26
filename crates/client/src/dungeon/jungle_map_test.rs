//! 树精丛林 28、29 通知，MAP 物件加载、离屏绘制与 15h 双端回放。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::action::{Candidate, Key, Kind};
use dnf_protocol::dungeon::{
    DungeonInfo, MapCreateInfo, MapInfo, Notification, SelectDungeon, StartMap,
};
use dnf_pvf::town::WorldMap;
use std::collections::BTreeSet;

/// 以原迷宫触发领主位置和封印门替换，按 29 的空怪物列表单独推进地图。
fn start(position: [u8; 2], index: u16, mode: u8) -> StartMap {
    StartMap {
        position,
        map_random_seed: 0,
        dungeon_flags: mode,
        info: MapInfo::Create(MapCreateInfo {
            map_index: index,
            monsters: vec![],
            items: vec![],
            hell_enabled: mode,
        }),
    }
}

/// 检查不同入口、领主、指定、任务和深渊组合，逐图核实常驻植物数量及其实际绘制。
#[test]
fn jungle_map_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, active) = benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 22))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let world = WorldMap::load(&assets.pvf, 4)?;
    let mut loaded = BTreeSet::new();
    let mut counts = [0; 3];
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    for (boss, index) in [([3, 0], 3251), ([0, 6], 3252)] {
        for mode in [0, 1] {
            let mut entry = DungeonEntry::select(
                &assets.pvf,
                &world,
                31,
                SelectDungeon {
                    dungeon_index: 22,
                    dungeon_difficulty: 0,
                    mode,
                },
            )?;
            entry.notify(
                &assets.pvf,
                &maps,
                &Notification::DungeonInfo(DungeonInfo {
                    dungeon_index: 22,
                    dungeon_difficulty: 0,
                    maze_index: 0,
                    boss_position: boss,
                    seal_door_position: [3, 4],
                })
                .frame()?,
            )?;
            let layout = entry.layout().context("layout")?;
            assert_eq!(layout.starts.len(), 2);
            let choices = |xy| &layout.rooms.iter().find(|r| r.position == xy).unwrap().maps;
            assert_eq!(choices(boss), &[index]);
            if mode == 1 {
                assert_eq!(choices([3, 4]), &[60009]);
            }
            assert_eq!(
                layout
                    .quest_rooms
                    .iter()
                    .map(|q| (q.quest, q.map, q.chance))
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from([(25, 3255, 100), (50, 3255, 100)])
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
                *dungeon.entry.loading_room()? = room;
                dungeon.bind_map_contents(&active)?;
                let scene = &mut dungeon.world;
                scene.advance_traps(&assets.pvf, 0, [].into(), false, None)?;
                for o in scene.traps.iter().flat_map(|t| &t.world.instances) {
                    match o.definition.index {
                        i @ (1006 | 1007) => {
                            counts[(i - 1006) as usize] += 1;
                            assert_eq!(o.motion.right, i == 1007);
                            assert_eq!(o.attached.len(), 1);
                            assert_eq!(o.attached[0].layer, 100);
                        }
                        1023 => counts[2] += 1,
                        _ => {}
                    }
                }
                scene
                    .scene(&mut assets)?
                    .render(&mut assets, &mut font, &mut canvas)?;
            }
        }
    }
    assert_eq!(loaded, (3201..=3252).chain([3255, 60009]).collect());
    assert_eq!(counts, [64, 173, 64]);
    Ok(())
}

/// 真实控制端与观察端推进 3216 的向右花和 3204 的缠绕，重复 15h 不得多建。
#[test]
fn jungle_map_party() -> Result<()> {
    use super::equipment::tests::{party_room, transfer};
    use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (source, _) = benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 22))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let layout = source.entry.layout().context("layout")?;
    for (index, position, child) in [(3216, [415, 197, 0], 48021), (3204, [576, 253, 0], 1030)] {
        let pos = layout
            .rooms
            .iter()
            .find(|r| r.maps.contains(&index))
            .context("missing map")?
            .position;
        let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
        let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
        let now = local.player.runtime.resources.now_ms;
        for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
            let mut room = layout.room(
                &assets.pvf,
                &maps,
                source.entry.script(),
                start(pos, index, 0),
            )?;
            scene.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
            scene
                .world
                .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
            scene.outgoing.clear();
        }
        let id = local.player.runtime.network_identity.context("actor")?;
        let victim = Candidate {
            key: Key::Character(id),
            network: Some(id),
            kind: Kind::Character(0),
            team: Some(0),
            position,
            right: true,
            level: 31,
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
        for delta in (3001..5501).step_by(10) {
            let t = now + delta;
            other.player.runtime.resources.now_ms = t;
            local.player.runtime.resources.now_ms = t;
            host.world.advance_traps(
                &assets.pvf,
                t,
                [victim].into(),
                false,
                Some((0, &mut local.player.objects)),
            )?;
            host.collect_objects(&mut local)?;
            for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
                let create = msg.opcode == CREATE_PASSIVE_OBJECT;
                assert!(
                    peer.receive(9, msg.clone(), &mut other, &assets.pvf)?,
                    "{index}/{delta} opcode {:x}",
                    msg.opcode
                );
                if create {
                    assert!(!peer.receive(9, msg, &mut other, &assets.pvf)?);
                }
            }
            if !local.player.objects.instances.is_empty() {
                break;
            }
        }
        let read = |a: &ActiveCharacter| {
            a.player
                .objects
                .instances
                .iter()
                .filter(|o| o.definition.index == child)
                .map(|o| {
                    (
                        o.local_identity(),
                        o.position(),
                        o.motion.right,
                        o.device_attack(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let made = read(&local);
        assert_eq!(made.len(), 1, "{index}");
        assert!(made[0].3);
        assert_eq!(read(&peer.others[0].active), made);
    }
    Ok(())
}

/// 对 3216 的第一株只发一次火属性命中。其余命中必须来自实际登记的机关，观察端不能再生成。
#[test]
fn jungle_map_flower_chain() -> Result<()> {
    use super::equipment::tests::{party_room, transfer};
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT, HitPacket,
        MAP_OBJECT_NETWORK, PassiveObjectHeader, SET_STATE, SetStatePacket, StationaryObjectPacket,
    };
    use std::collections::BTreeMap;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (source, _) = benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 22))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let layout = source.entry.layout().context("layout")?;
    let pos = layout
        .rooms
        .iter()
        .find(|r| r.maps.contains(&3216))
        .context("3216")?
        .position;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut other) = party_room(&mut assets, 10, 0)?;
    let start_ms = local.player.runtime.resources.now_ms;
    for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
        let mut room = layout.room(
            &assets.pvf,
            &maps,
            source.entry.script(),
            start(pos, 3216, 0),
        )?;
        scene.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
        scene
            .world
            .advance_traps(&assets.pvf, start_ms, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    let flowers = |scene: &DungeonScene| {
        scene
            .world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .filter(|o| !o.dead && matches!(o.definition.index, 1006 | 1007))
            .map(|o| (o.local_identity(), o.position()))
            .collect::<BTreeMap<_, _>>()
    };
    let initial = flowers(&host);
    assert_eq!(initial.len(), 15);
    assert_eq!(initial, flowers(&peer));
    let first = *initial
        .iter()
        .find(|(_, pos)| **pos == [263, 190, 0])
        .context("first flower")?
        .0;
    let packet = HitPacket {
        attacker: other.player.runtime.network_identity.context("actor")?,
        target: first,
        contact_x_bits: 263f32.to_bits(),
        contact_remaining: [190, 0, 8, 8, 8],
        stuck: false,
        random_seed: 2,
    };
    // 首次命中由非房主的角色发出，角色两端的攻击资料一致，只有房主持有 MAP 控制权。
    for r in [
        &mut other.player.runtime,
        &mut host.others[0].active.player.runtime,
    ] {
        r.attack_enabled = true;
        r.resources.now_ms = start_ms;
        let attack = &mut r.resources.motions.attack;
        attack.elemental_properties = BTreeSet::from([0]);
        attack.attack_enemy = true;
        attack.weapon_damage_apply = true;
    }
    assert!(peer.combat.battle.receive_map_hit(
        &mut other.player,
        &mut peer.world.traps.as_mut().unwrap().world,
        &packet
    )?);
    let first_hit = dnf_protocol::peer::ObjectMessage::Hit(packet).message()?;
    for msg in transfer(1, vec![first_hit])? {
        assert!(host.receive(10, msg.clone(), &mut local, &assets.pvf)?);
        assert!(!host.receive(10, msg, &mut local, &assets.pvf)?);
    }
    other.player.runtime.attack_enabled = false;
    host.others[0].active.player.runtime.attack_enabled = false;
    let mut origins = BTreeMap::new();
    let mut burned = BTreeSet::new();
    let mut hits = BTreeSet::new();
    let mut adjacent = BTreeSet::new();
    let mut active = BTreeSet::new();
    let mut peak = [0; 2];
    let mut lit = BTreeMap::new();
    let mut damaged = BTreeSet::new();
    let mut replay = None;
    for delta in (0..=12000).step_by(10) {
        let t = start_ms + delta;
        local.player.runtime.resources.now_ms = t;
        other.player.runtime.resources.now_ms = t;
        host.world.advance_traps(
            &assets.pvf,
            t,
            [].into(),
            false,
            Some((0, &mut local.player.objects)),
        )?;
        peer.world
            .advance_traps(&assets.pvf, t, [].into(), true, None)?;
        for (i, actor) in [&mut local, &mut peer.others[0].active]
            .into_iter()
            .enumerate()
        {
            let player = &mut actor.player;
            player.runtime.resources.now_ms = t;
            player.objects.advance(t, player.runtime.position(), true)?;
            player
                .particles
                .advance(&assets.pvf, &mut player.objects, t)?;
            peak[i] = peak[i].max(player.particles.particles.len());
        }
        host.collect_objects(&mut local)?;
        host.attack_map_objects(&mut local, t)?;
        local.player.objects.publish_removals(&mut host.outgoing)?;
        if !host.outgoing.is_empty() {
            for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let p = PassiveObjectHeader::decode(&msg.body)?;
                        let parent = p.owner.context("flower parent")?;
                        assert!(active.insert(p.identity));
                        origins.insert(p.identity, (p.index, parent));
                        if p.index == 1070 {
                            let packet = StationaryObjectPacket::<2>::decode_body(&msg.body)?;
                            assert_eq!(packet.data, 200u16.to_le_bytes());
                            assert_eq!(packet.position.map(i32::from), initial[&parent]);
                            assert_eq!(delta, lit[&parent] + 500);
                            assert!(burned.insert(parent));
                        } else {
                            assert_eq!(p.index, 40006);
                            assert!(burned.contains(&parent));
                        }
                    }
                    HIT => {
                        let p = HitPacket::decode_body(&msg.body)?;
                        assert!(active.contains(&p.attacker) && !p.stuck);
                        let (index, parent) = origins[&p.attacker];
                        assert_ne!(parent, p.target);
                        assert!(hits.insert((p.attacker, p.target)));
                        if index == 1070 && parent == first {
                            assert_eq!(delta, 500);
                            adjacent.insert(initial[&p.target]);
                        }
                        assert!(!host.receive(10, msg.clone(), &mut local, &assets.pvf)?);
                        if replay.is_none() {
                            let mut bad = p.clone();
                            bad.stuck = true;
                            let mut invalid = msg.clone();
                            invalid.body = bad.encode_body();
                            assert!(!peer.receive(9, invalid.clone(), &mut other, &assets.pvf)?);
                            bad.stuck = false;
                            bad.contact_x_bits = f32::NAN.to_bits();
                            invalid.body = bad.encode_body();
                            assert!(!peer.receive(9, invalid, &mut other, &assets.pvf)?);
                            replay = Some(msg.clone());
                        }
                    }
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&msg.body)?;
                        let id = [p.network_id, p.object_id];
                        assert!(id == first || hits.iter().any(|(_, t)| *t == id));
                        if initial.contains_key(&id) {
                            assert_eq!(p.state, 6);
                            lit.insert(id, delta);
                        } else {
                            assert_eq!(p.state, 1);
                            assert_eq!(p.arguments.len(), 7);
                            assert!(p.arguments[0] > 0);
                            let source = [p.arguments[5] as u16, p.arguments[6] as u16];
                            assert_ne!(source[0], 0x111);
                            assert!(origins.contains_key(&source) || burned.contains(&source));
                            damaged.insert(id);
                        }
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        if id[0] == MAP_OBJECT_NETWORK {
                            assert!(burned.contains(&id) || damaged.contains(&id));
                        } else {
                            assert!(active.remove(&id));
                        }
                    }
                    _ => panic!("unexpected opcode {:x}", msg.opcode),
                }
                let accepted = peer.receive(9, msg.clone(), &mut other, &assets.pvf)?;
                assert!(accepted, "{delta} opcode {:x} {:?}", msg.opcode, msg.body);
                if matches!(msg.opcode, HIT | CREATE_PASSIVE_OBJECT) {
                    assert!(!peer.receive(9, msg, &mut other, &assets.pvf)?);
                }
            }
        }
        peer.attack_map_objects(&mut other, t)?;
        assert!(peer.outgoing.is_empty());
        assert_eq!(flowers(&host), flowers(&peer), "t={delta}");
    }
    eprintln!(
        "3216 chain damaged={damaged:?} burned={burned:?} hits={} peak={peak:?} active={active:?}",
        hits.len()
    );
    assert!(!peer.receive(
        9,
        replay.context("missing explosion hit")?,
        &mut other,
        &assets.pvf
    )?);
    assert_eq!(adjacent, BTreeSet::from([[407, 196, 0], [289, 241, 0]]));
    assert_eq!(burned.len(), 5);
    assert_eq!(damaged, BTreeSet::from([[MAP_OBJECT_NETWORK, 28]]));
    assert_eq!(flowers(&host).len() + burned.len(), initial.len());
    assert!(active.is_empty());
    for (i, actor) in [&local, &peer.others[0].active].into_iter().enumerate() {
        assert!(peak[i] > 0);
        assert!(actor.player.objects.instances.is_empty());
        assert_eq!(actor.player.particles.particles.capacity(), 0);
    }
    Ok(())
}

/// 真实 MAP 机关打另一 MAP 行，不经花的子物件路径。验证高度、阵营、攻击历史以及房主交接。
#[test]
fn jungle_map_device_collision() -> Result<()> {
    use dnf_game::passive_object::{ObjectDefinition, ObjectWorld};
    use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket};
    use std::sync::Arc;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut host, mut local) = equipment::tests::party_room(&mut assets, 9, 0)?;
    let (mut peer, mut other) = equipment::tests::party_room(&mut assets, 10, 0)?;
    let mut map = ObjectWorld::default();
    map.install_map_scene([].into());
    for (idx, row) in [(1058, 8), (1007, 9)] {
        map.create_stationary(
            Arc::new(ObjectDefinition::load(&assets.pvf, idx)?),
            [300, 190, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(row)),
        )?;
    }
    let mut hits = Vec::new();
    let mut check = |map: &mut ObjectWorld, now: i32| -> Result<usize> {
        local.player.runtime.resources.now_ms = now;
        host.combat.battle.attack_map_devices(
            &mut local.player,
            std::iter::empty(),
            map,
            &mut hits,
        )?;
        Ok(hits.len())
    };
    map.advance(600, [0; 3], true)?;
    assert_eq!(check(&mut map, 600)?, 0);
    map.advance(800, [0; 3], true)?;
    let o = &mut map.instances[0];
    o.team = Some(100);
    o.attack.as_mut().unwrap().attack_friend = false;
    assert_eq!(check(&mut map, 800)?, 0);
    map.instances[0].attack.as_mut().unwrap().attack_friend = true;
    peer.combat.battle.attack_map_devices(
        &mut other.player,
        std::iter::empty(),
        &mut map,
        &mut Vec::new(),
    )?;
    map.install_map_control([].into(), true);
    assert_eq!(check(&mut map, 800)?, 0);
    map.install_map_control([].into(), false);
    map.instances[0]
        .attack
        .as_mut()
        .unwrap()
        .elemental_properties
        .clear();
    assert_eq!(check(&mut map, 800)?, 1);
    assert_eq!(check(&mut map, 801)?, 1);
    let changes = map
        .take_messages()
        .into_iter()
        .filter(|m| m.opcode == SET_STATE)
        .map(|m| SetStatePacket::decode_body(&m.body).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].state, 5);
    assert_eq!(hits[0].attacker, [MAP_OBJECT_NETWORK, 8]);
    assert_eq!(hits[0].target, [MAP_OBJECT_NETWORK, 9]);
    Ok(())
}
