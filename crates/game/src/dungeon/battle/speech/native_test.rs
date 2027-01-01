//! 通过正式 MOB 解析、原槽映射及实例气泡队列隔离检查派生请求。
use super::*;

/// 使用同版本原始登记，观察端和控制端各建自己的实例。
fn actor(id: u16) -> Result<Monster> {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = crate::test_archive().unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    let (pvf, maps) = &*DATA;
    let info = MapMonster {
        prefix: 0,
        list_index: 0,
        monster_unique_id: 10000,
        monster_index: id,
        monster_level: 58,
        monster_type: 0,
        is_box_monster: 0,
        box_index: 0,
    };
    let mut difficulty = MonsterDifficulty::new(
        &dnf_pvf::town::dungeon::DungeonScript {
            basis_level: Some(58),
            ..Default::default()
        },
        0,
    )?;
    // 3013 和 3014 的 [ability table] 为混沌表，战场十夫长使用战场表。
    difficulty.dungeon_index = match id {
        3013 | 3014 => Some(3000),
        40002 | 41002 => Some(2000),
        _ => None,
    };
    let data = Template::load(
        pvf,
        &maps.monster_resources.paths,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(difficulty, 0),
    )?;
    let mut m = Monster::spawn(Arc::new(data), info, [400, 250, 0], true, 0)?;
    m.set_master(Some(11), 0);
    Ok(m)
}

/// 取当前语言词条的原始引用，核对下标并验证请求不会跨帧重复消费。
fn check(m: &mut Monster, group: i32, index: usize, roll: u32) {
    let line = m.data.speech.groups[&group][index].clone();
    let id = m.info.monster_index;
    assert_eq!(
        m.take_speech(|| roll),
        Some(&line),
        "MOB {id} group {group} index {index}"
    );
    assert!(m.take_speech(|| 0).is_none());
}

/// 501530 在选句之后抽取。仃高通过 50% 门槛时第二句可以覆盖固定句。
#[test]
fn independent_draws() -> Result<()> {
    let mut m = actor(50090)?;
    m.take_speech(|| 99);
    m.request_speech(24, Some(0), false);
    m.request_etc_pair(0, Some(50), false);
    check(&mut m, 24, 0, 50);
    m.request_speech(24, Some(0), false);
    m.request_etc_pair(0, Some(50), false);
    check(&mut m, 24, 1, 0);
    m.request_etc_choice(2, 2, Some(10), true);
    let mut rolls = [9, 1, 14].into_iter();
    let line = m.data.speech.groups[&24][3].clone();
    assert_eq!(m.take_speech(|| rolls.next().unwrap()), Some(&line));
    assert_eq!(rolls.next(), None);
    m.request_etc_choice(2, 2, Some(10), true);
    let mut rolls = [9, 1, 15].into_iter();
    assert!(m.take_speech(|| rolls.next().unwrap()).is_none());
    Ok(())
}

/// 87D294 使用严格小于，对端只播命令，不重发状态。
#[test]
fn myojin_threshold() -> Result<()> {
    for id in [1072, 55012] {
        let mut m = actor(id)?;
        m.take_speech(|| 99);
        m.hp = m.max_hp() >> 1;
        m.advance_native_speech(false);
        assert!(m.take_speech(|| 0).is_none());
        m.hp -= 1;
        m.advance_native_speech(false);
        check(&mut m, 24, 6, 99);
        assert!(m.native.sounds.contains(&"MYOJIN_ORDER"));
        m.hp = m.max_hp();
        m.advance_native_speech(true);
        m.hp = 1;
        m.advance_native_speech(true);
        assert!(m.take_speech(|| 0).is_none());
    }
    Ok(())
}

/// 原槽、受控 05 动作和通常攻击共享进入入口，固定抽样使组 24 的每个下标都可复核。
#[test]
fn state_callbacks() -> Result<()> {
    let cases: &[(&[u16], usize, &[usize])] = &[
        (&[53], 2, &[0]),
        (&[760, 50030, 60107], 0, &[2]),
        (&[761, 50031, 60106, 762, 50032, 60105], 1, &[3]),
        (&[770, 771], 0, &[0]),
        (&[1050, 61425], 2, &[0]),
        (&[1050, 61425], 3, &[1]),
        (&[1050, 61425, 1051, 61426], 4, &[2]),
        (&[1051, 61426], 5, &[3]),
        (&[1052, 61427], 1, &[0]),
        (&[1052, 61427], 2, &[2]),
        (&[1052, 61427], 3, &[3]),
        (&[1072, 55012], 3, &[3]),
        (&[1072, 55012], 5, &[5]),
        (&[1077, 1078, 1096], 0, &[0]),
        (&[1081], 0, &[0, 1, 2, 3]),
        (&[1081], 2, &[4]),
        (&[1081], 5, &[4]),
        (&[1081], 6, &[7]),
        (&[1087, 55016, 1095, 1098, 55013], 0, &[0, 1]),
        (&[50073], 4, &[0]),
        (&[50076], 7, &[0]),
        (&[50090, 55026], 2, &[4]),
        (&[50090, 55026], 0, &[3, 2]),
        (&[50091], 0, &[2]),
        (&[50068], 2, &[2]),
    ];
    for &(ids, slot, indices) in cases {
        for &id in ids {
            let mut m = actor(id).with_context(|| format!("MOB {id}"))?;
            let i = m
                .data
                .attack_slot(slot)
                .with_context(|| format!("MOB {id} slot {slot}"))?;
            let start = m.prepare_attack_replay(i)?;
            m.take_speech(|| 99);
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
            for (roll, &line) in indices.iter().enumerate() {
                m.switch_from(State::Attack(i), start + roll as i32, None, roll % 2 == 1)?;
                check(&mut m, 24, line, roll as u32);
            }
            match (id, slot) {
                (53, 2) => assert!(m.native.sounds.contains(&"FLYDRAGON_MAD")),
                (1072 | 55012, 3) => assert!(m.native.sounds.contains(&"R_THIEF_THROW")),
                (1072 | 55012, 5) => assert!(m.native.sounds.contains(&"MYOJIN_WHISTLE")),
                _ => {}
            }
            if native_rtti::atlas(id) || native_rtti::goliath(id) || native_rtti::titan(id) {
                for roll in 0..=1 {
                    m.switch(State::Waiting, start + 10 + roll * 2)?;
                    check(&mut m, 24, 1 - roll as usize, roll as u32);
                    m.switch(State::Attack(i), start + 11 + roll * 2)?;
                    m.take_speech(|| 99);
                }
            }
            if cosmofiend::Kind::from_index(id).is_some() {
                m.switch(State::Down, start + 20)?;
                check(&mut m, 22, 0, 99);
            }
        }
    }
    let mut king = actor(711)?;
    let slot = king.data.attack_slot(3).unwrap();
    let start = king.prepare_attack_replay(slot)?;
    for (turn, tag) in ["HAMMER_KING_01", "HAMMER_KING_02", "HAMMER_KING_03"]
        .into_iter()
        .enumerate()
    {
        king.switch(State::Attack(slot), start + turn as i32)?;
        check(&mut king, 24, turn + 2, 99);
        assert!(king.native.sounds.contains(&tag));
    }
    let mut guard = actor(14)?;
    guard.switch(State::Custom(0), 1)?;
    check(&mut guard, 24, 2, 99);
    for roll in 0..=1 {
        guard.switch(State::Custom(1), 2 + roll)?;
        check(&mut guard, 24, roll as usize, roll as u32);
    }
    let mut looger = actor(1014)?;
    looger.switch_from(State::Custom(6), 1, None, true)?;
    check(&mut looger, 24, 6, 99);
    for id in [50090, 55026] {
        let mut m = actor(id)?;
        for (roll, line) in [(50, 0), (0, 1)] {
            m.switch(State::Custom(0), 51 - roll)?;
            check(&mut m, 24, line, roll as u32);
        }
    }
    Ok(())
}

/// 受击元素、STUCK、主动控制和登记通知分别通过独立回调进入原词组。
#[test]
fn contact_and_lifetime() -> Result<()> {
    for id in [1050, 1051, 1052, 61425, 61426, 61427] {
        let mut m = actor(id)?;
        check(&mut m, 25, 0, 99);
    }
    let mut attack = AttackInfo::default();
    let mut humpri = actor(50091)?;
    humpri.take_speech(|| 99);
    for (roll, line) in [(1, 0), (0, 1)] {
        humpri.native_target_speech(&attack, true, false);
        check(&mut humpri, 24, line, roll);
    }
    humpri.native_target_speech(&attack, true, false);
    assert!(humpri.take_speech(|| 10).is_none());
    for id in [50069, 50507] {
        let mut m = actor(id)?;
        m.take_speech(|| 99);
        m.native_target_speech(&attack, true, true);
        m.native_target_speech(&attack, false, false);
        assert!(m.take_speech(|| 0).is_none());
        m.native_target_speech(&attack, false, true);
        check(&mut m, 24, 1, 19);
        m.native_target_speech(&attack, false, true);
        assert!(m.take_speech(|| 20).is_none());
    }
    for id in [407, 408] {
        let mut m = actor(id)?;
        m.take_speech(|| 99);
        attack.setElement(1);
        m.native_target_speech(&attack, false, true);
        assert!(m.take_speech(|| 0).is_none());
        attack.setElement(0);
        m.native_target_speech(&attack, true, false);
        check(&mut m, 24, 2, 99);
        for roll in 0..=1 {
            m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 1 + roll)?;
            check(&mut m, 24, 1 - roll as usize, roll as u32);
        }
    }
    let mut m = actor(1090)?;
    m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 1)?;
    m.take_speech(|| 99);
    m.advance_native_speech(true);
    check(&mut m, 25, 0, 99);
    m.kane_hit_speech();
    check(&mut m, 0, 0, 99);
    m.switch(State::Attack(m.data.attack_slot(4).unwrap()), 2)?;
    m.take_speech(|| 99);
    m.advance_native_speech(true);
    m.kane_hit_speech();
    assert!(m.take_speech(|| 0).is_none());
    let mut captain = actor(50071)?;
    for id in [11, 16] {
        lower_spirit::notify(std::slice::from_mut(&mut captain), id, true);
        check(&mut captain, 24, 0, 99);
        lower_spirit::notify(std::slice::from_mut(&mut captain), id, false);
        check(&mut captain, 24, 1, 99);
    }
    let mut cow = actor(17)?;
    cow.switch(State::Held, 1)?;
    cow.switch(State::Waiting, 2)?;
    check(&mut cow, 24, 0, 99);
    Ok(())
}

/// 80CD41 的 15% 与其他直接请求分开。唤醒后重放 27、28 不触发公共攻击组。
#[test]
fn knight_callbacks() -> Result<()> {
    for id in [50064, 50066, 60109, 50068] {
        let mut m = actor(id)?;
        let now = m.prepare_attack_replay(0)?;
        if id == 50064 {
            check(&mut m, 24, 0, 99);
            assert!(m.apply_guard_state(24));
            check(&mut m, 24, 1, 14);
            assert!(m.receive_knight_state(34, &[], now)?);
            check(&mut m, 24, 2, 99);
        } else if id == 50068 {
            for _ in 0..3 {
                assert!(m.receive_knight_state(35, &[], now)?);
                check(&mut m, 24, 1, 99);
            }
            assert!(!m.receive_knight_state(35, &[], now)?);
        } else {
            for code in [27, 28] {
                assert!(m.receive_knight_state(code, &[0], now)?);
                check(&mut m, 24, usize::from(code - 26), 14);
            }
        }
    }
    Ok(())
}

/// 83A271 同伴列切入零不受 HP 列影响，火系施法帧门在控制席只通过一次。
#[test]
fn spell_callbacks() -> Result<()> {
    use sorceress::Spell;
    for id in [21, 3014, 50024, 60104, 22, 3013, 50023] {
        let mut m = actor(id)?;
        let ice = native_rtti::keraha(id);
        if ice {
            m.apply_condition([2, 0]);
            check(&mut m, 24, 2, 99);
            assert!(m.native.sounds.contains(&"SHIELD_ICE"));
            m.apply_condition([1, 0]);
            assert!(m.take_speech(|| 0).is_none());
        }
        m.sorceress.as_mut().unwrap().cast = Some(Spell::Summon);
        m.switch(State::Custom(0), 1)?;
        m.switch(State::Waiting, 2)?;
        check(&mut m, 24, 3, 14);
        for roll in 0..=1 {
            m.sorceress.as_mut().unwrap().cast = Some(Spell::Spike);
            m.switch(State::Custom(0), 3 + roll * 2)?;
            if !ice {
                // A1045 立即选帧，A1046 在未暂停时还需下一次动画推进。
                crate::global::animation::SetAnimationFrameIndex(&mut m.animation, 8)?;
                m.advance_native_speech(true);
                assert!(m.take_speech(|| 0).is_none());
                crate::global::animation::SetAnimationFrameIndex(&mut m.animation, 9)?;
                m.advance_native_speech(false);
                assert!(m.take_speech(|| 0).is_none());
                m.advance_native_speech(true);
                check(&mut m, 24, roll as usize, roll as u32);
                m.advance_native_speech(true);
                assert!(m.take_speech(|| 0).is_none());
            }
            m.switch(State::Waiting, 4 + roll * 2)?;
            if ice {
                check(&mut m, 24, roll as usize, roll as u32);
            }
        }
        if !ice {
            m.apply_condition([0, 1]);
            m.switch(State::Moving, 10)?;
            check(&mut m, 24, 2, 14);
        }
    }
    Ok(())
}

/// 3001 只有 [on time] 经过严格大于一万毫秒的判定后才激活，持续期间不可重复请求。
#[test]
fn armor_transition() -> Result<()> {
    let mut m = actor(3001)?;
    m.take_speech(|| 99);
    m.advance_script_armor(10000, true)?;
    assert!(m.take_speech(|| 0).is_none());
    m.advance_script_armor(10001, true)?;
    check(&mut m, 24, 0, 99);
    m.advance_script_armor(10002, true)?;
    assert!(m.take_speech(|| 0).is_none());
    Ok(())
}

/// 84C615、7E766C、839607 和 86D361 的下标属于 24 组，死亡标志已置位时仍按 5041E7 过滤。
#[test]
fn death_callbacks() -> Result<()> {
    for id in [5, 907, 40002, 41002, 9] {
        for roll in 0..2 {
            let mut m = actor(id).with_context(|| format!("MOB {id}"))?;
            m.take_speech(|| 99);
            m.record_active_attacker(Some([0x111, 11]));
            // 参照 charnak_goblin_alert_peer，同一个抽取同时控制 847060 和后续发言。
            m.reaction.runtime.clock = || 0;
            m.reaction.runtime.random.borrow_mut().seed = 1;
            m.die()?;
            m.die()?;
            assert_eq!(m.control.alerts.len(), 1, "MOB {id}");
            if id == 9 {
                assert!(m.take_speech(|| 0).is_none());
            } else {
                check(&mut m, 24, 5 + roll as usize, roll);
            }
        }
    }
    for id in [50034, 50033, 50501, 1017, 50086] {
        for (roll, dead) in [(14, false), (15, false), (0, true)] {
            let mut m = actor(id).with_context(|| format!("MOB {id}"))?;
            m.prepare_attack_replay(0)?;
            m.take_speech(|| 99);
            if dead {
                m.hp = 0;
            }
            m.switch(State::Down, 5000)?;
            if !dead && roll < 15 {
                check(&mut m, 24, if id == 50034 { 1 } else { 2 }, roll);
            } else {
                assert!(m.take_speech(|| roll).is_none(), "MOB {id}");
            }
        }
    }
    Ok(())
}

/// 837E75 检查两次独立门槛，838086 检查原始四分之一边界与重复生命通知。
#[test]
fn hela_callbacks() -> Result<()> {
    for id in [50033, 50501] {
        let mut m = actor(id)?;
        m.take_speech(|| 99);
        for (mode, gate, show) in [(2, 0, false), (1, 15, false), (1, 14, true)] {
            m.zombie_mode(1)?;
            let mut draws = [mode, gate].into_iter();
            assert_eq!(m.take_speech(|| draws.next().unwrap()).is_some(), show);
        }
        let quarter = m.max_hp() / 4;
        m.assign_act_hp(quarter + 1, 2)?;
        assert!(m.take_speech(|| 0).is_none());
        m.assign_act_hp(quarter, 3)?;
        check(&mut m, 24, 1, 14);
        m.hela_hp_speech(quarter);
        m.assign_act_hp(m.max_hp(), 4)?;
        m.assign_act_hp(quarter - 1, 5)?;
        assert!(m.take_speech(|| 0).is_none());
    }
    Ok(())
}
