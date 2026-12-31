//! 真实施法者和观察席均使用原技能、对象注册表与完整 15h 运动块。
use super::*;
use crate::{
    action::appendage::elemental_weak::Reduction,
    character::{StateRequest, attributes::AttributeValue},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket};

/// 角色协议的低四位转职、高四位觉醒必须同时满足，随后才读前置和 SP。
#[test]
fn mage_elementalist_awakening_learning() -> Result<()> {
    use crate::skill::learning::{load, maximum, prepare, teacher_limit};
    use dnf_protocol::{Character, skill::SkillInfo};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 3,
        growth: 1,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for (id, limit, cap, cost) in [(73, 10, 6, 30), (74, 20, 7, 50)] {
        let data = load(&a, 3, id)?;
        let mut info = SkillInfo {
            sp: 100,
            ..Default::default()
        };
        for growth in [0, 1, 2, 0x12, 0x13, 0x14] {
            c.growth = growth;
            assert_eq!(maximum(&data, id, &c), Ok(0));
            assert_eq!(prepare(&data, id, &c, &info), Err(1250));
        }
        c.growth = 0x11;
        assert_eq!(teacher_limit(&data, c.growth), Some(limit));
        assert_eq!(maximum(&data, id, &c), Ok(limit));
        if id == 74 {
            for slot in 0..4 {
                assert_eq!(prepare(&data, id, &c, &info), Err(13060));
                info.skills.push([slot, 61 + slot, 2]);
            }
        }
        assert_eq!(prepare(&data, id, &c, &info).unwrap().sp, 100 - cost);
        info.skills.push([5, id, cap - 1]);
        assert_eq!(prepare(&data, id, &c, &info).unwrap().level, cap);
        info.skills.last_mut().unwrap()[2] = cap;
        assert_eq!(prepare(&data, id, &c, &info), Err(1250));
    }
    Ok(())
}

/// 预先安装火系权重，保证普通和最终晶石都能在同一元素上比较。
fn actor(a: &Archive, kind: usize, remote: bool) -> Result<PlayerCharacter> {
    elemental_actor(a, kind, remote, 15, [0x111, 7])
}

/// 单系权重使晶石来自确定的技能和角色，命中附加仍按实际 ATK 元素判定。
fn elemental_actor(
    a: &Archive,
    kind: usize,
    remote: bool,
    skill: u8,
    owner: [u16; 2],
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [400., 230., 0.], kind, 0, 60, 1)?;
    p.install_skills(a, &[[skill, 10], [73, 1], [74, 1]])?;
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.objects.install_scene(owner, remote, [].into());
    for arguments in [vec![0, 0, 74, 1500, -1, 2, 4, 0], vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 走按键采样、公共施法与本地通知。保持发动键和立即松手都不能把 74 变成额外蓄力。
#[test]
fn mage_elementalist_awakening_input_and_room() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for command in [false, true] {
        let mut p = PlayerCharacter::load_job(&a, 3, [400., 230., 0.], 2, 0, 60, 1)?;
        p.install_skills(
            &a,
            &[
                [19, 10],
                [61, 2],
                [62, 2],
                [63, 2],
                [64, 2],
                [73, 1],
                [74, 1],
            ],
        )?;
        p.runtime.network_identity = Some([0x111, 7]);
        p.skill_environment.network_identity = p.runtime.network_identity;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        let slots = &mut p.runtime.skill_input.entries;
        let slot = slots
            .iter()
            .position(|v| *v == Some(74))
            .context("缺少陨星幻灭快捷键")?;
        slots.swap(0, slot);
        let bindings = &p.skill_environment.bindings;
        let [up, down, right, skill] = [
            LogicalKey::Up,
            LogicalKey::Down,
            LogicalKey::Right,
            LogicalKey::Skill,
        ]
        .map(|k| bindings.keys[&(k as i32)].key);
        let key = if command {
            skill
        } else {
            bindings.shortcuts[0]
        };
        let mut dev = crate::input::BindingInputContext::default();
        let mut release_at = None;
        let mut applied = false;
        for now in (10..=2500).step_by(10) {
            dev.primary.set_key(up, command && matches!(now, 10 | 50));
            dev.primary
                .set_key(down, command && matches!(now, 90 | 130));
            dev.primary
                .set_key(key, now == 170 || !command && now > 170);
            dev.primary.set_key(right, now >= 300);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, None)?;
            if let Some(q) = p.runtime.pending_request()
                && q.state == CharacterState::Casting
                && q.arguments.first() == Some(&1)
            {
                assert_eq!(q.arguments, [1]);
                let due = release_at.context("未进入准备")?;
                assert!((due..due + 10).contains(&now), "准备时长 {now} 预期 {due}");
                applied = true;
            }
            p.apply_local_notifications()?;
            if now == 170 {
                let cast = p
                    .runtime
                    .casting
                    .with_context(|| format!("未发动 74，指令 {command}"))?;
                assert_eq!(cast.skill, 74);
                assert_eq!(cast.getThrowShootTime(), -1);
                release_at = Some(now + cast.getThrowChargeTime());
                assert!(!p.runtime.skill_effects.ungrabbable);
            }
        }
        assert!(applied && !p.objects.instances.is_empty());
        assert!(p.runtime.skill_effects.ungrabbable);
        assert!(p.camera_position()[0] > p.runtime.position()[0]);
        assert!(p.effects.mono_layer.is_some());
        assert!(p.runtime.skills.skills[&74].isInCoolTime(2500));
        p.leave_room_objects(2500)?;
        assert!(p.runtime.casting.is_none() && p.effects.mono_layer.is_none());
        assert!(p.runtime.cursor_effects().next().is_none());
        assert!(!p.runtime.skill_effects.ungrabbable && !p.runtime.shows_super_armor());
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|v| v.attached && v.animation.flip_type == Some(3))
        );
        assert!(
            p.runtime
                .resources
                .outputs
                .iter()
                .any(|e| matches!(e, ActionOutput::StopSoundGroup(24)))
        );
        p.place_in_scene(1234, 2500, [480, 180])?;
        for now in [2550, 3500, 11000, 17000] {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            assert!(p.objects.instances.is_empty());
            assert_eq!(p.camera_position(), p.runtime.position());
        }
    }
    Ok(())
}

/// 同为状态 10 的新准备必须解除上个 74 的持续效果，已经生成的物件继续自身时间线。
#[test]
fn mage_elementalist_awakening_cast_replaced() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for remote in [false, true] {
        let mut p = actor(&a, 0, remote)?;
        p.update(0, &Default::default(), None)?;
        assert_eq!(p.objects.instances.len(), usize::from(!remote));
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: vec![0, 0, 15, 400, 500, 1, 4, 4, 1000, 1000, -1, 1000],
            priority: 1,
            sent: true,
        })?;
        assert_eq!(p.runtime.casting.context("新施法丢失")?.skill, 15);
        assert!(!p.runtime.skill_effects.ungrabbable && !p.runtime.shows_super_armor());
        assert!(p.effects.mono_layer.is_none());
        assert!(p.runtime.cursor_position().is_none());
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|v| v.attached && v.animation.flip_type == Some(3))
        );
        assert_eq!(p.objects.instances.len(), usize::from(!remote));
    }
    Ok(())
}

/// 5F957B 同屏两个施放者按触地顺序隔次震屏，独立房间的首颗仍触发。
#[test]
fn mage_elementalist_awakening_shake() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut first = actor(&a, 0, false)?;
    let mut second = elemental_actor(&a, 1, false, 16, [0x111, 8])?;
    let mut isolated = actor(&a, 2, false)?;
    first.objects.share_shower_shake(&mut second.objects);
    let mut count = [0; 3];
    for now in (0..=225).step_by(25) {
        for (index, player) in [&mut first, &mut second, &mut isolated]
            .into_iter()
            .enumerate()
        {
            player.update(now, &Default::default(), None)?;
            count[index] += player
                .objects
                .outputs
                .drain(..)
                .filter(|(_, _, _, command)| {
                    matches!(command, crate::action::Command::Shake([5, 150]))
                })
                .count();
        }
    }
    assert_eq!(count, [1, 0, 1]);
    Ok(())
}

/// 578F40 按目标上的 39h 类别限制层数，四个不同施法者也只留下后两层。
#[test]
fn mage_elementalist_awakening_shared_target() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut active = crate::action::appendage::Appendages::default();
    let mut projection = vec![];
    for (group, skill) in [15, 16, 18, 17].into_iter().enumerate() {
        let mut p = elemental_actor(&a, group, false, skill, [0x111, 7 + group as u16])?;
        p.update(0, &Default::default(), None)?;
        let target = p
            .weak_target(0, group as i32)
            .context("缺少该属性晶石的元素集中")?;
        assert_eq!(target.change.group, group);
        active.elemental_weak.attach(target);
        active.elemental_weak.project(&mut projection);
        assert_eq!(
            projection.iter().map(|v| v.group).collect::<Vec<_>>(),
            (group.saturating_sub(1)..=group).collect::<Vec<_>>()
        );
    }
    active.expire_modifiers(5002);
    active.elemental_weak.project(&mut projection);
    assert_eq!(projection.len(), 1);
    assert_eq!(projection[0].group, 3);
    active.expire_modifiers(5003);
    assert!(active.elemental_weak.is_empty());
    Ok(())
}

/// 13h 的角色攻击附加通知只在非 STUCK 时累积抗性，改动在重算时保留，到期后完整恢复。
#[test]
fn mage_elementalist_awakening_hit() -> Result<()> {
    use crate::combat::{character_hit::receive_attack_hit, damage::DamageRules};
    use dnf_protocol::peer::HitPacket;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let rules = DamageRules::load(&a)?;
    let mut source = actor(&a, 0, false)?;
    let mut target = PlayerCharacter::load_job(&a, 0, [400., 230., 0.], 0, 0, 60, 3)?;
    target.runtime.network_identity = Some([0x111, 22]);
    target.runtime.hp.value = target.runtime.attributes.integer("[hp max]")?;
    let base = target.runtime.attributes.integer("[fire resistance]")?;
    for (at, stuck) in [(0, true), (250, false)] {
        source.update(at, &Default::default(), None)?;
        let mut object = source.objects.instances.pop().context("缺少命中物件")?;
        let packet = HitPacket {
            attacker: object.local_identity(),
            target: [0x111, 22],
            contact_x_bits: 400f32.to_bits(),
            contact_remaining: [230, 40, 10, 0, 20],
            stuck,
            random_seed: 123,
        };
        let result =
            receive_attack_hit(&packet, &mut source, &mut target, &rules, Some(&mut object))?;
        assert!(result.received);
        assert_eq!(target.runtime.appendages.elemental_weak.is_empty(), stuck);
        target.runtime.refresh_base_attributes()?;
        assert_eq!(
            target.runtime.attributes.integer("[fire resistance]")?,
            if stuck || base <= -3 {
                base
            } else {
                (base - 3).max(-3)
            }
        );
    }
    target.update(5000, &Default::default(), None)?;
    assert!(target.runtime.appendages.elemental_weak.is_empty());
    assert_eq!(
        target.runtime.attributes.integer("[fire resistance]")?,
        base
    );
    Ok(())
}

/// 门槛、平局、零投入、余数分界、固定值舍入和抗性下界与原指令边界用例对应。
#[test]
fn mage_elementalist_awakening_arithmetic() {
    assert_eq!(threshold([0; 4], 10), ([1; 4], 0));
    assert_eq!(threshold([1, 3, 3, 4], 10), ([0, 3, 3, 4], 3));
    assert_eq!(threshold([9, 10, 40, 41], 10), ([0, 10, 40, 41], 3));
    assert_eq!(threshold([5, 10, 10, 5], 10), ([5, 10, 10, 5], 1));
    for (draw, result) in [(0, 1), (2, 1), (3, 2), (5, 2), (6, 3), (9, 3), (10, 1)] {
        assert_eq!(choose([0, 3, 3, 4], draw), result);
    }
    assert_eq!(
        diameter([400, 200], &VecDeque::new(), [120, 400, 200, 400]),
        400
    );
    assert_eq!(
        diameter(
            [400, 200],
            &VecDeque::from([[200, 200]]),
            [120, 400, 200, 400]
        ),
        200
    );
    for (base, multiplier, points, expected) in [
        (10, 1., 3, 7),
        (0, 1., 3, -3),
        (-5, 1., 3, -5),
        (1, 2., 3, -2),
        (1, 0.5, 30, -6),
    ] {
        let mut value = AttributeValue { base, multiplier };
        Reduction {
            group: 2,
            points,
            floor: -3,
        }
        .apply(2, &mut value);
        assert_eq!(value.base, expected);
    }
}

/// 五类武器和相同的有效技能等级产生相同两段固定值。观察席拒绝错席、重复、伪造运动或伤害。
#[test]
fn mage_elementalist_awakening_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for kind in 0..5 {
        let mut host = actor(&a, kind, false)?;
        let mut peer = actor(&a, kind, true)?;
        assert!(host.runtime.skill_effects.ungrabbable);
        assert!(peer.runtime.skill_effects.ungrabbable);
        let mut stats = [0, 0, 0];
        let mut seen = [false; 3];
        let mut transitions = std::collections::HashSet::new();
        let mut active = crate::action::appendage::Appendages::default();
        for now in (0..=14000).step_by(25) {
            host.update(now, &Default::default(), None)?;
            host.apply_local_notifications()?;
            peer.update(now, &Default::default(), None)?;
            let mut sent = vec![];
            host.objects.publish_creations(1, &mut sent)?;
            host.objects.publish_removals(&mut sent)?;
            for message in sent {
                match message.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                            &message.body,
                        )?;
                        assert_eq!(p.index, 23033);
                        assert_eq!(p.motion.position[2], 250);
                        let final_wave = p.data[6] == 1;
                        stats[usize::from(final_wave)] += 1;
                        assert_eq!(p.parameter, if final_wave { 545 } else { 218 });
                        assert_eq!(
                            i32::from_le_bytes(p.data[..4].try_into()?),
                            if final_wave { 2178 } else { 871 }
                        );
                        assert_eq!(
                            u16::from_le_bytes(p.data[4..6].try_into()?),
                            if final_wave { 160 } else { 130 }
                        );
                        if stats[0] == 1 {
                            peer.objects.install_creation_limits(
                                crate::action::Key::Character(p.owner),
                                &[i32::from(p.index)],
                            );
                            assert!(!peer.receive_mage_moving(p.clone(), 1, now)?);
                            assert!(peer.objects.instances.is_empty());
                            peer.objects.install_creation_limits(
                                crate::action::Key::Character(p.owner),
                                &[],
                            );
                            let mut bad = p.clone();
                            bad.motion.gravity += 1;
                            assert!(!peer.receive_mage_moving(bad, 1, now)?);
                            let mut bad = p.clone();
                            bad.data[1] ^= 1;
                            assert!(!peer.receive_mage_moving(bad, 1, now)?);
                            assert!(!peer.receive_mage_moving(p.clone(), 2, now)?);
                        }
                        assert!(peer.receive_mage_moving(p.clone(), 1, now)?);
                        assert!(!peer.receive_mage_moving(p, 1, now)?);
                    }
                    DESTROY_OBJECT => {
                        stats[2] += 1;
                        peer.objects
                            .receive_destroy(DestroyObjectPacket::decode_body(&message.body)?.0)?;
                    }
                    _ => {}
                }
            }
            if !host.objects.instances.is_empty() && !seen[0] {
                let mut projection = Vec::new();
                for n in 0..3 {
                    let target = host.weak_target(0, n).context("缺少元素集中")?;
                    active.elemental_weak.attach(target);
                }
                active.elemental_weak.project(&mut projection);
                assert_eq!(projection.len(), 2);
                let mut value = AttributeValue {
                    base: 30,
                    multiplier: 1.,
                };
                active.elemental_weak.apply(0, &mut value);
                assert_eq!(value.base, 24);
                let mut scene = crate::particle_scene::ParticleScene::default();
                scene.quality = 2;
                for at in (2..=1002).step_by(25) {
                    active
                        .elemental_weak
                        .emit(&mut scene, [200, 220, 0], 90, at)?;
                }
                assert!(!scene.particles.is_empty());
                active.expire_modifiers(5001);
                active.elemental_weak.project(&mut projection);
                assert_eq!(projection.len(), 1);
                active.expire_modifiers(5002);
                assert!(active.elemental_weak.is_empty());
                let mut objects = ObjectWorld::default();
                for at in (1002..=7002).step_by(50) {
                    scene.advance(&a, &mut objects, at)?;
                }
                assert!(scene.particles.is_empty());
                seen[0] = true;
            }
            // 两席首次触地的主附均取 1。换爆炸动作时，原主附移至背后且同帧显示 3。
            for (seat, player) in [&host, &peer].into_iter().enumerate() {
                for o in &player.objects.instances {
                    let count = o.attached.len();
                    if o.position()[2] != 0
                        || !matches!(count, 1 | 3)
                        || !transitions.insert((seat, o.id, count))
                    {
                        continue;
                    }
                    let body = o.animation.as_ref().context("缺少晶石主体")?;
                    if count == 1 {
                        assert_eq!(body.frame, Some(1));
                        assert_eq!(o.attached[0].clock.frame, Some(1));
                    } else {
                        assert!(body.frame.is_some() && o.attached[0].clock.frame.is_some());
                        for layer in &o.attached[1..] {
                            assert_eq!(layer.clock.frame, Some(3));
                        }
                    }
                }
            }
            for o in &host.objects.instances {
                if o.attached.len() == 3 {
                    let attack = o.attack.as_ref().context("缺少晶石爆炸攻击")?;
                    let final_wave = attack.damage_reaction == 2;
                    assert_eq!(attack.damage, if final_wave { 2178. } else { 871. });
                    assert!(o.attached.iter().all(|v| v.scale == o.body_scale()));
                    assert!(!o.attack_boxes().is_empty());
                    seen[1 + usize::from(final_wave)] = true;
                }
            }
            if kind != 0 && now >= 250 {
                break;
            }
        }
        if kind == 0 {
            assert_eq!(stats, [40, 5, 45]);
            for seat in 0..2 {
                for count in [1, 3] {
                    assert!(transitions.iter().any(|&(s, _, n)| s == seat && n == count));
                }
            }
            assert_eq!(seen, [true; 3]);
            assert!(host.objects.instances.is_empty() && peer.objects.instances.is_empty());
            assert!(host.effects.mono_layer.is_none());
            assert!(host.runtime.cursor_effects().next().is_none());
            assert!(!host.runtime.shows_super_armor());
            assert!(!host.runtime.skill_effects.ungrabbable);
            assert_eq!(host.runtime.action.state, CharacterState::Standing);
        } else {
            assert!(stats[0] > 0);
            host.receive_state(&StateRequest {
                state: CharacterState::Standing,
                arguments: vec![],
                priority: 1,
                sent: true,
            })?;
            assert!(host.effects.mono_layer.is_none());
            assert!(!host.runtime.shows_super_armor());
            assert!(!host.runtime.skill_effects.ungrabbable);
            assert!(!host.objects.instances.is_empty());
            host.objects.advance(600, [400, 230, 0], true)?;
            host.objects.advance(1800, [400, 230, 0], true)?;
            host.objects.advance(2700, [400, 230, 0], true)?;
            assert!(host.objects.instances.is_empty());
        }
    }
    Ok(())
}
