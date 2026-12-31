//! 阿尔伯特的三个技能在女机械师本人和接收席的实际输入、状态通知、枪弹与重火器对象。
use anyhow::Result;
use dnf_game::{
    character::{
        StateRequest, movement::MovementDirection, skill_use::SkillUseNotification,
        state::CharacterState,
    },
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{
    PassiveObjectPacket, SET_STATE, SetStatePacket, USE_SKILL, UseSkillPacket, passive_network,
};
use dnf_pvf::Archive;

/// 始终走女枪的技能目录，两端装入同一次测试修改的冻结列、拔枪列、炮弹列。
fn actor(a: &Archive, rank: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [500., 300., 0.], 3, 0, 60, 3)?;
    let owner = [0x111, 32];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, &[[2, rank], [11, rank], [40, rank], [79, 1]])?;
    for (id, col, value) in [
        (2, 0, 7),
        (2, 1, 53),
        (2, 2, 310),
        (2, 4, 1437),
        (11, 0, 217 + i32::from(rank)),
    ] {
        let skill = p.runtime.skills.skills.get_mut(&id).unwrap();
        assert_eq!(skill.level, i32::from(rank));
        skill.data.level_info[col][usize::from(rank - 1)] = value;
    }
    let steyr = p.runtime.skills.skills.get_mut(&40).unwrap();
    let col = steyr.static_data(2, None);
    steyr.data.level_info[col as usize][usize::from(rank - 1)] += 19;
    p.runtime.resources.facing = if rank == 1 {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.runtime.skill_input.entries[0] = Some(2);
    p.runtime.skill_input.entries[1] = Some(11);
    p.runtime.skill_input.entries[2] = Some(40);
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 在装填后的快捷键上使用快速拔枪和反坦克炮。保留与 40 同指令的 79，按槽位区分。
#[test]
fn at_mechanic_albert() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut rates = Vec::new();
    for rank in [1, 5] {
        for (index, id) in [(1, 11), (2, 40)] {
            let mut p = actor(&a, rank, false)?;
            let mut q = actor(&a, rank, true)?;
            let mut input = BindingInputContext::default();
            let mut used = vec![];
            let mut fired = false;
            for now in (1..3201).step_by(10) {
                q.update(now, &Default::default(), None)?;
                let b = &mut p.skill_environment.bindings;
                input.primary.set_key(b.shortcuts[0], now == 1);
                input.primary.set_key(b.shortcuts[index], now == 1601);
                let keys = b.sample(&mut input, &mut p.runtime, true);
                p.update(now, &keys, None)?;
                let mut messages = vec![];
                p.apply_notifications(Some(&mut messages))?;
                for m in messages {
                    match m.opcode {
                        SET_STATE => {
                            let packet = SetStatePacket::decode_body(&m.body)?;
                            q.receive_state(&StateRequest {
                                state: CharacterState::from_native(packet.state.into()),
                                arguments: packet.arguments,
                                priority: 0,
                                sent: true,
                            })?;
                        }
                        USE_SKILL => {
                            let n = UseSkillPacket::decode_body(&m.body)?;
                            q.receive_skill_use(&SkillUseNotification {
                                skill: n.skill,
                                level: n.level,
                                remaining_mp: n.remaining_mp,
                                run_skill_hooks: n.run_skill_hooks,
                            })?;
                            used.push(n.skill);
                        }
                        _ => {}
                    }
                }
                if now == 1601 && id == 11 {
                    assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
                    assert_eq!(
                        p.runtime.movement.animation_rate,
                        q.runtime.movement.animation_rate
                    );
                    rates.push(p.runtime.movement.animation_rate);
                }
                if id == 11 {
                    for o in &mut p.objects.instances {
                        let Some(packet) = o.take_creation(passive_network(1)) else {
                            continue;
                        };
                        let body = packet.encode_body()?;
                        q.receive_passive(PassiveObjectPacket::decode_body(&body)?)?;
                        assert!(
                            q.receive_passive(PassiveObjectPacket::decode_body(&body)?)
                                .is_err()
                        );
                        for bullet in [&*o, q.objects.instances.last().unwrap()] {
                            assert!(bullet.elemental_bullet());
                            let atk = bullet.attack.as_ref().unwrap();
                            assert!(atk.elemental_properties.contains(&1));
                            let ice = &atk.active_status[0];
                            assert_eq!(
                                (ice.status, ice.level, ice.probability, ice.duration),
                                (1, 53, 31., 1437)
                            );
                        }
                        fired = true;
                    }
                } else {
                    let mut objects = vec![];
                    p.objects.publish_creations(1, &mut objects)?;
                    for msg in objects {
                        let packet=PassiveObjectPacket::<dnf_protocol::peer::ParticleMovement>::decode_particle(&msg.body)?;
                        assert_eq!(packet.index, 22203);
                        assert!(!q.receive_steyr_projectile(packet.clone(), 0)?);
                        assert!(q.receive_steyr_projectile(packet.clone(), 1)?);
                        assert!(!q.receive_steyr_projectile(packet, 1)?);
                        for actor in [&p, &q] {
                            let bullet = actor
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.definition.index == 22203)
                                .unwrap();
                            let s = &actor.runtime.skills.skills[&40];
                            assert_eq!(
                                bullet.attack.as_ref().unwrap().damage_bonus,
                                s.attack_percent(s.static_data(2, None), None) - 100
                            );
                            assert!(!bullet.elemental_bullet());
                        }
                        fired = true;
                    }
                }
                if fired {
                    break;
                }
            }
            assert!(fired);
            assert_eq!(used, [2, id]);
        }
    }
    assert_eq!(rates[1] - rates[0], 4);
    Ok(())
}
