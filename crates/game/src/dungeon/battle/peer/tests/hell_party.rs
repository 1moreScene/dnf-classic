//! 用原 MAP 和原队伍表检查延迟创建、门的两次攻击、队员同步及过图。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, MapApcPacket};
use dnf_pvf::town::{dungeon_map::SpecialObjectContent, hellparty::HellParty};

/// 从原 MAP 的三元组中选同时覆盖 MOB、APC 的两波，消息经 NUDPCore 和正式解码。
#[test]
fn hell_party_seal_peer() -> Result<()> {
    replay_seal(None)
}

/// MAP 60007 三个难度下的十一组都是独立的单波 APC，逐组走相同的封印同步和清场。
#[test]
fn floating_castle_hell_party() -> Result<()> {
    replay_seal(Some((17, 11)))
}

/// 天帷禁地 60025 的八组均为单波 APC。守护者与频道预留 APC 各自使用 DGN 指定的等级。
#[test]
fn bloodhell_hell_party_seal() -> Result<()> {
    replay_seal(Some((27, 8)))
}

/// 炼狱 60010 的八组共用 30518，守护者取最低等级 29，频道预留队员取基准等级 32。
#[test]
fn purgatory_hell_party_seal() -> Result<()> {
    replay_seal(Some((23, 8)))
}

/// 同一套地图封印接收、死亡确认和开门断言覆盖单波和多波队伍。
fn replay_seal(single_wave: Option<(u32, usize)>) -> Result<()> {
    let (pvf, mut room, _, party) = fixture()?;
    let catalog = MapCatalog::load(&pvf)?;
    let rules = HellParty::load(&pvf)?;
    let mut chosen = vec![];
    let (script, seal, expected) = if let Some((index, count)) = single_wave {
        let script = dnf_pvf::town::dungeon::DungeonScript::load(&pvf, index)?;
        let (_, map) = script.seal(0).unwrap();
        (script, Some(map), count)
    } else {
        (
            dnf_pvf::town::dungeon::DungeonScript {
                basis_level: Some(50),
                minimum_required_level: Some(50),
                ..Default::default()
            },
            None,
            1,
        )
    };
    for (&id, map) in &catalog.maps {
        if seal.is_some_and(|map| id != map) {
            continue;
        }
        for (i, o) in map.map.dungeon.special_passive_objects.iter().enumerate() {
            for content in &o.contents {
                let SpecialObjectContent::HellParty(rows) = content else {
                    continue;
                };
                assert_eq!(i, 0, "MAP {id}");
                if seal.is_some() {
                    for row in rows {
                        let grade = rules.groups[&(row[0] as u16)].grade;
                        let waves = rules.waves(grade, &[*row], |_| 1)?;
                        assert_eq!(waves.len(), 1);
                        assert!(waves[0].1.members.iter().all(|v| v.1));
                        chosen.push((id, grade, waves));
                    }
                    continue;
                }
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
                        chosen.clear();
                        chosen.push((id, grade, waves));
                    }
                }
            }
        }
    }
    assert_eq!(chosen.len(), expected);
    let equipment = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    for (id, grade, waves) in chosen {
        room.map_index = id;
        room.start.dungeon_flags = grade;
        replay_waves(
            &pvf, &catalog, &mut room, party, &equipment, &script, &waves,
        )?;
    }
    Ok(())
}

/// 实际地图的第一件特殊物件是深渊封印，预先装入组员后由房主逐波通知。
fn replay_waves(
    pvf: &Archive,
    catalog: &MapCatalog,
    room: &mut Room,
    party: dnf_protocol::party::Party,
    equipment: &dnf_pvf::equipment::Catalog,
    script: &dnf_pvf::town::dungeon::DungeonScript,
    waves: &[(u8, &dnf_pvf::town::hellparty::Group)],
) -> Result<()> {
    let id = room.map_index;
    let o = &catalog.maps[&id].map.dungeon.special_passive_objects[0];
    let entry = &catalog.maps[&id];

    room.collision = CNRDMap::load(pvf, &entry.path, &entry.map)?;

    room.monster_difficulty = MonsterDifficulty::new(script, 0)?;
    let level: u8 = script.basis_level.unwrap().try_into()?;
    let guardian_level = script.minimum_required_level.unwrap();
    let mut monsters = vec![];
    for &(wave, group) in waves {
        for &(index, apc) in &group.members {
            monsters.push(MapMonster {
                prefix: wave.into(),
                list_index: monsters.len().try_into()?,
                monster_unique_id: 10000 + monsters.len() as u16,
                monster_index: index,
                monster_level: level,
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
    let load = |local, remote| -> Result<(Battle, ObjectWorld)> {
        let mut battle =
            Battle::load_with_equipment(pvf, catalog, room, false, 0, Some(equipment))?;
        battle.install_control(local, Some(party), 0);
        assert!(battle.open() && battle.monsters.is_empty() && battle.apcs.is_empty());
        let mut world = ObjectWorld::default();
        world.install_map_control(Arc::from([]), remote);
        world.create_stationary(
            ObjectDefinition::load(pvf, o.index.try_into()?)?.into(),
            o.position,
            true,
            guardian_level,
            0,
            (MAP_OBJECT_NETWORK, Some(2)),
        )?;
        world.instances[0].bind_seal(battle.gauge_reference_hp)?;
        Ok((battle, world))
    };
    let (mut host, mut world) = load(11, false)?;
    let (mut peer, mut copy) = load(22, true)?;
    let mut local = actor(pvf, 11, o.position)?;
    let remote = actor(pvf, 11, o.position)?;
    let map = &room.collision;
    for (now, step) in [(1000, None), (5000, Some(0)), (9000, Some(1))]
        .into_iter()
        .take(waves.len() + 1)
    {
        if step != Some(1) {
            let gate = &mut world.instances[0];
            assert!(gate.map_target());
            gate.damage(if step.is_none() { gate.hp.unwrap() } else { 1 }, true, now)?;
            for msg in transfer(0, world.take_messages())? {
                assert_eq!(msg.opcode, SET_STATE);
                peer.receive_map_state(&mut copy, &SetStatePacket::decode_body(&msg.body)?, now)?;
            }
        }
        assert!(host.update_map_summons(pvf, map, &mut local, &mut world, now)?);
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
                    assert!(!peer.receive_map_summon(pvf, map, &remote, &mut copy, bad, now)?);
                } else {
                    assert_eq!(m.monsters[0].index, 1006);
                    assert_eq!(i32::from(m.monsters[0].level), guardian_level);
                }
                assert!(peer.receive_map_summon(pvf, map, &remote, &mut copy, m.clone(), now)?);
                assert!(!peer.receive_map_summon(pvf, map, &remote, &mut copy, m, now)?);
            } else if msg.opcode == CREATE_APC {
                let a = MapApcPacket::decode(&msg.body)?;
                assert_eq!(a.level, level);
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
            assert!(!battle.update_map_summons(pvf, map, &mut local, w, now + 1)?);
            #[cfg(debug_assertions)]
            if step.is_some() {
                // 清房不能提前释放下一波。只有活跃深渊 APC 的控制端改写生命并等待频道确认。
                battle.gm_clear_enemies()?;
                for a in battle.apcs.iter().filter(|a| a.hostile() && !a.acknowledged) {
                    assert_eq!(a.player.runtime.hp.dead, a.player.runtime.controlling);
                }
                assert!(!battle.open());
            }
            // 独立模拟 17 和频道 38，最后一名确认以前不能释放下一波。
            for m in &mut battle.monsters {
                m.acknowledged = true;
            }
            for a in &mut battle.apcs {
                a.acknowledged = true;
            }
            if step.is_none() && battle.is_host() {
                assert!(!battle.update_map_summons(pvf, map, &mut local, w, now + 2)?);
            }
            assert_eq!(battle.open(), step == Some(waves.len() - 1));
        }
    }
    Ok(())
}
