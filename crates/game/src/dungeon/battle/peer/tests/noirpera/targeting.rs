//! 真实 MOB 参数、条件包与累计伤害进入公共选敌消费者，不以现有最近距离结果作期望值。
use super::*;
use crate::action::Key;
use crate::attack::AttackActiveStatus;

/// 从原 413 MOB 建立独立实例，保留原选敌声明及派生类型。
fn goliath(pvf: &Archive, room: &Room, battle: &Battle) -> Result<Monster> {
    let maps = MapCatalog::load(pvf)?;
    let info = MapMonster {monster_index: 413, ..battle.monsters[0].info.clone()};
    let data = Arc::new(Template::load(pvf, &Doc::paths(pvf)?, &info,
        &maps.monster_tables, &maps.monster_resources, Origin::Map(room.monster_difficulty, 0))?);
    Monster::spawn(data, info, [400, 250, 0], true, 0)
}

/// 只提供真实场景引用；重选门、MOB 参数、极值及计分均由生产消费者执行。
fn select(m: &mut Monster, battle: &mut Battle, player: &PlayerCharacter, others: &[&PlayerCharacter], now: i32) -> Result<()> {
    let party = PartyFrame {map_targets: &[], controller: true, others, before: &[], after: &[], seat: 0,
        winds: &mut battle.winds, summons: &mut battle.summons, monster_hit: None, player_object_count: 0,
        projectile_count: 0, target_hit: &mut battle.target_hit, equipment_hits: &mut battle.equipment_hits,
        hits: &mut battle.hits, score: &mut battle.score};
    m.update_targeting(player, &party, &[], now)
}

/// 原高等级声明、首个一秒门、条件后的火耐性偏好和同一累计伤害记录共同决定实际目标。
#[test]
fn noirpera_targeting_world_conditions_and_damage() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7106, 0, 58)?;
    let mut m = goliath(&pvf, &room, &battle)?;
    assert_eq!(m.targeting.extrema[0], 2);
    let mut near = actor(&pvf, 11, [450, 250, 0])?;
    let mut far = actor(&pvf, 22, [475, 250, 0])?;
    near.runtime.level = 10;
    far.runtime.level = 80;
    near.runtime.attributes.set_base("[fire resistance]", -100)?;
    far.runtime.attributes.set_base("[fire resistance]", 100)?;
    select(&mut m, &mut battle, &near, &[&far], 999)?;
    assert_eq!(m.control.target, None);
    select(&mut m, &mut battle, &near, &[&far], 1000)?;
    assert_eq!(m.control.target, Some(Key::Character([0x111, 22])));
    assert!(m.apply_condition([2, 0]));
    assert_eq!(m.targeting.extrema, [0; 3]);
    assert!(m.targeting.elements[0]);
    select(&mut m, &mut battle, &near, &[&far], 1001)?;
    assert_eq!(m.control.target, Some(Key::Character([0x111, 22])));
    select(&mut m, &mut battle, &near, &[&far], 2000)?;
    assert_eq!(m.control.target, Some(Key::Character([0x111, 11])));
    m.record_damage([0x111, 22], 1000);
    select(&mut m, &mut battle, &near, &[&far], 3000)?;
    assert_eq!(m.control.target, Some(Key::Character([0x111, 22])));
    assert!(m.apply_condition([2, 1]));
    assert!(!m.targeting.elements[0]);
    m.record_active_attacker(Some([0x111, 11]));
    m.record_active_attacker(Some([0x211, 11]));
    assert_eq!(m.control.recent_attacker, Some(Key::Monster([0x211, 11])));
    assert_eq!(m.control.attacker, Some(11));
    m.set_master(Some(22), 3001);
    assert_eq!(m.damage_contribution([0x111, 22]), 1000);
    assert_eq!(m.control.target_time, 3000);
    Ok(())
}

/// 两端收到相同完整条件列时仍以变化列分派；同伴数单独变化不能重新打开火偏好。
#[test]
fn noirpera_goliath_targeting_condition_peer() -> Result<()> {
    use dnf_protocol::peer::MonsterAICondition;
    let (pvf, room, mut battle, group) = placement_fixture(7106, 0, 58)?;
    let m = goliath(&pvf, &room, &battle)?;
    let id = m.identity();
    battle.monsters = vec![m];
    battle.install_control(22, Some(group), 0);
    battle.monsters[0].set_master(Some(11), 0);
    assert!(battle.receive_monster_ai_condition(11, &[MonsterAICondition {object: id, hp: 2, allies: 0}]));
    assert!(battle.monsters[0].targeting.elements[0]);
    assert!(battle.receive_monster_ai_condition(11, &[MonsterAICondition {object: id, hp: 2, allies: 1}]));
    assert!(!battle.monsters[0].targeting.elements[0]);
    assert!(!battle.receive_monster_ai_condition(11, &[MonsterAICondition {object: id, hp: 2, allies: 1}]));
    assert!(!battle.monsters[0].targeting.elements[0]);
    assert!(battle.receive_monster_ai_condition(11, &[MonsterAICondition {object: id, hp: 0, allies: 1}]));
    assert!(battle.monsters[0].targeting.elements[0]);
    Ok(())
}

/// 真正周期选敌产生 20h，另一控制席位回放 +654；缺失目标、重复、错来源及换主均沿正式 API。
#[test]
fn noirpera_targeting_peer() -> Result<()> {
    use dnf_protocol::peer::{MonsterTargetPacket, MONSTER_TARGET};
    let (pvf, room, mut host, group) = placement_fixture(7106, 0, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7106, 0, 58)?;
    let local_monster = goliath(&pvf, &room, &host)?;
    let remote_monster = goliath(&pvf, &room, &peer)?;
    host.monsters = vec![local_monster];
    peer.monsters = vec![remote_monster];
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    host.monsters[0].set_master(Some(11), 0);
    peer.monsters[0].set_master(Some(11), 0);
    let mut player = actor(&pvf, 11, [450, 250, 0])?;
    let mut other = actor(&pvf, 22, [475, 250, 0])?;
    player.runtime.level = 10;
    other.runtime.level = 80;
    player.runtime.hit_enabled = false;
    other.runtime.hit_enabled = false;
    host.update(&mut player, &room.collision, 999, &[&other])?;
    assert_eq!(host.monsters[0].control.target, None);
    host.update(&mut player, &room.collision, 1000, &[&other])?;
    let mut messages = Vec::new();
    host.collect_peer([0x111, 11], [0; 2], 1000, &mut messages)?;
    let messages = messages.into_iter().filter(|p|p.opcode == MONSTER_TARGET).collect::<Vec<_>>();
    assert_eq!(messages.len(), 1);
    let packet = MonsterTargetPacket::decode_body(&messages[0].body)?;
    assert_eq!(packet.target, [0x111, 22]);
    assert!(peer.receive_monster_target(11, packet, &[&player, &other], 1000));
    assert_eq!(peer.monsters[0].control.target, host.monsters[0].control.target);
    assert_eq!(peer.monsters[0].control.target_time, 1000);
    assert!(peer.monsters[0].sync.targets.is_empty());
    assert!(!peer.receive_monster_target(22, packet, &[&player, &other], 1001));
    assert!(!peer.receive_monster_target(99, packet, &[&player, &other], 1001));
    let unknown = MonsterTargetPacket {target: [0x211, u16::MAX], ..packet};
    assert!(peer.receive_monster_target(11, unknown, &[&player, &other], 1001));
    assert_eq!(peer.monsters[0].control.target, None);
    assert!(peer.receive_monster_target(11, packet, &[&player, &other], 1100));
    assert!(peer.receive_monster_target(11, packet, &[&player, &other], 1101));
    assert_eq!(peer.monsters[0].control.target_time, 1101);
    assert!(peer.receive_master(11, packet.identity, 22));
    assert!(!peer.receive_monster_target(11, packet, &[&player, &other], 1200));
    assert!(peer.monsters[0].sync.targets.is_empty());
    Ok(())
}

/// 目标同分以世界席位顺序决定，不能总偏向本机角色；离场同时清目标、最近来源和累计记录。
#[test]
fn noirpera_targeting_registration_and_removal() -> Result<()> {
    let (pvf, room, mut battle, group) = placement_fixture(7106, 0, 58)?;
    let mut m = goliath(&pvf, &room, &battle)?;
    m.apply_condition([2, 0]);
    m.apply_condition([2, 1]);
    battle.monsters = vec![m];
    battle.install_control(22, Some(group), 0);
    battle.monsters[0].set_master(Some(22), 0);
    let mut local = actor(&pvf, 22, [450, 250, 0])?;
    let remote = actor(&pvf, 11, [450, 250, 0])?;
    local.runtime.hit_enabled = false;
    battle.update(&mut local, &room.collision, 1000, &[&remote])?;
    assert_eq!(battle.monsters[0].control.target, Some(Key::Character([0x111, 11])));
    let m = &mut battle.monsters[0];
    m.record_damage([0x111, 11], 1000);
    m.record_active_attacker(Some([0x111, 11]));
    let time = m.control.target_time;
    battle.retain_control(None);
    battle.install_native_targets(&mut local, &[])?;
    let m = &battle.monsters[0];
    assert_eq!(m.control.target, None);
    assert_eq!(m.control.recent_attacker, None);
    assert_eq!(m.damage_contribution([0x111, 11]), 0);
    assert_eq!(m.control.target_time, time);
    Ok(())
}

/// 720 组原 86F1C0 输出覆盖所有角色值、整数精度边界、目标有无和已有缓存，非原公式自算期望。
#[test]
fn noirpera_targeting_cosmofiend_regeneration_original() -> Result<()> {
    for row in native_evidence()?["original_cosmofiend_regeneration"].as_array().unwrap() {
        let pair = if let Some(cached) = row["cached"].as_array() {
            [cached[0].as_i64().unwrap() as i32, cached[1].as_i64().unwrap() as i32]
        } else {
            crate::dungeon::battle::cosmofiend::target_regeneration(
                row["base"].as_i64().unwrap() as i32, row["maximum"].as_i64().unwrap() as i32)
        };
        let expected = row["pair"].as_array().unwrap().iter().map(|v|v.as_i64().unwrap() as i32).collect::<Vec<_>>();
        assert_eq!(pair.as_slice(), expected, "{row}");
        assert_eq!(pair[usize::from(!row["target"].as_bool().unwrap())], row["selected"].as_i64().unwrap() as i32, "{row}");
    }
    Ok(())
}

/// 实际宇宙恶魔的 +654 消费派生 +670，普通角色和自定义倍率不改分派；保留原失明免疫。
#[test]
fn noirpera_targeting_cosmofiend_regeneration_world() -> Result<()> {
    use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {monster_index: 1051, monster_type: 0, ..battle.monsters[0].info.clone()};
    let mut data = Template::load(&pvf, &Doc::paths(&pvf)?, &info, &maps.monster_tables,
        &maps.monster_resources, Origin::Map(room.monster_difficulty, 0))?;
    data.hp_regeneration = 19;
    data.hp_regen_rate = [0.125, 0.5];
    let mut m = Monster::spawn(Arc::new(data), info, [400, 250, 0], true, 0)?;
    let player = actor(&pvf, 11, [450, 250, 0])?;
    let status = AttackActiveStatus {status: ActiveStatus::Blind as i32, level: 1,
        duration: 15000, parameters: vec![50, 0], ..Default::default()};
    assert!(m.equipment_status(&pvf, 11, status, ActiveStatusSource::character(&player.runtime)?, 0, 0)?.is_none());
    let pair = crate::dungeon::battle::cosmofiend::target_regeneration(19, m.max_hp());
    for role in 0..=8 {
        m.info.monster_type = role;
        m.target_regeneration = None;
        for target in [true, false, true] {
            m.control.target = target.then_some(Key::Character([0x111, 11]));
            m.refresh_target_regeneration();
            assert_eq!(m.target_regeneration, Some(pair));
            assert_eq!(m.selected_regeneration, Some(pair[usize::from(!target)]));
        }
    }
    Ok(())
}
