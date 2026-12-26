//! 神殿外围的两个领主、信徒和黎明传道师。使用实际的地图摆放和原 MOB。
use super::*;

/// 以实际距离切过光环边界，检查计时和失去施法者后的结束动作。
#[test]
fn temple_aura() -> Result<()> {
    let (_, _, mut b, _) = bosses()?;
    for (m, x) in b.monsters.iter_mut().zip([480., 481., 780., 781.]) {
        m.position = [x, 220., 0.];
    }
    b.advance_zealot_auras(0)?;
    assert!(
        b.monsters[0]
            .zealot_layers()
            .next()
            .unwrap()
            .0
            .ends_with("battleauramaster.ani")
    );
    assert!(!b.monsters[1].native.battle_aura);
    assert!(b.monsters[2].native.battle_aura);
    assert!(!b.monsters[3].native.battle_aura);
    assert!(
        b.monsters[2]
            .zealot_layers()
            .next()
            .unwrap()
            .0
            .ends_with("battleauraminions.ani")
    );
    // 两个同级信徒只改变与光环的距离，控制端的 HP 恢复应有差异。
    for m in &mut b.monsters[2..] {
        m.hp = m.max_hp() / 2;
        m.advance_resources(0, true)?;
        m.advance_resources(10000, true)?;
    }
    let healed = |m: &Monster| m.hp - m.max_hp() / 2;
    assert!(healed(&b.monsters[2]) > healed(&b.monsters[3]));
    b.monsters[2].position[0] = 781.;
    b.monsters[3].position[0] = 780.;
    b.advance_zealot_auras(499)?;
    assert!(!b.monsters[3].native.battle_aura);
    b.advance_zealot_auras(500)?;
    assert!(
        b.monsters[2]
            .zealot_layers()
            .next()
            .unwrap()
            .0
            .ends_with("battleauraminione.ani")
    );
    assert!(b.monsters[3].native.battle_aura);
    b.advance_zealot_auras(2500)?;
    assert!(!b.monsters[2].native.battle_aura);
    b.monsters[0].acknowledged = true;
    b.advance_zealot_auras(2501)?;
    assert!(
        b.monsters[3]
            .zealot_layers()
            .next()
            .unwrap()
            .0
            .ends_with("battleauraminione.ani")
    );
    b.advance_zealot_auras(4500)?;
    assert!(!b.monsters[3].native.battle_aura);
    Ok(())
}

/// 3025 没有载具，单独把两台 270 放到神官面前，区别跟随低血量和维修登记顺序。
#[test]
fn temple_repair() -> Result<()> {
    let (pvf, room, mut host, _) = placement_fixture(3025, 4, 30)?;
    let mut player = actor(&pvf, 11, [500, 300, 0])?;
    let mut info = host.monsters[0].info.clone();
    info.monster_index = 270;
    info.is_box_monster = 1;
    for x in [600, 540] {
        info.monster_unique_id += 1;
        host.release_box_monster(&pvf, &room, info.clone(), [x, 300, 0], 0)?;
    }
    host.install_control(11, None, 0);
    host.monsters[0].position = [500., 300., 0.];
    let first = host.monsters[1].identity();
    let second = host.monsters[2].identity();
    for m in &mut host.monsters {
        m.next_attack = i32::MAX;
    }
    host.monsters[1].hp = host.monsters[1].max_hp() / 5;
    host.monsters[2].hp = host.monsters[2].max_hp() / 10;
    for now in [0, 6666, 7000] {
        player.runtime.resources.now_ms = now;
        host.update(&mut player, &room.collision, now, &[])?;
        if now == 6666 {
            assert_eq!(host.monsters[0].native.follow, Some(second));
            assert!(!matches!(host.monsters[0].state, State::Ritual(_)));
            for (m, x) in host.monsters.iter_mut().zip([500., 600., 540.]) {
                m.position = [x, 300., 0.];
            }
        }
    }
    assert_eq!(host.monsters[0].state, State::Ritual(Ritual::Repair(first)));
    host.resolve_zealots(&pvf, &room.collision, &mut player, 7000)?;
    assert_eq!(host.monsters[1].sync.delayed.len(), 1);
    assert!(host.monsters[2].sync.delayed.is_empty());
    Ok(())
}

/// 黎明之传道师只在第二列变为零时挂接。受击层独立重播，控制端和目标类型均通过才进入异常判定。
#[test]
fn temple_chilling() -> Result<()> {
    let (pvf, _, mut battle, _) = placement_fixture(3025, 5, 32)?;
    let player = actor(&pvf, 11, [480, 220, 0])?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 50009);
    m.apply_condition([2, 1]);
    assert!(!m.chilling());
    m.apply_condition([2, 0]);
    assert!(m.chilling());
    let count = m.native.sounds.len();
    m.apply_condition([0, 0]);
    m.apply_condition([2, 1]);
    assert_eq!(m.native.sounds.len(), count);
    assert!(m.chilling());
    battle.advance_zealot_auras(0)?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.zealot_layers().count(), 1);
    assert!(
        m.chilling_contact(1, false, Some(0x111), &player)?
            .is_none()
    );
    assert_eq!(m.zealot_layers().count(), 2);
    assert!(m.chilling_contact(2, true, None, &player)?.is_none());
    let slot = m.chilling_contact(3, true, Some(0x111), &player)?.unwrap();
    assert_eq!((slot.status, slot.level, slot.probability), (1, 7, 7.));
    m.hp = 0;
    battle.advance_zealot_auras(4)?;
    assert!(!battle.monsters[0].chilling());
    assert_eq!(
        battle.monsters[0].native.sound_groups.last(),
        Some(&(170, None))
    );
    Ok(())
}

/// 原始状态 0A、15h 召唤阵、16h 精灵、17h 回收。校验动画结束边界和换号重投。
#[test]
fn temple_summon() -> Result<()> {
    let (pvf, room, mut host, mut peer) = bosses()?;
    let map = &room.collision;
    let mut a = actor(&pvf, 11, [480, 220, 0])?;
    for (i, index, element) in [(0, 602, 3), (1, 603, 4)] {
        let now = 1000 + i as i32 * 10000;
        let m = &mut host.monsters[i];
        m.switch(State::Ritual(Ritual::Summon), now)?;
        assert!(m.praying());
        let caster = m.identity();
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        m.switch(State::Waiting, now + 1000)?;
        let end = m.state_packet();
        host.resolve_zealots(&pvf, map, &mut a, now + 1000)?;
        let begin = now + 1000;
        host.resolve_act_summons(&pvf, map, &mut a, begin)?;
        assert_eq!(host.monster_circles().len(), 1);
        let circle = &host.monster_circles()[0];
        assert_eq!(circle.layers.len(), 1);
        let (path, clock) = &circle.layers[0];
        let path = *path;
        assert!(path.ends_with(if element == 3 {
            "darkanimation/summon.ani"
        } else {
            "lightanimation/summon.ani"
        }));
        let finish = begin + clock.clip.duration_ms();
        let mut out = vec![];
        host.collect_peer([0x111, 11], [2, 1], begin, &mut out)?;
        let messages = transfer(0, out)?;
        assert!(!messages.iter().any(|p| p.opcode == SUMMON_MONSTER));
        let raw = messages
            .iter()
            .find(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            .unwrap();
        let c = dnf_protocol::peer::StationaryObjectPacket::<10>::decode_body(&raw.body)?;
        assert_eq!(c.data[0], element);
        assert_eq!(c.index, 48024);
        assert_eq!(c.position[2], 0);
        let mut bad = c.clone();
        bad.data[0] = 0;
        assert!(!peer.receive_native_monster_circle(&pvf, 11, &bad, begin)?);
        if i == 0 {
            assert!(peer.receive_object(11, ObjectMessage::State(end.clone()), map)?);
        }
        assert!(peer.receive_native_monster_circle(&pvf, 11, &c, begin)?);
        if i == 1 {
            assert!(peer.receive_object(11, ObjectMessage::State(end), map)?);
        }
        bad = c.clone();
        bad.identity[1] += 100;
        assert!(!peer.receive_native_monster_circle(&pvf, 11, &bad, begin)?);
        assert_eq!(peer.monster_circles()[0].layers[0].0, path);
        host.resolve_act_summons(&pvf, map, &mut a, finish - 1)?;
        assert_eq!(host.monsters.len(), 4 + i);
        host.resolve_act_summons(&pvf, map, &mut a, finish)?;
        assert!(host.monster_circles().is_empty());
        let mut out = vec![];
        host.collect_peer([0x111, 11], [2, 1], finish, &mut out)?;
        let messages = transfer(0, out)?;
        let packets = messages
            .iter()
            .filter(|p| p.opcode == SUMMON_MONSTER)
            .collect::<Vec<_>>();
        assert_eq!(packets.len(), 1);
        let mut p = SummonPacket::decode_body(&packets[0].body)?;
        assert_eq!(p.source, caster);
        assert_eq!(p.inherited, host.monsters[i].inheritance());
        assert_eq!(p.monsters.len(), 1);
        let row = &p.monsters[0];
        assert_eq!((row.index, row.action, row.level), (index, 0, 32));
        assert_eq!(row.position, [c.position[0], c.position[1], 40]);
        assert!(row.data.is_empty());
        let mut bad = p.clone();
        bad.monsters[0].position[2] = 0;
        assert!(!peer.receive_summon(&pvf, map, &a, bad, finish)?);
        assert!(peer.receive_summon(&pvf, map, &a, p.clone(), finish)?);
        assert!(peer.remove_monster_circle(11, c.identity));
        assert_eq!(peer.monsters.last().unwrap().source(), Some(caster));
        p.monsters[0].identity[1] += 100;
        assert!(!peer.receive_summon(&pvf, map, &a, p, finish)?);
    }
    Ok(())
}

/// 在领主房保留所测摆放行的真实身份、等级与角色。
pub(super) fn bosses() -> Result<(Archive, Room, Battle, Battle)> {
    let (pvf, mut room, original, group) = placement_fixture(3022, 3, 30)?;
    room.monster_difficulty.dungeon_index = Some(21);
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(create) = &mut room.start.info else {
        unreachable!()
    };
    create.monsters = [
        (3, 265, 32, 3),
        (4, 266, 32, 3),
        (0, 260, 30, 0),
        (2, 260, 30, 0),
    ]
    .into_iter()
    .map(
        |(list_index, monster_index, monster_level, monster_type)| MapMonster {
            list_index,
            monster_index,
            monster_level,
            monster_type,
            monster_unique_id: 10000 + u16::from(list_index),
            ..original.monsters[0].info.clone()
        },
    )
    .collect();
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        for m in &mut b.monsters {
            m.set_master(Some(11), 0);
        }
    }
    Ok((pvf, room, host, peer))
}

/// 大祭司和大主教可先后对同一信徒施法。检查接收端从 05 的参数还原并且只结算一次。
#[test]
fn temple_assists() -> Result<()> {
    let (pvf, room, mut host, mut peer) = bosses()?;
    let mut a = actor(&pvf, 11, [480, 240, 0])?;
    let mut b = actor(&pvf, 22, [490, 240, 0])?;
    let id = host.monsters[2].identity();
    for (i, action) in [(1, Ritual::Berserk(id)), (0, Ritual::Barrier(id))] {
        let m = &mut host.monsters[i];
        for state in [State::Ritual(action), State::Waiting] {
            m.switch(state, 100)?;
            assert!(!m.praying());
            assert!(peer.receive_object(
                11,
                ObjectMessage::State(m.state_packet()),
                &room.collision
            )?);
        }
        host.resolve_zealots(&pvf, &room.collision, &mut a, 100)?;
        peer.resolve_zealots(&pvf, &room.collision, &mut b, 100)?;
        for scene in [&mut host, &mut peer] {
            let target = &mut scene.monsters[2];
            assert!(target.native.berserk);
            assert_eq!(target.native.barrier, if i == 1 { 0 } else { 5 });
            assert_eq!(
                target.zealot_color(),
                Some(if i == 1 {
                    [255, 0, 0, 50]
                } else {
                    [0, 0, 255, 50]
                })
            );
            target.switch(State::Attack(0), 100)?;
            assert!(target.native.armor);
            target.switch(State::Waiting, 100)?;
            assert!(!target.native.armor);
        }
    }
    let target = &mut host.monsters[2];
    target.last = Some(350);
    for count in (0..5).rev() {
        assert_ne!(target.zealot_color().unwrap()[3], 50);
        target.barrier_hit();
        assert_eq!(target.native.barrier, count);
    }
    assert_eq!(target.zealot_color(), Some([255, 0, 0, 50]));
    let m = &mut host.monsters[1];
    for now in [200, 300] {
        m.switch(State::Ritual(Ritual::Berserk(id)), now)?;
        m.switch(State::Damage, now)?;
    }
    assert!(m.ritual(10, &[1, id[0].into(), id[1].into()]).is_none());
    assert!(m.ritual(10, &[0]).is_some());
    Ok(())
}

/// 从满血、半血条件到实际召唤。施法者保留两只时不再派生，注销一只后只补最后一次。
#[test]
fn temple_natural_summons() -> Result<()> {
    for (boss, child) in [(265, 602), (266, 603)] {
        let (pvf, room, mut host, _) = bosses()?;
        host.monsters.retain(|m| m.info.monster_index == boss);
        host.install_control(11, None, 0);
        let map = &room.collision;
        let mut player = actor(&pvf, 11, host.monsters[0].position())?;
        player.runtime.damage.clock = || 0;
        player.runtime.damage.random.borrow_mut().seed = 219;
        player.runtime.hit_enabled = false;
        player.runtime.attack_enabled = false;
        let mut casts = 0;
        let mut last = false;
        let mut full = None;
        let mut released = false;
        let mut finished = None;
        for now in (0..=240000).step_by(20) {
            let m = &mut host.monsters[0];
            if now == 10000 {
                m.hp = m.max_hp() / 2;
            }
            player.runtime.physics.axes[0].position =
                m.position[0] + if m.right { 120. } else { -120. };
            player.runtime.physics.axes[1].position = m.position[1];
            player.runtime.resources.now_ms = now;
            host.update(&mut player, map, now, &[])?;
            host.resolve_zealots(&pvf, map, &mut player, now)?;
            host.resolve_act_summons(&pvf, map, &mut player, now)?;
            let m = &host.monsters[0];
            let praying = m.praying();
            if praying && !last {
                casts += 1;
            }
            last = praying;
            let id = m.identity();
            let mut active = host
                .monsters
                .iter_mut()
                .filter(|v| v.source() == Some(id) && !v.acknowledged && v.hp > 0)
                .collect::<Vec<_>>();
            assert!(active.iter().all(|m| m.info.monster_index == child));
            assert!(active.len() <= 2);
            if active.len() == 2 && !released {
                assert_eq!(casts, 2);
                if now - *full.get_or_insert(now) >= 20000 {
                    active[0].confirm_death()?;
                    released = true;
                }
            } else if active.len() == 2 && released {
                active[0].confirm_death()?;
                finished = Some(now);
            }
            if finished.is_some_and(|t| now - t >= 30000) {
                break;
            }
        }
        assert!(finished.is_some(), "{boss} 已发动 {casts} 次");
        assert_eq!(casts, 3);
    }
    Ok(())
}

/// 大主教的落雷以每个直接接触目标为单位，含判定边界和两席对各自 48012 实例的去重。
#[test]
fn temple_thunder() -> Result<()> {
    let (pvf, room, mut host, mut peer) = bosses()?;
    let mut a = actor(&pvf, 11, [480, 240, 0])?;
    let m = &mut host.monsters[1];
    m.roll_thunder([480, 240, 0], || panic!());
    m.switch(State::Attack(0), 0)?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), &room.collision)?);
    for roll in [0, 49, 50, 99] {
        m.roll_thunder([480 + roll, 240, 10], || roll as u32);
    }
    assert_eq!(m.native.markers, [[480, 240], [529, 240]]);
    host.resolve_zealots(&pvf, &room.collision, &mut a, 0)?;
    assert_eq!(host.monsters[1].objects.instances.len(), 2);
    for msg in host
        .summons
        .created
        .iter()
        .filter(|msg| msg.opcode == CREATE_PASSIVE_OBJECT)
    {
        let p = dnf_protocol::peer::StationaryObjectPacket::<24>::decode_body(&msg.body)?;
        assert_eq!(p.index, 48012);
        assert!(peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 0)?);
        assert!(!peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 0)?);
    }
    assert_eq!(peer.monsters[1].objects.instances.len(), 2);
    Ok(())
}
