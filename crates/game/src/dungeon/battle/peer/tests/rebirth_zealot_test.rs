//! 天帷禁地实际摆放、召唤、抓取、爆炸和双方回放。测试用帧时钟，不依赖显示设备。
use super::*;
use crate::character::state::CharacterState;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ParticleMovement,
    PassiveObjectPacket, SUMMON_MONSTER, StationaryObjectPacket, SummonCircleData, SummonPacket,
};

/// 7B17D1 每只放一阵。检查双席 15h 完整十七字节、动画第九帧 16h 和终帧 17h。
#[test]
fn rebirth_zealot_summons() -> Result<()> {
    for (room_id, row, id, children) in [
        (6005, 0, 1040, vec![1038, 1038, 1039]),
        (6005, 1, 1041, vec![1040, 1040]),
        (6009, 3, 1042, vec![1041]),
        (6017, 6, 1043, vec![1042]),
    ] {
        let (pvf, room, mut host, group) = placement_fixture(room_id, row, 36)?;
        let (_, _, mut peer, _) = placement_fixture(room_id, row, 36)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let map = &room.collision;
        let pos = host.monsters[0].position();
        let mut local = actor(&pvf, 11, pos)?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            assert_eq!(m.info.monster_index, id);
            m.set_master(Some(11), 0);
            m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 0)?;
            assert!(m.state_before_creation());
            assert_eq!(
                m.attached.iter().map(|(a, _)| a.layer).collect::<Vec<_>>(),
                [100, 100, 200, 200, 300, 300]
            );
            assert!(!m.has_bishop_aura());
        }
        let mut opened = Vec::new();
        let mut spawned = Vec::new();
        let mut removed = 0;
        let mut scene = Default::default();
        for now in (0..=3000).step_by(20) {
            host.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
            for msg in std::mem::take(&mut host.summons.created) {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let (p, data) = SummonCircleData::decode(&msg.body)?;
                        assert_eq!(data.level, 36);
                        assert_eq!(p.data[10..], [0; 7]);
                        assert_eq!(p.position.map(i32::from), pos);
                        assert!(!peer.receive_monster_circle(&pvf, 22, &p, data, now)?);
                        assert!(peer.receive_monster_circle(&pvf, 11, &p, data, now)?);
                        assert!(!peer.receive_monster_circle(&pvf, 11, &p, data, now)?);
                        opened.push(data.index);
                    }
                    SUMMON_MONSTER => {
                        assert!(
                            host.monster_circles()
                                .iter()
                                .all(|c| c.layers[1].1.frame.unwrap() >= 9)
                        );
                        let packet = SummonPacket::decode_body(&msg.body)?;
                        spawned.push(packet.monsters[0].index);
                        assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), now)?);
                        assert!(!peer.receive_summon(&pvf, map, &local, packet, now)?);
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert!(peer.remove_monster_circle(11, id));
                        removed += 1;
                    }
                    _ => {}
                }
            }
            if now == 0 {
                assert_eq!(opened, children);
                // 离开施法动作不撤销已经建立的阵。
                host.monsters[0].switch(State::Waiting, now)?;
            }
        }
        assert_eq!(spawned, children);
        assert_eq!(removed, children.len());
        for b in [&mut host, &mut peer] {
            let source = b.monsters[0].identity();
            assert!(b.monster_circles().is_empty());
            assert_eq!(b.monsters.len(), children.len() + 1);
            assert_eq!(b.monsters[0].has_bishop_aura(), id == 1042);
            if id == 1042 {
                let mut status = Vec::new();
                let actors = b
                    .monsters
                    .iter()
                    .map(|m| crate::character::equipment_effects::AuraActor {
                        identity: m.identity(),
                        position: pos,
                        team: m.team(),
                        excluded: false,
                    })
                    .collect::<Vec<_>>();
                b.monsters[0].advance_native_appendages(3000, &actors, &mut status);
                assert_eq!(
                    status
                        .iter()
                        .map(|(id, c)| (*id, c.kind, c.percent, c.value))
                        .collect::<Vec<_>>(),
                    [(source, 3, true, 200.), (source, 2, true, 200.)]
                );
            }
            for child in &mut b.monsters[1..] {
                assert_eq!(child.source(), Some(source));
                assert_eq!(child.instance_scale(), 1.);
                child.summon.as_mut().unwrap().source = None;
            }
            b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, 3100)?;
            let weakened = children
                .iter()
                .filter(|&&n| matches!(n, 1040 | 1041))
                .count();
            assert_eq!(b.take_power_down_notices().len(), weakened);
            b.resolve_monster_summons(&pvf, map, &mut local, &mut scene, 3200)?;
            assert!(b.take_power_down_notices().is_empty());
            for child in &b.monsters[1..] {
                let expected = match child.info.monster_index {
                    1040 => 1,
                    1041 => 31,
                    _ => 36,
                };
                assert_eq!(child.info.monster_level, expected);
                assert_eq!(
                    child.instance_scale(),
                    if expected == 36 { 1. } else { 0.9 }
                );
                assert!(child.hp <= child.max_hp());
            }
        }
    }
    Ok(())
}

/// 509BAE 经过声明的第零帧后才投掷。远端按原槽与 PTL 匹配并拒绝重复对象。
#[test]
fn rebirth_zealot_projectiles() -> Result<()> {
    for (room_id, row, slot, id, count) in [
        (6005, 1, 1, 30014, 1),
        (6009, 3, 1, 50590, 1),
        (6017, 6, 3, 30014, 3),
        (6017, 6, 4, 50590, 1),
    ] {
        let (pvf, room, mut host, group) = placement_fixture(room_id, row, 36)?;
        let (_, _, mut peer, _) = placement_fixture(room_id, row, 36)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let map = &room.collision;
        let mut local = actor(&pvf, 11, [150, 220, 0])?;
        let other = actor(&pvf, 22, [150, 280, 0])?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.right = true;
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        }
        let mut found = 0;
        for now in (0..=1800).step_by(20) {
            host.update(&mut local, map, now, &[&other])?;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!(p.index, id);
                assert!(host.monsters[0].animation.frame.unwrap() > 0);
                assert!(peer.receive_native_throw(11, &p, map, now)?);
                assert!(!peer.receive_native_throw(11, &p, map, now)?);
                found += 1;
            }
            if found > 0 {
                break;
            }
        }
        assert_eq!(found, count, "{room_id}/{row} slot {slot}");
    }
    Ok(())
}

/// 82256E、82128C 的两个严格边界，检查同一输入不会重复解除。
#[test]
fn rebirth_zealot_sister() -> Result<()> {
    let (pvf, room, mut host, _) = placement_fixture(6001, 1, 36)?;
    host.install_control(11, None, 0);
    let map = &room.collision;
    let mut player = actor(&pvf, 11, host.monsters[0].position())?;
    let target = [0x111, 11];
    let m = &mut host.monsters[0];
    assert_eq!(m.info.monster_index, 1039);
    assert!(!m.sister_ready(2999));
    assert!(m.sister_ready(3000));
    m.right = true;
    m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 3000)?;
    assert!(m.try_bite(map, &mut player, 3000)?);
    let [x, y, z] = player.runtime.position();
    assert_eq!(m.position(), [x - 20, y + 1, z]);
    assert_eq!(m.bite_packet(), Some((17, vec![0x111, 11])));
    assert!(
        player
            .runtime
            .update_body_hold(host.monster_hold(target), map, false, false, None)
    );
    player.apply_notifications(None)?;
    assert_eq!(player.runtime.action.state, CharacterState::Down);
    for now in (3000..=4300).step_by(20) {
        if now == 3040 {
            player.runtime.resources.statuses.shake_sequence += 3;
        }
        player.runtime.resources.now_ms = now;
        host.update(&mut player, map, now, &[])?;
        assert!(host.monster_hold(target).is_some(), "{now}");
    }
    player.runtime.resources.statuses.shake_sequence += 1;
    for now in (4320..=5400).step_by(20) {
        player.runtime.resources.now_ms = now;
        host.update(&mut player, map, now, &[])?;
        if host.monster_hold(target).is_none() {
            assert_eq!(host.monsters[0].bite_packet(), Some((18, vec![])));
            assert!(!host.monsters[0].sister_ready(now + 2999));
            assert!(host.monsters[0].sister_ready(now + 3000));
            assert!(
                player
                    .runtime
                    .update_body_hold(None, map, false, false, None)
            );
            player.apply_notifications(None)?;
            assert_eq!(player.runtime.action.state, CharacterState::Standing);
            return Ok(());
        }
    }
    anyhow::bail!("第四次挣脱后 Catch 末帧尚未释放")
}

/// 实际 AI 的槽零由派生类申请。首批 16h 全部交付之前不能重复开阵，有直系子代时亦然。
#[test]
fn rebirth_zealot_natural_cast() -> Result<()> {
    let (pvf, room, mut host, _) = placement_fixture(6005, 0, 36)?;
    host.install_control(11, None, 0);
    let map = &room.collision;
    let mut player = actor(&pvf, 11, host.monsters[0].position())?;
    player.runtime.hit_enabled = false;
    let mut scene = Default::default();
    let mut start = None;
    for now in (0..=320000).step_by(100) {
        player.runtime.resources.now_ms = now;
        host.update(&mut player, map, now, &[])?;
        host.resolve_monster_summons(&pvf, map, &mut player, &mut scene, now)?;
        if !host.monster_circles().is_empty() && start.is_none() {
            assert!(now > 8000);
            assert_eq!(host.monster_circles().len(), 3);
            start = Some(now);
        }
        if let Some(time) = start
            && now - time > 20000
        {
            assert!(host.monster_circles().is_empty());
            assert_eq!(host.monsters.len(), 4);
            return Ok(());
        }
    }
    anyhow::bail!("未产生首轮召唤")
}

/// 821E83 抵达半径内切 18，821980 等 BombBG 结束。两席以相反顺序收 38，均须等到最后一个 UID。
#[test]
fn rebirth_zealot_blast() -> Result<()> {
    blast_with_attackers([None, None])?;
    blast_with_attackers([Some(22), Some(11)])
}

/// 两个起爆者各自保留最后有效的角色归属，未被攻击时不向房主分配击杀。
fn blast_with_attackers(owners: [Option<u16>; 2]) -> Result<()> {
    use dnf_protocol::dungeon::MonsterDied;

    let (pvf, room, mut host, group) = placement_fixture(6001, 0, 36)?;
    let (_, _, mut peer, _) = placement_fixture(6001, 0, 36)?;
    let (_, _, mut sister, _) = placement_fixture(6001, 1, 36)?;
    let mut sister = sister.monsters.remove(0);
    sister.info.monster_unique_id += 1;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x + 20, y, 0])?;
    let mut other = actor(&pvf, 22, [x + 300, y, 0])?;
    let mut seen = Vec::new();
    for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
        b.monsters.push(Monster::spawn(
            sister.data.clone(),
            sister.info.clone(),
            [x, y, 0],
            true,
            0,
        )?);
        b.install_control(seat, Some(group), 0);
        for (m, owner) in b.monsters.iter_mut().zip(owners) {
            m.set_master(Some(11), 3000);
            m.control.attacker = owner;
        }
        let m = &mut b.monsters[1];
        m.right = true;
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 3000)?;
        assert!(m.try_bite(map, &mut local, 3000)?);
    }
    let mut start = None;
    let mut blast = None;
    for now in (3000..=8000).step_by(10) {
        local.runtime.resources.now_ms = now;
        assert!(host.update(&mut local, map, now, &[&other])?.is_empty());
        let m = &host.monsters[0];
        if m.state == State::Custom(1) && start.is_none() {
            assert_eq!(m.state_packet().state, 18);
            assert_eq!(
                m.attached.iter().map(|(a, _)| a.layer).collect::<Vec<_>>(),
                [-100, -100, 100]
            );
            start = Some(now);
        }
        for msg in std::mem::take(&mut host.summons.created) {
            if msg.opcode != CREATE_PASSIVE_OBJECT {
                continue;
            }
            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert!(now > start.unwrap());
            assert_eq!((p.index, p.position[2], p.parameter), (30523, 50, 1));
            let owner = p.owner.unwrap();
            assert!(!peer.receive_laser(22, &p, map, now)?);
            assert!(peer.receive_laser(11, &p, map, now)?);
            assert!(!peer.receive_laser(11, &p, map, now)?);
            seen.push(owner);
        }
        if seen.len() == 2 {
            blast = Some(now);
            break;
        }
    }
    assert_eq!(seen.len(), 2, "起爆时间 {start:?}");
    assert_ne!(seen[0], seen[1]);
    for (m, owner) in host.monsters.iter().zip(owners) {
        assert_eq!((m.hp, m.killer), (0, Some(owner.unwrap_or(u16::MAX))));
    }
    assert!(host.monster_hold([0x111, 11]).is_none());

    // 05 和 0C 在观察席启动死亡动作。零 HP 和消失都不能代替频道的死亡确认。
    let blast = blast.unwrap();
    for m in &host.monsters {
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        assert!(peer.receive_object(11, ObjectMessage::Hp(m.hp_change().unwrap()), map)?);
    }
    let mut reports = Vec::new();
    for now in (blast + 10..=blast + 1000).step_by(10) {
        local.runtime.resources.now_ms = now;
        other.runtime.resources.now_ms = now;
        reports.extend(host.update(&mut local, map, now, &[&other])?);
        assert!(peer.update(&mut other, map, now, &[&local])?.is_empty());
        assert!(!host.open() && !peer.open());
    }
    // Battle::update 返回的每一行由客户端发送一次 42。即使另一行已经结算，剩余一行也能独立获准。
    reports.sort_by_key(|(row, _)| row.monster_index);
    assert_eq!(reports.len(), 2);
    for (((row, killer), m), owner) in reports.iter().zip(&host.monsters).zip(owners) {
        assert_eq!(row, &m.info);
        assert_eq!(*killer, owner.unwrap_or(u16::MAX));
        assert!(host.death_contributions(row.monster_unique_id).is_empty());
        assert!(declared_destruction(&pvf, std::slice::from_ref(row), row)?);
    }
    for (battle, order) in [(&mut host, [0, 1]), (&mut peer, [1, 0])] {
        assert!(
            battle
                .monsters
                .iter()
                .all(|m| !m.visible() && !m.acknowledged)
        );
        for (n, index) in order.into_iter().enumerate() {
            let packet = MonsterDied {
                uid: reports[index].0.monster_unique_id,
                drops: vec![],
                marks: 0,
                boss: None,
            };
            let death = MonsterDied::parse(&packet.body()?)?;
            let m = battle
                .monsters
                .iter_mut()
                .find(|m| m.is_map_monster() && m.info.monster_unique_id == death.uid)
                .unwrap();
            m.confirm_death()?;
            assert_eq!(battle.open(), n == 1, "确认顺序 {order:?}，第 {} 条", n + 1);
        }
    }
    Ok(())
}

/// 1039 由甲席操纵，首个命中框只向乙席提交一次 13。受体控制者按 17 本地建立拘束。
#[test]
fn rebirth_zealot_sister_contact() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(6001, 1, 36)?;
    let (_, _, mut peer, _) = placement_fixture(6001, 1, 36)?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x - 150, y, 0])?;
    let mut other = actor(&pvf, 22, [x + 20, y, 0])?;
    other
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    other.runtime.attributes.set_base("[hp max]", 1_000_000)?;
    other.runtime.assign_hp(1_000_000, true);
    for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
        b.install_control(seat, Some(group), 3000);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 3000);
        m.right = true;
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()), 3000)?;
    }
    let mut hits = 0;
    for now in (3000..=4500).step_by(20) {
        other.update(now, &Default::default(), Some(map))?;
        host.update(&mut local, map, now, &[&other])?;
        for p in std::mem::take(&mut host.hits) {
            assert_eq!(p.target, [0x111, 22]);
            assert!(!p.stuck);
            assert_eq!(
                peer.receive_native_contact(11, &p, &mut other, map, now)?,
                Some(true)
            );
            assert_eq!(
                peer.receive_native_contact(11, &p, &mut other, map, now)?,
                Some(false)
            );
            hits += 1;
        }
        let state = host.monsters[0].state_packet();
        if state.state == 17 {
            assert_eq!(hits, 1);
            assert!(peer.receive_object(11, ObjectMessage::State(state.clone()), map)?);
            assert!(!peer.receive_object(11, ObjectMessage::State(state), map)?);
            peer.update(&mut other, map, now, &[&local])?;
            let hold = peer.monster_hold([0x111, 22]).context("缺少姐妹拘束")?;
            if other
                .runtime
                .update_body_hold(Some(hold), map, true, false, None)
            {
                other.apply_notifications(None)?;
            }
            assert_eq!(other.runtime.action.state, CharacterState::Down);
            return Ok(());
        }
    }
    anyhow::bail!("姐妹实际命中框未触发抓取，命中 {hits}")
}
