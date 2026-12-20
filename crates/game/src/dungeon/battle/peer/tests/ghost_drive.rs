//! 20023 的普戾蒙追击沿用怪物的公共倒地和睡眠处理。
use super::*;
use crate::character::active_status::{ActiveStatus, ActiveStatusSource};

/// 使用六级噬灵鬼斩的睡眠等级和时长，固定状态抽签，保留原 ATK 的击退、浮空和停顿。
#[test]
fn ghost_drive_bremen_landing() -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let (_, _, mut normal, _) = fixture()?;
    normal.install_control(11, Some(group), 0);
    let mut other = actor(&pvf, 11, [180, 60, 0])?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let mut remote = actor(&pvf, 22, [170, 60, 0])?;
    let map = &room.collision;
    let mut attack = AttackInfo::from_script(
        &pvf.read("passiveobject/character/swordman/attackinfo/hardattackchargeafterbremen.atk")?,
    )?;
    assert_eq!((attack.push_aside, attack.lift_up), (300, 200));
    let slot = &mut attack.active_status[0];
    assert_eq!(slot.status, ActiveStatus::Sleep as i32);
    slot.probability = 100.;
    slot.level = 41;
    slot.duration = 4667;
    // 两次攻击只改变睡眠是否抽中。受击高度和水平速度的随机时钟必须一致。
    let baseline = &mut normal.monsters[0];
    baseline.reaction.runtime.clock = || 1000;
    let mut missed = attack.clone();
    missed.active_status[0].probability = 0.;
    baseline.attack_statuses(&mut other.runtime, &missed, [0x111, 11], None, 0)?;
    baseline.apply_damage(1, Some(11), &missed, MovementDirection::Left, 0, 0)?;
    assert!(baseline.status_kinds().is_empty());
    let m = &mut host.monsters[0];
    m.reaction.runtime.clock = || 1000;
    let start = m.position()[0];
    let source = ActiveStatusSource::character(&local.runtime)?;
    m.attack_statuses(&mut local.runtime, &attack, [0x111, 11], None, 0)?;
    m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
    assert_eq!(m.status_kinds(), [ActiveStatus::Sleep]);
    let status = m.statuses.as_ref().unwrap().outgoing[0].clone();
    assert!(peer.receive_monster_status(&pvf, 11, &status, source, 0)?);
    let mut landed = None;
    let mut lifted = false;
    let mut recovered = false;
    let duration = i32::from(status.duration);
    for now in (0..=duration + 2000).step_by(16) {
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?
                        .unwrap();
                assert!(peer.receive_object(11, packet, map)?);
            }
        }
        let (a, b) = (&host.monsters[0], &peer.monsters[0]);
        let pos = a.position();
        if landed.is_none() {
            normal.update(&mut other, map, now, &[&remote])?;
            assert_eq!(
                a.position, normal.monsters[0].position,
                "different trajectories at {now}"
            );
        }
        lifted |= pos[2] > 0;
        assert_eq!(a.state, b.state, "{now}");
        if a.status_kinds().contains(&ActiveStatus::Sleep) {
            assert_eq!(a.state, State::Damage);
            if a.damage_phase() == Some(crate::character::state::DamagePhase::Recovery) {
                assert_eq!(pos[2], 0);
                assert_eq!(a.reaction.axes.unwrap()[0].velocity, 0.);
                assert_eq!(pos, *landed.get_or_insert(pos), "{now}");
                assert_eq!(b.reaction.arguments, a.reaction.arguments);
            }
            if now >= 1000 {
                assert!(
                    landed.is_some(),
                    "sleeping, still moving at {now} ms: {start} -> {pos:?}"
                );
            }
        } else if a.state != State::Damage {
            recovered = true;
            break;
        }
    }
    assert!(
        lifted && recovered,
        "lifted {lifted}, recovered {recovered}, duration {duration}ms, landed {landed:?}, last {:?}, status {:?}",
        host.monsters[0].state,
        host.monsters[0].status_kinds()
    );
    assert!(landed.unwrap()[0] > start);
    eprintln!("Bremen start {start}, landing {landed:?}, duration {duration}");
    Ok(())
}

/// 4C01BC 的旧睡眠、526D53 的超过 200 毫秒和重施后的新槽分别计时。
#[test]
fn ghost_drive_sleep_wake_order() -> Result<()> {
    let (pvf, _, mut host, group) = fixture()?;
    host.install_control(11, Some(group), 0);
    let mut p = actor(&pvf, 11, [180, 60, 0])?;
    let m = &mut host.monsters[0];
    let source = ActiveStatusSource::character(&p.runtime)?;
    let slot = crate::attack::AttackActiveStatus {
        status: ActiveStatus::Sleep as i32,
        probability: 100.,
        level: 41,
        duration: 4667,
        ..Default::default()
    };
    m.equipment_status(&pvf, 11, slot.clone(), source, 0, 3)?
        .unwrap();
    m.advance_equipment(0, true)?;
    m.advance_sleep(0)?;
    assert_eq!(m.reaction.arguments, [4, 2, 0, 0, 0]);
    m.advance_equipment(16, true)?;
    let mut hit = AttackInfo {
        damage_reaction: 0,
        ..Default::default()
    };
    for now in [216, 217] {
        m.advance_equipment(now, true)?;
        m.attack_statuses(&mut p.runtime, &hit, [0x111, 11], None, now)?;
        assert_eq!(m.status_kinds(), [ActiveStatus::Sleep]);
        m.sleep_after_hit(true, now)?;
        assert_eq!(m.status_kinds().contains(&ActiveStatus::Sleep), now == 216);
    }
    m.equipment_status(&pvf, 11, slot.clone(), source, 220, 3)?
        .unwrap();
    hit.damage_reaction = 2;
    hit.active_status[0] = slot;
    m.attack_statuses(&mut p.runtime, &hit, [0x111, 11], None, 230)?;
    m.sleep_after_hit(true, 230)?;
    let packets = &m.statuses.as_ref().unwrap().outgoing;
    assert_eq!(packets.len(), 3);
    assert_eq!(packets[1].level, 0);
    assert!(packets[2].level > 0);
    assert_eq!(m.status_kinds(), [ActiveStatus::Sleep]);
    Ok(())
}
