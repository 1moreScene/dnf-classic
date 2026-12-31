//! 陌路者要塞的实际摆放、任务迷宫、AI 按键与 APC 物件跨席位验证。
use super::*;
use crate::dungeon::DungeonEntry;
use dnf_protocol::{
    dungeon::{DungeonInfo, MapCreateInfo, SelectDungeon, StartMap},
    party::Party,
    peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket},
};
use dnf_pvf::town::WorldMap;

/// 从原入口选图，测试用的坐标和怪物行都由正式建房器产生。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 复用通知 29 的行号、阵营和脚本难度；封印房的波次由独立的深渊回归核对。
fn build_room(
    pvf: &Archive,
    maps: &MapCatalog,
    entry: &DungeonEntry,
    layout: &crate::dungeon::DungeonLayout,
    position: [u8; 2],
    map_index: u16,
) -> Result<Room> {
    let (monsters, _) = maps.monster_rows(entry, map_index, 1, 10000, &[])?;
    layout.room(
        pvf,
        maps,
        entry.script(),
        StartMap {
            position,
            map_random_seed: 0,
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                monsters,
                items: vec![],
                hell_enabled: 0,
            }),
        },
    )
}

/// 所有任务路线分别展开。只有地图和敌对阵营都匹配时才把 APC 当作首领。
#[test]
fn fortress_rooms() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 10)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut seen = BTreeSet::new();
    let mut actors = BTreeSet::new();
    let mut mobs = BTreeSet::new();
    let mut bosses = Vec::new();
    let mut seals = BTreeSet::new();
    for (dungeon_index, expected) in [
        (60, vec![56303, 56301, 10602, 61708, 61708]),
        (
            61,
            vec![
                56302, 5603, 610, 56034, 61328, 61328, 61328, 61328, 61328, 61328,
            ],
        ),
    ] {
        let entry = DungeonEntry::select(
            &pvf,
            &world,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 3,
                mode: 0,
            },
        )?;
        for (i, maze) in entry.script().mazes.iter().enumerate() {
            let info = DungeonInfo {
                dungeon_index,
                dungeon_difficulty: 3,
                maze_index: i as u8,
                boss_position: maze.boss_map[0].map(|v| v as u8),
                seal_door_position: [0; 2],
            };
            let boss_position = info.boss_position;
            let mut layout = maps.layout(entry.script(), info)?;
            for cell in &layout.rooms {
                for &id in &cell.maps {
                    for size in 1..=4 {
                        let (rows, next) = maps.monster_rows(&entry, id, size, 10000, &[])?;
                        assert_eq!(usize::from(next - 10000), rows.len());
                        if size == 1 && cell.position == boss_position {
                            let ids = rows
                                .iter()
                                .filter(|row| crate::combat::is_boss(row.monster_type))
                                .map(|row| row.monster_index)
                                .collect::<Vec<_>>();
                            assert!(!ids.is_empty(), "DGN {dungeon_index} maze {i} MAP {id}");
                            bosses.push(ids);
                        }
                    }
                    if !seen.insert(id) {
                        continue;
                    }
                    let room = build_room(&pvf, &maps, &entry, &layout, cell.position, id)?;
                    let mut battle =
                        Battle::load_with_equipment(&pvf, &maps, &room, false, 0, Some(&catalog))
                            .with_context(|| format!("MAP {id}"))?;
                    for a in &battle.apcs {
                        assert!(
                            a.ai.scripts.diagnostics.is_empty(),
                            "{id} {:?}",
                            a.ai.scripts.diagnostics
                        );
                        assert_eq!(a.hostile(), a.info.monster_index != 10611);
                        actors.insert(a.info.monster_index);
                    }
                    mobs.extend(battle.monsters.iter().map(|m| m.info.monster_index));
                    if id == 11210 {
                        check_vine(&pvf, &room, &mut battle)?;
                    }
                    if matches!(id, 11223 | 11224) {
                        battle.install_control(11, None, 0);
                        let actor = &mut battle.apcs[0];
                        let uid = actor.identity()[1];
                        let alive = id == 11224;
                        actor.player.runtime.hp.value = i32::from(alive);
                        actor.player.runtime.hp.dead = !alive;
                        let exit = layout
                            .rooms
                            .iter()
                            .find(|r| r.position == boss_position)
                            .unwrap();
                        let target =
                            build_room(&pvf, &maps, &entry, &layout, exit.position, exit.maps[0])?;
                        assert_eq!(target.map_index, 11217);
                        let gate = target
                            .gates
                            .iter()
                            .find(|g| g.destination.is_some())
                            .context("missing entrance")?;
                        let mut next = Battle::load_with_equipment(
                            &pvf,
                            &maps,
                            &target,
                            false,
                            1,
                            Some(&catalog),
                        )?;
                        next.enter_from(&battle, 1);
                        let ids = next.transfer_apcs(
                            &mut battle,
                            &mut Default::default(),
                            &target,
                            gate,
                            &[[0x111, 11]],
                            1,
                        )?;
                        assert_eq!(ids.get(&uid).copied(), alive.then_some(uid));
                        assert_eq!(
                            next.apcs
                                .iter()
                                .any(|a| a.info.monster_index == 10611
                                    && a.player.runtime.hp.value == 1),
                            alive
                        );
                    }
                }
            }
            if let Some((pos, seal)) = entry.script().seal(i) {
                layout.info.seal_door_position = pos;
                layout.install_seal(entry.script(), &maps)?;
                let room = build_room(&pvf, &maps, &entry, &layout, pos, seal)?;
                assert!(room.gates.iter().any(|gate| gate.destination.is_some()));
                seals.insert(seal);
            }
        }
        eprintln!("DGN {dungeon_index}: {bosses:?}");
        assert_eq!(bosses.iter().map(|b| b[0]).collect::<Vec<_>>(), expected);
        bosses.clear();
    }
    assert_eq!(seals, BTreeSet::from([60043, 60044]));
    assert_eq!(seen.len(), 56);
    assert_eq!(actors, BTreeSet::from([610, 5603, 10602, 10611]));
    assert_eq!(mobs.len(), 18);
    Ok(())
}

/// 两名 APC 的自然思考分别产生螳螂和烟雾弹，15h 传原始起点，两边各自执行一次派生初始化。
#[test]
fn fortress_apc_creations() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 10)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    for (dungeon_index, maze_index, expected) in [(61, 2, 60002), (60, 2, 8019)] {
        let entry = DungeonEntry::select(
            &pvf,
            &world,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 1,
                mode: 0,
            },
        )?;
        let boss_position = entry.script().mazes[maze_index as usize].boss_map[0].map(|v| v as u8);
        let info = DungeonInfo {
            dungeon_index,
            dungeon_difficulty: 1,
            maze_index,
            boss_position,
            seal_door_position: [0; 2],
        };
        let layout = maps.layout(entry.script(), info)?;
        let id = layout
            .rooms
            .iter()
            .find(|r| r.position == boss_position)
            .unwrap()
            .maps[0];
        let room = build_room(&pvf, &maps, &entry, &layout, boss_position, id)?;
        let party = Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(11), Some(22), None, None],
            leader: 0,
        };
        let mut host = Battle::load_with_equipment(&pvf, &maps, &room, false, 0, Some(&catalog))?;
        let mut peer = Battle::load_with_equipment(&pvf, &maps, &room, false, 0, Some(&catalog))?;
        host.install_control(11, Some(party.clone()), 0);
        peer.install_control(22, Some(party), 0);
        let [x, y, _] = host.apcs[0].player.runtime.position();
        let mut player =
            PlayerCharacter::load_job(&pvf, 0, [(x + 90) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        player.runtime.network_identity = Some([0x111, 11]);
        let mut other =
            PlayerCharacter::load_job(&pvf, 0, [(x + 110) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        other.runtime.network_identity = Some([0x111, 22]);
        for a in [&mut host.apcs[0], &mut peer.apcs[0]] {
            a.player.runtime.damage.clock = || 0;
            a.player.objects.install_scene(
                a.identity(),
                !a.player.runtime.controlling,
                Arc::from([a.candidate()?]),
            );
        }
        let mut sent = vec![];
        let mut start = 0;
        for now in (1..5001).step_by(10) {
            host.apcs[0].advance(Some(Target::Actor(&player)), &room.collision, now, true)?;
            host.create_apc_objects(&pvf, &room.collision, &mut player, &[&other], now)?;
            host.collect_peer([0x111, 11], [0; 2], now, &mut sent)?;
            if sent.iter().any(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                start = now;
                break;
            }
        }
        let msg = sent
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .with_context(|| format!("MAP {id} no APC object"))?;
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
        assert_eq!(p.index, expected);
        assert_eq!(p.parameter, 40);
        assert!(!peer.receive_apc_object(&pvf, 22, start, Some(&p), None)?);
        assert!(peer.receive_apc_object(&pvf, 11, start, Some(&p), None)?);
        assert!(!peer.receive_apc_object(&pvf, 11, start, Some(&p), None)?);
        let mut states = BTreeSet::new();
        let mut removed = 0;
        let mut attack = false;
        for dt in (0..=15010).step_by(10) {
            for a in [&mut host.apcs[0], &mut peer.apcs[0]] {
                a.player.runtime.resources.now_ms = start + dt;
                let world = &mut a.player.objects;
                world.advance(start + dt, [x, y, 0], true)?;
            }
            for packet in host.apcs[0].player.objects.take_messages() {
                use dnf_protocol::peer::*;
                let msg = match packet.opcode {
                    SET_STATE => ObjectMessage::State(SetStatePacket::decode_body(&packet.body)?),
                    DESTROY_OBJECT => {
                        removed += 1;
                        ObjectMessage::Destroy(DestroyObjectPacket::decode_body(&packet.body)?.0)
                    }
                    DO_BEHAVIOR => {
                        let behavior = BehaviorPacket::decode_body(&packet.body)?;
                        assert_eq!(
                            peer.receive_apc_behavior(11, &behavior, start + dt)?,
                            Some(true)
                        );
                        continue;
                    }
                    other => anyhow::bail!("unexpected APC packet {other}"),
                };
                assert!(peer.receive_object(11, msg, &room.collision)?);
            }
            assert!(peer.apcs[0].player.objects.take_messages().is_empty());
            let Some(local) = host.apcs[0].player.objects.instances.first() else {
                break;
            };
            states.insert(local.action_pair()?);
            let remote = &peer.apcs[0].player.objects.instances[0];
            assert_eq!(local.action_pair()?, remote.action_pair()?);
            if expected == 60002 {
                let mut pos = p.motion.position;
                let sign = if p.motion.right { 1 } else { -1 };
                pos[0] -= 10 * sign;
                pos[1] -= 10;
                if dt == 0 || dt == 560 {
                    assert_eq!(local.position(), pos);
                    assert_eq!(
                        local
                            .object_layers()
                            .iter()
                            .map(|l| l.layer)
                            .collect::<Vec<_>>(),
                        [-1, 1]
                    );
                }
                if dt == 660 {
                    pos[0] += 50 * sign;
                    assert_eq!(local.position(), pos);
                }
                attack |= !local.attack_boxes().is_empty();
                assert_eq!(local.position(), remote.position());
                assert_eq!(local.attack_boxes(), remote.attack_boxes());
            }
        }
        if expected == 60002 {
            assert!(attack);
        } else {
            assert_eq!(states, BTreeSet::from([[0, 0], [10, 0], [10, 1], [10, 2]]));
        }
        assert!(host.apcs[0].player.objects.instances.is_empty());
        assert_eq!(removed, 1);
        assert!(peer.apcs[0].player.objects.instances.iter().all(|o| o.dead));
    }
    Ok(())
}

/// 原始 AIC 选择名逐个经过同一套 KEY 解释器。职业技能只检验输入，单独比对按键流发出的 OBJ。
#[test]
fn fortress_apc_keys() -> Result<()> {
    let report: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/fortress.json"
    )))?;
    let played = super::noirpera::replay_programs(&report, None)?;
    for (id, actor) in report["apcs"].as_object().unwrap() {
        for (key, expected) in actor["creations"].as_object().unwrap() {
            let row = played
                .iter()
                .find(|r| r["index"] == id.as_str() && r["key"] == key.as_str())
                .with_context(|| format!("APC {id} KEY {key}"))?;
            assert_eq!(row["created_requests"], *expected, "{row}");
            assert_eq!(row["unfinished"], false, "{row}");
        }
    }
    Ok(())
}

/// 梅亚事件流的 [CREATE PASSIVEOBJECT] 在目标上生成 30525。即使 STUCK 也走同一 13 接触回调。
fn check_vine(pvf: &Archive, room: &Room, battle: &mut Battle) -> Result<()> {
    use crate::combat::character_hit::receive_attack_hit;
    let mut player = PlayerCharacter::load_job(pvf, 0, [425., 275., 0.], 0, 0, 60, 0)?;
    let victim = [0x111, 11];
    player.runtime.network_identity = Some(victim);
    player.update(0, &Default::default(), Some(&room.collision))?;
    battle.install_control(11, None, 0);
    battle.install_native_targets(&mut player, &[])?;
    let actor = &mut battle.apcs[0];
    let spawn = actor
        .ai
        .scripts
        .creations()
        .find(|s| s.index == 30525)
        .context("missing vine KEY")?
        .clone();
    actor.ai.creations.push(spawn);
    battle.create_apc_objects(pvf, &room.collision, &mut player, &[], 0)?;
    let source = &mut battle.apcs[0].player;
    let mut objs = std::mem::take(&mut source.objects.instances);
    let vine = objs.first_mut().context("missing vine")?;
    assert_eq!(vine.definition.index, 30525);
    let [x, y, z] = vine.position();
    assert_eq!([x, y, z], player.runtime.position());
    let bounds = crate::collision::CollisionBox {
        origin: [x as f32, y as f32, 0.],
        size: [1.; 3],
    };
    let p = crate::global::network::SendHitObjectPacket(
        source,
        vine.local_identity(),
        victim,
        bounds,
        true,
    );
    assert!(receive_attack_hit(&p, source, &mut player, &battle.rules, Some(vine))?.received);
    source.objects.instances = objs;
    battle.resolve_apc_target_commands(&mut player, &room.collision, 0)?;
    assert_eq!(player.runtime.position(), [x, y - 1, 0]);
    for now in [300, 4999, 5000, 5001] {
        player.runtime.physics.axes[0].position = (x + 10) as f32;
        battle.apcs[0]
            .player
            .objects
            .advance(now, [x, y, z], true)?;
        battle.resolve_apc_target_commands(&mut player, &room.collision, now)?;
        assert_eq!(
            player.runtime.position()[0],
            if now < 5000 { x } else { x + 10 },
            "vine {now}"
        );
    }
    assert!(battle.apcs[0].player.objects.instances.is_empty());
    Ok(())
}
