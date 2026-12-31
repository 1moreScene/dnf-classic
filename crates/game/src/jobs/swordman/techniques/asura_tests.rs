//! 从波动剑的同一职业动作发出 15，由另一个角色按自身资料重建。
use super::*;
use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;

/// 走实际快捷栏和道具请求，不让接收端状态测试掩盖技能不可发动或重复扣料。
#[test]
fn spirit_wave_shortcuts() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (skill, growth, index, needs_cube) in [
        (21, 4, 20002, false),
        (22, 4, 20024, true),
        (36, 2, 20012, true),
    ] {
        for inventory in [false, true] {
            let mut p = PlayerCharacter::load_job(&a, 0, [300., 100., 0.], 0, 0, 60, growth)?;
            p.install_skills(&a, &[[skill, 1]])?;
            if inventory {
                p.skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: 169,
                        id: 3037,
                        additional: 1,
                        ..Default::default()
                    });
            }
            let entries = &mut p.runtime.skill_input.entries;
            let slot = entries
                .iter()
                .position(|s| *s == Some(skill.into()))
                .context("missing shortcut")?;
            entries.swap(slot, 0);
            let mut device = crate::input::BindingInputContext::default();
            let mut materials = vec![];
            let mut seen = false;
            for now in (10..=1800).step_by(10) {
                device
                    .primary
                    .set_key(p.skill_environment.bindings.shortcuts[0], now == 10);
                let keys = p
                    .skill_environment
                    .bindings
                    .sample(&mut device, &mut p.runtime, true);
                p.update(now, &keys, None)?;
                p.apply_local_notifications()?;
                if let Some(request) = p.skill_environment.inventory.take_request() {
                    materials.extend(request.into_iter().map(|r| (r.id, r.amount)));
                }
                seen |= p
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == index);
            }
            assert_eq!(
                seen,
                !needs_cube || inventory,
                "skill {skill} inventory {inventory}"
            );
            assert_eq!(
                materials,
                if needs_cube && inventory {
                    vec![(3037, 1)]
                } else {
                    vec![]
                }
            );
        }
    }
    Ok(())
}

/// 覆盖相同模版同时存在、序号跨越第六枚、火焰创建后角色转身及错误席位。
#[test]
fn spirit_wave_chains() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (skill, rank) in [(21, 1), (21, 20), (22, 1)] {
        for right in [false, true] {
            let make = || -> Result<PlayerCharacter> {
                let mut p = PlayerCharacter::load_job(&a, 0, [600., 100., 0.], 0, 0, 60, 4)?;
                p.runtime.network_identity = Some([0x111, 22]);
                p.install_skills(
                    &a,
                    &[
                        [20, 5],
                        [21, if skill == 21 { rank } else { 5 }],
                        [22, if skill == 22 { rank } else { 0 }],
                    ],
                )?;
                p.runtime.resources.facing = if right {
                    Direction::Right
                } else {
                    Direction::Left
                };
                Ok(p)
            };
            let (mut p, mut peer) = (make()?, make()?);
            peer.runtime.controlling = false;
            peer.objects.remote = true;
            for actor in [&mut p, &mut peer] {
                assert_eq!(enter(actor, Action::for_job(State::Wave), &[skill])?, 9);
            }
            let mut seen = vec![];
            let mut position = [600, 100, 0];
            let sign = if right { 1 } else { -1 };
            for now in (10..2600).step_by(10) {
                p.update(now, &BTreeSet::new(), None)?;
                peer.update(now, &BTreeSet::new(), None)?;
                let mut out = vec![];
                p.objects.publish_creations(1, &mut out)?;
                for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                    assert!(!peer.receive_mastery_object(&msg.body, 2, now)?);
                    assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                    assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
                    let step = seen.len() as i32;
                    let o = peer.objects.instances.last().unwrap();
                    let atk = o.attack.as_ref().unwrap();
                    assert_eq!(o.motion.right, right);
                    if skill == 21 {
                        if step == 0 {
                            position = [600 + sign * 100, 96, 0];
                        } else {
                            position[0] += sign * (21 + (1.2 * (step - 1) as f32) as i32);
                            position[1] = if step % 2 == 1 { 104 } else { 96 };
                            assert_eq!(now - seen.last().unwrap(), 100);
                        }
                        assert_eq!(o.definition.index, 20002 + step as u32 % 6);
                        assert_eq!(o.level, (step << 16) | i32::from(rank));
                        assert_eq!(o.body_scale(), 1.5 + 0.075 * step as f32);
                        assert_eq!(o.animation.as_ref().unwrap().GetFrameStartTime(2), 200);
                        if rank == 1 {
                            assert_eq!(atk.damage, 184.);
                            let freeze = &atk.active_status[0];
                            assert_eq!(
                                (freeze.probability, freeze.level, freeze.duration),
                                (20., 21, 2000)
                            );
                        }
                    } else {
                        assert_eq!(o.definition.index, 20024 + step as u32);
                        assert_eq!(atk.damage, [1031., 1718.][step as usize]);
                        assert_eq!(o.attached.len(), 1);
                        assert_eq!(o.attached[0].layer, -1);
                        if step == 0 {
                            p.runtime.resources.facing = if right {
                                Direction::Left
                            } else {
                                Direction::Right
                            };
                        } else {
                            position[0] += sign * 360;
                        }
                    }
                    assert_eq!(o.position(), position);
                    seen.push(now);
                }
                p.apply_local_notifications()?;
                assert!(peer.objects.wave_children.is_empty());
            }
            assert_eq!(
                seen.len(),
                if skill == 22 {
                    2
                } else {
                    p.runtime.skills.skills[&21].level_data(1, rank.into(), None) as usize
                }
            );
            assert!(p.objects.instances.is_empty() && peer.objects.instances.is_empty());
        }
    }
    Ok(())
}
