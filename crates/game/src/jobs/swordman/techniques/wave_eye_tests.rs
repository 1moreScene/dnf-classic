//! 通过实际技能槽发动 52 和 88，按状态与创建包重放到副本。
use super::*;
use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;

/// 创建满级觉醒角色，记录普通材料消耗。使用真实的技能表载入 88。
fn asura(a: &Archive, cubes: u32) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [600., 200., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.install_skills(a, &[[20, 5], [21, 5], [22, 5], [52, 5], [88, 1]])?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: cubes as _,
            ..Default::default()
        });
    for (slot, id) in [52, 88, 20, 21, 22].into_iter().enumerate() {
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries
            .iter()
            .position(|e| e == &Some(id))
            .context("missing wave eye skill")?;
        entries.swap(i, slot);
    }
    Ok(p)
}

/// 真实快捷栏触发含 52 的门槛、变异技和重复觉醒键提前终结。
#[test]
fn wave_eye_shortcuts() -> Result<()> {
    use crate::age_type::AgeType;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for right in [false, true] {
        let (mut p, mut peer) = (asura(&a, 7)?, asura(&a, 7)?);
        peer.runtime.controlling = false;
        peer.objects.remote = true;
        // 同一 15h 在两端读取不同观看者环境，反向再测一次。
        p.runtime.age_type = if right { AgeType::Teen } else { AgeType::Adult };
        peer.runtime.age_type = if right {
            AgeType::Normal
        } else {
            AgeType::Teen
        };
        p.particles.quality = 2;
        peer.particles.quality = 2;
        for actor in [&mut p, &mut peer] {
            actor.runtime.resources.facing = if right {
                Direction::Right
            } else {
                Direction::Left
            };
        }
        let mut dev = crate::input::BindingInputContext::default();
        let mut motions = BTreeSet::new();
        let mut hits = BTreeSet::new();
        let mut objects = BTreeMap::new();
        let mut count = 0;
        let mut eyes = 0;
        let mut removals = Vec::new();
        for now in (10..=12100).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            for (n, key) in b.shortcuts.iter().enumerate().take(5) {
                dev.primary.set_key(
                    *key,
                    [
                        (10, 1),
                        (100, 0),
                        (1100, 1),
                        (3500, 2),
                        (4500, 3),
                        (5500, 4),
                        (6500, 1),
                    ]
                    .contains(&(now, n)),
                );
            }
            let held = b.sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, None)?;
            peer.update(now, &BTreeSet::new(), None)?;
            let req = p.runtime.pending_request().cloned();
            p.apply_local_notifications()?;
            if let Some(q) = req {
                peer.receive_state(&q)?;
            }
            if let Some(items) = p.skill_environment.inventory.take_request() {
                for item in items {
                    assert_eq!(item.id, 3037);
                    count += item.amount;
                }
            }
            if now == 50 {
                assert_eq!(count, 0);
                assert!(!p.runtime.common_skills.active(88));
            }
            if now == 1050 {
                assert!(p.runtime.common_skills.active(52));
            }
            if now == 3200 {
                assert!(p.runtime.common_skills.active(88));
                assert_eq!(
                    p.effects
                        .animations
                        .iter()
                        .filter(|a| a.attached && a.animation.flip_type == Some(3))
                        .count(),
                    2
                );
            }
            if now == 3600 {
                assert_eq!(p.runtime.resources.motions.attack.attack_type, 1);
                assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 104);
            }
            if now == 6700 {
                assert!(p.runtime.common_skills.active(88));
            }
            if now == 9200 {
                for actor in [&p, &peer] {
                    let obj = actor
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 20058)
                        .context("missing finish")?;
                    let tn = obj
                        .wave_eye_layers()
                        .filter(|a| a.path.to_ascii_lowercase().contains("finisheyetn"))
                        .count();
                    assert_eq!(
                        tn,
                        if actor.runtime.age_type == AgeType::Teen {
                            48
                        } else {
                            0
                        }
                    );
                    assert!(obj.attack_boxes().is_empty());
                }
            }
            if let Some((motion, _)) = p.runtime.resources.current_motion() {
                motions.insert(motion.index);
            }
            let mut out = vec![];
            p.objects.publish_creations(1, &mut out)?;
            for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                let header = PassiveObjectHeader::decode(&msg.body)?;
                *objects.entry(header.index).or_insert(0) += 1;
                assert!(!peer.receive_mastery_object(&msg.body, 2, now)?);
                assert!(
                    peer.receive_mastery_object(&msg.body, 1, now)?,
                    "receive {} at {now}",
                    header.index
                );
                assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
                let o = peer.objects.instances.last().unwrap();
                let real = p
                    .objects
                    .instances
                    .iter()
                    .find(|x| x.local_identity() == o.local_identity())
                    .unwrap();
                assert_eq!(o.position(), real.position());
                assert_eq!(
                    o.attack.as_ref().unwrap().damage_bonus,
                    real.attack.as_ref().unwrap().damage_bonus
                );
            }
            for o in &p.objects.instances {
                if !o.attack_boxes().is_empty() {
                    hits.insert(o.definition.index);
                }
                eyes = eyes.max(o.wave_eye_layers().count());
            }
            removals.extend(deliver_removals(&mut p, &mut peer)?);
            assert!(peer.objects.eye_claws.is_empty());
        }
        assert_eq!(removals.len(), objects.values().sum::<usize>());
        assert_eq!(count, 7);
        for index in [89, 90, 94, 95, 96] {
            assert!(motions.contains(&index), "missing {index} {motions:?}");
        }
        assert_eq!(
            objects,
            BTreeMap::from([(20055, 7), (20056, 7), (20058, 1)])
        );
        assert_eq!(hits, BTreeSet::from([20055, 20056, 20058]));
        assert!(eyes >= 48);
        for player in [&p, &peer] {
            check_sound(player, "A_WING_CREATION", 1);
            check_sound(player, "DRAWING_SWORD", 1);
            check_sound(player, "A_EYE_FLASH", 24);
        }
        assert!(!p.runtime.common_skills.active(88));
        assert!(!peer.runtime.common_skills.active(88));
        assert!(p.objects.instances.is_empty());
        assert!(peer.objects.instances.is_empty());
    }
    Ok(())
}

/// 781350 的三段 ATK 与第三击刺轮独立结算，光环在两个半径的边界分别进入。
#[test]
fn wave_eye_combo() -> Result<()> {
    use crate::character::equipment_effects::{AuraActor, AuraChanges};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = asura(&a, 0)?;
    p.runtime.common_skills.maintain_mp(52, 0);
    let cast = Action::for_job(State::WaveEye);
    assert_eq!(enter(&mut p, cast, &[0])?, 89);
    assert_eq!(enter(&mut p, cast, &[1])?, 90);
    enter(&mut p, Action::Standing, &[])?;
    let owner = AuraActor {
        identity: [1, 1],
        position: [600, 200, 0],
        team: 1,
        excluded: false,
    };
    let actors = [100, 101, 350, 351].map(|x| AuraActor {
        identity: [2, x],
        position: [600 + i32::from(x), 200, 0],
        team: 2,
        excluded: false,
    });
    let mut changes = AuraChanges::default();
    p.advance_skill_auras(0, owner, &actors, &mut changes);
    let mut effects = vec![];
    changes.append_to(&mut effects);
    assert_eq!(effects.len(), 4);
    assert!(
        effects
            .iter()
            .any(|(id, c)| id[1] == 350 && c.kind == 33 && c.value == 5.)
    );
    assert!(
        effects
            .iter()
            .any(|(id, c)| id[1] == 100 && c.kind == 10 && c.value == -80.)
    );
    let mut changes = AuraChanges::default();
    changes.targets.insert(
        [2, 100],
        (crate::combat::target_kind::TargetKind::Boss, false),
    );
    p.advance_skill_auras(250, owner, &actors, &mut changes);
    let mut effects = vec![];
    changes.append_to(&mut effects);
    assert!(
        effects
            .iter()
            .any(|(id, c)| id[1] == 100 && c.kind == 10 && c.value == -40.)
    );
    assert!(
        effects
            .iter()
            .any(|(id, c)| id[1] == 100 && c.kind == 33 && c.value == 5.)
    );
    let layer = &p.skill_map_layers()[0];
    assert_eq!(layer.alpha([2, 100], 250), 75);
    assert_eq!(layer.alpha([2, 351], 250), 0);
    let mut away = actors;
    away[0].position[0] += 500;
    p.advance_skill_auras(250, owner, &away, &mut Default::default());
    let layer = &p.skill_map_layers()[0];
    assert_eq!(layer.alpha([2, 100], 250), 75);
    assert_eq!(layer.alpha([2, 100], 500), 0);
    for (n, power) in [20, 32, 44].into_iter().enumerate() {
        assert_eq!(enter(&mut p, Action::NormalAttack, &[n as i32])?, 91 + n);
        assert_eq!(p.runtime.resources.motions.attack.attack_type, 1);
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, power);
    }
    let mut shots = BTreeSet::new();
    let mut locations = BTreeSet::new();
    for now in (10..=1800).step_by(10) {
        p.update(now, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        for obj in &p.objects.instances {
            assert_eq!(obj.definition.index, 20057);
            assert_eq!(obj.attack.as_ref().unwrap().damage_bonus, -76);
            shots.insert(obj.id);
            if !obj.attack_boxes().is_empty() {
                locations.insert(obj.position());
            }
        }
    }
    assert_eq!(shots.len(), 1);
    check_sound(&p, "A_WHEEL_CREATION", 1);
    check_sound(&p, "A_WHEEL", 1);
    assert!(locations.len() > 2);
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 5C9EB5 持续时间末段自动产生一枚终结物件，解除后普攻恢复原动作。
#[test]
fn wave_eye_timeout() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = asura(&a, 0)?;
    p.runtime.common_skills.maintain_mp(52, 0);
    let cast = Action::for_job(State::WaveEye);
    enter(&mut p, cast, &[0])?;
    enter(&mut p, cast, &[1])?;
    enter(&mut p, Action::Standing, &[])?;
    let mut finish = BTreeSet::new();
    for now in (100..=42000).step_by(100) {
        p.update(now, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        for o in &p.objects.instances {
            assert_eq!(o.definition.index, 20058);
            assert!(now > 36000);
            finish.insert(o.id);
        }
    }
    assert_eq!(finish.len(), 1);
    assert!(!p.runtime.common_skills.active(88));
    assert!(p.objects.instances.is_empty());
    assert_ne!(enter(&mut p, Action::NormalAttack, &[0])?, 91);
    Ok(())
}

/// 已验过五个 WORD 的 20032 达到命中上限后，再校验两端 20048 的比例、加成和唯一性。
#[test]
fn reflect_guard_bead_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let make = || -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&a, 0, [600., 200., 0.], 0, 0, 60, 4)?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.install_skills(&a, &[[47, 5], [2, 1]])?;
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries
            .iter()
            .position(|e| e == &Some(2))
            .context("missing bead")?;
        entries.swap(i, 0);
        asura::grant_mark(&mut p.runtime, &mut p.skill_environment.modifier, 0)?;
        Ok(p)
    };
    let (mut p, mut peer) = (make()?, make()?);
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    let mut device = crate::input::BindingInputContext::default();
    let mut seen = vec![];
    for now in (10..=1700).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        device.primary.set_key(b.shortcuts[0], now == 10);
        let held = b.sample(&mut device, &mut p.runtime, true);
        p.update(now, &held, None)?;
        peer.update(now, &Default::default(), None)?;
        let request = p.runtime.pending_request().cloned();
        p.apply_local_notifications()?;
        if let Some(q) = request {
            peer.receive_state(&q)?;
        }
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
            let h = PassiveObjectHeader::decode(&msg.body)?;
            assert!(!peer.receive_mastery_object(&msg.body, 2, now)?);
            assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
            assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
            seen.push(h.index);
            let o = p.objects.instances.last_mut().unwrap();
            let r = peer.objects.instances.last_mut().unwrap();
            assert_eq!(
                o.attack.as_ref().unwrap().damage_bonus,
                r.attack.as_ref().unwrap().damage_bonus
            );
            assert_eq!(o.body_scale(), r.body_scale());
            if h.index == 20032 {
                let packet = dnf_protocol::peer::PassiveObjectPacket::decode_body(&msg.body)?;
                let limit = u16::from_le_bytes([packet.data[4], packet.data[5]]);
                for _ in 0..limit {
                    for bead in [&mut *o, &mut *r] {
                        let b =
                            crate::collision::CollisionBox::from_bounds([780, 200, 65, 15, 12, 15]);
                        bead.contact_effect(b,crate::passive_object::ContactTarget{position:[780,200,0],height:0,identity:None},now)?;
                    }
                }
            }
        }
        assert!(peer.objects.bead_explosions.is_empty());
    }
    assert_eq!(seen, vec![20032, 20048]);
    for player in [&p, &peer] {
        check_sound(player, "WAVE_CARVING", 1);
        check_sound(player, "WAVE_CARVING_LOOP", 1);
        check_sound(player, "WAVE_CARVING_END", 0);
        check_sound(player, "GHOST_BALL", 1);
        check_sound(player, "SM_RETURN_DISK", 1);
        assert_eq!(player.runtime.resources.outputs.iter().filter(|e| matches!(
            e, crate::character::runtime_resources::ActionOutput::StopSoundGroup(14)
        )).count(), 1);
    }
    Ok(())
}
