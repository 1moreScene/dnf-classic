//! 只在试探时注入一次接触。其余状态、运动、枪口、子弹及粒子均用实际角色通路。
use super::*;
use crate::{character::grab::GrabFrame, particle_scene::Visual};
use dnf_protocol::peer::{HitPacket, passive_network};

/// 按未转职女枪手 CHR 初始化，从公共技能栏发起动作。
fn player(a: &Archive, kind: usize, right: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [300., 300., 0.], kind, 0, 60, 0)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.objects.install_scene([0x111, 10000], false, [].into());
    p.install_skills(a, &[[6, 5]])?;
    p.runtime.skill_input.entries[0] = Some(ID);
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 真实 CHR、动作、技能和物件表共用原始归档。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 左右五种武器都保留同一锚点。首次后跳才创建冲击波，每次连射只产生一次指定接触。
#[test]
fn at_gunner_spriggan_weapons() -> Result<()> {
    let a = archive()?;
    for (kind, bullet, name) in [
        (0, 22001, "revolver"),
        (1, 22004, "automatic"),
        (2, 22007, "musket"),
        (3, 22010, "handcannon"),
        (4, 22013, "bowgun"),
    ] {
        for right in [false, true] {
            let mut p = player(&a, kind, right)?;
            // 70DC29、70DC56 早于 70DCB6，先以起手时的移动倍率生成本次滑行速度。
            let initial_rate = p.runtime.movement.movement_rate;
            start(&mut p, true)?;
            let dir = if right { 1 } else { -1 };
            let anchor = [300 + dir * 60, 301, 0];
            assert_eq!(p.grab_position(TARGET, [0; 3], 0), Some(anchor));
            assert_eq!(p.grab_frame(), Some(GrabFrame::LandingStart));
            let base = p.runtime.movement.axes[0].parameters;
            assert_eq!(
                (base.straight_speed, base.diagonal_speed, base.acceleration),
                (500, 500, -1500)
            );
            let resolved = base.resolve(p.runtime.resources.facing, false, initial_rate);
            assert_eq!(p.runtime.physics.axes[0].velocity, resolved.velocity);
            assert_eq!(
                p.runtime.physics.axes[0].acceleration,
                resolved.acceleration
            );
            assert_eq!(p.runtime.movement.movement_rate, 1000);
            assert!(
                p.runtime
                    .resources
                    .motions
                    .current_path()
                    .unwrap()
                    .to_ascii_lowercase()
                    .ends_with("/atanimation/trytread.ani")
            );
            assert!(
                p.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.ends_with("/attrytread.ani"))
            );
            let skill = &p.runtime.skills.skills[&ID];
            let shock_damage = skill.fixed_damage(1, None);
            let fixed = skill.fixed_damage(2, None);
            let mut shots = 0;
            let mut shock = None;
            let mut elevated = false;
            let mut shell = false;
            let mut dust = [false; 2];
            let mut landed = false;
            for now in (11..5001).step_by(10) {
                step(&mut p, now, false)?;
                p.advance_particles(&a)?;
                let [x, y, z] = p.runtime.position();
                elevated |= z > 0;
                if p.runtime.action.state == CharacterState::Standing && !landed {
                    assert_eq!(z, 0);
                    assert!(!p.runtime.damage_box_active());
                    landed = true;
                }
                if let Some(key) = p.grab_target() {
                    assert_eq!(key, KEY);
                    assert_eq!(p.grab_position(TARGET, [0; 3], 0), Some(anchor));
                }
                for particle in &p.particles.particles {
                    if let Visual::Animation(path, _) = &particle.visual {
                        let path = path.to_ascii_lowercase();
                        shell |= path.ends_with("/automaticshell.ani");
                        dust[0] |= path.ends_with("/musketdustsmall4.ani");
                        dust[1] |= path.ends_with("/musketdustlarge.ani");
                    }
                }
                for o in &mut p.objects.instances {
                    if o.definition.index == u32::from(SHOCK) {
                        if shock.is_none() {
                            assert_eq!(o.motion.spawn.position, [x as f32, y as f32, 0.]);
                            assert_eq!(o.attack.as_ref().unwrap().damage, shock_damage as f32);
                            assert!(o.excludes_target(TARGET));
                            assert!(!p.runtime.damage_box_active());
                            assert_eq!(p.runtime.physics.axes[2].velocity, 250.);
                            assert_eq!(p.runtime.physics.axes[0].velocity, (-250 * dir) as f32);
                            assert_eq!(
                                p.runtime.resources.motions.motion_snapshot().unwrap().frame,
                                0
                            );
                            assert!((x - 300) * dir > 0);
                        }
                        assert_eq!(*shock.get_or_insert(o.id), o.id);
                        continue;
                    }
                    if o.take_creation(0x111).is_none() {
                        continue;
                    }
                    assert!(shock.is_some());
                    assert_eq!(o.definition.index, bullet);
                    assert_eq!(o.piercing_power, Some(1000));
                    assert_eq!(o.gunner_rotation, Some(-0.785));
                    assert!(o.animation.is_none() && o.collision.is_none());
                    let info = o.attack.as_ref().unwrap();
                    assert_eq!(
                        info.damage,
                        (fixed * 100 / (100 + info.damage_bonus)) as f32
                    );
                    // 先走客户端的队员移动碰撞收尾，钉刺射的追射仍应等待抓取目标消费。
                    o.finish_move_collision()?;
                    assert!(!o.dead);
                    let (hit, flags) = o.take_native_contact_for(Key::Monster(TARGET)).unwrap();
                    assert_eq!(hit.origin, [(300 + dir * 70) as f32, 301., 16.]);
                    assert_eq!(flags, [1, 1]);
                    assert!(o.take_native_contact_for(Key::Monster(TARGET)).is_none());
                    o.finish_native_contact_attempt()?;
                    assert!(o.dead);
                    let flash = format!("/attread{name}.ani");
                    assert!(p.effects.following.iter().any(|e| e.path.ends_with(&flash)
                        && e.mirrored != right
                        && e.animation.speed_percent == p.runtime.resources.animation_percent));
                    assert_eq!(
                        p.runtime.resources.motions.motion_snapshot().unwrap().frame,
                        2
                    );
                    assert!(p.runtime.damage_box_active());
                    assert_eq!(p.runtime.physics.axes[2].velocity, 250.);
                    assert_eq!(p.runtime.physics.axes[0].velocity, (-250 * dir) as f32);
                    assert_eq!(
                        p.runtime.physics.axes[2].acceleration_remaining_ms,
                        p.runtime.physics.axes[0].acceleration_remaining_ms
                    );
                    shots += 1;
                }
            }
            assert_eq!(shots, 5, "{name}/{right}");
            assert_eq!((shell, dust), (kind == 1, [kind == 2; 2]));
            assert!(elevated && landed && p.runtime.damage_box_active());
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(p.grab_target().is_none() && p.objects.instances.is_empty());
            assert!(p.effects.following.is_empty() && p.particles.particles.is_empty());
            assert_eq!(p.particles.generator_count_with_objects(&p.objects), 0);
        }
    }
    Ok(())
}

/// 滑行中途确认时不重启时钟。空挥、失去受体和换房均不得继续发射。
#[test]
fn at_gunner_spriggan_release() -> Result<()> {
    let a = archive()?;
    for mode in 0..4 {
        let mut p = player(&a, 0, true)?;
        start(&mut p, false)?;
        step(&mut p, 121, false)?;
        if mode != 0 {
            let before = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
            assert!(before > 0);
            p.grab_contact(TARGET, CollisionBox::from_bounds([1; 6]));
            p.apply_local_notifications()?;
            assert_eq!(
                p.runtime.resources.motions.motion_snapshot().unwrap().frame,
                before
            );
            step(&mut p, 131, false)?;
            assert!(!p.runtime.damage_box_active());
            match mode {
                1 => p.check_grab_target(&[]),
                2 => p.leave_room_objects(131)?,
                _ => p.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?,
            }
        }
        for t in (141..2501).step_by(10) {
            step(&mut p, t, false)?;
            assert!(p.grab_target().is_none() && p.objects.instances.is_empty());
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.runtime.damage_box_active() && p.effects.following.is_empty());
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("/attrytread.ani"))
        );
    }
    Ok(())
}

/// 回放端不自行申请动作和造弹。验证 22 绑定、定点 15 及运动 15，复用正式身份和销毁入口。
#[test]
fn at_gunner_spriggan_peer() -> Result<()> {
    let a = archive()?;
    let mut local = player(&a, 1, true)?;
    let mut peer = player(&a, 1, true)?;
    peer.runtime.controlling = false;
    peer.objects.install_scene([0x111, 10000], true, [].into());
    let phase = |state, args| StateRequest {
        state: CharacterState::for_job(state),
        arguments: args,
        priority: 0,
        sent: true,
    };
    let confirm = phase(GunnerState::TreadShoot, vec![0, KEY as i32]);
    let fire = phase(GunnerState::TreadShoot, vec![1]);
    peer.receive_state(&phase(GunnerState::TryTread, vec![]))?;
    assert_eq!(peer.peer_grab_request(22, &confirm.arguments), Some(TARGET));
    assert!(peer.receive_state(&confirm).is_err());
    assert!(peer.bind_peer_grab(TARGET, 22));
    peer.receive_state(&confirm)?;
    assert!(peer.receive_state(&confirm).is_err());
    start(&mut local, true)?;
    let mut shock = None;
    let mut shots = 0;
    for now in (11..3001).step_by(10) {
        step(&mut local, now, false)?;
        peer.update(now, &Default::default(), None)?;
        assert!(peer.runtime.pending_request().is_none());
        if shock.is_none()
            && local
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == u32::from(SHOCK))
        {
            assert!(peer.objects.instances.is_empty());
            let mut queue = Vec::new();
            local.objects.publish_creations(1, &mut queue)?;
            let packet = StationaryObjectPacket::<0>::decode_body(&queue[0].body)?;
            let mut bad = packet.clone();
            bad.parameter += 1;
            assert!(!peer.receive_gunner_stationary(bad, 1)?);
            assert!(peer.receive_gunner_stationary(packet.clone(), 1)?);
            shock = Some(packet.identity);
            assert!(!peer.receive_gunner_stationary(packet, 1)?);
            assert!(peer.objects.instances[0].excludes_target(TARGET));
        }
        for o in &mut local.objects.instances {
            let Some(packet) = o.take_creation(passive_network(1)) else {
                continue;
            };
            if shots == 1 {
                // 队长先确认第一发致死，队员收到死亡通知前已提交下一段 05。
                peer.check_grab_target(&[]);
                assert_eq!(peer.grab_target(), None);
            }
            peer.receive_state(&fire)?;
            if shots > 0 {
                assert_eq!(peer.grab_target(), None);
            }
            let id = packet.identity;
            peer.receive_passive(packet.clone())?;
            assert!(peer.receive_passive(packet).is_err());
            let remote = peer.objects.instances.last_mut().unwrap();
            assert_eq!(remote.network_identity(), Some(id));
            assert!(!remote.pending_single_contact(TARGET));
            assert_eq!(
                remote.attack.as_ref().unwrap().damage,
                o.attack.as_ref().unwrap().damage
            );
            let (bounds, _) = o.take_native_contact_for(Key::Monster(TARGET)).unwrap();
            let (contact_x_bits, contact_remaining) =
                crate::combat::hit_dispatch::quantize_hit_contact(bounds);
            let mut hit = HitPacket {
                attacker: id,
                target: [TARGET[0], TARGET[1] + 1],
                contact_x_bits,
                contact_remaining,
                stuck: false,
                random_seed: 0,
            };
            assert!(!remote.accept_single_contact(&hit));
            hit.target = TARGET;
            assert!(remote.accept_single_contact(&hit));
            assert!(!remote.accept_single_contact(&hit));
            o.finish_native_contact_attempt()?;
            peer.objects.receive_destroy(id)?;
            shots += 1;
        }
        peer.advance_particles(&a)?;
        if shots == 5 {
            break;
        }
    }
    peer.objects
        .receive_destroy(shock.context("missing shock packet")?)?;
    assert_eq!(shots, 5);
    assert!(peer.receive_state(&fire).is_err());
    peer.receive_state(&phase(GunnerState::TreadShoot, vec![2]))?;
    peer.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 0,
        sent: true,
    })?;
    peer.objects.advance(4000, peer.runtime.position(), true)?;
    peer.particles.advance(&a, &mut peer.objects, 4000)?;
    assert!(peer.grab_target().is_none() && peer.objects.instances.is_empty());
    assert_eq!(
        peer.particles.generator_count_with_objects(&peer.objects),
        0
    );
    assert!(peer.particles.particles.is_empty());
    Ok(())
}

/// 装填后使用手弩钉刺射。原弹、附加攻击、留在受体上的箭尾分别走一次真实创建和回收。
#[test]
fn at_gunner_spriggan_silver_bowgun() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, 4, false)?;
    p.install_skills(&a, &[[30, 1], [6, 5]])?;
    p.runtime.skill_input.entries[0] = Some(30);
    for now in (1..1501).step_by(10) {
        step(&mut p, now, now == 1)?;
    }
    assert!(p.runtime.common_skills.active(30));
    let silver = &p.runtime.skills.skills[&30];
    let stock = silver.level_data(0, silver.level, None);
    p.runtime.skill_input.entries[0] = Some(ID);
    step(&mut p, 1501, true)?;
    p.grab_contact(TARGET, CollisionBox::from_bounds([1; 6]));
    p.apply_local_notifications()?;
    let mut shots = 0;
    for now in (1511..7001).step_by(10) {
        step(&mut p, now, false)?;
        p.advance_particles(&a)?;
        let Some(index) = p
            .objects
            .instances
            .iter()
            .position(|o| o.pending_single_contact(TARGET) && o.definition.index == 22013)
        else {
            continue;
        };
        let before = p.objects.effects.len();
        let o = &mut p.objects.instances[index];
        let owner = o.take_creation(passive_network(1)).unwrap().identity;
        assert!(o.silver_bullet() && o.motion_emitters.is_empty());
        let (bounds, _) = o.take_native_contact_for(Key::Monster(TARGET)).unwrap();
        o.bullet_contact(TARGET, [240, 301, 0], bounds, Some(&[7]), now, || 30)?;
        o.finish_native_contact_attempt()?;
        let mut out = Vec::new();
        let n = p
            .objects
            .shoot_bullet_impact(index, TARGET, now, &mut out)?
            .unwrap();
        let child = &mut p.objects.instances[n];
        assert_eq!(child.definition.index, 42006);
        let packet = StationaryObjectPacket::<21>::decode_body(&out[0].body)?;
        assert_eq!(packet.owner, p.runtime.network_identity);
        assert_ne!(packet.owner, Some(owner));
        assert_eq!(packet.identity[0], owner[0]);
        assert_eq!(packet.position, [230, 302, 16]);
        assert!(
            child
                .take_native_contact_for(Key::Monster(TARGET))
                .is_some()
        );
        child.finish_native_contact_attempt()?;
        assert!(child.dead);
        p.objects.collect_outputs();
        let mut arrows = p.objects.effects[before..]
            .iter()
            .filter(|e| e.path.ends_with("/silverbowgun.ani"));
        let arrow = arrows.next().context("missing Spriggan silver arrow")?;
        assert!(arrows.next().is_none());
        assert_eq!(arrow.animation.rotation, -0.785);
        assert_eq!(arrow.follow_target, Some(TARGET));
        assert!(!arrow.right);
        shots += 1;
    }
    assert_eq!(shots, 5);
    // 其余弹数必须恰好等于原技能装填数减去 5 发，直接走玩家下一次射击的公共扣数入口。
    for _ in shots..stock {
        assert!(p.runtime.common_skills.consume(30, 7001).is_some());
    }
    assert!(p.runtime.common_skills.consume(30, 7001).is_none());
    assert!(p.objects.effects.is_empty() && p.objects.instances.is_empty());
    assert_eq!(p.particles.generator_count_with_objects(&p.objects), 0);
    assert!(p.particles.particles.is_empty());
    Ok(())
}
