//! 堕落的盗贼 6206 的第三行。用真实的出生资料和两套独立的队伍对象回放。
use super::*;

/// 淡出后才报告击杀，38 确认时只向本体回调一次，单独检查普通攻击退出和移除。
#[test]
fn city_hall_removal() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(6206, 2, 51)?;
    let (_, _, mut peer, _) = placement_fixture(6206, 2, 51)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut scene = death::DeathScene::load(&pvf)?;
    let map = &room.collision;
    let mut local = actor(&pvf, 11, [337, 242, 0])?;
    let mut remote = death::DeathScene::load(&pvf)?;
    let mut other = actor(&pvf, 22, [363, 324, 0])?;
    let m = &mut host.monsters[0];
    assert_eq!(m.info.monster_index, 1093);
    assert_eq!(m.position(), [875, 151, 0]);
    // 4954EE 已覆盖构造值。20ms 即遭击毁，未到 8742B0 的第一次普通 AI。
    assert_eq!(m.team(), 100);
    let source = m.identity();
    m.apply_damage(
        m.hp,
        Some(11),
        &AttackInfo::default(),
        MovementDirection::Left,
        0,
        20,
    )?;
    assert!(host.update(&mut local, map, 20, &[&other])?.is_empty());
    let report = host.update(&mut local, map, 300, &[&other])?;
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].0.monster_index, 1093);
    host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, 300)?;
    assert_eq!(host.monsters.len(), 1);
    assert!(!host.open());
    for battle in [&mut host, &mut peer] {
        battle.monsters[0].confirm_death()?;
        battle.monsters[0].confirm_death()?;
    }
    peer.update(&mut other, map, 400, &[&local])?;
    host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, 400)?;
    peer.resolve_monster_summons(&pvf, map, &mut other, &mut remote.scene, 400)?;
    assert_eq!(host.monsters.len(), 15);
    assert_eq!(peer.monsters.len(), 1);
    assert!(peer.summons.created.is_empty());
    let mut out = vec![];
    host.collect_peer([0x111, 11], [2, 1], 400, &mut out)?;
    let messages = transfer(0, out)?;
    let mut ids = std::collections::BTreeSet::new();
    assert!(
        host.monsters[1..]
            .iter()
            .all(|m| Arc::ptr_eq(&m.data, &host.monsters[1].data))
    );
    for msg in messages.iter().filter(|p| p.opcode == SUMMON_MONSTER) {
        let packet = SummonPacket::decode_body(&msg.body)?;
        assert!(!packet.channel);
        assert_eq!(packet.source, source);
        assert_eq!(packet.team, 100);
        let [row] = packet.monsters.as_slice() else {
            panic!("16h")
        };
        assert_eq!(
            (row.index, row.level, row.action, row.direction),
            (1069, 51, 1, 1)
        );
        assert_eq!(row.position, [886, 176, 0]);
        assert_eq!(row.data.len(), 8);
        assert!(ids.insert(row.identity));
        let mut bad = packet.clone();
        bad.monsters[0].index = 1070;
        assert!(!peer.receive_summon(&pvf, map, &local, bad, 400)?);
        assert!(!peer.receive_summon(&pvf, map, &other, packet.clone(), 400)?);
        assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), 400)?);
        assert!(!peer.receive_summon(&pvf, map, &local, packet, 400)?);
    }
    assert_eq!(ids.len(), 14);
    for (battle, player, effects) in [
        (&mut host, &mut local, &mut scene),
        (&mut peer, &mut other, &mut remote),
    ] {
        battle.resolve_monster_summons(&pvf, map, player, &mut effects.scene, 401)?;
        assert!(!battle.open());
        assert_eq!(battle.monsters.len(), 15);
        assert!(battle.monsters[1..].iter().all(|v| v.hp > 0
            && v.hostile
            && v.source() == Some(source)
            && !v.is_map_monster()
            && v.summon.as_ref().unwrap().launch.is_some()));
        effects.advance(401, player.particles.quality)?;
        assert!(effects.scene.particles.iter().any(|p|matches!(&p.visual,crate::particle_scene::Visual::Animation(path,_) if path.ends_with("cityhallgate_destroyed.ani"))));
    }
    host.update(&mut local, map, 416, &[&other])?;
    host.update(&mut local, map, 432, &[&other])?;
    assert!(
        host.monsters[1..]
            .iter()
            .all(|m| m.source().is_none() && m.master().is_some())
    );
    assert!(host.monsters[1..].iter().any(|m| m.position()[2] > 0));
    Ok(())
}

/// 先播状态八附层，再由中断出怪。退场数取移除时钟，重复推进不能重新领取。
#[test]
fn city_hall_attack() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(6206, 2, 51)?;
    battle.install_control(11, None, 0);
    let mut scene = death::DeathScene::load(&pvf)?;
    let map = &room.collision;
    let mut local = actor(&pvf, 11, [337, 242, 0])?;
    for now in [0, 333, 334, 2000, 2334, 2335] {
        battle.update(&mut local, map, now, &[])?;
        assert_eq!(
            battle.monsters[0].state,
            if now > 2334 {
                State::Attack(0)
            } else {
                State::Waiting
            }
        );
    }
    // 87471A 的 +2698 只在第一次取得实际目标时发给本体，后续切换动作不重播。
    let id = battle.monsters[0].identity();
    assert_eq!(
        battle.take_object_audio()
            .iter()
            .filter(|(who, _, group, sound)| *who == id && *group == -1 && *sound == Some("R_DOOR_VOICE"))
            .count(),
        1
    );
    let m = &mut battle.monsters[0];
    assert!(
        m.attached
            .iter()
            .any(|(a, _)| a.layer == 100 && a.path.ends_with("cityhallgatethief.ani"))
    );
    m.apply_damage(
        m.hp,
        Some(11),
        &AttackInfo::default(),
        MovementDirection::Left,
        0,
        2434,
    )?;
    battle.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, 2434)?;
    assert_eq!(battle.monsters.len(), 2);
    battle.update(&mut local, map, 2734, &[])?;
    battle.monsters[0].confirm_death()?;
    for now in [8000, 11000, 20000] {
        battle.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
        assert_eq!(battle.monsters.len(), 14);
        assert!(battle.summons.created.is_empty());
    }
    Ok(())
}

/// 逐帧推进自然退出，检查快速十次用完后恢复普通分支，普通次数用完仍可退场召唤。
#[test]
fn city_hall_intervals() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(6206, 2, 51)?;
    let mut scene = death::DeathScene::load(&pvf)?;
    battle.install_control(11, None, 0);
    let map = &room.collision;
    let mut player = actor(&pvf, 11, [337, 242, 0])?;
    let m = &mut battle.monsters[0];
    let p = m.hall().unwrap();
    for (end, count) in [(8000, 14), (11000, 12), (14000, 10), (17000, 8), (20000, 6)] {
        assert_eq!(p.removal_count(end - 1), count);
        assert_eq!(p.removal_count(end), count - 2);
    }
    // 首次 8742C0 重启时钟后再降血，单独检查快速分支和上限。
    battle.update(&mut player,map,334,&[])?;
    let m=&mut battle.monsters[0];
    assert_eq!(m.team(),101);
    m.hp = m.max_hp() * 20 / 100 - 1;
    let mut now = 334;
    for count in 0..22 {
        let wait = if count < 10 { 101 } else { 2001 };
        // 874A39 在 100 毫秒后清快速标志，当帧不再回到 874940 的普通分支。
        let times = [
            Some(now),
            Some(now + 100),
            (count == 10).then_some(now + 101),
            Some(now + wait),
        ];
        for time in times.into_iter().flatten() {
            battle.update(&mut player, map, time, &[])?;
            let expected = if time == now + wait {
                State::Attack(0)
            } else {
                State::Waiting
            };
            assert_eq!(battle.monsters[0].state, expected, "{count} at {time}");
        }
        now += wait + 2000;
        battle.update(&mut player, map, now, &[])?;
        assert_eq!(battle.monsters[0].state, State::Waiting);
        battle.resolve_monster_summons(&pvf, map, &mut player, &mut scene.scene, now)?;
        assert_eq!(battle.monsters.len(), count + 2);
    }
    battle.update(&mut player, map, now + 3000, &[])?;
    assert_eq!(battle.monsters[0].state, State::Waiting);
    battle.monsters[0].confirm_death()?;
    battle.update(&mut player, map, now + 3400, &[])?;
    battle.resolve_monster_summons(&pvf, map, &mut player, &mut scene.scene, now + 3400)?;
    assert_eq!(battle.monsters.len(), 27);
    Ok(())
}

/// 87480C 的受击附层在 200 毫秒处卸下，不改变主体颜色，也不触发召唤。
#[test]
fn city_hall_damage() -> Result<()> {
    let (_, _, mut battle, _) = placement_fixture(6206, 2, 51)?;
    let m = &mut battle.monsters[0];
    m.switch(State::Knockback(0), 20)?;
    m.finish_city_hall_frame(219);
    assert_eq!(m.attached.len(), 2);
    assert_eq!(m.attached_color(&m.animation), None);
    for (layer, offset) in &m.attached {
        assert_eq!(*offset, [97, 21]);
        assert_eq!(m.attached_color(&layer.clock), Some([80, 0, 80, 255]));
    }
    m.finish_city_hall_frame(220);
    assert!(m.attached.is_empty());
    Ok(())
}

/// 6206 同时装入两只地图盗匪和市政厅，检查初次 AI 回调及普通召唤的双方敌我判定。
#[test]
fn city_hall_mad_thief_team() -> Result<()> {
    let (pvf, mut room, _, group) = placement_fixture(6206, 2, 51)?;
    let maps = MapCatalog::load(&pvf)?;
    let rows = &maps.maps[&room.map_index].map.dungeon;
    let MapInfo::Create(info) = &mut room.start.info else { unreachable!() };
    let base = info.monsters[0].clone();
    info.monsters = rows.monsters.iter().enumerate().map(|(i, row)| MapMonster {
        list_index: i as u8,
        monster_unique_id: base.monster_unique_id + i as u16,
        monster_index: row.index as u16,
        ..base.clone()
    }).collect();
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [875, 151, 0])?;
    let mut other = actor(&pvf, 22, [337, 242, 0])?;
    let mut scene = death::DeathScene::load(&pvf)?;
    let map = &room.collision;
    for now in [0, 333, 334, 2334, 2335, 4335] {
        host.update(&mut local, map, now, &[&other])?;
        peer.update(&mut other, map, now, &[&local])?;
        for battle in [&host, &peer] {
            assert_eq!(battle.monsters[2].team(), if now <= 333 { 100 } else { 101 });
            for m in &battle.monsters[..2] {
                assert_eq!(m.info.monster_index, 1069);
                assert_eq!(m.team(), if now <= 333 { 100 } else { 101 });
                assert!(m.hostile && m.enemy_of_character(&local, 0));
            }
        }
    }
    host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, 4335)?;
    let mut out = Vec::new();
    host.collect_peer([0x111, 11], [2, 1], 4335, &mut out)?;
    for msg in transfer(0, out)?.iter().filter(|p| p.opcode == SUMMON_MONSTER) {
        let packet = SummonPacket::decode_body(&msg.body)?;
        assert_eq!(packet.team, 101);
        assert!(peer.receive_summon(&pvf, map, &local, packet, 4335)?);
    }
    for battle in [&host, &peer] {
        assert_eq!(battle.monsters.len(), 4);
        let thief = &battle.monsters[3];
        assert_eq!(thief.source(), Some(battle.monsters[2].identity()));
        assert!(thief.enemy_of_character(&local, 0));
        for m in &battle.monsters[..3] {
            assert!(!m.opposes(thief) && !thief.opposes(m));
        }
        assert!(!battle.open());
    }
    Ok(())
}
