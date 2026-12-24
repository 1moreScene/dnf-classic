//! 派生 AI、条件参数与受击声音按固定原指令交叉验证。
use super::*;

/// 原派生状态分派保持十个百分点的边界和随机调用次数，不把两类怪物都改成固定追击。
#[test]
fn noirpera_ghoul_goliath_modes() -> Result<()> {
    use crate::dungeon::battle::ghoul_goliath::{Class, transition};
    for row in native_evidence()?["original_ghoul_goliath_ai"]
        .as_array()
        .unwrap()
    {
        let class = match row["class_name"].as_str().unwrap() {
            "CNGhoul" => Class::CNGhoul,
            "CNIncompleteGoliath" => Class::CNIncompleteGoliath,
            _ => unreachable!(),
        };
        let mode = row["mode"].as_i64().unwrap() as i32;
        let mut draws = 0;
        let changed = transition(
            class,
            mode,
            row["target"].as_bool().unwrap(),
            row["controls"].as_bool().unwrap(),
            || {
                draws += 1;
                row["roll"].as_u64().unwrap() as u32
            },
        );
        assert_eq!(
            changed.unwrap_or(mode),
            row["after"].as_i64().unwrap() as i32,
            "{row}"
        );
        let calls = row["calls"].as_array().unwrap();
        assert_eq!(
            draws,
            calls.iter().filter(|s| **s == "random").count(),
            "{row}"
        );
        assert_eq!(calls.iter().any(|s| *s == "initialize"), mode == 0, "{row}");
    }
    Ok(())
}

/// 受击使用公共状态入口并触发真实声音队列，同状态再次受击仍播放该派生回调。
#[test]
fn noirpera_incomplete_goliath_feedback() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 413,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    let mut m = Monster::spawn(data, info, [400, 250, 0], true, 0)?;
    for row in native_evidence()?["original_goliath_feedback"]
        .as_array()
        .unwrap()
    {
        m.native.sounds.clear();
        m.state = if row["state"] == 4 {
            State::Damage
        } else {
            State::Waiting
        };
        m.enter_incomplete_goliath();
        let expected = row["sounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(m.native.sounds, expected, "{row}");
    }
    m.native.sounds.clear();
    m.switch(State::Damage, 1)?;
    m.switch(State::Damage, 2)?;
    assert_eq!(m.native.sounds, ["HAMMER_KING_CRASH", "HAMMER_KING_CRASH"]);
    Ok(())
}

/// 玩家及 APC 共用的零伤害接触保留完整 13 回调，不进入最低伤害或额外 HP 结算。
#[test]
fn noirpera_non_damage_attack_keeps_monster_hp() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 413,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    let mut m = Monster::spawn(data, info, [400, 250, 0], true, 0)?;
    let mut p = actor(&pvf, 11, [350, 250, 0])?;
    p.update(0, &Default::default(), Some(&room.collision))?;
    let attack = &mut p.runtime.resources.motions.attack;
    attack.weapon_damage_apply = false;
    attack.damage = 0.;
    attack.absolute_damage = 0;
    attack.attack_enemy = true;
    assert!(!attack.can_combo());
    let packet = crate::dungeon::battle::hit::contact_packet(
        &mut p,
        [0x111, 11],
        m.identity(),
        crate::collision::CollisionBox {
            origin: [400., 250., 30.],
            size: [1.; 3],
        },
        false,
    );
    let before = m.hp;
    assert!(m.receive_attack(&mut p, &packet, true, &battle.rules, &mut Vec::new(), None)?);
    assert_eq!(m.hp, before);
    assert!(m.take_damage_reports().is_empty());
    Ok(())
}
