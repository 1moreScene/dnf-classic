//! 炼狱 3401 的实际出生行，经两个控制席分别推进命中和创建。
use super::purgatory::{fixture, maps};
use super::*;
use crate::character::active_status::ActiveStatus;

/// 8379F0 和 8386F0 分别检查模式转移与出血目标切换；同一身份恢复后不反复切换倍率。
#[test]
fn purgatory_zombie_target() -> Result<()> {
    let (pvf, room, mut b, group) = fixture(3401, 1, 32)?;
    b.install_control(11, Some(group), 0);
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 210);
    m.set_master(Some(11), 0);
    let [x, y, _] = m.position();
    let mut local = actor(pvf, 11, [x + 40, y, 0])?;
    let distant = actor(pvf, 22, [x + 80, y, 0])?;
    let initial = m.data.attack_kinds[1].parameters[0];
    m.zombie_mode(0)?;
    assert_eq!(m.native_ai_mode.mode, 13);
    local
        .runtime
        .set_active_status(ActiveStatus::Bleeding, 1, 5000, &[1], Default::default())?;
    m.assign_ai_target(Some(crate::action::Key::Character([0x111, 11])), 1, false);
    m.zombie_mode(1)?;
    assert_eq!(m.native_ai_mode.mode, 4);
    m.take_speech(|| 99);
    b.update(&mut local, &room.collision, 1, &[&distant])?;
    let m = &mut b.monsters[0];
    assert_eq!(m.native_multipliers.get(&11), Some(&1.3));
    assert_eq!(m.condition_chance(1, initial), initial * 1.3);
    // 8387D8 调 501530，百分位上界不包含 15。
    assert!(m.take_speech(|| 14).is_some());
    assert!(
        m.objects
            .effects
            .iter()
            .any(|e| e.path.ends_with("/command.ani"))
    );
    local
        .runtime
        .remove_active_status(ActiveStatus::Bleeding, false)?;
    b.update(&mut local, &room.collision, 2, &[&distant])?;
    let m = &mut b.monsters[0];
    assert_eq!(m.condition_chance(1, initial), initial * 1.3);
    assert!(m.take_speech(|| 99).is_none());
    m.assign_ai_target(None, 3, false);
    m.zombie_mode(3)?;
    assert_eq!(m.native_ai_mode.mode, 13);
    b.update(&mut local, &room.collision, 3, &[&distant])?;
    let m = &mut b.monsters[0];
    assert_eq!(m.condition_chance(1, initial), initial * 1.3);
    m.assign_ai_target(Some(crate::action::Key::Character([0x111, 22])), 4, false);
    b.update(&mut local, &room.collision, 4, &[&distant])?;
    let m = &b.monsters[0];
    assert!((m.native_multipliers.get(&11).copied().unwrap_or(1.) - 1.).abs() < 1e-6);
    assert!((m.condition_chance(1, initial) - initial).abs() < 1e-6);
    Ok(())
}

/// 原槽一的抓取接触、受体状态九、每轮 13 和退出 18 在不同控制席运行。
#[test]
fn purgatory_zombie_bite() -> Result<()> {
    for (row, id, shake, count) in [(1, 210, false, 4), (0, 211, false, 5), (0, 211, true, 1)] {
        let (pvf, room, mut host, group) = fixture(3401, row, 32)?;
        let mut peer = Battle::load(pvf, maps(), &room, false, 0)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let map = &room.collision;
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(pvf, 11, [x - 200, y, 0])?;
        let mut victim = actor(pvf, 22, [x + 30, y, 0])?;
        victim
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        victim.runtime.attributes.set_base("[hp max]", 1000000)?;
        victim.runtime.assign_hp(1000000, true);
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            assert_eq!(m.info.monster_index, id);
            m.set_master(Some(11), 0);
            m.right = true;
            m.probe_attack(1, 0)?;
        }
        let mut hits = 0;
        let mut states = vec![];
        for now in (0..16000).step_by(10) {
            victim.update(now, &Default::default(), Some(map))?;
            let before = victim.runtime.hp.value;
            host.update(&mut local, map, now, &[&victim])?;
            assert_eq!(victim.runtime.hp.value, before);
            for p in std::mem::take(&mut host.hits) {
                assert_eq!(p.target, [0x111, 22]);
                assert!(!p.stuck);
                assert_eq!(
                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                    Some(true),
                    "{id} {now} {p:?}"
                );
                assert_eq!(
                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                    Some(false)
                );
                if hits > 0 {
                    assert_eq!(p.contact_remaining[2..], [0; 3]);
                    assert!(victim.runtime.hp.value < before);
                }
                hits += 1;
            }
            let s = host.monsters[0].state_packet();
            if matches!(s.state, 17 | 18) && states.last() != Some(&s.state) {
                states.push(s.state);
                assert!(peer.receive_object(11, ObjectMessage::State(s.clone()), map)?);
                assert!(!peer.receive_object(11, ObjectMessage::State(s), map)?);
            }
            peer.update(&mut victim, map, now, &[&local])?;
            let hold = peer.monster_hold([0x111, 22]);
            if victim
                .runtime
                .update_body_hold(hold, map, hold.is_some(), false, None)
            {
                victim.apply_notifications(None)?;
            }
            let m = &peer.monsters[0];
            if let Some(h) = hold {
                assert_eq!(victim.runtime.action.state, CharacterState::Down);
                assert!(m.blocks_status_install());
                assert_eq!(victim.runtime.hit_damage_type(), 1);
                assert!(!victim.runtime.damage_box_active());
                assert!(!crate::character::grab::Grab::eligible(&victim.runtime));
                if !shake {
                    assert_eq!(m.position(), [h.origin[0] - 40, h.origin[1] + 1, 0]);
                }
                let atk = &m.attack_body().frame_attacks[&0];
                assert!(atk.blood && atk.damage_bonus == -50);
                assert_eq!(atk.active_status[0].status, ActiveStatus::Bleeding as i32);
                if shake {
                    victim.runtime.resources.statuses.shake();
                }
            } else if states.last() == Some(&18) {
                assert_eq!(victim.runtime.action.state, CharacterState::Damage);
                assert!(!m.blocks_status_install());
                assert!(victim.runtime.damage_box_active());
                assert!(m.attack_motion.axes.is_none());
                break;
            }
        }
        assert_eq!(states, [17, 18], "MOB {id}, {hits} hits");
        assert_eq!(hits, 1 + count, "MOB {id} shake {shake}");
    }
    Ok(())
}

/// 0Eh、30004 PTL、控制席 13 和受体席 30005 的完整回放，校验双方均只有一份附层。
#[test]
fn purgatory_zombie_eye() -> Result<()> {
    for right in [true, false] {
        let (pvf, room, mut host, group) = fixture(3401, 0, 32)?;
        let mut peer = Battle::load(pvf, maps(), &room, false, 0)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let map = &room.collision;
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(pvf, 11, [x + if right { -200 } else { 200 }, y, 0])?;
        let mut victim = actor(pvf, 22, [x + if right { 75 } else { -75 }, y, 0])?;
        victim
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        victim.runtime.attributes.set_base("[hp max]", 1000000)?;
        victim.runtime.assign_hp(1000000, true);
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            assert_eq!(m.info.monster_index, 211);
            m.set_master(Some(11), 0);
            m.right = right;
            m.probe_attack(2, 0)?;
        }
        let mut seen = [0; 4];
        for now in (0..3500).step_by(10) {
            victim.update(now, &Default::default(), Some(map))?;
            host.update(&mut local, map, now, &[&victim])?;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode == MONSTER_MESSAGE {
                    let seed = MonsterMessagePacket::decode_body(&msg.body)?;
                    assert_eq!(seed.command, 0xe);
                    assert!(peer.receive_monster_message(11, &seed, map, &mut victim, now)?);
                    assert!(!peer.receive_monster_message(11, &seed, map, &mut victim, now)?);
                    for m in [&host.monsters[0], &peer.monsters[0]] {
                        assert_eq!(
                            m.attached.iter().map(|a| a.0.layer).collect::<Vec<_>>(),
                            [1, 3]
                        );
                    }
                    seen[0] += 1;
                } else if msg.opcode == CREATE_PASSIVE_OBJECT {
                    let p = PassiveObjectPacket::decode_particle(&msg.body)?;
                    assert_eq!((p.index, p.parameter), (30004, 99));
                    assert_eq!(host.monsters[0].animation.frame, Some(6));
                    let mut bad = p.clone();
                    bad.parameter += 1;
                    assert!(!peer.receive_native_throw(11, &bad, map, now)?);
                    assert!(peer.receive_native_throw(11, &p, map, now)?);
                    assert!(!peer.receive_native_throw(11, &p, map, now)?);
                    for m in [&host.monsters[0], &peer.monsters[0]] {
                        let o = m.objects.instances.last().unwrap();
                        assert_eq!(o.position(), [x + if right { 40 } else { -30 }, y, 50]);
                        assert_eq!(o.attack.as_ref().unwrap().damage, 99.);
                        assert_eq!(o.attached.len(), 1);
                        assert_eq!(o.attached[0].layer, 1);
                    }
                    seen[1] += 1;
                }
            }
            for p in std::mem::take(&mut host.hits) {
                let before = victim.runtime.hp.value;
                assert!(!p.stuck);
                assert_eq!(
                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                    Some(true)
                );
                assert_eq!(
                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                    Some(false)
                );
                assert!(victim.runtime.hp.value < before);
                seen[2] += 1;
            }
            peer.update(&mut victim, map, now, &[&local])?;
            for msg in std::mem::take(&mut peer.summons.contact_creations) {
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!((p.index, p.parameter), (30005, 0));
                let mut bad = p.clone();
                bad.position[1] += 1;
                assert!(!host.receive_laser(22, &bad, map, now)?);
                assert!(host.receive_laser(22, &p, map, now)?);
                assert!(!host.receive_laser(22, &p, map, now)?);
                for m in [&host.monsters[0], &peer.monsters[0]] {
                    let o = m.objects.instances.last().unwrap();
                    let a = o.attack.as_ref().unwrap();
                    assert_eq!(a.damage, 0.);
                    assert_eq!(a.active_status[0].status, ActiveStatus::Blind as i32);
                    assert_eq!(a.active_status[0].parameters, [50, 10]);
                    assert_eq!(o.attached.len(), 1);
                    assert_eq!(o.attached[0].layer, 1);
                }
                seen[3] += 1;
            }
            if seen[3] > 0 {
                for b in [&mut host, &mut peer] {
                    b.monsters[0].switch(State::Damage, now)?;
                    assert!(b.monsters[0].attached.is_empty());
                }
                break;
            }
        }
        assert_eq!(seen, [1, 1, 1, 1], "right={right}");
    }
    Ok(())
}

/// 838200 在 4FAF50 返回的同一帧检查 HP，不能额外重启一次 Bite 或等待下一帧。
#[test]
fn purgatory_zombie_lethal() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture(3401, 1, 32)?;
    battle.install_control(11, None, 0);
    let map = &room.collision;
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut victim = actor(pvf, 11, [x + 30, y, 0])?;
    victim
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    victim.runtime.assign_hp(1, true);
    m.right = true;
    m.probe_attack(1, 0)?;
    assert!(m.try_bite(map, &mut victim, 0)?);
    for now in (0..10000).step_by(10) {
        battle.update(&mut victim, map, now, &[])?;
        let hold = battle.monster_hold([0x111, 11]);
        if victim.runtime.hp.value <= 0 {
            assert!(hold.is_none());
            assert_eq!(battle.monsters[0].state_packet().state, 18);
            assert!(!battle.monsters[0].blocks_status_install());
            victim.runtime.follow_suspension(hold);
            assert!(!victim.runtime.suspension_protected());
            return Ok(());
        }
        if victim
            .runtime
            .update_body_hold(hold, map, hold.is_some(), false, None)
        {
            victim.apply_notifications(None)?;
        }
    }
    anyhow::bail!("咬击没有命中仅剩一点生命的受体")
}
