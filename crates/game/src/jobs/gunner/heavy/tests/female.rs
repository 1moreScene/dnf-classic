//! 女枪手的 CHR、AT 武器附层、发射位置和 05、1A、15、13、17 接收链。
use super::*;
use crate::action::Key;
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, HitPacket, ObjectMessage, SET_STATE, SetStatePacket,
};

/// 05 与 1A 严格按控制席发送顺序重放，不替接收席预测拔枪、发射和收招。
pub(super) fn relay(local: &mut PlayerCharacter, peer: &mut PlayerCharacter) -> Result<Option<u8>> {
    let mut notifications = Vec::new();
    local.apply_notifications(Some(&mut notifications))?;
    let mut direction = None;
    for msg in notifications {
        match msg.opcode {
            CHANGE_SKILL_EFFECT if SkillEffectPacket::<4>::decode_body(&msg.body).is_ok_and(|packet| packet.skill == 73) => {
                let release = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                assert!(peer.receive_cannon_release(release));
                assert!(!peer.receive_cannon_release(release));
            }
            CHANGE_SKILL_EFFECT => {
                let effect = SkillEffectPacket::<1>::decode_body(&msg.body)?;
                direction = Some(effect.data[0]);
                assert!(peer.receive_skill_effect(effect)?);
            }
            SET_STATE => {
                let packet = SetStatePacket::decode_body(&msg.body)?;
                assert_eq!(
                    Some([packet.network_id, packet.object_id]),
                    peer.runtime.network_identity
                );
                peer.receive_state(&StateRequest {
                    state: CharacterState::from_native(packet.state.into()),
                    arguments: packet.arguments,
                    priority: 0,
                    sent: true,
                })?;
            }
            _ => {}
        }
    }
    Ok(direction)
}

/// 控制席只对已发布且已注销的对象发出 17，接收席按同一身份释放。
pub(super) fn retire(local: &mut PlayerCharacter, peer: &mut PlayerCharacter, t: i32) -> Result<usize> {
    let mut messages = Vec::new();
    local.objects.publish_removals(&mut messages)?;
    let owner = local.runtime.network_identity.unwrap();
    let mut count = 0;
    for message in messages {
        if let Some(ObjectMessage::Destroy(id)) =
            ObjectMessage::decode(&message, [0; 2], owner, |_| None)?
        {
            peer.objects.receive_destroy(id)?;
            count += 1;
        }
    }
    peer.objects.advance(t, peer.runtime.position(), true)?;
    Ok(count)
}

/// 两席都从女枪手实际学习表读取技能列。接收席禁止自行创建攻击物件。
fn pair(a: &Archive, skill: i32, right: bool) -> Result<(PlayerCharacter, PlayerCharacter)> {
    let mut local = player_for(a, 5)?;
    let mut peer = player_for(a, 5)?;
    for p in [&mut local, &mut peer] {
        p.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
    }
    local.runtime.skill_input.entries[0] = Some(skill);
    peer.runtime.controlling = false;
    peer.objects.install_scene([0x111, 10000], true, [].into());
    directed_update(&mut local, 1, true, false)?;
    peer.update(1, &Default::default(), None)?;
    relay(&mut local, &mut peer)?;
    let voice = match skill {
        GATLING => "FG_GATTLING",
        FLAME => "FG_FGUN",
        BBQ => "R_FG_BBQ",
        _ => unreachable!(),
    };
    assert!(
        local
            .runtime
            .resources
            .outputs
            .iter()
            .any(|v| matches!(v, ActionOutput::SoundResource(s) if s == voice))
    );
    Ok((local, peer))
}

/// 只检查当前已经挂接的层，避免错误地用预载但没有绘制的 ANI 通过验证。
pub(super) fn layer<'a>(p: &'a PlayerCharacter, suffix: &str) -> &'a EffectAnimation {
    p.effects
        .animations
        .iter()
        .find(|v| v.attached && v.path.ends_with(suffix))
        .unwrap_or_else(|| panic!("missing {suffix}"))
}

/// 71D6B8 修正一次性闪光和 PTL 共用的散布，45 度射击时横轴沿用同一次 Z 抽样。
fn check_shot(p: &PlayerCharacter, packet: &PassiveObjectPacket, up: bool) {
    let f = p
        .objects
        .effects
        .iter()
        .rev()
        .find(|f| f.path.contains("gatlingshoot"))
        .unwrap();
    let [x, y, z] = p.runtime.position();
    let sign = if packet.motion.right { 1 } else { -1 };
    let [u, v, w] = f.position;
    let dz = w - z + if up { 18 } else { 13 };
    assert!((-5..5).contains(&(v - y)));
    assert!(if up {
        (-3..3).contains(&dz)
    } else {
        (-5..5).contains(&dz)
    });
    assert_eq!(u - x, sign * (-22 + if up { dz } else { 0 }));
    let [dx, dz] = if up { [148, 155] } else { [175, 57] };
    assert_eq!(packet.motion.position, [u + sign * dx, v, w + dz]);
}

/// 按住再松开上方向键，检查两次 1A、实际出弹间隔和弹壳按自身时钟清理。
#[test]
fn gunner_heavy_female_gatling() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for right in [true, false] {
        let (mut local, mut peer) = pair(&a, GATLING, right)?;
        for p in [&local, &peer] {
            assert_eq!(layer(p, "/atfrontrapid1a.ani").layer, 3000);
            assert_eq!(layer(p, "/atfrontrapid1b.ani").layer, -1);
        }
        let mut shots = Vec::new();
        let mut directions = Vec::new();
        let mut retired = 0;
        let mut overheat = false;
        let mut saw_shell = false;
        for t in (11..3001).step_by(10) {
            peer.update(t, &Default::default(), None)?;
            directed_update(&mut local, t, t % 300 == 1, (601..1001).contains(&t))?;
            if let Some(direction) = relay(&mut local, &mut peer)? {
                directions.push(direction);
            }
            let mut out = Vec::new();
            local.objects.publish_creations(1, &mut out)?;
            for m in out {
                let packet = PassiveObjectPacket::decode_body(&m.body)?;
                let up = directions.last() == Some(&2);
                assert_eq!(packet.index, if up { 22202 } else { 22200 });
                assert_eq!(packet.motion.right, right);
                check_shot(&local, &packet, up);
                for p in [&local, &peer] {
                    let name = if up {
                        "/gatlinggunshootup.ani"
                    } else {
                        "/gatlinggunshootfront.ani"
                    };
                    assert_eq!(layer(p, name).offset, [-22, if up { 18 } else { 13 }]);
                    let gun = if up {
                        "/atuprapid2a.ani"
                    } else {
                        "/atfrontrapid2a.ani"
                    };
                    assert_eq!(layer(p, gun).layer, 3000);
                }
                let id = packet.identity;
                peer.receive_passive(packet)?;
                assert_eq!(
                    peer.objects.instances.last().unwrap().network_identity(),
                    Some(id)
                );
                shots.push(t);
            }
            if local
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("/gatlingoverheat.ani"))
            {
                assert_eq!(layer(&local, "/gatlinggunoverheat.ani").offset, [-22, 13]);
                overheat = true;
            }
            for s in &local.particles.particles {
                if let crate::particle_scene::Visual::Animation(path, _) = &s.visual
                    && path.ends_with("/gatlingshell.ani")
                {
                    let [x, _, z] = s.motion.spawn.position;
                    assert_eq!(x, if right { -22. } else { 22. });
                    assert!((-18. ..=-13.).contains(&z));
                    saw_shell = true;
                }
            }
            local.objects.advance(t, local.runtime.position(), true)?;
            local.advance_particles(&a)?;
            retired += retire(&mut local, &mut peer, t)?;
            peer.advance_particles(&a)?;
        }
        assert_eq!(directions, [2, 1]);
        assert_eq!(shots.len(), 14);
        assert_eq!(retired, 14);
        assert_eq!(shots[13] - shots[1], 1200);
        assert!(overheat && saw_shell);
        assert_eq!(local.runtime.action.state, CharacterState::Standing);
        assert_eq!(peer.runtime.action.state, CharacterState::Standing);
        assert!(local.objects.instances.is_empty() && peer.objects.instances.is_empty());
        assert!(local.particles.particles.is_empty() && local.objects.effects.is_empty());
    }
    Ok(())
}

/// 22201 经真实发布和接收接口只创建一次，左向也使用画面坐标上的武器发光偏移。
#[test]
fn gunner_heavy_female_flame() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for right in [true, false] {
        let (mut local, mut peer) = pair(&a, FLAME, right)?;
        assert_eq!(layer(&local, "/flamethrower/atfrontrapid1b.ani").layer, -1);
        let mut sent = None;
        let mut phases = BTreeSet::new();
        for t in (11..4501).step_by(10) {
            peer.update(t, &Default::default(), None)?;
            directed_update(&mut local, t, true, false)?;
            relay(&mut local, &mut peer)?;
            let mut out = Vec::new();
            local.objects.publish_creations(1, &mut out)?;
            for m in out {
                let packet = StationaryObjectPacket::<0>::decode_body(&m.body)?;
                assert_eq!(packet.position, [if right { 444 } else { 156 }, 300, 65]);
                assert!(sent.replace(packet.identity).is_none());
                assert!(peer.objects.instances.is_empty());
                assert!(!peer.receive_gunner_stationary(packet.clone(), 2)?);
                assert!(peer.receive_gunner_stationary(packet.clone(), 1)?);
                assert!(!peer.receive_gunner_stationary(packet.clone(), 1)?);
                for p in [&local, &peer] {
                    assert_eq!(layer(p, "/body_glow_woman.ani").offset, [0, 0]);
                    assert_eq!(
                        layer(p, "/weapon_glow.ani").offset,
                        [if right { 13 } else { -13 }, 14]
                    );
                    assert_eq!(layer(p, "/flamethrower/atfrontrapid2a.ani").layer, 3000);
                    let o = &p.objects.instances[0];
                    assert_eq!(o.position(), packet.position.map(i32::from));
                    assert_eq!(o.attack.as_ref().unwrap().damage_bonus, -61);
                }
            }
            local.objects.advance(t, local.runtime.position(), true)?;
            // 故意延迟 17。接收席即使已经播完末段，也不能提前注销相同网络身份。
            peer.objects.advance(t, peer.runtime.position(), true)?;
            for o in &local.objects.instances {
                phases.insert(o.animation_path().to_owned());
            }
        }
        assert!(phases.iter().any(|p| p.ends_with("/fire_loop.ani")));
        assert!(phases.iter().any(|p| p.ends_with("/fire_end.ani")));
        assert_eq!(peer.objects.instances.len(), 1);
        assert_eq!(peer.objects.instances[0].network_identity(), sent);
        assert_eq!(retire(&mut local, &mut peer, 4501)?, 1);
        assert!(local.objects.instances.is_empty() && peer.objects.instances.is_empty());
        assert_eq!(local.runtime.action.state, CharacterState::Standing);
        assert_eq!(peer.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 喷火器指令与格林机枪共享末三个输入，检查完整指令优先级、末键持续、松开和命中停顿。
#[test]
fn gunner_heavy_female_flame_hold() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for command in [true, false] {
        for early in [true, false] {
            let mut p = player_for(&a, 5)?;
            p.runtime.skill_input.entries[0] = Some(FLAME);
            let b = &p.skill_environment.bindings;
            let [left, down, right, attack] = [
                LogicalKey::Left,
                LogicalKey::Down,
                LogicalKey::Right,
                LogicalKey::Attack,
            ]
            .map(|key| b.keys[&(key as i32)].key);
            let key = if command { attack } else { b.shortcuts[0] };
            let mut device = BindingInputContext::default();
            let mut phases = Vec::new();
            let mut progress = 0.;
            for now in (10..=4500).step_by(10) {
                device.primary.set_key(left, command && now == 10);
                device.primary.set_key(down, command && now == 30);
                device.primary.set_key(right, command && now == 50);
                device
                    .primary
                    .set_key(key, (70..if early { 900 } else { 3200 }).contains(&now));
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut device, &mut p.runtime, true);
                p.update(now, &held, None)?;
                if let Some(q) = p.runtime.pending_request()
                    && q.state == state()
                {
                    assert_eq!(q.arguments[0], FLAME, "command={command}");
                    phases.push((now, q.arguments[1]));
                }
                p.apply_local_notifications()?;
                if now == 700 {
                    progress = p.skill_hold(FLAME).unwrap().progress;
                    assert!(progress > 0.);
                    p.runtime.pause_for_hit(100)?;
                } else if now == 800 {
                    assert_eq!(p.skill_hold(FLAME).unwrap().progress, progress);
                }
                p.objects.advance(now, p.runtime.position(), true)?;
                if !early && phases.len() >= 2 && now == phases[1].0 + 2550 {
                    // 火焰自身计时已经超过 L1，角色因命中停顿仍在射击。
                    assert!(p.skill_hold(FLAME).unwrap().active);
                    assert_eq!(p.objects.instances.len(), 1);
                    assert!(
                        p.objects.instances[0]
                            .animation_path()
                            .ends_with("/fire_end.ani")
                    );
                }
            }
            assert_eq!(phases.len(), 3);
            assert_eq!(phases[0], (70, 0));
            assert_eq!(phases[1].1, 1);
            assert_eq!(
                phases[2],
                (if early { 900 } else { phases[1].0 + 2500 + 100 }, 1)
            );
            assert!(!p.skill_hold(FLAME).unwrap().active);
            assert!(p.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 原 20 在两席确认相同的对象身份，26 的十颗子弹只允许指定目标消费一次。
#[test]
fn gunner_heavy_female_bbq_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (mut local, mut peer) = pair(&a, BBQ, true)?;
    let target = [0x211, 7];
    let knee = CharacterState::for_job(GunnerState::AerialKnee);
    assert_eq!(local.runtime.action.state, knee);
    assert_eq!(local.runtime.resources.motions.attack.lift_up, 424);
    assert_eq!(peer.runtime.action.state, knee);
    local.grab_contact(
        target,
        crate::collision::CollisionBox {
            origin: [0.; 3],
            size: [0.; 3],
        },
    );
    let confirmation = local.runtime.pending_request().unwrap();
    assert_eq!(confirmation.arguments, [14, 0x211, 7]);
    assert!(peer.bind_peer_grab(target, 20));
    relay(&mut local, &mut peer)?;
    assert_eq!(local.grab_target(), Some(GetObjectId(target)));
    assert_eq!(peer.grab_target(), local.grab_target());
    let mut drew = false;
    let mut hits = 0;
    let mut retired = 0;
    for t in (11..3501).step_by(10) {
        peer.update(t, &Default::default(), None)?;
        directed_update(&mut local, t, false, false)?;
        relay(&mut local, &mut peer)?;
        if !drew && peer.runtime.action.state == state() {
            drew = true;
            assert_eq!(layer(&peer, "/atuprapid1a.ani").layer, 3000);
        }
        let mut out = Vec::new();
        local.objects.publish_creations(1, &mut out)?;
        for m in out {
            let packet = PassiveObjectPacket::decode_body(&m.body)?;
            assert_eq!(packet.index, 22217);
            // 观察席先解除拘束，仍按确认身份接收控制席已发出的上射子弹。
            if hits > 0 {
                peer.check_grab_target(&[]);
                assert_eq!(peer.grab_target(), None);
            }
            check_shot(&local, &packet, true);
            for p in [&local, &peer] {
                assert_eq!(layer(p, "/gatlinggunshootup.ani").offset, [0, 0]);
            }
            peer.receive_passive(packet.clone())?;
            assert!(peer.receive_passive(packet).is_err());
        }
        local.objects.advance(t, local.runtime.position(), true)?;
        for o in &mut local.objects.instances {
            if let Some((point, flags)) = o.take_native_contact_for(Key::Monster(target)) {
                assert_eq!(flags, [1, 1]);
                assert!(t - o.motion.spawn.at >= 50);
                let id = o.network_identity().unwrap();
                let copy = peer
                    .objects
                    .instances
                    .iter_mut()
                    .find(|o| o.network_identity() == Some(id))
                    .unwrap();
                let (x, rest) = crate::combat::hit_dispatch::quantize_hit_contact(point);
                let mut hit = HitPacket {
                    attacker: id,
                    target: [0x211, 8],
                    contact_x_bits: x,
                    contact_remaining: rest,
                    stuck: hits % 2 == 1,
                    random_seed: 0,
                };
                assert!(!copy.accept_single_contact(&hit));
                hit.target = target;
                assert!(copy.accept_single_contact(&hit));
                assert!(!copy.accept_single_contact(&hit));
                o.finish_native_contact_attempt()?;
                hits += 1;
            }
        }
        retired += retire(&mut local, &mut peer, t)?;
        local.advance_particles(&a)?;
        peer.advance_particles(&a)?;
    }
    assert!(drew);
    assert_eq!(hits, 10);
    assert_eq!(retired, 10);
    for p in [&local, &peer] {
        assert_eq!(p.grab_target(), None);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}
