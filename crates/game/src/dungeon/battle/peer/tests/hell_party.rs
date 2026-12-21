//! 用原 MAP 和原队伍表检查延迟创建、门的两次攻击、队员同步及过图。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, MapApcPacket};
use dnf_pvf::town::{dungeon_map::SpecialObjectContent, hellparty::HellParty};

/// 从原 MAP 的三元组中选同时覆盖 MOB、APC 的两波，消息经 NUDPCore 和正式解码。
#[test]
fn hell_party_seal_peer() -> Result<()> {
    let (pvf, mut room, _, party) = fixture()?;
    let catalog = MapCatalog::load(&pvf)?;
    let rules = HellParty::load(&pvf)?;
    let mut chosen = None;
    for (&id, map) in &catalog.maps {
        for (i, o) in map.map.dungeon.special_passive_objects.iter().enumerate() {
            for content in &o.contents {
                let SpecialObjectContent::HellParty(rows) = content else {
                    continue;
                };
                assert_eq!(i, 0, "MAP {id}");
                for &grade in rules.difficulty.keys() {
                    let Ok(waves) = rules.waves(grade, rows, |_| 1) else {
                        continue;
                    };
                    let has = |apc| {
                        waves
                            .iter()
                            .flat_map(|(_, g)| &g.members)
                            .any(|&(_, a)| a == apc)
                    };
                    if waves.len() >= 2 && has(false) && has(true) {
                        chosen = Some((id, o, grade, waves));
                    }
                }
            }
        }
    }
    let (id, o, grade, waves) = chosen.context("missing mixed hell party")?;
    let entry = &catalog.maps[&id];
    room.map_index = id;
    room.collision = CNRDMap::load(&pvf, &entry.path, &entry.map)?;
    room.start.dungeon_flags = grade;
    room.monster_difficulty = MonsterDifficulty::new(
        &dnf_pvf::town::dungeon::DungeonScript {
            basis_level: Some(50),
            ..Default::default()
        },
        0,
    )?;
    let mut monsters = vec![];
    for &(wave, group) in &waves {
        for &(index, apc) in &group.members {
            monsters.push(MapMonster {
                prefix: wave.into(),
                list_index: monsters.len().try_into()?,
                monster_unique_id: 10000 + monsters.len() as u16,
                monster_index: index,
                monster_level: 50,
                monster_type: if apc { 5 } else { 0 },
                is_box_monster: 1,
                box_index: 0,
            });
        }
    }
    room.start.info = MapInfo::Create(MapCreateInfo {
        map_index: id,
        monsters,
        items: vec![],
        hell_enabled: 1,
    });
    let contents = crate::dungeon::buildings::Contents::bind(
        &entry.map.dungeon.special_passive_objects,
        &room.start,
        0,
    )?;
    assert!(contents[0].monsters.is_empty());
    let equipment = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let load = |local, remote| -> Result<(Battle, ObjectWorld)> {
        let mut battle =
            Battle::load_with_equipment(&pvf, &catalog, &room, false, 0, Some(&equipment))?;
        battle.install_control(local, Some(party), 0);
        assert!(battle.open() && battle.monsters.is_empty() && battle.apcs.is_empty());
        let mut world = ObjectWorld::default();
        world.install_map_control(Arc::from([]), remote);
        world.create_stationary(
            ObjectDefinition::load(&pvf, o.index.try_into()?)?.into(),
            o.position,
            true,
            50,
            0,
            (MAP_OBJECT_NETWORK, Some(2)),
        )?;
        world.instances[0].bind_seal(battle.gauge_reference_hp)?;
        Ok((battle, world))
    };
    let (mut host, mut world) = load(11, false)?;
    let (mut peer, mut copy) = load(22, true)?;
    let mut local = actor(&pvf, 11, o.position)?;
    let remote = actor(&pvf, 11, o.position)?;
    let map = &room.collision;
    for (now, step) in [(1000, None), (5000, Some(0)), (9000, Some(1))] {
        if step != Some(1) {
            let gate = &mut world.instances[0];
            assert!(gate.map_target());
            gate.damage(if step.is_none() { gate.hp.unwrap() } else { 1 }, true, now)?;
            for msg in transfer(0, world.take_messages())? {
                assert_eq!(msg.opcode, SET_STATE);
                peer.receive_map_state(&mut copy, &SetStatePacket::decode_body(&msg.body)?, now)?;
            }
        }
        assert!(host.update_map_summons(&pvf, map, &mut local, &mut world, now)?);
        assert_eq!(host.hell_waves.take_start(), step == Some(0));
        assert!(!host.hell_waves.take_start());
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        let mut count = 0;
        for msg in transfer(0, out)? {
            if msg.opcode == SUMMON_MONSTER {
                let m = SummonPacket::decode_body(&msg.body)?;
                if m.channel {
                    count += 1;
                    let mut bad = m.clone();
                    bad.monsters[0].level += 1;
                    assert!(!peer.receive_map_summon(&pvf, map, &remote, &mut copy, bad, now)?);
                }
                assert!(peer.receive_map_summon(&pvf, map, &remote, &mut copy, m.clone(), now)?);
                assert!(!peer.receive_map_summon(&pvf, map, &remote, &mut copy, m, now)?);
            } else if msg.opcode == CREATE_APC {
                let a = MapApcPacket::decode(&msg.body)?;
                for n in 0..msg.body.len() {
                    assert!(MapApcPacket::decode(&msg.body[..n]).is_err())
                }
                assert!(!peer.receive_map_apc(22, &copy, map, a, now)?);
                assert!(peer.receive_map_apc(11, &copy, map, a, now)?);
                assert!(!peer.receive_map_apc(11, &copy, map, a, now)?);
                count += 1;
            }
        }
        assert_eq!(count, step.map_or(0, |i| waves[i].1.members.len()));
        assert!(!peer.hell_waves.take_start());
        assert_eq!(host.monsters.len(), peer.monsters.len());
        assert_eq!(host.apcs.len(), peer.apcs.len());
        for (a, b) in host.apcs.iter().zip(&peer.apcs) {
            assert_eq!(a.identity(), b.identity());
            assert_eq!(a.player.runtime.position(), b.player.runtime.position());
            assert!(a.player.runtime.controlling && !b.player.runtime.controlling);
        }
        for (a, b) in host.monsters.iter().zip(&peer.monsters) {
            assert_eq!(a.identity(), b.identity());
            assert_eq!(a.position(), b.position());
        }
        for (battle, w) in [(&mut host, &mut world), (&mut peer, &mut copy)] {
            assert!(!battle.open());
            if step.is_none() {
                assert_eq!(battle.monsters.len(), 4)
            }
            assert!(!battle.update_map_summons(&pvf, map, &mut local, w, now + 1)?);
            // 独立模拟 17 和频道 38，最后一名确认以前不能释放下一波。
            for m in &mut battle.monsters {
                m.acknowledged = true;
            }
            for a in &mut battle.apcs {
                a.acknowledged = true;
            }
            if step.is_none() && battle.is_host() {
                assert!(!battle.update_map_summons(&pvf, map, &mut local, w, now + 2)?);
            }
            assert_eq!(battle.open(), step == Some(1));
        }
    }
    Ok(())
}
