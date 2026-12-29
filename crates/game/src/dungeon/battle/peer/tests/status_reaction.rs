//! 以同一只哥布林的受击轨迹区分立即固定和等待倒地。观察端只接收控制端的动作。
use super::*;
use crate::character::{
    active_status::{ActiveStatus, ActiveStatus::*, ActiveStatusSource},
    state::DamagePhase,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Moment {
    SameHit,
    Knockback,
    Airborne,
    Recovery,
}

const MOMENTS: [Moment; 4] = [
    Moment::SameHit,
    Moment::Knockback,
    Moment::Airborne,
    Moment::Recovery,
];

/// 同击走 ATK 异常槽，受击途中走装备附加。两条路径均把实际的 0E 送到观察端。
fn check_motion(kind: ActiveStatus, moment: Moment) -> Result<()> {
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let mut remote = actor(&pvf, 22, [170, 60, 0])?;
    let source = ActiveStatusSource::character(&local.runtime)?;
    let mut slot = kind.parameters(&local.runtime.resources.statuses.table, 41, MONSTER);
    slot.probability = 100.;
    slot.duration = 2200;
    let mut attack = AttackInfo {
        hit_scale: 1.,
        damage_reaction: if moment == Moment::Knockback { 1 } else { 2 },
        lift_up: 300,
        push_aside: 300,
        ..Default::default()
    };
    let m = &mut host.monsters[0];
    if moment == Moment::SameHit {
        attack.active_status[0] = slot.clone();
        m.attack_statuses(&mut local.runtime, &attack, [0x111, 11], None, 0)?;
    }
    m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
    let mut applied = None;
    let mut resting = None;
    let map = &room.collision;
    for now in (0..=10000).step_by(16) {
        let m = &mut host.monsters[0];
        if applied.is_none()
            && match moment {
                Moment::SameHit => true,
                Moment::Knockback => now >= 64 && matches!(m.state, State::Knockback(_)),
                Moment::Airborne => now >= 128 && m.position()[2] > 0,
                Moment::Recovery => m.damage_phase() == Some(DamagePhase::Recovery),
            }
        {
            let packet = if moment == Moment::SameHit {
                m.statuses.as_mut().unwrap().outgoing.pop()
            } else {
                m.equipment_status(&pvf, 11, slot.clone(), source, now, 3)?
            }
            .context("缺少异常通知")?;
            let packet = ActiveStatusPacket::decode_body(&packet.message()?.body)?;
            assert!(peer.receive_monster_status(&pvf, 11, &packet, source, now)?);
            applied = Some(m.position);
        }
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                if let ObjectMessage::State(p) = &packet
                    && p.state == 9
                {
                    assert!(p.arguments.is_empty());
                }
                assert!(peer.receive_object(11, packet, map)?);
            }
        }
        let Some(origin) = applied else { continue };
        let (a, b) = (&host.monsters[0], &peer.monsters[0]);
        assert_eq!(a.state, b.state, "{moment:?} {now}");
        if !a.statuses.as_ref().unwrap().has(kind) {
            assert!(resting.is_some(), "{moment:?} 未停稳");
            assert_ne!(a.state, State::Held);
            return Ok(());
        }
        if kind == Sleep {
            assert_ne!(a.state, State::Held);
            if a.damage_phase() != Some(DamagePhase::Recovery) {
                assert!(resting.is_none());
                continue;
            }
        } else {
            assert_eq!(a.position[..2], origin[..2], "{moment:?} {now}");
            assert_eq!(b.position(), a.position(), "{moment:?} 观察端 {now}");
            assert!(a.position[2] <= origin[2]);
            assert_eq!(a.state, State::Held);
            assert!(a.reaction.axes.is_none() && b.reaction.axes.is_none());
        }
        if a.position[2] == 0. {
            assert_eq!(a.position, *resting.get_or_insert(a.position));
            assert_eq!(b.position(), a.position());
            assert_eq!(a.walking_velocity, [0.; 2]);
        }
    }
    anyhow::bail!("{kind:?} {moment:?} 没有正常解除")
}

/// 冰冻和石化不允许继续消耗旧的水平击退。
#[test]
fn monster_freeze_motion() -> Result<()> {
    for when in MOMENTS {
        check_motion(Freeze, when)?;
    }
    Ok(())
}

/// 石化打断地面硬直和空中倒地，解除后不恢复旧受击轴。
#[test]
fn monster_stone_motion() -> Result<()> {
    for when in MOMENTS {
        check_motion(Stone, when)?;
    }
    Ok(())
}

/// 睡眠保留浮空和反弹，进入倒地恢复后原地等待。
#[test]
fn monster_sleep_motion() -> Result<()> {
    for when in MOMENTS {
        check_motion(Sleep, when)?;
    }
    Ok(())
}

/// 火属性解除冰冻后允许本次攻击重新击退。若仍有石化，不能复用旧速度或叠加新速度。
#[test]
fn monster_freeze_thaw_hit() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [180, 60, 0])?;
    let source = ActiveStatusSource::character(&p.runtime)?;
    let mut attack = AttackInfo {
        damage_reaction: 1,
        hit_scale: 1.,
        ..Default::default()
    };
    let m = &mut battle.monsters[0];
    m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
    battle.update(&mut p, &room.collision, 48, &[])?;
    let start = battle.monsters[0].position;
    for kind in [Freeze, Stone] {
        let slot = kind.parameters(&p.runtime.resources.statuses.table, 41, MONSTER);
        battle.monsters[0]
            .equipment_status(&pvf, 11, slot, source, 48, 3)?
            .context("未附加异常")?;
    }
    battle.update(&mut p, &room.collision, 64, &[])?;
    attack
        .elemental_properties
        .insert(dnf_pvf::attack::elemental_property("[fire element]"));
    let m = &mut battle.monsters[0];
    m.attack_statuses(&mut p.runtime, &attack, [0x111, 11], None, 64)?;
    assert_eq!(m.status_kinds(), [Stone]);
    m.apply_damage(1, Some(11), &attack, MovementDirection::Right, 0, 64)?;
    battle.update(&mut p, &room.collision, 96, &[])?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.state, State::Held);
    assert_eq!(m.position, start);
    assert!(m.reaction.axes.is_none());
    let states = m.statuses.as_mut().unwrap();
    assert!(states.set_monster(Stone, &Default::default(), source, 96)?);
    let slot = Freeze.parameters(&p.runtime.resources.statuses.table, 41, MONSTER);
    assert!(states.set_monster(Freeze, &slot, source, 96)?);
    m.attack_statuses(&mut p.runtime, &attack, [0x111, 11], None, 96)?;
    assert!(m.status_kinds().is_empty());
    m.apply_damage(1, Some(11), &attack, MovementDirection::Right, 0, 96)?;
    battle.update(&mut p, &room.collision, 128, &[])?;
    assert!(matches!(battle.monsters[0].state, State::Knockback(_)));
    assert!(battle.monsters[0].position[0] < start[0]);
    Ok(())
}
