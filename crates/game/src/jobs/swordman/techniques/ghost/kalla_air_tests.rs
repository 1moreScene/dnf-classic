//! 从技能栏、跳跃和攻击键开始，逐帧把控制端的状态与投射物交给接收端。
use super::*;
use crate::{input::BindingInputContext, jobs::player::PlayerCharacter};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ObjectMessage, SET_STATE};
use dnf_pvf::KeyMaterial;

/// 把卡洛放到第一个技能栏，走正常施放和物品扣除。
fn caster(archive: &Archive, controlling: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(archive, 0, [500., 200., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.install_skills(archive, &[[82, 1]])?;
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries
        .iter()
        .position(|e| *e == Some(82))
        .context("卡洛快捷键")?;
    entries.swap(0, slot);
    p.runtime.controlling = controlling;
    p.objects.remote = !controlling;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 9998,
            ..Default::default()
        });
    Ok(p)
}

/// 长跳按住第一发直到回到空中，再松开、重按两次。短跳在即将触地时出手。
fn jump_and_attack(long_jump: bool, skip_frames: bool) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = caster(&a, true)?;
    let mut peer = caster(&a, false)?;
    let map = CNRDMap {
        tiles: vec![vec![[0; 14]; 80]; 30],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut dev = BindingInputContext::default();
    let mut shots = vec![];
    let mut returns = 0;
    let mut airborne_attacks = 0;
    let mut release_at = None;
    let mut landed = false;
    let mut history = vec![];
    let kalla = Action::for_job(State::Kalla);
    let mut skip_until = 0;
    let mut grouped = 0;
    for now in (10..=6500).step_by(10) {
        if now < skip_until {
            continue;
        }
        let state = p.runtime.action.state;
        let airborne = state == Action::Jump && p.runtime.action.jump_phase == JumpPhase::Airborne;
        // 长跳只放大一次起跳的力度，之后完全依赖角色的重力、碰撞与跳跃动作。
        if long_jump && state == Action::Jump && p.runtime.action.jump_phase == JumpPhase::Preparing
        {
            p.runtime.resources.attributes.jump_power =
                p.runtime.attributes.integer("[jump power]")? * 3;
        }
        let attack = if landed {
            state == Action::Standing && shots.last() != Some(&20045)
        } else if long_jump {
            match release_at {
                None => airborne || state == kalla,
                Some(t) => now < t || (now > t && airborne && airborne_attacks < 3),
            }
        } else {
            airborne && p.runtime.physics.axes[2].velocity < 0. && p.runtime.position()[2] < 20
        };
        let b = &mut p.skill_environment.bindings;
        dev.primary.set_key(b.shortcuts[0], now == 10);
        dev.primary
            .set_key(b.keys[&(LogicalKey::Jump as i32)].key, now == 1900);
        dev.primary
            .set_key(b.keys[&(LogicalKey::Attack as i32)].key, attack);
        let held = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &held, Some(&map))?;
        peer.update(now, &BTreeSet::new(), Some(&map))?;
        assert!(peer.runtime.pending_request().is_none());
        let q = p.runtime.pending_request().cloned();
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.skill_environment.inventory.take_request();
        p.objects.publish_creations(1, &mut out)?;
        if let Some(shot) = out.iter().position(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            && let Some(exit) = out.iter().position(|m| m.opcode == SET_STATE)
        {
            grouped += 1;
            assert!(shot < exit, "{now} {history:?}");
        }
        for msg in &out {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let header = PassiveObjectHeader::decode(&msg.body)?;
                assert!(header.moving);
                assert!(crate::jobs::swordman::moving_mastery_object(header.index));
                shots.push(header.index);
                assert!(
                    peer.receive_mastery_object(&msg.body, 1, now)?,
                    "{history:?}"
                );
                assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
            } else if let Some(packet) = ObjectMessage::decode(msg, [0; 2], [0x111, 22], |_| None)?
            {
                assert!(peer.receive_object(packet, 1, &map, &mut None)?);
            }
        }
        assert_eq!(
            peer.runtime.action.state, p.runtime.action.state,
            "{history:?}"
        );
        if let Some(q) = q {
            history.push((now, q.state, q.arguments.clone()));
            if state == kalla && !landed {
                assert_eq!(q.state, Action::Jump, "{history:?}");
                if long_jump {
                    assert_eq!(q.arguments, [1, 0, 0], "{history:?}");
                    returns += 1;
                    release_at.get_or_insert(now + 60);
                } else {
                    assert_eq!(q.arguments, [2, 0, 0], "{history:?}");
                }
            }
            if q.state == Action::Jump && q.arguments == [2, 0, 0] {
                assert_eq!(state == kalla, !long_jump, "{history:?}");
                landed = true;
            }
            if q.state == kalla {
                assert_eq!(q.arguments, [i32::from(!landed)], "{history:?}");
                if !landed {
                    assert!(airborne, "{history:?}");
                    assert!(release_at.is_none_or(|t| now > t), "{history:?}");
                    airborne_attacks += 1;
                }
                // 地面和空中各让一段完整动作在下一次更新内播完。
                if skip_frames && (landed || airborne_attacks == 1) {
                    let res = &p.runtime.resources;
                    let duration = res
                        .motions
                        .body_duration(ActionMotion::Extra, if landed { 68 } else { 69 })?;
                    skip_until =
                        now + (duration as f32 * 100. / res.animation_percent).ceil() as i32 + 10;
                }
            }
        }
        for side in [&p, &peer] {
            let r = &side.runtime;
            if r.action.state == kalla {
                let (body, _) = r.resources.current_motion().context("卡洛动作")?;
                assert_eq!(body.action, ActionMotion::Extra);
                assert_eq!(body.index, if landed { 68 } else { 69 });
                assert_eq!(
                    r.movement.rate_sources,
                    if landed { [4, 4] } else { [1, 4] }
                );
                assert_eq!(r.action.jump_attack_count, airborne_attacks);
            }
            if !landed && airborne_attacks > 0 {
                assert!(
                    r.action.state == kalla || r.action.state == Action::Jump,
                    "{history:?}"
                );
            }
        }
        if shots.last() == Some(&20045) && p.runtime.action.state == Action::Standing {
            break;
        }
    }
    assert!(landed, "{history:?}");
    assert_eq!(grouped, if skip_frames { 2 } else { 0 });
    assert_eq!(p.runtime.position()[2], 0);
    assert_eq!(peer.runtime.position()[2], 0);
    assert_eq!(p.runtime.action.state, Action::Standing);
    assert_eq!(peer.runtime.action.state, Action::Standing);
    if long_jump {
        assert_eq!(returns, 3, "{history:?}");
        assert_eq!(shots, [20046, 20046, 20046, 20045], "{history:?}");
    } else {
        assert_eq!(airborne_attacks, 1, "{history:?}");
        assert_eq!(shots, [20045], "{history:?}");
    }
    Ok(())
}

/// 同次起跳超过普通跳跃攻击次数后，三发均使用空中动作和对象。
#[test]
fn kalla_air_three_shots_and_peer() -> Result<()> {
    jump_and_attack(true, false)
}

/// 触地比出手帧更早时立即进入落地，不得补发空中对象。
#[test]
fn kalla_air_landing_interrupt() -> Result<()> {
    jump_and_attack(false, false)
}

/// 一次更新跨过发射帧和结束帧时，先向接收端传递投射物，再切换角色状态。
#[test]
fn kalla_air_shot_before_exit() -> Result<()> {
    jump_and_attack(true, true)
}
