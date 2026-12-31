/// 23067 同时覆盖本机、观察席、左右、出现时打断、待机时打断及攻击帧二结束角色施法。
#[test]
fn witch_pluto_peers() -> Result<()> {
    use crate::{
        jobs::player::PlayerCharacter,
        particle_scene::{ParticleScene, Visual},
    };
    let a = crate::test_archive()?;
    let template = Arc::new(ObjectDefinition::load(&a, 23067)?);
    let owner = [0x111, 7];
    let mut p = PlayerCharacter::load_job(&a, 3, [420., 230., 0.], 4, 0, 60, 4)?;
    p.install_skills(&a, &[[109, 1]])?;
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    for remote in [false, true] {
        p.runtime.controlling = !remote;
        for right in [false, true] {
            let sign = if right { 1 } else { -1 };
            for stop in [2, 3, 4] {
                let mut w = ObjectWorld::default();
                w.install_scene(owner, remote, [].into());
                w.create_stationary(
                    template.clone(),
                    [420, 230, 0],
                    right,
                    321,
                    0,
                    (dnf_protocol::peer::passive_network(0), Some(91)),
                )?;
                let o = &mut w.instances[0];
                o.install_mage_parameters(&p.runtime, &mut p.skill_environment.modifier, &[])?;
                assert_eq!(o.attack.as_ref().unwrap().damage, 321.);
                let mut states = p.runtime.resources.statuses.empty_like();
                let hold = AttackActiveStatus {
                    status: 16,
                    level: 1,
                    duration: 1000,
                    ..Default::default()
                };
                states.set_monster(ActiveStatus::Hold, &hold, Default::default(), 0)?;
                assert!(o.pluto_releases(false, &states));
                o.release_pluto_monster(&mut states, owner, true, 0)?;
                assert!(states.has(ActiveStatus::Hold) && states.outgoing.is_empty());
                o.release_pluto_monster(&mut states, owner, false, 0)?;
                o.release_pluto_monster(&mut states, owner, false, 0)?;
                assert!(!states.has(ActiveStatus::Hold));
                assert_eq!(states.outgoing.len(), 1);
                let clear = &states.outgoing[0];
                assert_eq!(
                    (clear.target, clear.status, clear.level, clear.duration),
                    (owner, 16, 0, 0)
                );
                let mut end = 0;
                if stop >= 3 {
                    end = o.attached[0].clock.clip.duration_ms();
                    o.attached[0].clock.advance(end)?;
                    o.advance_device(end, &mut Vec::new())?;
                    assert_eq!(o.mage_device.as_ref().unwrap().phase, 3);
                }
                if stop == 4 {
                    let start = end + o.mage_device.as_ref().unwrap().duration;
                    o.advance_device(start - 1000, &mut Vec::new())?;
                    o.advance_device(start, &mut Vec::new())?;
                    assert_eq!(o.attached.len(), 5);
                    assert_eq!(o.animation.as_ref().unwrap().clip.duration_ms(), 1040);
                    for dt in [159, 160, 239, 240, 319, 320, 560, 1039, 1040] {
                        end = start + dt;
                        for layer in &mut o.attached {
                            layer.clock.advance(end)?;
                        }
                        o.animation.as_mut().unwrap().advance(end)?;
                        o.animation_sounds();
                        o.advance_device(end, &mut Vec::new())?;
                        assert_eq!(o.take_device_event(), (dt == 160).then_some(23067));
                        assert_eq!(!o.attack_boxes().is_empty(), (160..320).contains(&dt));
                        if dt == 160 {
                            o.finish_pluto(end)?;
                            assert_eq!(o.mage_device.as_ref().unwrap().phase, 4);
                            assert!(o.outputs.iter().any(|(_,at,_,cmd)|*at==[420+sign*300,230,0]&&matches!(cmd,Command::Sound(tag) if tag=="FCRAFT_PLUTO_PUNCH")));
                            assert_eq!(o.position(), [420, 230, 0]);
                        }
                        if dt == 560 {
                            assert_eq!(o.attached.len(), 4);
                        }
                    }
                }
                o.finish_pluto(end)?;
                o.finish_pluto(end)?;
                assert_eq!(o.mage_device.as_ref().unwrap().phase, 5);
                assert!(o.animation.is_none() && o.attached.is_empty() && !o.attack_enabled);
                let origins = o
                    .outputs
                    .iter()
                    .filter_map(|(_, at, _, cmd)| {
                        matches!(cmd, Command::ParticleAt(_)).then_some(*at)
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    origins,
                    [
                        [420, 230, 100],
                        [420 + sign * 375, 230, 80],
                        [420 + sign * 166, 230, 88]
                    ]
                );
                assert_eq!(
                    o.outputs
                        .iter()
                        .filter(|(_, _, _, cmd)| matches!(cmd, Command::Shake([15, 200])))
                        .count(),
                    1
                );
                let mut scene = ParticleScene::default();
                scene.quality = 2;
                for dt in [0, 49, 50, 79, 80, 119, 120, 159, 160, 359, 360] {
                    let o = &mut w.instances[0];
                    o.advance_device(end + dt, &mut Vec::new())?;
                    o.fusion_graphics(&mut scene, end + dt)?;
                    assert_eq!(o.dead, !remote && dt >= 360);
                    assert_eq!(
                        o.mage_device.as_ref().unwrap().fire_start,
                        [160, 0, 80, 50, 120, 0].map(|v| (dt >= v).then_some(end + v))
                    );
                    scene.advance(&a, &mut w, end + dt)?;
                    if dt == 0 {
                        assert_eq!(scene.particles.iter().filter(|p|matches!(&p.visual,Visual::Animation(path,_) if path.to_ascii_lowercase().contains("plutopunch"))).count(),8);
                    }
                }
            }
        }
    }
    Ok(())
}

/// 经 13h 六次回调命中受束缚的真实角色。仅目标控制席且非 STUCK 时提交一次零级 0E。
#[test]
fn witch_pluto_hit() -> Result<()> {
    use crate::{
        combat::{character_hit::receive_attack_hit, damage::DamageRules},
        jobs::player::PlayerCharacter,
    };
    use dnf_protocol::peer::{HitPacket, passive_network};
    let a = crate::test_archive()?;
    let rules = DamageRules::load(&a)?;
    let template = Arc::new(ObjectDefinition::load(&a, 23067)?);
    let owner = [0x111, 7];
    let id = [0x111, 22];
    for stuck in [false, true] {
        for local in [false, true] {
            let mut p = PlayerCharacter::load_job(&a, 3, [320., 230., 0.], 4, 0, 60, 4)?;
            p.install_skills(&a, &[[109, 1]])?;
            p.runtime.network_identity = Some(owner);
            p.skill_environment.network_identity = Some(owner);
            p.runtime.controlling = !local;
            let attack = crate::global::skill::GetPower(&p.runtime.skills.skills[&109], 7, Some(&mut p.skill_environment.modifier));
            p.objects.install_scene(owner, local, [].into());
            p.objects.create_stationary(
                template.clone(),
                [320, 230, 0],
                true,
                attack,
                0,
                (passive_network(0), Some(91)),
            )?;
            let mut o = p.objects.instances.pop().unwrap();
            o.install_mage_parameters(&p.runtime, &mut p.skill_environment.modifier, &[])?;
            let ready = o.attached[0].clock.clip.duration_ms();
            o.attached[0].clock.advance(ready)?;
            o.advance_device(ready, &mut Vec::new())?;
            let start = ready + o.mage_device.as_ref().unwrap().duration;
            o.advance_device(start, &mut Vec::new())?;
            o.animation.as_mut().unwrap().advance(start + 160)?;
            o.advance_device(start + 160, &mut Vec::new())?;
            assert_eq!(o.attack_boxes(), [[0, -75, -40, 470, 150, 240]]);
            let mut t = PlayerCharacter::load_job(&a, 0, [400., 230., 0.], 0, 0, 60, 3)?;
            t.runtime.network_identity = Some(id);
            t.runtime.hp.value = t.runtime.attributes.integer("[hp max]")?;
            t.runtime.controlling = local;
            assert!(t.runtime.set_active_status(
                ActiveStatus::Hold,
                1,
                1000,
                &[],
                Default::default()
            )?);
            let packet = HitPacket {
                attacker: o.local_identity(),
                target: id,
                contact_x_bits: 400f32.to_bits(),
                contact_remaining: [230, 40, 10, 0, 20],
                stuck,
                random_seed: 123,
            };
            let hit = HitPacket::decode_body(&packet.encode_body())?;
            let result = receive_attack_hit(&hit, &mut p, &mut t, &rules, Some(&mut o))?;
            assert!(result.received);
            assert_eq!(
                t.runtime.has_active_status(ActiveStatus::Hold),
                stuck || !local
            );
            assert_eq!(
                t.runtime
                    .resources
                    .statuses
                    .outgoing
                    .iter()
                    .filter(|p| p.status == 16 && p.level == 0 && p.duration == 0 && p.target == id)
                    .count(),
                usize::from(!stuck && local)
            );
        }
    }
    Ok(())
}
