//! 从攻击异常槽到受击、眩晕和解除，检查控制端与观察端共用的怪物动作。
use super::*;
use crate::character::{
    active_status::{ActiveStatus::Stun, ActiveStatusSource},
    state::DamagePhase,
};

/// 同一份 ATK 仅固定眩晕抽签。落地之前与未附加眩晕的轨迹逐帧一致，之后原地进入 9。
#[test]
fn monster_stun_landing_peer() -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let (_, _, mut baseline, _) = fixture()?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    baseline.install_control(11, Some(group), 0);
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let mut other = actor(&pvf, 11, [180, 60, 0])?;
    let mut remote = actor(&pvf, 22, [170, 60, 0])?;
    let map = &room.collision;
    let mut attack = AttackInfo::from_script(
        &pvf.read("passiveobject/monster/goblin/attackinfo/bombsub_stun.atk")?,
    )?;
    assert_eq!(attack.active_status[0].status, Stun as i32);
    let source = ActiveStatusSource::character(&local.runtime)?;
    for (battle, player, chance) in [
        (&mut host, &mut local, 100.),
        (&mut baseline, &mut other, 0.),
    ] {
        let m = &mut battle.monsters[0];
        m.reaction.runtime.clock = || 1000;
        attack.active_status[0].probability = chance;
        m.attack_statuses(&mut player.runtime, &attack, [0x111, 11], None, 0)?;
        m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
    }
    let status = host.monsters[0]
        .statuses
        .as_mut()
        .unwrap()
        .outgoing
        .pop()
        .context("缺少眩晕通知")?;
    let status = ActiveStatusPacket::decode_body(&status.message()?.body)?;
    assert!(peer.receive_monster_status(&pvf, 11, &status, source, 0)?);
    let duration = i32::from(status.duration);
    let start = host.monsters[0].position();
    let mut landed = None;
    let mut held = None;
    let mut airborne = false;
    let mut states = Vec::new();
    for now in (0..=duration + 3000).step_by(16) {
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                if let ObjectMessage::State(p) = &packet {
                    states.push(p.state);
                    if p.state == 9 {
                        assert!(p.arguments.is_empty());
                    }
                }
                assert!(peer.receive_object(11, packet, map)?);
            }
        }
        let (a, b) = (&host.monsters[0], &peer.monsters[0]);
        assert_eq!(a.state, b.state, "{now}");
        if landed.is_none() {
            baseline.update(&mut other, map, now, &[&remote])?;
            let normal = &baseline.monsters[0];
            assert_eq!(a.position, normal.position, "击退轨迹 {now}");
            assert_eq!(a.damage_phase(), normal.damage_phase(), "落地阶段 {now}");
        }
        if a.state == State::Damage {
            airborne |= a.position()[2] > 0;
            if a.damage_phase() == Some(DamagePhase::Recovery) {
                assert_eq!(a.position()[2], 0);
                assert_eq!(a.position(), *landed.get_or_insert(a.position()));
            }
        } else if a.state == State::Held {
            held.get_or_insert(now);
            for m in [a, b] {
                assert_eq!(Some(m.position()), landed);
                assert!(m.has_damage_box());
                assert!(m.reaction.axes.is_none());
                assert_eq!(m.walking_velocity, [0.; 2]);
                assert!(m.statuses.as_ref().unwrap().has(Stun));
            }
        } else {
            assert_eq!(a.state, State::Waiting);
            assert!(now - held.context("跳过眩晕")? >= duration);
            assert!(!a.stunned() && !b.stunned());
            break;
        }
    }
    assert!(airborne && landed.unwrap()[0] > start[0]);
    assert_eq!(states, [4, 4, 4, 9, 0]);
    Ok(())
}

/// 硬直及其停顿期间不消耗眩晕。眩晕中再受击仍可倒地，解除时不能留下固定姿态。
#[test]
fn monster_stun_knockback_and_rehit() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [180, 60, 0])?;
    let source = ActiveStatusSource::character(&p.runtime)?;
    let m = &mut battle.monsters[0];
    let slot = crate::attack::AttackActiveStatus {
        status: Stun as i32,
        level: 1,
        duration: 3000,
        ..Default::default()
    };
    assert!(
        m.monster_statuses(&p.runtime.resources.statuses)
            .set_monster(Stun, &slot, source, 0)?
    );
    let attack = AttackInfo {
        hit_scale: 1.,
        hit_integer: 90,
        hit_attack_type: 0,
        ..Default::default()
    };
    m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
    let end = attack.hit_integer + m.reaction.runtime.knockback_duration_ms;
    for now in [0, 90, end - 1, end] {
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.state == State::Held, now == end);
        let states = m.statuses.as_ref().unwrap();
        assert!(states.has(Stun));
        assert_eq!(states.get(Stun).elapsed(None), 0);
    }
    // 等状态 9 已实际启动计时，再追加一次带命中停顿的浮空攻击。
    let resumed = end + 16;
    battle.update(&mut p, &room.collision, resumed, &[])?;
    let m = &mut battle.monsters[0];
    m.apply_damage(
        1,
        Some(11),
        &AttackInfo {
            damage_reaction: 2,
            lift_up: 300,
            push_aside: 300,
            ..attack
        },
        MovementDirection::Left,
        0,
        resumed,
    )?;
    assert_eq!(m.state, State::Damage);
    for now in (resumed + 16..=resumed + slot.duration).step_by(16) {
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &mut battle.monsters[0];
        assert_eq!(
            m.statuses.as_ref().unwrap().get(Stun).elapsed(None),
            now - resumed
        );
        if m.state == State::Held {
            assert!(m.statuses.as_mut().unwrap().set_monster(
                Stun,
                &Default::default(),
                source,
                now
            )?);
            battle.update(&mut p, &room.collision, now + 16, &[])?;
            assert_ne!(battle.monsters[0].state, State::Held);
            return Ok(());
        }
    }
    anyhow::bail!("二次倒地后未恢复眩晕")
}

/// 未触发受击动作时立即中止自主移动。仅保留下落，眩晕解除不能提前释放重叠的拘束。
#[test]
fn monster_stun_airborne_and_hold() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [180, 60, 0])?;
    let source = ActiveStatusSource::character(&p.runtime)?;
    let m = &mut battle.monsters[0];
    m.switch(State::Moving, 0)?;
    let start = m.position;
    m.walking_velocity = [100., 25.];
    m.position[2] = 40.;
    m.act_vertical = Some(300.);
    let slot = crate::attack::AttackActiveStatus {
        status: Stun as i32,
        level: 1,
        duration: 400,
        ..Default::default()
    };
    assert!(
        m.monster_statuses(&p.runtime.resources.statuses)
            .set_monster(Stun, &slot, source, 0)?
    );
    let mut height = m.position[2];
    for now in (0..=320).step_by(16) {
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.state, State::Held);
        assert_eq!(m.position[..2], start[..2]);
        assert_eq!(m.walking_velocity, [0.; 2]);
        assert!(m.position[2] <= height);
        height = m.position[2];
    }
    let m = &mut battle.monsters[0];
    assert_eq!(m.position, start);
    m.touch_column(320, false, true, false, false);
    battle.update(&mut p, &room.collision, 432, &[])?;
    let m = &mut battle.monsters[0];
    assert!(!m.stunned());
    assert_eq!(m.state, State::Held);
    m.sync_hold(920, true)?;
    assert_eq!(m.state, State::Waiting);
    Ok(())
}

/// 倒地途中才附加的短眩晕仍应等到恢复帧结束。骑士不能抢先发出起身冲击波。
#[test]
fn monster_stun_during_fall() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(4802, 0, 53)?;
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [550, 260, 0])?;
    p.runtime.hit_enabled = false;
    let m = &mut battle.monsters[0];
    assert_eq!(m.info.monster_index, 50066);
    m.set_master(Some(11), 0);
    let start = super::monster_audit::awaken_knight(m)?;
    m.enter_reaction(State::Damage, vec![4, 0, 0, 300, 100], start)?;
    let slot = crate::attack::AttackActiveStatus {
        status: Stun as i32,
        level: 1,
        duration: 100,
        ..Default::default()
    };
    let source = ActiveStatusSource::character(&p.runtime)?;
    let mut held = None;
    for now in (start + 20..=start + 6000).step_by(20) {
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &mut battle.monsters[0];
        if now == start + 20 {
            assert!(m.position()[2] > 0);
            assert!(
                m.monster_statuses(&p.runtime.resources.statuses)
                    .set_monster(Stun, &slot, source, now)?
            );
        }
        assert!(
            !m.objects
                .instances
                .iter()
                .any(|o| o.definition.index == 30022)
        );
        if m.state == State::Held {
            assert_eq!(m.position()[2], 0);
            assert!(now - start > slot.duration);
            held.get_or_insert(now);
        } else if let Some(at) = held {
            assert!(now - at >= slot.duration);
            assert!(!m.stunned());
            return Ok(());
        } else {
            assert_eq!(m.state, State::Damage);
        }
    }
    anyhow::bail!("倒地途中附加眩晕后未恢复")
}
