//! 使用 60 版 SKL、CHR、ATK 和原始快捷键路径验证狂战士。
use super::*;
use crate::combat::target_kind::TargetKind;

/// 创建狱血魔神，两端安装同一张技能表。
fn actor(a: &Archive) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [0.; 3], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 23]);
    p.install_skills(
        a,
        &[
            [19, 1],
            [23, 1],
            [24, 1],
            [34, 1],
            [40, 1],
            [76, 1],
            [79, 1],
            [81, 1],
            [85, 1],
            [90, 1],
            [64, 5],
        ],
    )?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    Ok(p)
}

/// 用第一格快捷键发动，按十毫秒间隔经过正常通知和施放结束。
fn press(p: &mut PlayerCharacter, id: i32, start: i32, end: i32) -> Result<()> {
    let entries = &mut p.runtime.skill_input.entries;
    let i = entries
        .iter()
        .position(|slot| *slot == Some(id))
        .context("skill input missing")?;
    entries.swap(i, 0);
    let mut device = crate::input::BindingInputContext::default();
    for now in (start..=end).step_by(10) {
        device
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], now == start);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        // 模拟客户端在本帧将无色小晶块请求交给装备材料队列。
        p.skill_environment.inventory.take_request();
    }
    Ok(())
}

/// 出血直径、数量上限、刷新间隔、低血门槛和撤销。
#[test]
fn berserker_passives() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
    p.refresh_scene_passives(0, &[[200, 0, 50], [201, 0, 0], [0, 59, 0]])?;
    let values = |p: &PlayerCharacter| {
        p.runtime
            .common_skills
            .changes()
            .map(|c| (c.kind, c.value))
            .collect::<Vec<_>>()
    };
    assert_eq!(values(&p), vec![(0, 6.), (33, -0.2)]);
    p.refresh_scene_passives(199, &[])?;
    assert_eq!(values(&p).len(), 2);
    p.refresh_scene_passives(200, &[[0; 3]; 7])?;
    assert_eq!(values(&p), vec![(0, 30.), (33, -1.)]);
    p.runtime.hp.value = 1;
    p.refresh_scene_passives(400, &[])?;
    assert_eq!(values(&p), vec![(0, 29.), (27, 9.)]);
    p.runtime.hp.dead = true;
    p.refresh_scene_passives(401, &[])?;
    assert!(values(&p).is_empty());
    Ok(())
}

/// 实际施法后验证暴走的正负能力和死亡抗拒的分次交付。
#[test]
fn berserker_buffs() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    let before = p.usage.mp.value;
    press(&mut p, 34, 10, 100)?;
    assert_eq!(p.usage.mp.value, before);
    p.runtime.hp.value = 1;
    press(&mut p, 34, 110, 1100)?;
    assert!(p.runtime.common_skills.active(34));
    assert!((2..126).contains(&p.runtime.hp.value));
    p.update(6200, &BTreeSet::new(), None)?;
    assert!(p.runtime.hp.value >= 126);
    press(&mut p, 40, 6210, 8050)?;
    assert!(p.runtime.common_skills.active(40));
    let stats = p
        .runtime
        .common_skills
        .changes()
        .map(|c| (c.kind, c.value))
        .collect::<Vec<_>>();
    assert!(stats.contains(&(0, 50.)) && stats.contains(&(1, -20.)) && stats.contains(&(26, 5.)));
    let rows = p.runtime.common_skills.status_changes(8050)
        .map(|(v, _, source)| (v.kind, source)).collect::<Vec<_>>();
    assert_eq!(rows, [(5, Some(34)), (34, Some(34))]);
    p.disenchant()?;
    let c = &p.runtime.common_skills;
    assert!(c.active(34) && !c.active(40));
    assert_eq!(c.status_changes(8050).count(), 2);
    Ok(())
}

/// 逐段核对二刀流和延迟出血。远端拒绝伪造的等级、重复通知和缺失数据。
#[test]
fn berserker_frenzy() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    let hp = p.runtime.hp.value;
    press(&mut p, 76, 10, 1500)?;
    assert!(p.runtime.common_skills.active(76));
    assert!(p.ai_skill_on(76));
    p.disenchant()?;
    assert!(p.runtime.common_skills.active(76));
    assert!(!p.runtime.common_skills.status_changes(1500).any(|(_, _, skill)| skill == Some(76)));
    assert!(p.runtime.hp.value <= hp - 10);
    assert!(
        p.effects
            .body_overlay
            .is_some_and(|(_, c)| (40..=80).contains(&c[3]))
    );
    let mut peer = actor(&a)?;
    peer.runtime.controlling = false;
    enter(&mut peer, Action::Casting, &[0, 0, 76, 500, 350, 0, 4, 4])?;
    enter(&mut peer, Action::Casting, &[1])?;
    enter(&mut peer, Action::Standing, &[])?;
    let target = [0x222, 12];
    for n in 0..4 {
        for actor in [&mut p, &mut peer] {
            enter(actor, Action::NormalAttack, &[n])?;
            assert_eq!(
                actor.runtime.resources.motions.attack.damage_bonus,
                [-40, -30, -20, 0][n as usize]
            );
            actor.dual_contact(
                target,
                [10, 20, 0],
                crate::collision::CollisionBox::from_bounds([10, 20, 30, 10, 12, 16]),
            )?;
            enter(actor, Action::Standing, &[])?;
        }
        let mut messages = vec![];
        p.objects.publish_creations(1, &mut messages)?;
        if n == 0 {
            assert!(peer.receive_mastery_object(&messages[0].body, 1, 0)?);
        }
        let body = &messages.last().unwrap().body;
        let packet = dnf_protocol::peer::DualSwordHitPacket::decode_body(body)?;
        assert_eq!(packet.delay, 70);
        assert_eq!(packet.bleeding, Some((10f32.to_bits(), 37, 3000, 126)));
        let mut bad = packet;
        bad.bleeding.as_mut().unwrap().1 += 1;
        assert!(!peer.receive_dual_hit(bad));
        assert!(peer.receive_dual_hit(packet));
        assert!(!peer.receive_dual_hit(packet));
        for actor in [&mut p, &mut peer] {
            let obj = &mut actor.objects.instances[0];
            assert!(obj.install_dual(target));
            assert_eq!(obj.attack.as_ref().unwrap().active_status[0].status, 11);
        }
    }
    press(&mut p, 76, 1510, 1710)?;
    assert!(p.runtime.common_skills.active(76));
    press(&mut p, 76, 11100, 11200)?;
    assert!(!p.runtime.common_skills.active(76));
    assert!(!p.ai_skill_on(76));
    assert!(p.runtime.skills.skills[&76].is_in_cool_time(11200));
    assert!(p.effects.body_overlay.is_none());
    Ok(())
}

/// 由按键启动怒气爆发，在对端按三份原始创建消息各重建一次。
#[test]
fn berserker_blast() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    let mut peer = actor(&a)?;
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    press(&mut p, 24, 10, 10)?;
    assert_eq!(p.runtime.action.state, Action::Casting);
    enter(&mut peer, Action::Casting, &[0, 0, 24, 400, 700, 1, 3, 3])?;
    let mut messages = vec![];
    p.objects.publish_creations(1, &mut messages)?;
    assert_eq!(messages.len(), 3);
    for msg in messages {
        assert!(peer.receive_mastery_object(&msg.body, 1, 10)?);
        assert!(!peer.receive_mastery_object(&msg.body, 1, 10)?);
    }
    for actor in [&mut p, &mut peer] {
        let mut rows = actor
            .objects
            .instances
            .iter()
            .map(|o| {
                let atk = o.attack.as_ref().unwrap();
                let ground = o
                    .attached
                    .iter()
                    .filter(|a| a.ground)
                    .map(|a| a.layer)
                    .collect::<Vec<_>>();
                match o.definition.index {
                    20009 => assert_eq!(ground, [0, 1, 2]),
                    20031 => assert_eq!(ground, [1]),
                    _ => assert!(ground.is_empty()),
                }
                (
                    o.definition.index,
                    atk.damage as i32,
                    atk.lift_up,
                    [o.position()[1], o.position()[2]],
                )
            })
            .collect::<Vec<_>>();
        rows.sort();
        assert_eq!(
            rows,
            vec![
                (20009, 340, 550, [50, 0]),
                (20010, 340, 450, [0, 0]),
                (20031, 510, 400, [0, 0])
            ]
        );
    }
    for actor in [&mut p, &mut peer] {
        let bounds = crate::collision::CollisionBox::from_bounds([10, 11, 12, 13, 14, 15]);
        for o in &mut actor.objects.instances {
            o.contact_effect(bounds,crate::passive_object::ContactTarget{position:[100,55,1],height:0,identity:None},10)?;
            o.contact_effect(bounds,crate::passive_object::ContactTarget{position:[100,55,0],height:0,identity:None},10)?;
        }
        actor.objects.advance_on_map(11, [0; 3], true, None)?;
        let layers = actor
            .objects
            .effects
            .iter()
            .filter(|e| e.path.contains("blastbloodhit"))
            .collect::<Vec<_>>();
        assert_eq!(layers.len(), 2);
        assert!(layers.iter().all(|e| e.position == [100, 55, 0]));
    }
    for t in (20..2500).step_by(10) {
        p.update(t, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
    }
    assert!(p.objects.instances.iter().all(|o| o.dead));
    Ok(())
}

/// 用精英与首领的不同蓄血倍率达到上限，再次按键后验证三段攻击和销毁。
#[test]
fn berserker_hellbenter() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    let mut peer = actor(&a)?;
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    press(&mut p, 85, 10, 2010)?;
    enter(&mut peer, Action::Casting, &[0, 0, 85, 600, 800, 1, 3, 3])?;
    enter(&mut peer, Action::Casting, &[1])?;
    // 接收端按附层当前帧消费，未到第 1 帧时不发声，同一帧多次更新只发一次。
    let plays = |actor: &PlayerCharacter, expected: &str| {
        use crate::character::runtime_resources::ActionOutput;
        actor
            .runtime
            .resources
            .outputs
            .iter()
            .filter(|event| matches!(event, ActionOutput::SoundResource(tag) if tag == expected))
            .count()
    };
    assert_eq!(plays(&p, "B_START"), 1);
    for (now, n) in [(99, 0), (100, 1), (110, 1), (180, 1)] {
        peer.update(now, &BTreeSet::new(), None)?;
        assert_eq!(plays(&peer, "B_START"), n, "{now}");
    }
    assert_eq!(p.runtime.common_skills.meter.as_ref().unwrap().amount, 0);
    for kind in [TargetKind::Normal, TargetKind::Champion, TargetKind::Boss] {
        p.absorb_hit(kind, [10, 20, 30]);
    }
    assert_eq!(p.runtime.common_skills.meter.as_ref().unwrap().amount, 0);
    for _ in 0..50 {
        p.absorb_hit(TargetKind::Boss, [10, 20, 30]);
    }
    let messages = p.take_absorptions();
    assert_eq!(messages.len(), 80);
    peer.runtime.resources.now_ms = 2010;
    for m in messages {
        assert!(peer.receive_absorption(m));
    }
    for actor in [&mut p, &mut peer] {
        actor.update(2609, &BTreeSet::new(), None)?;
        assert_eq!(
            actor.runtime.common_skills.meter.as_ref().unwrap().amount,
            0
        );
        assert!(actor.effects.flying.len() >= 80);
        actor.update(2610, &BTreeSet::new(), None)?;
        assert!(actor.effects.flying.len() < 80);
        assert_eq!(plays(actor, "W_SPIRITS_FLASH"), 1);
        assert_eq!(plays(actor, "B_START"), 1);
    }
    for actor in [&p, &peer] {
        let m = actor.runtime.common_skills.meter.as_ref().unwrap();
        assert_eq!(m.amount, 80);
        assert_eq!(m.changes[0].value, 50.);
    }
    press(&mut p, 85, 2650, 2650)?;
    let state = Action::for_job(State::HellbenterFinish);
    assert_eq!(p.runtime.action.state, state);
    enter(&mut peer, state, &[])?;
    assert_eq!(p.runtime.resources.motions.attack.damage, 1716.);
    let mut damage = vec![];
    let mut sent = false;
    p.particles.quality = 2;
    let mut phases = [false; 6];
    for t in (2660..9000).step_by(10) {
        p.update(t, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        let mut messages = vec![];
        p.objects.publish_creations(1, &mut messages)?;
        for msg in messages {
            assert!(!sent);
            sent = true;
            assert!(peer.receive_mastery_object(&msg.body, 1, t)?);
            assert!(!peer.receive_mastery_object(&msg.body, 1, t)?);
        }
        p.advance_particles(&a)?;
        phases[0] |= p.particles.particles.iter().any(|p| {
            p.overlay.is_some() && p.image.as_ref().is_some_and(|(_, n)| (0..6).contains(n))
        });
        for particle in &p.particles.particles {
            if let crate::particle_scene::Visual::Animation(path, _) = &particle.visual {
                phases[1] |= path.to_ascii_lowercase().contains("disappearparticle");
                phases[2] |= path.to_ascii_lowercase().contains("noneexplosionparticle");
            }
        }
        phases[3] |= p.effects.flashes.iter().any(|f| f.spans == [70, 0, 70]);
        if let Some(o) = p
            .objects
            .instances
            .iter()
            .find(|o| !o.dead && o.definition.index == 20052)
        {
            for sub in &o.attached {
                let name = sub.path.rsplit('/').next().unwrap().to_ascii_lowercase();
                assert_eq!(
                    sub.ground,
                    matches!(
                        name.as_str(),
                        "appear1.ani" | "appear2.ani" | "appear3.ani" | "disappear1.ani"
                    ),
                    "{name}"
                );
            }
            let [x, y, _] = o.position();
            for (dx, expected) in [(150, true), (151, false)] {
                assert_eq!(
                    o.column_contact(crate::collision::CollisionBox::from_bounds([
                        x + dx,
                        y,
                        0,
                        50,
                        30,
                        80
                    ])),
                    Some(expected)
                );
            }
            if o.animation.as_ref().unwrap().flip_type == Some(1) {
                phases[4] = true;
                phases[5] |= o
                    .attached
                    .iter()
                    .any(|layer| layer.clock.flip_type == Some(1));
            }
            damage.push(o.attack.as_ref().unwrap().damage as i32);
        }
    }
    damage.dedup();
    assert!(sent);
    assert_eq!(damage, vec![1144, 5148]);
    assert_eq!(phases, [true; 6]);
    // 另一端在循环中换房，即使地图声音列表不变，也不能继续播放旧血柱的循环声。
    use crate::action::Command;
    let mut loop_id = None;
    for t in (2660..9000).step_by(10) {
        let Some(o) = peer
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20052)
        else {
            break;
        };
        if t < o.motion.spawn.at {
            continue;
        }
        peer.objects.advance(t, peer.runtime.position(), true)?;
        for (id, _, _, command) in peer.objects.outputs.drain(..) {
            if matches!(command, Command::MotionSound(10000, Some(_))) {
                loop_id = Some(id);
            }
        }
        if loop_id.is_some() {
            break;
        }
    }
    peer.objects.reset_for_room();
    assert!(peer.objects.instances.is_empty());
    assert!(
        matches!(&peer.objects.outputs[..], [(id, _, _, Command::MotionSound(10000, None))] if Some(*id)==loop_id)
    );
    assert!(p.runtime.common_skills.meter.is_none());
    assert!(p.objects.instances.iter().all(|o| o.dead));
    Ok(())
}

/// 未开启双刀不能耗血。验证起跳、落地和熔岩物件的独立创建消息。
#[test]
fn berserker_outrage() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    let mut peer = actor(&a)?;
    let state = Action::for_job(State::OutRageBreak);
    press(&mut p, 81, 10, 110)?;
    assert_ne!(p.runtime.action.state, state);
    for x in [&mut p, &mut peer] {
        x.runtime.hp.value = x.runtime.attributes.integer("[hp max]")?;
        press(x, 76, 210, 1810)?;
        assert!(x.runtime.common_skills.active(76));
    }
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    let hp = p.runtime.hp.value;
    assert!(hp > 140, "{hp}");
    assert!(!p.runtime.skills.skills[&81].is_in_cool_time(1900));
    assert!(p.runtime.skills.skills[&81].enabled_for_state);
    press(&mut p, 81, 1900, 1900)?;
    assert_eq!(p.runtime.action.state, state);
    assert!(p.runtime.hp.value <= hp - 140);
    enter(&mut peer, state, &[0])?;
    enter(&mut peer, state, &[1])?;
    let mut ids = vec![];
    let mut max_z = 0;
    p.particles.quality = 2;
    let mut eruption = vec![];
    let mut particles = [false; 3];
    for t in (1910..12000).step_by(10) {
        p.update(t, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        p.advance_particles(&a)?;
        for particle in &p.particles.particles {
            if let crate::particle_scene::Visual::Animation(path, _) = &particle.visual {
                for (flag, name) in particles
                    .iter_mut()
                    .zip(["stone_part", "drops", "light_part"])
                {
                    *flag |= path.to_ascii_lowercase().contains(name);
                }
            }
        }
        max_z = max_z.max(p.runtime.position()[2]);
        let mut messages = vec![];
        p.objects.publish_creations(1, &mut messages)?;
        for msg in messages {
            assert!(peer.receive_mastery_object(&msg.body, 1, t)?);
            assert!(!peer.receive_mastery_object(&msg.body, 1, t)?);
            let o = peer.objects.instances.last().unwrap();
            if o.definition.index == 20044 {
                for world in [&p.objects, &peer.objects] {
                    let group: Vec<_> = world
                        .effects
                        .iter()
                        .filter(|e| e.path.contains("bloodexp"))
                        .collect();
                    assert_eq!(group.len(), 3);
                    assert!(
                        group
                            .iter()
                            .all(|e| e.right == group[0].right && e.position == group[0].position)
                    );
                }
            }
            eruption.push(t);
            ids.push((o.definition.index, o.attack.as_ref().unwrap().damage as i32));
        }
    }
    assert_eq!(particles, [true; 3]);
    assert!(max_z > 0);
    assert_eq!(ids, vec![(20043, 1860), (20044, 1488)]);
    // floor_blood 第四帧在 800 + 3 × 80 毫秒。主体第四帧在 2300 毫秒。
    assert_eq!(eruption[1] - eruption[0], 1040);
    assert!(!p.objects.effects.iter().any(|fx| fx.independent));
    assert!(
        p.objects.instances.iter().all(|o| o.dead),
        "{:?}",
        p.objects
            .instances
            .iter()
            .map(|o| (
                o.definition.index,
                o.dead,
                o.animation.as_ref().map(|a| (a.frame, a.finished))
            ))
            .collect::<Vec<_>>()
    );
    Ok(())
}

/// 记录蓄力键，松开后仍须跨过最短吸附时间，两个首领达到满伤。
#[test]
fn berserker_rave() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
    press(&mut p, 76, 10, 1500)?;
    press(&mut p, 79, 1600, 1600)?;
    assert_eq!(p.runtime.action.state, Action::for_job(State::BloodyRave));
    assert_eq!(
        p.runtime.resources.motions.attack.active_status[0].status,
        11
    );
    let mut contacted = false;
    let mut slash = false;
    for t in (1610..12500).step_by(10) {
        p.update(t, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        if !contacted
            && p.runtime
                .resources
                .current_motion()
                .is_some_and(|(_, m)| m.frame == Some(9))
        {
            for id in [[1, 10], [1, 11]] {
                p.draw_contact(id, TargetKind::Boss, id[1].into());
                assert!(p.suction(id).is_some());
            }
            contacted = true;
        }
        if let Some(o) = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20041)
        {
            assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 1100);
            slash = true;
        }
    }
    assert!(contacted && slash);

    assert_eq!(p.runtime.action.state, Action::Standing);
    Ok(())
}

/// 两个席位选择队友，检查只对目标恢复，出界不消耗第二次，暴走与分流互斥。
#[test]
fn berserker_sacrifice() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    let mut ally = actor(&a)?;
    ally.runtime.network_identity = Some([0x111, 24]);
    let cap = p.runtime.attributes.integer("[hp max]")?;
    p.runtime.hp.value = cap;
    ally.runtime.hp.value = cap / 2;
    let own = p.runtime.network_identity.unwrap();
    let other = ally.runtime.network_identity.unwrap();
    p.runtime
        .set_party_targets([(own, [0; 3]), (other, [350, 0, 0])]);
    press(&mut p, 23, 10, 1200)?;
    assert_eq!(
        p.runtime.casting.unwrap().phase,
        crate::character::state::CastingPhase::Recovery
    );
    let right = BTreeSet::from([LogicalKey::Right as i32]);
    p.update(1210, &right, None)?;
    use crate::character::player_skill_environment::PlayerSkillOutput;
    assert!(
        p.skill_environment
            .outputs
            .iter()
            .any(|out| matches!(out, PlayerSkillOutput::OutOfRange(id) if *id == other))
    );
    assert!(p.runtime.take_party_effect().is_none());
    p.runtime
        .set_party_targets([(own, [0; 3]), (other, [349, 0, 0])]);
    p.update(1220, &right, None)?;
    assert!(p.runtime.pending_request().is_none());
    p.update(1230, &BTreeSet::new(), None)?;
    p.update(1240, &right, None)?;
    p.apply_local_notifications()?;
    let effect = p
        .runtime
        .take_party_effect()
        .context("missing party effect")?;
    assert!(ally.runtime.apply_party_effect(effect, 1240));
    // 受益者确实获得 36h 的力量，但不占用本职业 23 号技能的附加指针。
    assert!(!ally.runtime.common_skills.active(23));
    assert!(ally.runtime.common_skills.status_changes(1240)
        .any(|(change, _, origin)| change.kind == 0 && change.value > 0. && origin.is_none()));
    assert!(!p.runtime.common_skills.active(23));
    assert!(p.runtime.hp.value < cap);
    for t in (1250..2200).step_by(10) {
        ally.update(t, &BTreeSet::new(), None)?;
    }
    assert!(ally.runtime.hp.value > cap / 2);
    let mut solo = actor(&a)?;
    solo.runtime.hp.value = cap;
    press(&mut solo, 23, 10, 1600)?;
    assert!(solo.runtime.common_skills.active(23));
    assert_eq!(solo.runtime.common_skills.status_changes(1600).next().unwrap().2, Some(23));
    assert!(solo.runtime.hp.value < cap);
    press(&mut solo, 40, 1800, 3600)?;
    assert!(solo.runtime.common_skills.active(40));
    assert!(!solo.runtime.common_skills.active(23));
    assert_eq!(solo.runtime.common_skills.status_changes(3600).count(), 0);
    Ok(())
}

/// 5C4140 在出血表里删除已命中的死亡对象，下一次回调不能重复恢复。
#[test]
fn berserker_frenzy_heal() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")? / 2;
    press(&mut p, 76, 10, 1500)?;
    let target = [2, 5];
    p.observe_bleeding_enemies(1500, std::iter::once(target));
    p.frenzy_kill([2, 6], [0; 3], 10000);
    assert!(p.take_frenzy_heals().is_empty());
    for _ in 0..2 {
        p.frenzy_kill(target, [100, 0, 0], 10000);
    }
    let heals = p.take_frenzy_heals();
    assert_eq!(heals.len(), 1);
    p.update(1520, &BTreeSet::new(), None)?;
    assert!(!p.effects.flying.is_empty());
    let hp = p.runtime.hp.value;
    for now in (1530..3150).step_by(10) {
        p.update(now, &BTreeSet::new(), None)?;
    }
    assert!(p.effects.flying.is_empty());
    assert!(p.runtime.hp.value > hp);
    Ok(())
}

/// 5C69B0 先登记出血目标，按各自的间隔发球，离开后重新登记。超时自动进入状态 46。
#[test]
fn berserker_hellbenter_timer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    press(&mut p, 85, 10, 2010)?;
    let [x, y, z] = p.runtime.position();
    let targets = [([2, 2], [x + 640, y, z]), ([2, 3], [x + 641, y, z])];
    for now in [2010, 2260, 2509] {
        p.advance_bleeding_absorption(now, &[], targets.into_iter());
        assert!(p.take_absorptions().is_empty());
    }
    p.advance_bleeding_absorption(2510, &[], targets.into_iter());
    let messages = p.take_absorptions();
    assert_eq!(messages.len(), 1);
    p.advance_bleeding_absorption(2760, &[], std::iter::empty());
    p.advance_bleeding_absorption(3010, &[], targets.into_iter());
    assert!(p.take_absorptions().is_empty());
    let casters = [
        (p.runtime.network_identity.unwrap(), [x, y, z]),
        ([2, 7], [x + 600, y, z]),
        ([2, 8], [x + 400, y, z]),
    ];
    p.update(3110, &BTreeSet::new(), None)?;
    let m = p.runtime.common_skills.meter.as_ref().unwrap();
    assert_eq!(m.amount, 1);
    let expiry = m.start + m.duration;
    p.advance_bleeding_absorption(3510, &casters, targets.into_iter());
    assert!(p.take_absorptions().is_empty());
    p.advance_bleeding_absorption(4010, &casters[..2], targets.into_iter());
    assert_eq!(p.take_absorptions().len(), 1);
    p.update(expiry - 1, &BTreeSet::new(), None)?;
    p.apply_local_notifications()?;
    assert_eq!(p.runtime.action.state, Action::Standing);
    p.update(expiry, &BTreeSet::new(), None)?;
    p.apply_local_notifications()?;
    assert_eq!(
        p.runtime.action.state,
        Action::for_job(State::HellbenterFinish)
    );
    Ok(())
}

/// 79 与破军升龙击共用左、右、右、技能指令。按住发动键至上限，停顿不消耗吸附时钟。
#[test]
fn berserker_rave_charge() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for command in [false, true] {
        let mut p = actor(&a)?;
        p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
        press(&mut p, 76, 10, 1500)?;
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries.iter().position(|e| *e == Some(79)).unwrap();
        entries.swap(0, slot);
        let mut dev = crate::input::BindingInputContext::default();
        let b = &p.skill_environment.bindings;
        let left = b.keys[&(LogicalKey::Left as i32)].key;
        let right = b.keys[&(LogicalKey::Right as i32)].key;
        let key = if command {
            b.keys[&(LogicalKey::Skill as i32)].key
        } else {
            b.shortcuts[0]
        };
        let mut paused = false;
        let mut released = false;
        let mut sounds = Vec::new();
        for now in (1904..8200).step_by(16) {
            dev.primary.set_key(left, command && now == 1904);
            dev.primary
                .set_key(right, command && matches!(now, 1936 | 1968));
            dev.primary.set_key(key, now >= 2000);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            if let Some(q) = p.runtime.pending_request()
                && q.state == Action::for_job(State::BloodyRave)
                && q.arguments == [1]
            {
                let age = super::super::rave::inhale_time(&p.runtime.resources);
                assert!((3000..3040).contains(&age), "{command} {age}");
                released = true;
            }
            p.apply_local_notifications()?;
            if now == 2000 {
                assert_eq!(
                    p.runtime.action.state,
                    Action::for_job(State::BloodyRave),
                    "{command}"
                );
            }
            use crate::character::runtime_resources::ActionOutput;
            for out in p.runtime.resources.outputs.drain(..) {
                match out {
                    ActionOutput::StatusLoop(tag, 25) if tag == "BLOODYR_BLACKHOLE_LOOP" => {
                        sounds.push(true)
                    }
                    ActionOutput::StopSoundGroup(25) => sounds.push(false),
                    _ => {}
                }
            }
            if released {
                assert!(p.runtime.shows_super_armor(), "slash after empty inhale");
                break;
            }
            if p.runtime.action.state == Action::for_job(State::BloodyRave) {
                assert!(!p.runtime.shows_super_armor(), "empty inhale");
            }
            if now > 2000 && !paused && super::super::rave::inhale_time(&p.runtime.resources) > 600
            {
                p.runtime.pause_for_hit(25)?;
                paused = true;
            }
        }
        assert!(paused && released, "{command}");
        assert_eq!(sounds, [true, false]);
    }
    Ok(())
}

/// 只变更当前生命，逐一验证扣血边界与血之狂暴的开启、等待和关闭条件。
#[test]
fn berserker_shortcut_hp() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = actor(&a)?;
    let max = p.runtime.attributes.integer("[hp max]")?;
    let skills = &p.runtime.skills.skills;
    let sacrifice = max * skills[&23].static_data(0, None) / 100;
    let frenzy = skills[&76].level_data(0, 1, None) + 1;
    let delay = skills[&76].static_data(1, None);
    let outrage = skills[&81].level_data(3, 1, None);
    let mp = p.usage.mp.value;
    for (id, threshold) in [(23, sacrifice), (76, frenzy)] {
        p.runtime.hp.value = threshold;
        assert!(p.shortcut_status(id, 0).reason.is_some());
        p.runtime.hp.value += 1;
        assert_eq!(p.shortcut_status(id, 0).reason, None);
    }
    p.runtime.hp.value = max;
    for id in [79, 81] {
        assert!(p.shortcut_status(id, 0).reason.is_some());
    }
    p.runtime.common_skills.sustain(76, 0, 0., vec![]);
    for (id, threshold) in [(79, 1), (81, outrage)] {
        p.runtime.hp.value = threshold;
        assert!(p.shortcut_status(id, 0).reason.is_some());
        p.runtime.hp.value += 1;
        assert_eq!(p.shortcut_status(id, 0).reason, None);
    }
    assert_eq!(p.usage.mp.value, mp);
    assert!(p.skill_environment.inventory.take_request().is_none());
    p.runtime.hp.value = 1;
    p.usage.mp.value = 0;
    p.runtime.resources.now_ms = delay - 1;
    assert!(p.shortcut_status(76, 0).reason.is_some());
    p.runtime.resources.now_ms = delay;
    assert_eq!(p.shortcut_status(76, 0).reason, None);
    Ok(())
}

/// 四个强制技能分别解锁对应普通攻击取消，不改变其余三项。
#[test]
fn berserker_cancels() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let pairs = [(31, 54), (65, 66), (24, 70), (64, 78)];
    for learned in [None, Some(54), Some(66), Some(70), Some(78)] {
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 1, 0, 60, 3)?;
        let mut skills = pairs.map(|(id, _)| [id, 5]).to_vec();
        if let Some(id) = learned {
            skills.push([id, 1]);
        }
        p.install_skills(&a, &skills)?;
        enter(&mut p, Action::NormalAttack, &[0])?;
        if learned == Some(70) {
            // 学会强制怒气爆发也不能绕开无色小晶块消耗。
            assert_eq!(p.shortcut_status(24, 0).reason, Some("materials"));
            p.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 1,
                ..Default::default()
            });
        }
        for (id, cancel) in pairs {
            let status = p.shortcut_status(id.into(), 0);
            assert_eq!(
                status.reason.is_none(),
                learned == Some(cancel),
                "{id} {learned:?} {:?}", status.reason
            );
            assert_eq!(
                p.runtime.skills.skills[&i32::from(id)].enabled_for_state,
                learned == Some(cancel),
                "{id} {learned:?}"
            );
        }
    }
    Ok(())
}

/// 对照 501350 两段编号边界和类型判断优先级。
#[test]
fn berserker_target_kinds() {
    use TargetKind::*;
    for index in [50000, 51000, 56000, 60000] {
        assert_eq!(TargetKind::monster(index, 3, true, &[18]), Hell);
        assert_eq!(TargetKind::monster(index, 8, false, &[18]), Special);
    }
    for index in [49999, 51001, 55999, 60001] {
        for kind in [3, 8] {
            assert_eq!(TargetKind::monster(index, kind, false, &[18]), Boss);
        }
        for kind in [1, 2, 6, 7] {
            assert_eq!(TargetKind::monster(index, kind, false, &[18]), Champion);
        }
        assert_eq!(TargetKind::monster(index, 0, false, &[18]), HumanArmor);
        assert_eq!(TargetKind::monster(index, 0, false, &[24]), Normal);
    }
}
