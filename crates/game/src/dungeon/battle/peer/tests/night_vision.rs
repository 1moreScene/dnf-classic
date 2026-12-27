//! 夜视镜卡格以原 MAP 摆放走定点移动和 05 状态回放。
use super::*;
use crate::passive_object::ObjectDefinition;

/// 用真实 889 受击跨越耐久阈值，验证两端同一轮切换只各播一次台词并各加一次移速。
#[test]
fn chandelier_kagel_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(2203, 5, 25)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    guest.install_control(22, Some(group), 0);
    let mut world = ObjectWorld::default();
    let pos = [1092, 214, 0];
    world.create_stationary(
        ObjectDefinition::load(&pvf, 889)?.into(),
        pos,
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(1)),
    )?;
    let base = host.monsters[0].movement_rate();
    assert_eq!(host.monsters[0].info.monster_index, 1100);
    for battle in [&mut host, &mut guest] {
        battle.sync_chandeliers(&mut world, 0)?;
        let m = &battle.monsters[0];
        assert_eq!(m.chandelier_switches.resistance, 0);
        assert_eq!(m.lit_chandelier_switch(), None);
    }
    world.instances[0].damage_contact(None, 8000, true, pos, false, 1)?;
    for (battle, controller) in [(&mut host, true), (&mut guest, false)] {
        battle.sync_chandeliers(&mut world, 1)?;
        battle.install_attack_targets(Some(&world));
        let m = &mut battle.monsters[0];
        assert_eq!(m.lit_chandelier_switch(), Some(pos));
        m.advance_night_vision(controller, 1)?;
        assert_eq!(m.movement_rate(), base * 3 / 2);
        assert_eq!(m.kagel_chasing_switch(), controller);
        assert!(
            matches!(m.take_speech(|| panic!()),Some(dnf_pvf::character::TextValue::Reference{table:7,key}) if key=="speech_on_situation_1945")
        );
        m.advance_night_vision(controller, 2)?;
        assert_eq!(m.movement_rate(), base * 3 / 2);
        assert!(m.take_speech(|| panic!()).is_none());
    }
    let mut messages = vec![];
    host.collect_peer([0x111, 11], [0; 2], 2, &mut messages)?;
    let mut goals = 0;
    for msg in transfer(0, messages)? {
        if msg.opcode != SET_STATE {
            continue;
        }
        let p = SetStatePacket::decode_body(&msg.body)?;
        if p.state != 17 {
            continue;
        }
        goals += 1;
        assert_eq!(p.arguments, pos[..2]);
        let mut bad = p.clone();
        bad.arguments[0] += 1;
        assert!(!guest.receive_object(11, ObjectMessage::State(bad), &room.collision)?);
        assert!(guest.receive_object(11, ObjectMessage::State(p), &room.collision)?);
    }
    assert_eq!(goals, 1);
    assert!(guest.monsters[0].kagel_chasing_switch());
    assert_eq!(guest.monsters[0].native_ai_mode.pending_goal, None);
    world.instances[0].damage_contact(None, 8000, true, pos, false, 3)?;
    for (battle, controller) in [(&mut host, true), (&mut guest, false)] {
        battle.sync_chandeliers(&mut world, 3)?;
        let m = &mut battle.monsters[0];
        m.advance_night_vision(controller, 3)?;
        assert_eq!(m.movement_rate(), base);
        assert!(
            matches!(m.take_speech(|| panic!()),Some(dnf_pvf::character::TextValue::Reference{table:7,key}) if key=="speech_on_situation_1946")
        );
        m.advance_night_vision(controller, 4)?;
        assert!(m.take_speech(|| panic!()).is_none());
        assert_eq!(m.native_ai_mode.pending_goal, None);
    }
    Ok(())
}

/// 步行动画已选帧后才亮灯、灭灯，两端换速都要保留已经走过的动作进度。
#[test]
fn chandelier_kagel_change_speed_while_moving() -> Result<()> {
    for controller in [true, false] {
        let (pvf, _, mut battle, _) = placement_fixture(2203, 5, 25)?;
        let mut world = ObjectWorld::default();
        let pos = [1092, 214, 0];
        world.create_stationary(
            ObjectDefinition::load(&pvf, 889)?.into(),
            pos,
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(1)),
        )?;
        battle.sync_chandeliers(&mut world, 0)?;
        let m = &mut battle.monsters[0];
        m.switch(State::Moving, 0)?;
        let base = m.animation.speed_percent;
        for (now, lit) in [(30, true), (45, false)] {
            world.instances[0].damage_contact(None, 8000, true, pos, false, now)?;
            battle.sync_chandeliers(&mut world, now)?;
            let m = &mut battle.monsters[0];
            assert_eq!(m.lit_chandelier_switch().is_some(), lit);
            m.advance_body(now)?;
            let old_speed = m.animation.speed_percent;
            let elapsed = m.animation.frame_start_ms + m.animation.frame_elapsed_ms();
            assert!(elapsed > 0);
            m.advance_night_vision(controller, now)?;
            assert_eq!(m.state, State::Moving);
            let speed = m.animation.speed_percent;
            assert_eq!(speed, if lit { base * 1.5 } else { base });
            assert_eq!(
                m.animation.frame_start_ms + m.animation.frame_elapsed_ms(),
                (f64::from(old_speed) / f64::from(speed) * f64::from(elapsed)) as i32
            );
        }
    }
    Ok(())
}

/// 黑暗玄廊、城主宫殿分别从开关两侧起步，保留宫殿三张 MAP 的原始出生点和开关位置。
#[test]
fn chandelier_kagel_walk() -> Result<()> {
    for (map, row, level, pos) in [
        (2203, 5, 25, [1092, 214, 0]),
        (2402, 2, 28, [1613, 222, 0]),
        (2410, 0, 28, [618, 215, 0]),
        (2417, 1, 28, [952, 214, 0]),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(map, row, level)?;
        battle.install_control(11, None, 0);
        let mut world = ObjectWorld::default();
        world.install_map_control(Arc::from([]), false);
        world.create_stationary(
            ObjectDefinition::load(&pvf, 889)?.into(),
            pos,
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(1)),
        )?;
        for _ in 0..3 {
            world.instances[0].trigger_contact(true, false, false, 0)?;
        }
        let mut p = actor(&pvf, 11, [160, 300, 0])?;
        let mut attack = None;
        let mut hits = vec![];
        let mut records = vec![];
        let mut off = None;
        let base = battle.monsters[0].movement_rate();
        for now in (0..=60000).step_by(16) {
            p.runtime.resources.now_ms = now;
            world.advance(now, [0; 3], true)?;
            battle.sync_chandeliers(&mut world, now)?;
            battle.install_attack_targets(Some(&world));
            battle.update(&mut p, &room.collision, now, &[])?;
            if battle.monsters[0].lit_chandelier_switch().is_none() {
                assert_eq!(battle.monsters[0].movement_rate(), base);
                off = Some(now);
                break;
            }
            battle.attack_room_traps(&mut p, &mut world, &mut hits, now)?;
            for msg in world.take_messages() {
                let state = SetStatePacket::decode_body(&msg.body)?;
                assert_eq!(state.state, 1);
                assert_eq!(state.arguments[1], world.instances[0].hp.unwrap());
                records.push((now, state.arguments[1]));
            }
            let m = &battle.monsters[0];
            if let State::Attack(slot) = m.state {
                let [x, y, _] = m.position();
                assert_eq!(m.data.skills[slot].index, 0);
                assert_eq!(m.right, x < pos[0], "{map} at {x} {y}");
                assert!(
                    vehicle::attack_area(
                        m.data.attack_kinds[0].ranges,
                        [pos[0] - x, pos[1] - y],
                        [0; 2],
                        m.right,
                        0
                    ),
                    "{map} at {x} {y}"
                );
                attack.get_or_insert(now);
            }
        }
        assert!(
            attack.is_some(),
            "MAP {map}, end {:?}",
            battle.monsters[0].position()
        );
        assert!(
            off.is_some(),
            "MAP {map}, attack {attack:?}, records {records:?}, end {:?}",
            battle.monsters[0].position()
        );
        assert_eq!(hits.len(), records.len());
        assert!(
            hits.len() > 1
                && hits
                    .iter()
                    .all(|hit| hit.attacker == battle.monsters[0].identity())
        );
        eprintln!("MAP {map}, attack {attack:?}, records {records:?}, off {off:?}");
    }
    Ok(())
}
