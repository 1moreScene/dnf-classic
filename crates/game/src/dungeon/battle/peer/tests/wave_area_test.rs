//! 两种波动阵走真实战斗表、地图、受击框和 HP 结算。
use super::*;

/// 使用快捷栏积累一枚刻印后释放技能 74，技能 57 直接释放，只有怪物控制者写回伤害。
#[test]
fn wave_area_battle() -> Result<()> {
    use crate::action::{Candidate, Key, Kind};
    enum Interrupt {
        Death,
        BreakArmor,
    }
    for (skill, in_range, interrupt) in [
        (57, false, None),
        (57, true, None),
        (74, true, None),
        (74, true, Some(Interrupt::Death)),
        (74, true, Some(Interrupt::BreakArmor)),
    ] {
        let (pvf, room, mut battle, party) = fixture()?;
        battle.install_control(11, Some(party), 0);
        let owner = [0x111, 11];
        let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 1, 0, 60, 4)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.resources.facing = MovementDirection::Right;
        battle.monsters[0].animation.advance(0)?;
        let height = battle.monsters[0].hit_height();
        assert!(height > 0);
        assert_eq!(battle.monsters[0].hold_target().unwrap().height, height);
        p.install_skills(&pvf, &[[47, 1], [57, 1], [74, 1]])?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                id: 3037,
                slot: 169,
                additional: 5,
                ..Default::default()
            });
        let entries = &mut p.runtime.skill_input.entries;
        for (slot, id) in [skill, 47].into_iter().enumerate() {
            let i = entries
                .iter()
                .position(|s| *s == Some(id))
                .context("missing wave shortcut")?;
            entries.swap(i, slot);
        }
        let mut dev = crate::input::BindingInputContext::default();
        let mut observed = false;
        let mut held = false;
        let mut floating = false;
        let mut interrupted = false;
        let mut damage = 0;
        for now in (10..=10000).step_by(10) {
            let m = &mut battle.monsters[0];
            let before = 100000;
            m.hp = before;
            m.set_master(Some(11), now);
            if !observed {
                m.position = if in_range {
                    [302., 60., 0.]
                } else {
                    [800., 60., 0.]
                };
            }
            let actor = Candidate {
                key: Key::Character(owner),
                network: Some(owner),
                kind: Kind::Character(0),
                team: Some(0),
                position: p.runtime.position(),
                right: true,
                level: 60,
                hp: Some(p.runtime.hp.value),
                max: None,
                mp: None,
                alive: true,
                confused: false,
                master: None,
                ai_target: None,
                attack: None,
                velocity: None,
            };
            p.objects.install_scene(
                owner,
                false,
                Arc::from([actor, m.object_candidate().context("missing goblin")?]),
            );
            p.objects.hold_targets = m.hold_target().into_iter().collect();
            let b = &mut p.skill_environment.bindings;
            dev.primary
                .set_key(b.shortcuts[1], now == 10 && skill == 74);
            dev.primary.set_key(b.shortcuts[0], now == 1610);
            let keys = b.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            p.apply_local_notifications()?;
            if p.skill_environment.inventory.take_request().is_some() {
                p.end_limit_control();
            }
            if p.wave_hold(m.identity()).is_some() {
                observed = true;
            }
            if !in_range {
                assert!(p.objects.instances.is_empty() && p.wave_hold(m.identity()).is_none());
                battle.update(&mut p, &room.collision, now, &[])?;
                assert!(battle.monsters[0].wave_held.is_none());
                assert_eq!(battle.monsters[0].hp, before);
                assert!(battle.monsters[0].take_damage_reports().is_empty());
                continue;
            }
            if !observed {
                continue;
            }
            for o in &mut p.objects.instances {
                if let Some(a) = &mut o.attack {
                    a.stuck = -100.;
                }
            }
            battle.update(&mut p, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            // 该怪物无专属高度写入，从待机、受击到浮空共用初始身高。
            assert_eq!(m.hit_height(), height);
            held |= m.wave_held.is_some();
            floating |= m.wave_held.is_some() && m.position()[2] > 0;
            if m.hp < before {
                damage += 1;
            }
            if let Some(cause) = &interrupt
                && floating
                && m.state == State::Held
            {
                let elevated = m.position();
                let (_, _, mut peer, _) = fixture()?;
                let other = &mut peer.monsters[0];
                let map = &room.collision;
                let m = &mut battle.monsters[0];
                // 远端不持有施法快照，仍须能单独用 05 与 04 重放拘束、释放和垂直运动。
                replay_monster(m, other, map, now)?;
                assert_eq!(other.state, State::Held);
                assert_eq!(other.position(), elevated);
                match cause {
                    Interrupt::Death => p.runtime.hp.dead = true,
                    Interrupt::BreakArmor => hit_during_suspension(&pvf, &mut p, m.identity())?,
                }
                interrupted = true;
                assert!(p.body_hold(m.identity()).is_none());
                battle.update(&mut p, map, now + 10, &[])?;
                let m = &mut battle.monsters[0];
                assert!(m.wave_held.is_none());
                assert_eq!(m.state, State::Damage);
                assert_eq!(m.position()[2], elevated[2]);
                assert_eq!(m.state_packet().arguments, [4, 0, 1, 300, 300]);
                replay_monster(m, other, map, now + 10)?;
                assert_eq!(other.state, State::Damage);
                assert!(m.reaction.axes.unwrap()[2].velocity > 0.);
                assert_eq!(m.reaction.axes.unwrap()[2].velocity, other.reaction.axes.unwrap()[2].velocity);
                for dt in (20..=3010).step_by(10) {
                    let t = now + dt;
                    battle.update(&mut p, map, t, &[])?;
                    let m = &mut battle.monsters[0];
                    replay_monster(m, other, map, t)?;
                    if m.position()[2] == 0 && other.position()[2] == 0 {
                        break;
                    }
                }
                assert_eq!(battle.monsters[0].position()[2], 0);
                assert_eq!(other.position()[2], 0);
                break;
            }
            if p.objects.instances.is_empty() && m.wave_held.is_none() {
                break;
            }
        }
        if !in_range {
            assert!(!observed);
            continue;
        }
        assert!(
            observed && held,
            "skill {skill}, held={held} observed={observed}"
        );
        assert_eq!(floating, skill == 74);
        assert_eq!(interrupted, interrupt.is_some());
        if interrupt.is_none() {
            assert!(
                damage >= if skill == 57 { 6 } else { 1 },
                "skill {skill} damage events {damage}"
            );
        }
        assert!(battle.monsters[0].wave_held.is_none());
    }
    Ok(())
}

/// 同一目标仍在空中时施法者先挨普通攻击，再受到破霸体攻击。两个动作都走角色受击和状态消费。
fn hit_during_suspension(pvf: &Archive, p: &mut PlayerCharacter, target: [u16; 2]) -> Result<()> {
    use crate::character::{StateRequest, state::CharacterState};
    use crate::combat::defense_response::DefenseResponse;
    let mut attacker = actor(pvf, 22, [210, 60, 0])?;
    attacker.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0],
        priority: 1,
        sent: true,
    })?;
    let mut attack = attacker.runtime.resources.motions.attack.clone();
    assert!(attack.reacts_to_hit(true) && attack.ignore_super_armor == 0);
    let defense = DefenseResponse { kind: 0, damage_percent: 100 };
    for breaks_armor in [false, true] {
        if breaks_armor {
            attack.ignore_super_armor = 1;
        }
        let hp = p.runtime.hp.value;
        p.runtime.apply_hit_damage(&attack, 1)?;
        p.runtime.receive_hit_reaction(&attack, defense, MovementDirection::Left, 0, false)?;
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.hp.value, hp - 1);
        assert!(!p.runtime.hp.dead);
        assert_eq!(p.body_hold(target).is_none(), breaks_armor);
    }
    Ok(())
}

/// 复用真实差分编解码。怪物生命由测试固定以避免死亡，不向远端写虚增的 HP。
fn replay_monster(m: &mut Monster, other: &mut Monster, map: &CNRDMap, now: i32) -> Result<()> {
    let owner = [0x111, 11];
    let mut out = vec![];
    m.collect(owner, [0; 2], now, &mut out)?;
    for msg in transfer(0, out)? {
        if matches!(msg.opcode, MOTION | SET_STATE) {
            let packet = ObjectMessage::decode(&msg, [0; 2], owner, |_| other.sync.motion.map(|p|p.0))?.unwrap();
            assert!(other.receive(map, packet)?);
        }
    }
    Ok(())
}

/// 角色与 APC 共用的目标执行器只在本机发一次释放。保留原浮空高度，从状态四接管初速度到触地。
#[test]
fn wave_area_character_release() -> Result<()> {
    let (pvf, room, _, _) = fixture()?;
    let map = &room.collision;
    let owner = [0x111, 11];
    for identity in [owner, [0x111, 44]] {
        let mut p = actor(&pvf, 11, [190, 60, 0])?;
        let mut peer = actor(&pvf, 11, [190, 60, 0])?;
        p.runtime.network_identity = Some(identity);
        peer.runtime.network_identity = Some(identity);
        peer.runtime.controlling = false;
        let binding = crate::character::grab::Suspension {
            shakeable: false,
            protect_target: false,
            attached_at: None,
            origin: p.runtime.position(),
            position: [280, 60, 75],
            facing: MovementDirection::Left,
            impulse: Some([300, 300]),
        };
        let mut motion = None;
        let mut sent = None;
        for (now, hold, state) in [(10, Some(binding), 9), (50, None, 4)] {
            let mut out = vec![];
            assert!(p.runtime.update_body_hold(hold, map, hold.is_some(), false, None));
            p.apply_state_notification(Some(&mut out))?;
            assert_eq!(out.len(), 1);
            let args = SetStatePacket::decode_body(&out[0].body)?;
            assert_eq!(args.state, state);
            assert_eq!(args.arguments, if hold.is_some() {vec![0, 0]} else {vec![4, 0, 1, 300, 300]});
            let axes = p.runtime.physics.axes;
            MotionPacket {
                object: identity, owner, room: [0; 2], position: axes.map(|a|a.position),
                velocity: axes.map(|a|a.velocity), acceleration: axes.map(|a|a.acceleration),
                remaining: axes.map(|a|a.acceleration_remaining_ms), direction: p.runtime.resources.facing as u8,
            }.collect(&mut sent, now, &mut out);
            for msg in transfer(0, out)? {
                let packet = ObjectMessage::decode(&msg, [0;2], owner, |_| motion)?.unwrap();
                assert!(peer.receive_controlled(packet, 0, map, &mut motion, owner)?);
            }
            assert_eq!(peer.runtime.position(), p.runtime.position());
            assert_eq!(peer.runtime.action.state, p.runtime.action.state);
            assert_eq!(p.runtime.physics.axes[2].velocity, peer.runtime.physics.axes[2].velocity);
            assert!(!p.runtime.update_body_hold(hold, map, hold.is_some(), false, None));
            assert!(!peer.runtime.update_body_hold(hold, map, hold.is_some(), false, None));
            assert!(peer.runtime.pending_request().is_none());
            if hold.is_some() {
                p.runtime.advance_physics(40, Some(map))?;
                peer.runtime.advance_physics(40, Some(map))?;
                assert_eq!(p.runtime.position(), binding.position);
                assert_eq!(peer.runtime.position(), binding.position);
            }
        }
        assert!(p.runtime.physics.axes[2].velocity > 0.);
        for _ in 0..300 {
            p.runtime.advance_physics(10, Some(map))?;
            if p.runtime.position()[2] == 0 {
                break;
            }
        }
        assert_eq!(p.runtime.position()[2], 0);
    }
    Ok(())
}
