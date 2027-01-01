//! 同帧切入抓取仍须先判交原动作，不得重新扫描前一帧。
use super::*;

/// 从真实里鬼第一刀的攻击框找到首个相交帧，在前后各一帧用裂波快捷键测试切招和本体命中的顺序。
#[test]
fn attack_cancel_same_frame() -> Result<()> {
    use crate::character::{StateRequest, state::CharacterState};
    let (pvf, maps) = antberr_archive();
    let mut baseline: Vec<(i32, i32)> = Vec::new();
    for delta in [None, Some(0), Some(10), Some(-10)] {
        let (room, mut battle, party) = placement_with_maps(pvf, maps, 3, 0, 1)?;
        battle.install_control(11, Some(party), 0);
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.hp = 100000;
        let [x, y, _] = m.position();
        m.next_think = i32::MAX;
        m.next_attack = i32::MAX;
        m.animation.advance(0)?;
        let mut p =
            PlayerCharacter::load_job(pvf, 0, [(x - 45) as f32, y as f32, 0.], 5, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.runtime.damage.clock = || 0;
        p.runtime.controlling = true;
        p.install_skills(pvf, &[[67, 1], [58, 1], [59, 1]])?;
        let entries = &mut p.runtime.skill_input.entries;
        let ix = entries.iter().position(|e| *e == Some(58)).unwrap();
        entries.swap(0, ix);
        p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
        let mut input = crate::input::BindingInputContext::default();
        p.receive_state(&StateRequest {
            state: CharacterState::NormalAttack,
            arguments: vec![0, 67],
            priority: 1,
            sent: true,
        })?;
        // ActorView::prepare 在客户端装入武器层。取原版光剑两套动作中实际含攻击框的 B1 层。
        let combo = p.runtime.resources.current_motion().unwrap().0;
        let vane = crate::character::motion_player::BodyMotion {
            action: crate::character::action_entry::ActionMotion::Extra,
            index: 14,
        };
        for (motion, name) in [(combo, "weaponcombolight1"), (vane, "vaneslashtry")] {
            let path =
                format!("equipment/character/swordman/weapon/beamsword/beamswdb1/{name}.ani");
            let ani = dnf_pvf::ani::Animation::parse(&pvf.read(&path)?)?;
            let clip = crate::animation::AnimationClip::from_animation(&ani)?;
            assert!(clip.frames.iter().any(|f| !f.attack_boxes.is_empty()));
            p.runtime
                .resources
                .motions
                .install_weapon_bodies(motion, vec![Arc::new(clip)])?;
        }
        p.runtime.resources.motions.attack.stuck = -100.;
        let mut events = Vec::new();
        p.runtime.resources.facing = crate::character::movement::MovementDirection::Right;
        let press_at = delta.map(|d| baseline[0].0 + d);
        for now in (10..=480).step_by(10) {
            let press = press_at == Some(now);
            input
                .primary
                .set_key(p.skill_environment.bindings.shortcuts[0], press);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_before_collisions(None)?;
            if press {
                // 19 已写入新技能号，05 尚未切换攻击动作和碰撞源。
                assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
                assert_eq!(p.runtime.action.current_attack_skill, 58);
                assert_eq!(p.runtime.pending_request().unwrap().state.native_code(), 32);
            }
            let prev = battle.monsters[0].hp;
            battle.update(&mut p, &room.collision, now, &[])?;
            p.apply_state_notification(None)?;
            if press {
                assert_eq!(p.runtime.action.current_attack_skill, 58);
            }
            let damage = prev - battle.monsters[0].hp;
            if damage > 0 {
                events.push((now, damage));
            }
            if delta.is_some() && now >= baseline[1].0 {
                break;
            }
        }
        match delta {
            None => {
                assert_eq!(events.len(), 2);
                baseline = events;
            }
            Some(-10) => assert!(events.is_empty(), "相交前取消不能补发伤害"),
            _ => assert_eq!(events, baseline, "同帧或次帧抓取应保留原有两段且各结算一次"),
        }
    }
    Ok(())
}

/// 格斗家的普攻回报在背摔试探中到达。普通命中应保留原 ATK，STUCK 不能扣血或申请抓取。
#[test]
fn attack_cancel_suplex() -> Result<()> {
    use crate::{
        character::{StateRequest, state::CharacterState},
        combat::character_hit::QueuedHit,
        jobs::fighter::FighterState,
    };
    let (pvf, maps) = antberr_archive();
    let (_, battle, _) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    for stuck in [false, true] {
        let mut p = PlayerCharacter::load_job(pvf, 1, [400., 300., 0.], 0, 0, 60, 0)?;
        let owner = [0x111, 11];
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.damage.clock = || 0;
        p.install_skills(pvf, &[[9, 1]])?;
        p.update(0, &Default::default(), None)?;
        let mut t = actor(pvf, 22, [450, 300, 0])?;
        t.runtime.controlling = true;
        t.runtime.damage.clock = || 0;
        t.runtime.assign_hp(100000, true);
        t.update(0, &Default::default(), None)?;
        let before = t.runtime.hp.value;
        let target = t.runtime.network_identity.unwrap();
        let request = |state, arguments| StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        };
        p.receive_state(&request(CharacterState::NormalAttack, vec![0]))?;
        let bounds = crate::collision::CollisionBox::from_bounds([440, 300, 30, 10, 10, 10]);
        let packet =
            crate::global::network::SendHitObjectPacket(&mut p, owner, target, bounds, stuck);
        let hit = QueuedHit::capture(packet, &mut p, &t.runtime, None)?.unwrap();
        p.receive_state(&request(
            CharacterState::for_job(FighterState::TryGrab),
            vec![9],
        ))?;
        assert!(p.runtime.pending_request().is_none());
        assert_eq!(t.runtime.hp.value, before);
        let now = p.runtime.resources.now_ms;
        let result = hit.deliver(&mut p, &mut t, &battle.rules, now)?;
        assert!(result.received);
        assert_eq!(t.runtime.hp.value < before, !stuck);
        assert_eq!(t.runtime.damage.reports.len(), usize::from(!stuck));
        if stuck {
            assert!(p.runtime.pending_request().is_none());
        } else {
            assert_eq!(
                p.runtime.pending_request().unwrap().state,
                CharacterState::for_job(FighterState::Suplex)
            );
            p.apply_state_notification(None)?;
            assert_eq!(
                p.grab_target(),
                Some(crate::global::network::GetObjectId(target))
            );
        }
    }
    Ok(())
}

/// 角色与怪物编号相同但网络域不同。失效目标只能消耗当帧一条，后一条保留到下一帧。
#[test]
fn attack_cancel_mixed_targets() -> Result<()> {
    use crate::character::{StateRequest, state::CharacterState};
    let (pvf, maps) = antberr_archive();
    let (_, mut battle, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    m.hp = 100000;
    m.animation.advance(0)?;
    let monster = m.identity();
    let missing = [dnf_protocol::peer::APC_NETWORK, monster[1]];
    let mut p = PlayerCharacter::load_job(pvf, 0, [180., 60., 0.], 5, 0, 60, 1)?;
    p.install_skills(pvf, &[[67, 1]])?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.controlling = true;
    p.runtime.damage.clock = || 0;
    p.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0, 67],
        priority: 1,
        sent: true,
    })?;
    p.runtime.resources.motions.attack.stuck = -100.;
    let bounds = crate::collision::CollisionBox::from_bounds([200, 60, 30, 10, 10, 10]);
    let mut out = vec![];
    for id in [missing, monster] {
        p.dual_contact(id, m.position(), bounds)?;
        assert!(p.objects.pending_creations());
        p.objects.publish_creations(0, &mut out)?;
        assert!(!p.objects.pending_creations());
    }
    assert_eq!(
        out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [0x15, 0x1a, 0x1a]
    );
    // 观察席已经收到两份登记。失效的角色不会有 13，仍须接到后面的怪物命中。
    let mut peer = PlayerCharacter::load_job(pvf, 0, [180., 60., 0.], 5, 0, 60, 1)?;
    peer.install_skills(pvf, &[[67, 1]])?;
    peer.runtime.network_identity = p.runtime.network_identity;
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    peer.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0, 67],
        priority: 1,
        sent: true,
    })?;
    for id in [missing, monster] {
        peer.dual_contact(id, m.position(), bounds)?;
    }
    assert!(peer.receive_mastery_object(&out[0].body, 0, 0)?);
    for msg in &out[1..] {
        let packet = dnf_protocol::peer::DualSwordHitPacket::decode_body(&msg.body)?;
        assert!(peer.receive_dual_hit(packet));
        assert!(!peer.receive_dual_hit(packet));
    }
    let due = i32::from(dnf_protocol::peer::DualSwordHitPacket::decode_body(&out[1].body)?.delay);
    battle.advance_dual_hit(&mut p, due, true)?;
    let o = p
        .objects
        .instances
        .iter_mut()
        .find(|o| o.dual_object())
        .unwrap();
    assert_eq!(o.due_dual_target(due), Some(missing));
    o.finish_dual_characters(due);
    battle.advance_dual_hit(&mut p, due, true)?;
    assert!(battle.hits.is_empty());
    battle.advance_dual_hit(&mut p, due + 1, true)?;
    assert_eq!(battle.hits.len(), 1);
    assert_eq!(battle.hits[0].target, monster);
    assert!(battle.monsters[0].hp < 100000);
    let o = peer
        .objects
        .instances
        .iter_mut()
        .find(|o| o.dual_object())
        .unwrap();
    let packet = &battle.hits[0];
    o.update(due - 1, peer.runtime.position(), true)?;
    assert!(!o.accept_dual_hit(packet));
    o.update(due, peer.runtime.position(), true)?;
    o.update(due + 1, peer.runtime.position(), true)?;
    assert!(o.due_dual_target(due + 1).is_none());
    assert!(o.notified_attack(monster).is_some());
    assert!(o.accept_dual_hit(packet));
    assert!(!o.accept_dual_hit(packet));
    assert!(o.notified_attack(missing).is_none());
    Ok(())
}
