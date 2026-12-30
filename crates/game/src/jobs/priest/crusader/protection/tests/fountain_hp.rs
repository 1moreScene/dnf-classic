//! 0Ch 在 4BE21D 之前发原请求。受体和观察席只能在赋值回调中拦截，不改传输正文。
use super::*;
use crate::character::{active_status::ActiveStatus, hp::HpOutput};
use dnf_protocol::peer::{HpDamagePacket, HpPacket};

/// 只读角色实际发出的 0Ch，其他 HP 事件保留在各自原有入口。
fn packets(p: &mut PlayerCharacter) -> Vec<HpPacket> {
    p.runtime
        .hp_outputs
        .drain(..)
        .filter_map(|e| match e {
            HpOutput::Synchronize(hp) => Some(hp),
            _ => None,
        })
        .collect()
}

/// 两个副本使用同一次施放的附加参数。角色原本剩两点，不依赖初始最大生命。
fn pair(a: &Archive) -> Result<(PlayerCharacter, PlayerCharacter)> {
    let mut own = actor(a, 11, true)?;
    let mut copy = actor(a, 11, false)?;
    let gift = take(&mut own, FOUNTAIN)?;
    for p in [&mut own, &mut copy] {
        p.runtime.assign_hp(2, true);
        gift.clone().apply(&mut p.runtime, 0)?;
        p.runtime.hp_outputs.clear();
    }
    Ok((own, copy))
}

/// 1 HP 和治疗都不能触发附加，已触发后的即时正请求仍服从 +34。换级后旧完成通知不能再消耗新父附加。
#[test]
fn priest_fountain_raw_hp_requests() -> Result<()> {
    let a = archive()?;
    for fatal in [0, -3] {
        let (mut own, mut copy) = pair(&a)?;
        let id = own.runtime.network_identity.unwrap();
        let prior = copy.runtime.fountain_instance().unwrap();
        let mut wrong = HpPacket {
            identity: [0x111, 12],
            requested: fatal,
            decrease: 2 - fatal,
        };
        assert!(copy.runtime.receive_hp(&wrong).is_err());
        assert_eq!(copy.runtime.hp.value, 2);
        let report = HpDamagePacket {
            attacker: [0x111, 13],
            target: id,
            hp: 1,
            damage: 1,
            applied: 1,
            contact_x_bits: 0,
            contact_remaining: [0; 5],
            critical: false,
            additional: 0,
            response: 0,
        };
        copy.runtime.record_damage_report(report)?;
        for hp in [1, 120, 1, 2] {
            assert!(own.runtime.request_hp(hp, true)?);
            let sent = packets(&mut own);
            assert_eq!(sent.len(), 1);
            copy.runtime.receive_hp(&sent[0])?;
            for p in [&own, &copy] {
                assert_eq!(p.runtime.hp.value, hp);
                assert!(!p.runtime.common_skills.awaiting_damage_landing());
            }
        }
        assert!(own.runtime.request_hp(fatal, false)?);
        wrong.identity = id;
        let sent = packets(&mut own);
        assert_eq!(sent, [wrong]);
        copy.runtime.receive_hp(&sent[0])?;
        copy.runtime.receive_hp(&sent[0])?;
        assert!(own.runtime.request_hp(120, true)?);
        let healing = packets(&mut own);
        assert_eq!(healing.len(), 1);
        assert_eq!((healing[0].requested, healing[0].decrease), (120, -119));
        copy.runtime.receive_hp(&healing[0])?;
        for p in [&own, &copy] {
            assert_eq!(p.runtime.hp.value, 1);
            assert!(!p.runtime.hp.dead);
            assert!(p.runtime.common_skills.awaiting_damage_landing());
        }
        assert_eq!(copy.runtime.fountain_instance(), Some(prior));
        let mut next = actor(&a, 12, true)?;
        next.install_skills(&a, &[[21, 5]])?;
        take(&mut next, FOUNTAIN)?.apply(&mut copy.runtime, 10)?;
        let renewed = copy.runtime.fountain_instance().unwrap();
        assert_ne!(renewed.0, prior.0);
        assert_ne!(renewed.2, prior.2);
        let completed = HpPacket {
            identity: id,
            requested: 180,
            decrease: 0,
        };
        copy.runtime.receive_hp(&completed)?;
        copy.runtime.receive_hp(&completed)?;
        assert_eq!(copy.runtime.hp.value, 180);
        assert_eq!(copy.runtime.fountain_instance(), Some(renewed));
        assert!(packets(&mut copy).is_empty());
    }
    Ok(())
}

/// 529810 的中毒、灼伤和出血各走真实受体更新。无 14h，控制端通过 0Ch 触发和结算。
#[test]
fn priest_fountain_status_damage() -> Result<()> {
    use ActiveStatus::{Bleeding, Burn, Poison};
    let a = archive()?;
    for kind in [Poison, Burn, Bleeding] {
        let (mut own, mut copy) = pair(&a)?;
        own.runtime.physics.locally_controlled = true;
        own.update(0, &Default::default(), None)?;
        own.apply_local_notifications()?;
        assert!(own.runtime.set_active_status(
            kind,
            1,
            1000,
            &[60, 0, 0, 0],
            Default::default()
        )?);
        let mut lethal = 0;
        let mut completion = 0;
        for at in (20..=8000).step_by(20) {
            own.update(at, &Default::default(), None)?;
            own.apply_local_notifications()?;
            own.advance_particles(&a)?;
            for msg in packets(&mut own) {
                copy.runtime.receive_hp(&msg)?;
                if msg.requested <= 0 {
                    lethal += 1;
                    assert!(copy.runtime.common_skills.awaiting_damage_landing());
                    assert_eq!(copy.runtime.hp.value, 1);
                } else if msg.requested > 1 && own.runtime.fountain_aura().is_none() {
                    completion += 1;
                    assert_eq!(own.runtime.hp.value, copy.runtime.hp.value);
                }
            }
            if completion > 0 {
                break;
            }
        }
        assert!(lethal > 0, "{kind:?}");
        assert_eq!(completion, 1, "{kind:?}");
        for p in [&own, &copy] {
            assert!(!p.runtime.hp.dead && p.runtime.hp.value > 1);
            assert!(p.runtime.fountain_aura().is_none());
            assert_eq!(
                p.runtime
                    .resources
                    .outputs
                    .iter()
                    .filter(|e| matches!(e,ActionOutput::SoundResource(tag) if tag=="FOL_OUT_02"))
                    .count(),
                1
            );
        }
        assert!(packets(&mut copy).is_empty());
    }
    Ok(())
}

/// 累计刚好扣到一点，以及只扣 MP 的攻击均不进入复活。治疗后两席保留原实例。
#[test]
fn priest_fountain_nonlethal_burn() -> Result<()> {
    let a = archive()?;
    for (hit, damage, hp) in [("[burn]", 1, 1), ("[mana burn]", 100, 2)] {
        let (mut own, mut copy) = pair(&a)?;
        let atk =
            AttackInfo::from_script(format!("[hit info] `{hit}` `[no blood]` 0 1").as_bytes())?;
        assert!(!atk.reports_hit_damage());
        own.runtime.apply_hit_damage(&atk, damage)?;
        let initial = copy.runtime.fountain_instance().unwrap();
        for at in [0, 500, 1000, 2001] {
            own.update(at, &Default::default(), None)?;
            own.apply_local_notifications()?;
            for msg in packets(&mut own) {
                assert!(msg.requested > 0);
                copy.runtime.receive_hp(&msg)?;
            }
        }
        assert_eq!(own.runtime.hp.value, hp);
        assert_eq!(copy.runtime.hp.value, hp);
        assert!(own.runtime.request_hp(180, true)?);
        for msg in packets(&mut own) {
            copy.runtime.receive_hp(&msg)?;
        }
        assert_eq!(copy.runtime.hp.value, 180);
        assert_eq!(copy.runtime.fountain_instance(), Some(initial));
        assert!(packets(&mut copy).is_empty());
    }
    Ok(())
}

/// 双端都推进天使和倒地时钟。仅末段 0Ch 延迟到达，旧致死请求不能在另一席留下死亡位。
#[test]
fn priest_fountain_poison_in_flight() -> Result<()> {
    let a = archive()?;
    for lag in [0, 60, 400] {
        let (mut own, mut copy) = pair(&a)?;
        own.runtime.physics.locally_controlled = true;
        for p in [&mut own, &mut copy] {
            p.update(0, &Default::default(), None)?;
            p.apply_local_notifications()?;
            p.advance_particles(&a)?;
            p.receive_state(&crate::character::StateRequest {
                state: CharacterState::Damage,
                arguments: vec![4, 2, 0, 0, 0],
                priority: 3,
                sent: true,
            })?;
        }
        assert!(own.runtime.set_active_status(
            ActiveStatus::Poison,
            1,
            2400,
            &[240, 0, 0, 0],
            Default::default()
        )?);
        let mut queue = std::collections::VecDeque::new();
        let mut late = false;
        for at in (20..=3800).step_by(20) {
            own.update(at, &Default::default(), None)?;
            own.apply_local_notifications()?;
            own.advance_particles(&a)?;
            for m in packets(&mut own) {
                queue.push_back((if at > 1940 { at + lag } else { at }, m));
            }
            while queue.front().is_some_and(|(due, _)| at >= *due) {
                let (_, m) = queue.pop_front().unwrap();
                late |= m.requested <= 0 && copy.runtime.fountain_aura().is_none();
                copy.runtime.receive_hp(&m)?;
                assert!(!copy.runtime.hp.dead, "延后 {lag} ms，时刻 {at}，{m:?}");
            }
            copy.update(at, &Default::default(), None)?;
            copy.apply_local_notifications()?;
            copy.advance_particles(&a)?;
        }
        assert_eq!(late, lag != 0);
        assert!(queue.is_empty() && own.runtime.hp.value > 1);
        assert_eq!(copy.runtime.hp.value, own.runtime.hp.value);
        assert!(copy.runtime.fountain_aura().is_none());
        assert!(packets(&mut copy).is_empty());
        assert!(own.runtime.request_hp(0, false)?);
        copy.runtime.receive_hp(&packets(&mut own)[0])?;
        assert!(copy.runtime.hp.dead && own.runtime.hp.dead);
    }
    Ok(())
}
