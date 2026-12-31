//! 按原 SKL 期限检查两个枪手职业的装配、打断、续投和离场。
use super::*;
use crate::jobs::gunner::GunnerState;

/// 观察席过房保留未用余量。准备段中断不扣，合法 1Ah 才扣，续投不刷新 S1。
#[test]
fn c4_stock_until_original_deadline() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [BasicJob::Gunner, BasicJob::AtGunner] {
        let mut p = actor_for_job(&a, job, C4, 2, true)?;
        let s = &p.runtime.skills.skills[&C4];
        let duration = s.data.static_data[1];
        let stock = s.data.static_data[2];
        let mp = p.usage.mp.value;
        let put = |state, arguments| StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        };
        let ready = CharacterState::for_job(GunnerState::C4Remote);
        let effect = SkillEffectPacket {
            identity: p.runtime.network_identity.unwrap(),
            skill: C4 as u8,
            data: [],
        };
        p.receive_state(&put(ready, vec![1]))?;
        assert!(p.tactical_gauge().is_none());
        p.leave_room_objects(40)?;
        assert!(!p.receive_empty_skill_effect(effect)?);
        assert!(p.receive_state(&put(ready, vec![1])).is_err());
        for _ in 0..stock {
            p.receive_state(&put(ready, vec![0]))?;
            assert!(p.receive_empty_skill_effect(effect)?);
            assert!(!p.receive_empty_skill_effect(effect)?);
            p.receive_state(&put(CharacterState::Standing, vec![]))?;
        }
        assert!(p.receive_state(&put(ready, vec![0])).is_err());
        assert_eq!(p.usage.mp.value, mp);
        assert!(p.skill_environment.inventory.take_request().is_none());

        let mut host = actor_for_job(&a, job, C4, 2, false)?;
        host.receive_state(&put(ready, vec![1]))?;
        host.leave_room_objects(40)?;
        host.update(80, &Default::default(), None)?;
        host.receive_state(&put(ready, vec![0]))?;
        host.receive_state(&put(CharacterState::Standing, vec![]))?;
        host.update(duration - 1, &Default::default(), None)?;
        let gauge = host.tactical_gauge().context("库存提前失效")?;
        assert_eq!(
            (gauge.stock, gauge.elapsed, gauge.duration),
            (stock, duration - 1, duration)
        );
        host.update(duration, &Default::default(), None)?;
        assert!(host.tactical_gauge().is_none());
        assert!(host.runtime.skills.skills[&C4].isInCoolTime(duration));
    }
    Ok(())
}

/// 两份 SKL 的指令均为左、右、技能。首投按住、续投松开、最后再按住，以实际的 1Ah 和物件 05h 为准。
#[test]
fn c4_stock_command_release_and_order() -> Result<()> {
    use crate::{
        character::input::LogicalKey,
        collision::CollisionBox,
        combat::target_kind::{BodyTarget, TargetKind},
    };
    use dnf_protocol::peer::{C4_DATA_SIZE, CHANGE_SKILL_EFFECT};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let delay = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?
        .int("c4 explosion delay")?;
    let target = [0x222, 17];
    let at = [377, 300, 0];
    for job in [BasicJob::Gunner, BasicJob::AtGunner] {
        let mut p = actor_for_job(&a, job, C4, 2, false)?;
        let target_actor = crate::action::Candidate {
            key: Key::Monster(target),
            network: Some(target),
            kind: crate::action::Kind::Monster(1),
            team: Some(1),
            position: at,
            right: true,
            level: 60,
            hp: Some(100),
            max: Some(100),
            mp: None,
            alive: true,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        };
        p.objects.install_scene(
            p.runtime.network_identity.unwrap(),
            false,
            [target_actor].into(),
        );
        let b = &p.skill_environment.bindings;
        let [left, right, skill] = [LogicalKey::Left, LogicalKey::Right, LogicalKey::Skill]
            .map(|k| b.keys[&(k as i32)].key);
        let mut keys = BindingInputContext::default();
        let mut spawned = Vec::new();
        let mut orders = Vec::new();
        let mut held_seen = [false; 2];
        let mut cost = 0;
        for now in (10..=4000).step_by(10) {
            keys.primary.set_key(left, matches!(now, 10 | 1210 | 2410));
            keys.primary.set_key(right, matches!(now, 30 | 1230 | 2430));
            keys.primary
                .set_key(skill, matches!(now, 50..=600 | 1250..=1350 | 2450..=3500));
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            p.update(now, &held, None)?;
            let mut out = vec![];
            p.apply_notifications(Some(&mut out))?;
            p.objects.advance(now, p.runtime.position(), true)?;
            if let Some(items) = p.skill_environment.inventory.take_request() {
                cost += items[0].amount;
            }
            if p.skill_hold(C4)
                .is_some_and(|h| h.active && h.progress > 0.)
            {
                assert!(now >= 1210 && p.objects.has_attached_slow());
                held_seen[usize::from(now >= 2400)] = true;
            }
            for msg in out.iter().filter(|msg| msg.opcode == CHANGE_SKILL_EFFECT) {
                let packet = SkillEffectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(i32::from(packet.skill), C4);
                p.gunner_body_contact(
                    || {
                        Some(BodyTarget {
                            key: Key::Monster(target),
                            at,
                            height: 120,
                            kind: TargetKind::Boss,
                            armor: false,
                        })
                    },
                    CollisionBox {
                        origin: [370., 291., 52.],
                        size: [14., 6., 16.],
                    },
                    false,
                )?;
                let mut creations = vec![];
                p.objects.publish_creations(0, &mut creations)?;
                assert_eq!(creations.len(), 1);
                let object = StationaryObjectPacket::<C4_DATA_SIZE>::decode_with_secondary(
                    &creations[0].body,
                    target,
                )?;
                spawned.push((now, object.identity));
            }
            for msg in p
                .objects
                .take_messages()
                .into_iter()
                .filter(|m| m.opcode == SET_STATE)
            {
                let state = SetStatePacket::decode_body(&msg.body)?;
                orders.push((
                    [state.network_id, state.object_id],
                    state.state,
                    state.arguments,
                ));
            }
            if orders.len() >= 2 {
                break;
            }
        }
        assert_eq!(
            spawned.len(),
            2,
            "{job:?} {spawned:?} {orders:?} {held_seen:?}"
        );
        assert!(spawned[0].0 < 1210 && spawned[1].0 > 1350 && spawned[1].0 < 2410);
        assert_eq!(held_seen, [true, true]);
        assert_eq!(cost, 1);
        assert_eq!(
            orders,
            [(spawned[0].1, 3, vec![0]), (spawned[1].1, 3, vec![delay])]
        );
    }
    Ok(())
}
