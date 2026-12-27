//! 两脊椎实际房间里的艾力斯跳跃、树精直抓和树魔投掷。选敌、控制权和攻击表均走普通更新。
use super::spine::{catalog, fixture};
use super::*;

/// 让第一席处于视野内，第二席只观察。既不指定技能和目标，也不改变攻击计时或 AI 模式。
fn natural(map_id: u16, row: u8, level: u8, id: u16) -> Result<()> {
    let (pvf, room, mut host, party) = fixture(map_id, row, level)?;
    let mut peer = Battle::load(pvf, &catalog().1, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let m = &host.monsters[0];
    assert_eq!(m.info.monster_index, id);
    let mut local = PlayerCharacter::load_job(pvf, 0, m.position, 0, 0, level.try_into()?, 0)?;
    local.runtime.network_identity = Some([0x111, 11]);
    local.runtime.damage.clock = || 0;
    let mut other = actor(pvf, 22, m.position())?;
    let map = &room.collision;
    let mut phases = vec![];
    let mut prepared = false;
    let mut selected = vec![];
    let mut reached = false;
    let mut apex = 0;
    let mut got_target = false;
    let mut held = false;
    let mut released = false;
    let mut contacts = 0;
    let jump = id == 201;
    for now in (0..=90000).step_by(20) {
        let m = &host.monsters[0];
        let [x, y, _] = m.position();
        let distance = if jump { 120 } else { 350 };
        if !held {
            local.runtime.physics.axes[0].position =
                (x + if m.right { distance } else { -distance }) as f32;
            local.runtime.physics.axes[1].position = (y + if jump { 45 } else { 0 }) as f32;
        }
        if !jump {
            local.update(now, &Default::default(), None)?;
        }
        local.runtime.resources.now_ms = now;
        other.runtime.physics.axes[0].position = if x < map.columns() as i32 * 8 {
            (x + 500) as f32
        } else {
            (x - 500) as f32
        };
        // 501F90 以 1.4 倍视野计算，第二席沿深度轴错位，避免同级同血时挡住近处角色。
        other.runtime.physics.axes[1].position = (y + if y < 250 { 120 } else { -120 }) as f32;
        other.runtime.resources.now_ms = now;
        host.update(&mut local, map, now, &[&other])?;
        let m = &host.monsters[0];
        got_target |= m.control.target == Some(crate::action::Key::Character([0x111, 11]));
        apex = apex.max(m.position()[2]);
        if !jump {
            let hold = host.monster_hold([0x111, 11]);
            if local
                .runtime
                .update_body_hold(hold, map, hold.is_some(), false, None)
            {
                local.apply_notifications(None)?;
            }
            contacts += host
                .hits
                .iter()
                .filter(|h| h.target == [0x111, 11] && !h.stuck)
                .count();
        }
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        if !out.is_empty() {
            for msg in transfer(0, out)? {
                match msg.opcode {
                    MONSTER_AI_CONDITION => {
                        let rows = MonsterAICondition::decode_body(&msg.body)?;
                        assert!(peer.receive_monster_ai_condition(11, &rows));
                    }
                    MONSTER_TARGET => {
                        let p = MonsterTargetPacket::decode_body(&msg.body)?;
                        assert!(peer.receive_monster_target(11, p, &[&local, &other], now));
                    }
                    SET_MASTER | MOTION | SET_HP | SET_STATE => {
                        let Some(packet) =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| {
                                peer.motion(key)
                            })?
                        else {
                            continue;
                        };
                        if packet.identity() != host.monsters[0].identity() {
                            continue;
                        }
                        if let ObjectMessage::State(s) = &packet {
                            match s.state {
                                6 => phases.push(s.arguments[0]),
                                8 => selected.push(s.arguments[0]),
                                17 => {
                                    assert_eq!(
                                        s.arguments,
                                        [0x111, 11, if id == 500 { 1 } else { 2 }]
                                    );
                                    held = true;
                                }
                                18 => {
                                    assert!(held);
                                    released = true;
                                }
                                _ => {}
                            }
                        }
                        assert!(
                            peer.receive_object(11, packet, map)?,
                            "{map_id} at {now} opcode {}",
                            msg.opcode
                        );
                    }
                    CREATE_PASSIVE_OBJECT if jump => {
                        let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!((p.index, p.parameter), (30022, 0));
                        assert_eq!(peer.receive_get_up(11, &p, now)?, Some(true));
                        assert_eq!(peer.receive_get_up(11, &p, now)?, Some(false));
                        reached = true;
                    }
                    _ => {}
                }
            }
        }
        peer.update(&mut other, map, now, &[&local])?;
        prepared |= host.monsters[0].hunter_attack_jump() && peer.monsters[0].hunter_attack_jump();
        if jump && reached || released {
            break;
        }
    }
    assert!(
        got_target,
        "{map_id} {id} {:?} {selected:?}",
        host.monsters[0].control.target
    );
    assert_eq!(peer.monsters[0].master(), Some(11));
    if jump {
        // 81D6E8 由状态八内嵌 81D430，前摇在线上仍是原槽 1。起身直跳才从状态六发阶段零。
        assert!(prepared, "{map_id} {selected:?}");
        assert_eq!(selected, [1], "{map_id}");
        assert_eq!(phases, [1, 2], "{map_id}");
        assert!(apex > 0 && reached);
        for b in [&host, &peer] {
            assert_eq!(
                b.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 30022)
                    .count(),
                1
            );
        }
    } else {
        let slot = if id == 500 { 1 } else { 2 };
        assert!(
            !selected.is_empty() && selected.iter().all(|&s| s == slot),
            "{map_id} {id} {selected:?}"
        );
        assert!(
            held && released && contacts >= 2,
            "{map_id} {id} {selected:?} held={held} released={released} contacts={contacts}"
        );
        for b in [&host, &peer] {
            assert!(b.monster_hold([0x111, 11]).is_none());
        }
    }
    Ok(())
}

/// 3809 与 4012 的同族普通摆放均应从索敌进入跳跃并创建地面爆炸。
#[test]
fn spine_jungle_alex() -> Result<()> {
    natural(3809, 0, 35, 201)?;
    natural(4012, 0, 37, 201)
}

/// 第一脊椎同图的两种树怪共享抓取动画，按 MOB 各自的有效概率槽选中直抓或投掷。
#[test]
fn spine_jungle_tree() -> Result<()> {
    natural(3809, 6, 35, 500)?;
    natural(3809, 5, 35, 501)
}

/// 501 失血后自动进入种类二，检查地面植物、治疗和拔根。共享的种子、地刺始终没有启用。
#[test]
fn spine_jungle_goliden() -> Result<()> {
    let (pvf, room, mut host, party) = fixture(3809, 5, 35)?;
    let mut peer = Battle::load(pvf, &catalog().1, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let m = &mut host.monsters[0];
    assert_eq!(m.info.monster_index, 501);
    m.hp = m.max_hp() / 3;
    let mut local = actor(pvf, 11, m.position())?;
    let mut other = actor(pvf, 22, m.position())?;
    let mut roots = vec![];
    let mut flowers = vec![];
    let mut gas = 0;
    let map = &room.collision;
    let mut fixed = false;
    for now in (0..=20000).step_by(20) {
        let [x, y, _] = host.monsters[0].position();
        local.runtime.physics.axes[0].position = (x + 160) as f32;
        local.runtime.physics.axes[1].position = y as f32;
        local.runtime.resources.now_ms = now;
        other.runtime.physics.axes[0].position = if x < map.columns() as i32 * 8 {
            (x + 500) as f32
        } else {
            (x - 500) as f32
        };
        other.runtime.physics.axes[1].position = (y + if y < 250 { 120 } else { -120 }) as f32;
        other.runtime.resources.now_ms = now;
        host.update(&mut local, map, now, &[&other])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in out {
            match msg.opcode {
                MONSTER_TARGET => {
                    let p = MonsterTargetPacket::decode_body(&msg.body)?;
                    assert!(peer.receive_monster_target(11, p, &[&local, &other], now));
                }
                MONSTER_AI_CONDITION => {
                    let rows = MonsterAICondition::decode_body(&msg.body)?;
                    assert!(peer.receive_monster_ai_condition(11, &rows));
                }
                CREATE_PASSIVE_OBJECT => {
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    if p.index == 48021 {
                        assert!(flowers.contains(&p.owner.unwrap()));
                        assert_eq!(
                            peer.receive_device_creation(11, None, &mut local.objects, &p, now)?,
                            Some(true)
                        );
                        assert_eq!(
                            peer.receive_device_creation(11, None, &mut local.objects, &p, now)?,
                            Some(false)
                        );
                        gas += 1;
                    } else {
                        assert!(matches!(p.index, 1006 | 1007), "{now} {p:?} {roots:?}");
                        assert_eq!(peer.receive_jungle_object(11, &p, now)?, Some(true));
                        assert_eq!(peer.receive_jungle_object(11, &p, now)?, Some(false));
                        flowers.push(p.identity);
                    }
                }
                SET_MASTER | MOTION | SET_HP | SET_STATE | DESTROY_OBJECT => {
                    let Some(packet) =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    else {
                        continue;
                    };
                    if packet.identity() != host.monsters[0].identity() {
                        assert!(
                            peer.receive_object(11, packet, map)?,
                            "{now} {}",
                            msg.opcode
                        );
                        continue;
                    }
                    if let ObjectMessage::State(s) = &packet {
                        match s.state {
                            19 => {
                                assert_eq!(s.arguments, [2]);
                                roots.push(19);
                            }
                            20 => roots.push(20),
                            8 => assert!(!matches!(s.arguments[0], 1 | 3 | 4)),
                            _ => {}
                        }
                    }
                    assert!(
                        peer.receive_object(11, packet, map)?,
                        "{now} {}",
                        msg.opcode
                    );
                }
                _ => {}
            }
        }
        peer.update(&mut other, map, now, &[&local])?;
        let m = &host.monsters[0];
        for slot in [3, 4] {
            assert!(matches!(
                m.attack_timers[m.data.attack_slot(slot).unwrap()],
                AttackTimer::Disabled
            ));
        }
        assert_eq!(
            m.condition_chance(1, m.data.attack_kinds[1].parameters[0]),
            0.
        );
        fixed |= m.display().categories.contains(&24)
            && peer.monsters[0].display().categories.contains(&24);
        if roots.last() == Some(&20) {
            assert_eq!(roots, [19, 20]);
            assert!(
                fixed && gas > 0 && (3..=5).contains(&flowers.len()),
                "{fixed} {flowers:?} {gas}"
            );
            assert!(m.hp * 2 > m.max_hp());
            assert!(!peer.monsters[0].rooted());
            return Ok(());
        }
    }
    anyhow::bail!("3809 恢复未结束 {roots:?} 植物 {flowers:?} 气体 {gas}")
}

/// 51CF90 实际每秒采样，重复的条件包不得再次加速。树魔的同名动画没有树精的移速修正。
#[test]
fn spine_jungle_condition() -> Result<()> {
    for (row, id) in [(6, 500), (5, 501)] {
        let (pvf, room, mut host, party) = fixture(3809, row, 35)?;
        let mut peer = Battle::load(pvf, &catalog().1, &room, false, 0)?;
        host.install_control(11, Some(party), 0);
        peer.install_control(22, Some(party), 0);
        let base = host.monsters[0].movement_rate();
        let half = host.monsters[0].max_hp() / 2;
        for (now, hp) in [
            (1000, half + 1),
            (2000, half),
            (3000, half - 1),
            (4000, half + 1),
        ] {
            host.monsters[0].hp = hp;
            host.update_conditions(now);
            let mut out = vec![];
            host.publish_conditions(&mut out);
            assert_eq!(out.len(), usize::from(now != 3000));
            for msg in transfer(0, out)? {
                assert_eq!(msg.opcode, MONSTER_AI_CONDITION);
                let rows = MonsterAICondition::decode_body(&msg.body)?;
                assert!(peer.receive_monster_ai_condition(11, &rows));
                assert!(!peer.receive_monster_ai_condition(11, &rows));
            }
            for b in [&host, &peer] {
                let m = &b.monsters[0];
                assert_eq!(m.info.monster_index, id);
                let ratio = if hp <= half && id == 500 { 2 } else { 1 };
                assert_eq!(m.movement_rate(), base * ratio, "{id} {now}");
                let rates = [1, 2, 3, 4]
                    .map(|i| m.condition_chance(i, m.data.attack_kinds[i].parameters[0]));
                assert_eq!(
                    rates,
                    if id == 500 {
                        [30. * ratio as f32, 0., 30., 60.]
                    } else {
                        [0., 30., 0., 70.]
                    }
                );
            }
        }
    }
    Ok(())
}
