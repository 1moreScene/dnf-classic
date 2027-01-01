//! 同一条哥布林命令在控制席和观察席分别消耗一次。气泡抽取与口令发声独立。
use super::native_behavior::native_monster;
use super::*;
use crate::action::Key;
use dnf_protocol::peer::{MONSTER_MESSAGE, MonsterMessagePacket};
use dnf_pvf::character::TextValue;

/// 直接比对原表的台词键，避免仅凭非空判定命中了正确分支。
fn line(m: &mut Monster, roll: u32) -> Option<String> {
    match m.take_speech(|| roll) {
        Some(TextValue::Reference { table: 7, key }) => Some(key.clone()),
        _ => None,
    }
}

/// 84D916 的双列条件重复接收不再抽取，单列变化不构成同一事件。
#[test]
fn kinol_speech_lupete() -> Result<()> {
    let (pvf, room, b, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut m = native_monster(&pvf, &maps, &room, &b.monsters[0].info, 7)?;
    m.apply_condition([1, 1]);
    m.apply_condition([0, 1]);
    m.apply_condition([0, 0]);
    assert!(!m.native.sounds.contains(&"AURA_FURY"));
    m.apply_condition([1, 1]);
    assert!(m.apply_condition([0, 0]));
    assert!(!m.apply_condition([0, 0]));
    assert_eq!(
        m.native
            .sounds
            .iter()
            .filter(|&&s| s == "AURA_FURY")
            .count(),
        1
    );
    assert_eq!(line(&mut m, 1).as_deref(), Some("speech_on_situation_645"));
    Ok(())
}

/// 84C4D5 两次独立判定，超时严格大于 3000，攻击与超时都要恢复初始概率。
#[test]
fn kinol_speech_charge() -> Result<()> {
    let (pvf, room, b, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for attack in [true, false] {
        let mut m = native_monster(&pvf, &maps, &room, &b.monsters[0].info, 5)?;
        let enemy = super::candidate_test::character(11, 0, [300, 180, 0]);
        m.control.target = Some(enemy.key);
        m.vapor.scene = vec![enemy].into();
        m.change_native_ai_mode(4, 1)?;
        let mut draws = [5, 9, 29].into_iter();
        m.advance_goblin_mode(100, || draws.next().unwrap())?;
        assert_eq!(m.native_ai_mode.mode, 5);
        assert!(m.control.alerts.is_empty());
        assert!(m.native.sounds.contains(&"GOBLIN_SCARED"));
        m.advance_goblin_mode(3100, || panic!())?;
        assert!(m.native_ai_mode.kinol_charge);
        if attack {
            m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 3101)?;
        } else {
            m.advance_goblin_mode(3101, || panic!())?;
        }
        assert_eq!(m.native_ai_mode.mode, 6);
        assert!(!m.native_ai_mode.kinol_charge);
        assert_eq!(line(&mut m, 0).as_deref(), Some("speech_on_situation_710"));
    }
    Ok(())
}

/// 1Dh/0Dh 只发给首个同队可见的哥布林，受令者和目标各使用完整的双标识。
#[test]
fn kinol_speech_command() -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut local = actor(&pvf, 11, [300, 180, 0])?;
    let mut remote = actor(&pvf, 22, [310, 180, 0])?;
    for id in [5, 9] {
        for (b, seat) in [(&mut host, 11), (&mut guest, 22)] {
            let mut info = b.monsters[0].info.clone();
            b.monsters.clear();
            for (uid, mob, team) in [(101, id, 100), (102, 1, 99), (103, 1, 100), (104, 1, 100)] {
                info.monster_unique_id = uid;
                info.monster_type = if uid == 101 { 3 } else { 0 };
                let mut m = native_monster(&pvf, &maps, &room, &info, mob)?;
                m.set_initial_team(team);
                b.monsters.push(m);
            }
            b.install_control(seat, Some(group.clone()), 0);
            b.monsters[0].set_master(Some(11), 0);
            for m in &mut b.monsters[1..] {
                m.set_master(Some(22), 0);
            }
        }
        let lead = &mut host.monsters[0];
        lead.assign_ai_target(Some(Key::Character([0x111, 22])), 0, false);
        lead.record_active_attacker(Some([0x111, 11]));
        let mut draws = [99, if id == 5 { 9 } else { 29 }].into_iter();
        lead.begin_alert(|| draws.next().unwrap());
        host.dispatch_alerts(&mut local, &[&remote], 1000)?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0, 0], 1000, &mut out)?;
        let rows = out
            .iter()
            .filter(|p| p.opcode == MONSTER_MESSAGE)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1);
        let p = MonsterMessagePacket::decode_body(&rows[0].body)?;
        assert_eq!(p.command, 0x0d);
        assert_eq!(p.arguments, [0x211, 103, 0x111, 11]);
        let mut bad = p.clone();
        bad.arguments[1] = 102;
        assert!(!guest.receive_monster_message_with_party(
            11,
            &bad,
            &room.collision,
            &mut remote,
            &[&local],
            1000
        )?);
        bad.arguments[1] = 103;
        bad.arguments[3] = 33;
        assert!(!guest.receive_monster_message_with_party(
            11,
            &bad,
            &room.collision,
            &mut remote,
            &[&local],
            1000
        )?);
        assert!(!host.receive_monster_message_with_party(
            11,
            &p,
            &room.collision,
            &mut local,
            &[&remote],
            1000
        )?);
        assert!(guest.receive_monster_message_with_party(
            11,
            &p,
            &room.collision,
            &mut remote,
            &[&local],
            1000
        )?);
        for b in [&mut host, &mut guest] {
            let m = &mut b.monsters[0];
            assert_eq!(
                m.native
                    .sounds
                    .iter()
                    .filter(|&&s| s == "GOBLIN_COMMAND")
                    .count(),
                1
            );
            assert_eq!(line(m, 0).as_deref(), Some("speech_on_situation_680"));
            assert_eq!(b.monsters[2].native_ai_mode.mode, 20);
            assert_eq!(
                b.monsters[2].control.target,
                Some(Key::Character([0x111, 11]))
            );
            assert_ne!(b.monsters[3].native_ai_mode.mode, 20);
        }
    }
    Ok(())
}

/// 84BFD0 在单人房也须有目标和合格的受令者。模式 7 或其他队伍不能代为触发。
#[test]
fn kinol_speech_single() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut local = actor(&pvf, 11, [300, 180, 0])?;
    let mut info = battle.monsters[0].info.clone();
    battle.monsters.clear();
    for id in [5, 1] {
        info.monster_unique_id = id;
        info.monster_type = 0;
        let mut m = native_monster(&pvf, &maps, &room, &info, id)?;
        m.set_initial_team(100);
        battle.monsters.push(m);
    }
    battle.install_control(11, None, 0);
    battle.monsters[0].queue_kinol_command(false);
    assert!(battle.monsters[0].control.alerts.is_empty());
    battle.monsters[0].control.target = Some(Key::Character([0x111, 11]));
    battle.monsters[1].change_native_ai_mode(7, 1)?;
    battle.monsters[0].queue_kinol_command(false);
    battle.dispatch_alerts(&mut local, &[], 1)?;
    assert!(!battle.monsters[0].native.sounds.contains(&"GOBLIN_COMMAND"));
    battle.monsters[1].change_native_ai_mode(4, 2)?;
    let m = &mut battle.monsters[0];
    m.apply_condition([2, 0]);
    m.apply_condition([0, 2]);
    assert!(!m.apply_condition([0, 2]));
    m.change_native_ai_mode(4, 2)?;
    let mut draw = [9, 10].into_iter();
    m.advance_goblin_mode(3, || draw.next().unwrap())?;
    battle.dispatch_alerts(&mut local, &[], 3)?;
    assert!(battle.monsters[0].native.sounds.contains(&"GOBLIN_COMMAND"));
    assert!(line(&mut battle.monsters[0], 15).is_none());
    assert_eq!(battle.monsters[1].native_ai_mode.mode, 20);
    assert!(
        battle
            .summons
            .created
            .iter()
            .all(|p| p.opcode != MONSTER_MESSAGE)
    );
    Ok(())
}
