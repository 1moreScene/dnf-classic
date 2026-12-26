//! 施法、生成对象和网络通知均通过角色入口。沼泽与回收光球使用不同的计时基准。
use super::*;
use crate::character::equipment_effects::{AuraActor, AuraChanges};
use crate::combat::target_kind::TargetKind;
use dnf_protocol::peer::SkillEffectPacket;

/// 63C3B1 使用半开屏幕边界，639F40 可在同一帧覆盖先前的震动。
#[test]
fn soulbringer_blache_camera() {
    use crate::passive_object::{CameraShake, ObjectWorld};
    for (point, visible) in [
        ([0, 0], true),
        ([639, 479], true),
        ([-1, 0], false),
        ([0, -1], false),
        ([640, 0], false),
        ([0, 480], false),
    ] {
        let mut world = ObjectWorld::default();
        let mut camera = CameraShake::default();
        world.shake_in_view([20, 40, 0], [7, 250]);
        let in_view = |source| {
            assert_eq!(source, [20, 40, 0]);
            (0..640).contains(&point[0]) && (0..480).contains(&point[1])
        };
        camera.consume_world(&mut world, 100, in_view);
        let moved = (100..350).step_by(10).any(|now| {
            camera.advance(now);
            camera.offset != [0, 0]
        });
        assert_eq!(moved, visible);
        camera.advance(350);
        assert_eq!(camera.offset, [0, 0]);
        world.shake_in_view([20, 40, 0], [7, 250]);
        world
            .outputs
            .push((1, [0; 3], false, crate::action::Command::Shake([0, 0])));
        camera.consume_world(&mut world, 400, in_view);
        for now in (400..650).step_by(10) {
            camera.advance(now);
            assert_eq!(camera.offset, [0, 0]);
        }
    }
}

/// 实际投递一帧的范围变化，覆盖怪物分类、友军和退场。
fn scan(
    p: &mut PlayerCharacter,
    a: &mut AuraChanges,
    now: i32,
    point: [i32; 3],
) -> Vec<(u16, i32, f32)> {
    let owner = AuraActor {
        identity: [0x111, 22],
        team: 0,
        position: point,
        excluded: false,
    };
    let mut actors = vec![owner];
    let targets = [
        (TargetKind::Normal, false),
        (TargetKind::Special, true),
        (TargetKind::Boss, false),
        (TargetKind::Hell, true),
        (TargetKind::Champion, true),
    ];
    actors.extend((1..=5).map(|id| AuraActor {
        identity: [0x211, id],
        team: 1,
        ..owner
    }));
    a.begin(&actors);
    a.source(&p.runtime, p.skill_environment.modifier.mode);
    a.character(owner.identity, &p.runtime);
    for (target, kind) in actors.iter().skip(1).zip(targets) {
        a.targets.insert(target.identity, kind);
    }
    p.advance_skill_auras(now, owner, &actors, a);
    let mut changes = Vec::new();
    a.append_to(&mut changes);
    changes
        .into_iter()
        .filter_map(|(id, c)| matches!(c.kind, 11 | 33).then_some((id[1], c.kind, c.value)))
        .collect()
}

/// 攻击前后仅控制端创建，播放结束再结算。击杀坐标保留符号，作用量和持续时间按 SKL 查取。
#[test]
fn soulbringer_blache_recovery() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = soul(&a, &[87, 84, 75])?;
    let mut peer = soul(&a, &[87, 84, 75])?;
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    p.particles.set_effect_rate(2);
    peer.particles.set_effect_rate(0);
    let mut dev = crate::input::BindingInputContext::default();
    let map = plain();
    let mut changes = AuraChanges::default();
    let mut started_bonus = false;
    let mut field = None;
    let mut sent = None;
    let mut max_tail = [0; 2];
    let mut shake = Vec::new();
    let mut camera = crate::passive_object::CameraShake::default();
    let mut projected = 0;
    let keys = [(200, 1), (2400, 2), (4700, 0)];
    for now in (10..=18000).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        for (i, key) in b.shortcuts.iter().enumerate().take(3) {
            dev.primary.set_key(*key, keys.contains(&(now, i)));
        }
        let held = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &held, Some(&map))?;
        peer.update(now, &BTreeSet::new(), Some(&map))?;
        let request = p.runtime.pending_request().cloned();
        p.apply_local_notifications()?;
        if let Some(q) = request {
            peer.receive_state(&q)?;
        }
        let _ = p.skill_environment.inventory.take_request();
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        for msg in out
            .iter()
            .filter(|m| m.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT)
        {
            let h = PassiveObjectHeader::decode(&msg.body)?;
            assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
            if h.index == 20053 {
                field = Some((
                    now,
                    p.objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 20053)
                        .unwrap()
                        .position(),
                ));
                p.object_kill(h.identity, [100, 200, 0], 100);
                assert!(p.take_absorptions().is_empty());
            }
            if h.index == 20054 {
                sent = Some(now);
                for _ in 0..11 {
                    p.object_kill(h.identity, [-10, 199, 20], 101);
                }
                let msgs = p.take_absorptions();
                assert_eq!(msgs.len(), 10);
                let msg = msgs[0];
                for msg in msgs {
                    let wire = msg.message();
                    let p87 = SkillEffectPacket::<6>::decode_body(&wire.body)?;
                    assert_eq!((wire.opcode, p87.skill), (0x1a, 87));
                    assert_eq!(p87.data, [246, 255, 200, 0, 70, 0]);
                    let mut other = p87;
                    other.identity[1] += 1;
                    assert!(!peer.receive_absorption(other));
                    assert!(!p.receive_absorption(p87));
                    assert!(peer.receive_absorption(p87));
                }
                assert!(!peer.receive_absorption(msg));
            }
        }
        if let Some((at, center)) = field {
            let age = now - at;
            let mut point = center;
            if (10..500).contains(&age) {
                point[0] += 1000;
            }
            let rows = scan(&mut p, &mut changes, now, point);
            if (250..500).contains(&age) || now == 18000 {
                assert_eq!(rows, vec![], "age={age}");
            } else if sent.is_none() || sent == Some(now) {
                assert_eq!(rows.len(), 10, "age={age} {rows:?}");
                for (i, rate) in [1., 0.5, 0.5, 0.5, 0.3].into_iter().enumerate() {
                    for (kind, value) in [(11, -500.), (33, 10.)] {
                        assert!(
                            rows.iter().any(|&(id, k, v)| id == i as u16 + 1
                                && k == kind
                                && (v - value * rate).abs() < 0.001),
                            "{rows:?}"
                        );
                    }
                }
            }
            for (_, _, _, cmd) in &p.objects.outputs {
                if let crate::action::Command::Shake(s) = cmd {
                    shake.push(*s);
                }
            }
            camera.consume_world(&mut p.objects, now, |source| {
                projected += 1;
                assert_eq!(source, center);
                true
            });
        }
        if let Some(at) = sent.filter(|&at| now > at) {
            if now - at >= 1810 && !started_bonus {
                let mut projection =
                    crate::character::equipment_effects::StatusProjection::default();
                let mut attrs = p.runtime.attributes.clone();
                let base = attrs.integer("[magical attack]")?;
                projection.sync(
                    &mut attrs,
                    p.runtime.common_skills.changes().cloned().collect(),
                )?;
                assert_eq!(attrs.integer("[magical attack]")?, base + 60);
                projection.sync(&mut attrs, vec![])?;
                assert_eq!(attrs.integer("[magical attack]")?, base);
                started_bonus = true;
            }
            for (i, side) in [&p, &peer].into_iter().enumerate() {
                assert!(side.runtime.common_skills.visuals().all(|v| v.icon.is_none()));
                let layers = &side.effects.flying;
                let count = layers
                    .iter()
                    .filter(|(e, _)| e.path.contains("/blache/balltail"))
                    .count();
                max_tail[i] = max_tail[i].max(count);
                let rewards = side
                    .runtime
                    .common_skills
                    .changes()
                    .filter(|c| c.kind == 1 && c.value == 6.)
                    .count();
                if now - at < 1800 {
                    assert_eq!(rewards, 0);
                    if now - at < 1200 {
                        assert_eq!(count, 0);
                        assert_eq!(layers.len(), 10);
                        assert!(layers.iter().all(|(e, _)| e.position == [-10, 200, 70]));
                    }
                } else if now - at > 1800 {
                    assert_eq!(rewards, 10, "now={now} at={at} tail={max_tail:?}");
                    assert!(layers.is_empty());
                }
            }
        }
    }
    assert!(projected > 0);
    assert_eq!(shake, [[0, 0], [30, 300]]);
    assert!(sent.is_some() && started_bonus);
    assert_eq!(max_tail, [150, 30]);
    for side in [&mut p, &mut peer] {
        check_sound(side, "FLENSE_GET", 10);
        let expires = sent.unwrap() + 1800 + 30000;
        side.update(expires - 1000, &BTreeSet::new(), Some(&map))?;
        assert!(side.runtime.common_skills.active(87));
        assert!(side.runtime.common_skills.visuals().all(|v| v.icon.is_none()));
        side.update(50000, &BTreeSet::new(), Some(&map))?;
        assert!(!side.runtime.common_skills.active(87));
    }
    Ok(())
}
