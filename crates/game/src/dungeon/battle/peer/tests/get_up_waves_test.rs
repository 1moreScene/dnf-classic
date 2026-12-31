//! 同一模板在不同角色下的回调、恢复和 1D/05/04/15 两席回放。
use super::*;
use crate::character::state::JumpPhase;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, MONSTER_MESSAGE, MOTION, MonsterMessagePacket, SET_STATE,
    StationaryObjectPacket,
};

/// 时钟固定后反找能够产生指定连续余数的种子。
fn seed_for(draws: &[u32]) -> u32 {
    (0..1_000_000)
        .find(|&seed| {
            let mut r = crate::random::SeededRandom { seed };
            draws.iter().all(|&d| r.next_value() % 100 == d)
        })
        .unwrap()
}

/// 将模板与出场身份一起加载，保留正式怪物构造、动作和装备。
fn spawn(
    pvf: &Archive,
    maps: &MapCatalog,
    room: &Room,
    battle: &mut Battle,
    id: u16,
    role: u8,
) -> Result<()> {
    let info = MapMonster {
        monster_index: id,
        monster_type: role,
        ..battle.monsters[0].info.clone()
    };
    let data = Template::load(
        pvf,
        &maps.monster_resources.paths,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?;
    battle.monsters[0] = Monster::spawn(Arc::new(data), info, [400, 250, 0], true, 0)?;
    battle.monsters[0].set_master(Some(11), 0);
    Ok(())
}

/// 触发一次换态，再用真实的控制席和 UID 分配器消费回调。
fn recover(
    b: &mut Battle,
    p: &mut PlayerCharacter,
    other: &PlayerCharacter,
    draws: &[u32],
    next: State,
) -> Result<()> {
    let m = &mut b.monsters[0];
    m.control.target = p
        .runtime
        .network_identity
        .map(crate::action::Key::Character);
    m.switch(State::Damage, 0)?;
    m.switch(next, 1)?;
    p.runtime.damage.random.borrow_mut().seed = seed_for(draws);
    let mut party = PartyFrame {
        map_targets: &[],
        controller: true,
        others: &[other],
        before: &[],
        after: &[],
        seat: 0,
        winds: &mut b.winds,
        summons: &mut b.summons,
        monster_hit: None,
        player_object_count: 0,
        projectile_count: 0,
        target_hit: &mut b.target_hit,
        equipment_hits: &mut b.equipment_hits,
        hits: &mut b.hits,
        score: &mut b.score,
    };
    m.flush_get_up(p, &mut party, 1)?;
    m.flush_get_up(p, &mut party, 1)?;
    Ok(())
}

/// 比对同一编号的普通、精英和领主身份，以及先调用 500A60 的覆盖、二次抽取和直接创建。
#[test]
fn get_up_dispatch() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(5203, 0, 53)?;
    let maps = MapCatalog::load(&pvf)?;
    b.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [450, 250, 0])?;
    let remote = actor(&pvf, 22, [640, 250, 0])?;
    for (id, role, draws, count) in [
        (2, 0, &[0][..], 0),
        (2, 1, &[0], 0),
        (2, 2, &[0], 0),
        (2, 3, &[29], 1),
        (2, 3, &[30], 0),
        (1014, 3, &[29], 1),
        (1017, 3, &[29], 1),
        (1072, 3, &[29], 1),
        (50089, 0, &[0], 0),
        (15, 3, &[0], 0),
        (71, 3, &[0], 0),
        (9, 3, &[0], 0),
        (5002, 3, &[0], 0),
        (3001, 3, &[49], 0),
        (3001, 3, &[50, 24], 1),
        (3001, 3, &[50, 25], 0),
        (50071, 0, &[99], 1),
        (50072, 0, &[99], 1),
        (17, 3, &[29], 2),
        (17, 3, &[30], 1),
        (711, 3, &[99], 1),
        (50065, 0, &[99], 1),
        (202, 3, &[10, 49], 1),
        (202, 3, &[10, 50], 0),
        (200, 0, &[9], 0),
    ] {
        spawn(&pvf, &maps, &room, &mut b, id, role)?;
        let next = if b.monsters[0].data.sitting.is_some() {
            State::Sitting
        } else {
            State::Waiting
        };
        recover(&mut b, &mut p, &remote, draws, next)?;
        let m = &b.monsters[0];
        assert_eq!(
            m.objects.instances.len(),
            count,
            "{id}/{role} {draws:?} {next:?}"
        );
        let mut seen = std::collections::BTreeSet::new();
        for o in &m.objects.instances {
            assert!(seen.insert(o.local_identity()));
            assert!(
                !o.dead && o.attack_enabled && !o.attack_boxes().is_empty(),
                "{id}"
            );
            assert_eq!(
                o.candidate().master,
                Some(crate::action::Key::Monster(m.identity()))
            );
            assert_eq!(o.position(), [400, 250, 0]);
            assert_eq!(o.definition.index, if id == 202 { 48001 } else { 30022 });
        }
        if id == 17 {
            assert_eq!(m.state_packet().arguments, [5]);
        }
        if id == 200 {
            assert!(m.native.sounds.contains(&"HUNT_JUMP"));
            assert_eq!(m.state, State::Sitting);
        }
        if id == 202 && count > 0 {
            assert_eq!(m.native_ai_mode.mode, 16);
        }
        b.summons.created.clear();
    }
    Ok(())
}

/// 用原地图和真实角色推进倒地恢复，确认未声明坐起动作的骑士同样会在恢复时发波。
#[test]
fn get_up_recovery_paths() -> Result<()> {
    for (map, row, id) in [
        (4802, 0, 50066),
        (5203, 0, 50071),
        (5204, 3, 50072),
        (5206, 0, 17),
    ] {
        let (pvf, room, mut b, _) = placement_fixture(map, row, 53)?;
        b.install_control(11, None, 0);
        let mut p = actor(&pvf, 11, [550, 260, 0])?;
        p.runtime.hit_enabled = false;
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        m.set_master(Some(11), 0);
        let start = super::monster_audit::awaken_knight(m)?;
        m.enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], start)?;
        let mut recovered = false;
        for now in (start + 20..=start + 6000).step_by(20) {
            b.update(&mut p, &room.collision, now, &[])?;
            let m = &b.monsters[0];
            if m.state != State::Damage {
                assert_eq!(
                    m.objects
                        .instances
                        .iter()
                        .filter(|o| o.definition.index == 30022)
                        .count(),
                    1,
                    "{id} {:?}",
                    m.state
                );
                recovered = true;
                break;
            }
        }
        assert!(recovered, "{id}");
    }
    Ok(())
}

/// 真实 NUDP 重复交付。起跳通知、阶段和位置分别通过原协议，落地只由控制端创建。
#[test]
fn get_up_jump_peer() -> Result<()> {
    for (map, row, id, role, index) in [(3423, 4, 202, 3, 30064), (3219, 3, 201, 0, 30022)] {
        let (pvf, room, mut host, group) = placement_fixture(map, row, 34)?;
        let (_, _, mut peer, _) = placement_fixture(map, row, 34)?;
        host.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group), 0);
        let maps = MapCatalog::load(&pvf)?;
        for b in [&mut host, &mut peer] {
            spawn(&pvf, &maps, &room, b, id, role)?;
        }
        let mut p = actor(&pvf, 11, [460, 260, 0])?;
        let mut other = actor(&pvf, 22, [700, 260, 0])?;
        p.runtime.hit_enabled = false;
        other.runtime.hit_enabled = false;
        recover(&mut host, &mut p, &other, &[9], State::Sitting)?;
        assert_eq!(host.monsters[0].state, State::Jump(JumpPhase::Preparing));
        let mut phases = vec![];
        let mut apex = 0;
        let mut notices = 0;
        let mut explosions = 0;
        for now in (1..=5001).step_by(20) {
            if now > 1 {
                host.update(&mut p, &room.collision, now, &[&other])?;
            }
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0, 0], now, &mut out)?;
            for msg in transfer(0, out)? {
                match msg.opcode {
                    MONSTER_MESSAGE => {
                        let msg = MonsterMessagePacket::decode_body(&msg.body)?;
                        assert_eq!((msg.command, msg.arguments.len()), (16, 0));
                        assert!(!peer.receive_monster_message(
                            22,
                            &msg,
                            &room.collision,
                            &mut other,
                            now
                        )?);
                        assert!(peer.receive_monster_message(
                            11,
                            &msg,
                            &room.collision,
                            &mut other,
                            now
                        )?);
                        notices += 1;
                    }
                    MOTION | SET_STATE => {
                        let Some(msg) =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        else {
                            continue;
                        };
                        if msg.identity() != host.monsters[0].identity() {
                            continue;
                        }
                        if let ObjectMessage::State(ref s) = msg
                            && s.state == 6
                        {
                            phases.push(s.arguments[0]);
                        }
                        assert!(peer.receive_object(11, msg, &room.collision)?);
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!((packet.index, packet.parameter), (index, 0));
                        assert_eq!(packet.position[2], 0);
                        assert_eq!(peer.receive_get_up(11, &packet, now)?, Some(true));
                        assert_eq!(peer.receive_get_up(11, &packet, now)?, Some(false));
                        explosions += 1;
                    }
                    _ => {}
                }
            }
            peer.update(&mut other, &room.collision, now, &[&p])?;
            apex = apex.max(host.monsters[0].position()[2]);
            if explosions > 0 {
                break;
            }
        }
        assert_eq!(
            (notices, phases, explosions),
            (1, vec![0, 1, 2], 1),
            "{id}: apex={apex}"
        );
        assert!(apex > 0);
        for b in [&host, &peer] {
            let m = &b.monsters[0];
            assert_eq!(m.objects.instances.len(), 1);
            assert_eq!(m.native_ai_mode.mode, 16);
            assert!(
                m.objects
                    .outputs
                    .iter()
                    .any(|v| matches!(v.3, crate::action::Command::Shake([3, 100])))
            );
            let o = &m.objects.instances[0];
            assert_eq!(
                o.candidate().master,
                Some(crate::action::Key::Monster(m.identity()))
            );
            assert_eq!(o.attached.len(), 3);
            assert_eq!(o.isMyControlObject(), b.local_actor() == 11);
            assert!(!o.attack_boxes().is_empty());
        }
    }
    Ok(())
}

/// 从控制席实际发出的 15h 接收 48001，确认模式二不被复活或普通爆炸抢走。
#[test]
fn get_up_blast_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(3423, 4, 34)?;
    let (_, _, mut peer, _) = placement_fixture(3423, 4, 34)?;
    let maps = MapCatalog::load(&pvf)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        spawn(&pvf, &maps, &room, b, 202, 3)?;
    }
    let mut p = actor(&pvf, 11, [440, 250, 0])?;
    let other = actor(&pvf, 22, [800, 250, 0])?;
    recover(&mut host, &mut p, &other, &[10, 49], State::Sitting)?;
    let msg = host
        .summons
        .created
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("缺少 15h")?;
    let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
    assert_eq!((packet.index, packet.parameter), (48001, 2));
    assert_eq!(peer.receive_resurrection(11, &packet, 1)?, None);
    assert_eq!(
        peer.receive_get_up(
            11,
            &StationaryObjectPacket {
                parameter: 3,
                ..packet.clone()
            },
            1
        )?,
        None
    );
    assert_eq!(peer.receive_get_up(11, &packet, 1)?, Some(true));
    assert_eq!(peer.receive_get_up(11, &packet, 1)?, Some(false));
    let obj = &peer.monsters[0].objects.instances[0];
    assert!(!obj.isMyControlObject() && obj.attack_enabled && !obj.dead);
    assert_eq!(obj.attached.len(), 2);
    let m = &mut host.monsters[0];
    m.advance_native_notifications(1000)?;
    assert_eq!(m.native_ai_mode.mode, 16);
    m.advance_native_notifications(1001)?;
    assert_eq!(m.native_ai_mode.mode, 13);
    Ok(())
}

/// 对齐原 OBJ 的攻击框，近处有受击记录，远处没有。主动画结束后回收原对象。
#[test]
fn get_up_wave_contact() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(5203, 0, 53)?;
    let maps = MapCatalog::load(&pvf)?;
    battle.install_control(11, None, 0);
    let other = actor(&pvf, 22, [900, 250, 0])?;
    for (id, index, draws) in [
        (2, 30022, &[29][..]),
        (202, 48001, &[10, 49][..]),
        (202, 30064, &[9][..]),
    ] {
        for (x, hit) in [(450, true), (700, false)] {
            spawn(&pvf, &maps, &room, &mut battle, id, 3)?;
            let mut p = actor(&pvf, 11, [x, 250, 0])?;
            p.update(0, &Default::default(), Some(&room.collision))?;
            let target = super::candidate_test::character(11, 0, p.runtime.position());
            p.objects
                .install_scene([0x111, 11], false, Arc::from([target]));
            // 夜叉王在没有目标时同一轮执行 6 → 0，生成地面爆炸后再让角色进入攻击框。
            if index == 30064 {
                p.runtime.network_identity = None;
            }
            recover(&mut battle, &mut p, &other, draws, State::Sitting)?;
            p.runtime.network_identity = Some([0x111, 11]);
            assert_eq!(
                battle.monsters[0].objects.instances[0].definition.index,
                index
            );
            let uid = battle.monsters[0].objects.instances[0].local_identity();
            for t in [2, 21] {
                battle.update(&mut p, &room.collision, t, &[&other])?;
                let obj = &battle.monsters[0].objects.instances[0];
                assert_eq!(
                    obj.history.objects.contains(&0x111),
                    hit,
                    "{id} x={x} t={t}"
                );
            }
            // 30022 的展开声只播一次，空挥时也应发出，与 ATK 命中声分开。
            if index == 30022 {
                let outputs = &battle.monsters[0].objects.outputs;
                let sounds = outputs.iter().filter(|(_, _, _, command)| {
                    matches!(command, crate::action::Command::Sound(tag) if tag == "SAJAHU_SPREAD")
                });
                assert_eq!(sounds.count(), 1, "{id} x={x}");
            }
            // 6B52C0 等待 Blast1 的 -1 层结束。30022、30064 则看主体结束位。
            let obj = &battle.monsters[0].objects.instances[0];
            let duration = if index == 48001 {
                obj.attached
                    .iter()
                    .find(|a| a.layer == -1)
                    .unwrap()
                    .clock
                    .clip
                    .duration_ms()
            } else {
                obj.animation.as_ref().unwrap().clip.duration_ms()
            };
            battle.update(&mut p, &room.collision, 21 + duration, &[&other])?;
            assert!(
                !battle.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.local_identity() == uid && !o.dead),
                "{id}"
            );
        }
    }
    Ok(())
}

/// 槽一和起身通知共用起跳。受击中断的状态六没有落地回调。
#[test]
fn get_up_jump_interrupt() -> Result<()> {
    let (pvf, mut room, mut b, _) = placement_fixture(3423, 4, 34)?;
    let maps = MapCatalog::load(&pvf)?;
    for (id, dungeon) in [
        (201, 22),
        (202, 23),
        (10004, 22),
        (3015, 3001),
        (42003, 2001),
        (43003, 2001),
    ] {
        room.monster_difficulty.dungeon_index = Some(dungeon);
        spawn(&pvf, &maps, &room, &mut b, id, 0)?;
        let m = &mut b.monsters[0];
        assert!(!m.receive_monster_jump(&[0, 0, -1], 0)?);
        assert!(!m.receive_monster_jump(&[0], 0)?);
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.probe_attack(1, 0)?;
        assert_eq!(m.state, State::Jump(JumpPhase::Preparing), "{id}");
        assert!(
            m.data.skills[m.data.attack_slot(1).unwrap()]
                .attack
                .is_some()
        );
        m.switch(State::Damage, 10)?;
        assert!(m.pending_get_up.is_none());
    }
    Ok(())
}

/// 50CD3E 的原始等级不随地下城表键变化，塔的表覆盖优先。逐行对照原程序的原始 HP。
#[test]
fn get_up_base_parameters() -> Result<()> {
    let (pvf, mut room, mut battle, _) = placement_fixture(3423, 4, 34)?;
    let maps = MapCatalog::load(&pvf)?;
    let cases: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/monster-get-up.json"
    )))?;
    for r in cases["base_tables"].as_array().unwrap() {
        let dungeon = r["dungeon"].as_u64().unwrap() as u16;
        let level = r["level"].as_u64().unwrap() as u8;
        let index = match r["declared"].as_u64().unwrap() {
            2 => 42003,
            3 => 3015,
            _ => 2,
        };
        let (_, mob) = Doc::load(&pvf, &maps.monster_resources.paths, index)?;
        let dgn = dnf_pvf::town::dungeon::DungeonScript::load(&pvf, dungeon.into())?;
        let mut d = MonsterDifficulty::new(&dgn, 0)?;
        d.dungeon_index = Some(dungeon);
        let row = d.base_parameters(&maps.monster_tables, &mob, level)?;
        assert_eq!(row[0], i32::from(level));
        assert_eq!(row[5], r["hp"].as_i64().unwrap() as i32, "{dungeon}");
        room.monster_difficulty = d;
        spawn(&pvf, &maps, &room, &mut battle, index, 0)?;
        assert_eq!(battle.monsters[0].info.monster_level, level);
    }
    Ok(())
}

/// 真正从通知 91 选取精英与领主艾力斯，对同一跳跃派生验证角色门和动态 UID。
#[test]
fn get_up_war_room() -> Result<()> {
    use dnf_protocol::warroom::{Notification, Seat, Spawn, WarRoomInfo};
    let (pvf, mut room, _, _) = placement_fixture(3423, 4, 34)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut seats = [Seat {
        state: 255,
        actor: u16::MAX,
    }; 8];
    seats[0] = Seat {
        state: 1,
        actor: 11,
    };
    seats[1] = Seat {
        state: 2,
        actor: 22,
    };
    for map in 45000..=45002 {
        let mut w = maps.war_room(
            &pvf,
            WarRoomInfo {
                room: 17,
                dungeon_kind: 0,
                level_separation: 0,
                list_index: 0,
                state: 0,
                map,
                seats,
            },
        )?;
        room.map_index = map;
        room.collision = CNRDMap::load(&pvf, &w.area.path, &w.area.map)?;
        room.monster_difficulty = MonsterDifficulty::new(&w.script, 0)?;
        room.monster_difficulty.dungeon_index = Some(w.dungeon);
        room.start.info = MapInfo::Create(MapCreateInfo {
            map_index: map,
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        });
        let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
        b.install_control(11, None, 0);
        w.notify(&Notification::Start.frame()?, 0)?;
        let rows = [2, 3].map(|kind| Spawn {
            uid: 100 + u16::from(kind),
            kind,
            level: 34,
            sequence: 2,
            position: kind,
            interval: 100,
        });
        w.notify(&Notification::Monsters(2, rows.to_vec()).frame()?, 0)?;
        assert!(w.spawn_next(&pvf, &mut b, 0)?);
        assert!(!w.spawn_next(&pvf, &mut b, 99)?);
        assert!(w.spawn_next(&pvf, &mut b, 100)?);
        assert_eq!(b.monsters.len(), 2);
        for (m, (id, role)) in b.monsters.iter_mut().zip([(42003, 2), (43003, 3)]) {
            assert_eq!((m.info.monster_index, m.info.monster_type), (id, role));
            assert_eq!(m.identity(), [0x211, 100 + u16::from(role)]);
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
            m.probe_attack(1, 101)?;
            assert_eq!(m.state, State::Jump(JumpPhase::Preparing));
        }
    }
    Ok(())
}

/// 81D906 在无目标时同帧退出，不能悬空或重抽一次起身。
#[test]
fn get_up_jump_without_target() -> Result<()> {
    let (pvf, mut room, mut b, _) = placement_fixture(3423, 4, 34)?;
    let maps = MapCatalog::load(&pvf)?;
    b.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [550, 260, 0])?;
    p.runtime.network_identity = None;
    let other = actor(&pvf, 22, [700, 260, 0])?;
    for (index, dungeon, object) in [
        (202, 23, 30064),
        (201, 22, 30022),
        (3015, 3000, 30022),
        (42003, 2000, 30022),
        (43003, 2000, 30022),
    ] {
        room.monster_difficulty.dungeon_index = Some(dungeon);
        spawn(&pvf, &maps, &room, &mut b, index, 0)?;
        recover(&mut b, &mut p, &other, &[9], State::Sitting)?;
        let m = &b.monsters[0];
        assert_eq!(m.state, State::Waiting);
        assert_eq!(m.objects.instances.len(), 1);
        assert_eq!(m.objects.instances[0].definition.index, object);
    }
    Ok(())
}
