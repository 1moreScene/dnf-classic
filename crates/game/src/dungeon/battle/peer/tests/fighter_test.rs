//! 用本地两席的实际 05 与 16h 消费者验证 CNFighterIllusion 的分配、重放和退场。
use super::*;
use crate::character::{StateRequest, movement::MovementDirection, state::CharacterState};
use dnf_protocol::peer::SummonPacket;

/// 在本地、观察席分别装同一技能表，出手时未开始运行场景，不能提前生成 MOB。
fn fighter(pvf: &Archive, controlling: bool, right: bool) -> Result<PlayerCharacter> {
    let mut actor = PlayerCharacter::load_job(pvf, 1, [380., 180., 0.], 0, 0, 32, 0)?;
    actor.runtime.network_identity = Some([0x111, 11]);
    actor.runtime.controlling = controlling;
    actor.runtime.physics.locally_controlled = controlling;
    actor.install_skills(pvf, &[[8, 4]])?;
    actor.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    for arguments in [vec![0, 0, 8, 200, 500, 2, 4, 4], vec![1]] {
        actor.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(actor)
}

/// 每只分身使用独立身份。乱序及错误级别不能消耗下一份创建资格，退出后不再占据对象列表。
#[test]
fn fighter_illusion_party_lifecycle() -> Result<()> {
    for right in [false, true] {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        host.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group), 0);
        let map = &room.collision;
        let mut owner = fighter(&pvf, true, right)?;
        let replica = fighter(&pvf, false, right)?;
        let mut viewer = actor(&pvf, 22, [150, 180, 0])?;
        host.resolve_fighter_illusions(&pvf, map, &mut owner, 0)?;
        host.resolve_fighter_illusions(&pvf, map, &mut owner, 0)?;
        let packets = std::mem::take(&mut host.summons.created);
        assert_eq!(packets.len(), 4);
        let dx = if right { 90 } else { -90 };
        let expected = [
            [380 + dx, 180, 0],
            [380, 206, 0],
            [380 - dx, 180, 0],
            [380, 154, 0],
        ];
        let mut ids = std::collections::BTreeSet::new();
        for (packet, position) in packets.iter().zip(expected) {
            let p = SummonPacket::decode_body(&packet.body)?;
            let row = &p.monsters[0];
            assert_eq!((row.index, row.level, row.position), (60001, 32, position));
            assert!(ids.insert(row.identity));
            let mut bad = p.clone();
            bad.monsters[0].level += 1;
            assert!(!peer.receive_summon(&pvf, map, &replica, bad, 0)?);
            assert!(peer.receive_summon(&pvf, map, &replica, p.clone(), 0)?);
            assert!(!peer.receive_summon(&pvf, map, &replica, p, 0)?);
        }
        assert!(replica.illusion_cast().unwrap().get().is_none());
        for m in host
            .monsters
            .iter_mut()
            .skip(1)
            .chain(peer.monsters.iter_mut().skip(1))
        {
            m.set_master(Some(11), 0);
            assert!(m.attack_body().body.ends_with("illusioncreate.ani"));
            assert_eq!(m.attached.len(), 1);
        }
        for now in (0..=1000).step_by(50) {
            host.update(&mut owner, map, now, &[])?;
            peer.update(&mut viewer, map, now, &[&replica])?;
        }
        for m in host
            .monsters
            .iter()
            .skip(1)
            .chain(peer.monsters.iter().skip(1))
        {
            assert!(
                m.attack_body().body.ends_with("illusion.ani"),
                "{}",
                m.attack_body().body
            );
            assert_eq!(m.attached.len(), 1);
        }
        host.update(&mut owner, map, 6999, &[])?;
        assert!(host.monsters.iter().skip(1).all(|m| m.hp > 0));
        peer.update(&mut viewer, map, 7000, &[&replica])?;
        assert!(peer.monsters.iter().skip(1).all(|m| m.hp > 0));
        host.update(&mut owner, map, 7000, &[])?;
        assert_eq!(host.monsters.len(), 5);
        for m in host.monsters.iter().skip(1) {
            assert_eq!(m.hp, 0);
            assert!(m.attached.is_empty());
            assert_eq!(m.objects.effects.len(), 2);
            assert!(m.acknowledged);
            assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
            assert!(peer.receive_object(11, ObjectMessage::Destroy(m.identity()), map)?);
        }
        for now in (7050..=9000).step_by(50) {
            host.update(&mut owner, map, now, &[])?;
            peer.update(&mut viewer, map, now, &[&replica])?;
        }
        assert_eq!((host.monsters.len(), peer.monsters.len()), (1, 1));
        assert!(!host.monsters.iter().any(|m| ids.contains(&m.identity())));
    }
    Ok(())
}

/// 成功出手但未交付的创建资格在离开旧房时撤下。
#[test]
fn fighter_illusion_room_exit() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut owner = fighter(&pvf, true, false)?;
    owner.leave_room_objects(100)?;
    assert_eq!(owner.runtime.action.state, CharacterState::Standing);
    battle.resolve_fighter_illusions(&pvf, &room.collision, &mut owner, 100)?;
    assert_eq!(battle.monsters.len(), 1);
    Ok(())
}

/// 对照原 6F783D 的全部等级与朝向。包括装备增加等级后超出学习上限的行。
#[test]
fn fighter_illusion_original_positions() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    battle.monsters.clear();
    let mut p = PlayerCharacter::load_job(&pvf, 1, [380., 180., 0.], 0, 0, 32, 0)?;
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/fighter-common.json"
    ))?;
    for row in data["casts"].as_array().unwrap() {
        let level = row["level"].as_u64().unwrap() as u8;
        p.install_skills(&pvf, &[[8, level]])?;
        p.runtime.resources.facing = if row["right"] == true {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        for arguments in [vec![0, 0, 8, 200, 500, 2, 4, 4], vec![1]] {
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: false,
            })?;
        }
        assert!(battle.has_summon_work_for(&p));
        let mut cast = p.illusion_cast().unwrap().take().unwrap();
        let mut positions = Vec::new();
        while let Some(packet) = cast.next_packet([0x111, 11], 0, [u16::MAX; 2], &room.collision) {
            positions.push(packet.monsters[0].position);
        }
        assert_eq!(
            serde_json::json!(positions),
            row["positions"],
            "level {level}"
        );
        assert!(!battle.has_summon_work_for(&p));
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: false,
        })?;
    }
    Ok(())
}

/// 仅给一次觉醒、狮子吼和螺旋念气场所需的材料，攻击走各自的快捷键、施法和实际 OBJ。
fn flower_actor(a: &Archive) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [380., 180., 0.], 0, 0, 60, 1)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(a, &[[67, 1], [42, 5], [12, 5], [15, 1], [16, 1]])?;
    p.runtime.skill_input.entries.fill(None);
    for (i, id) in [67, 15, 12, 16].into_iter().enumerate() {
        p.runtime.skill_input.entries[i] = Some(id);
    }
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 7,
            ..Default::default()
        });
    Ok(p)
}

/// 狮子吼原 ATK 无属性，念气波与螺旋念气场为光属性。只用原投射物和花朵的动画框判交。
#[test]
fn fighter_nen_flower_real_projectiles() -> Result<()> {
    let (a, room, mut battle, _) = fixture()?;
    let map = &room.collision;
    battle.monsters.clear();
    battle.install_control(11, None, 0);
    let mut p = flower_actor(&a)?;
    let mut keys = crate::input::BindingInputContext::default();
    let mut created = [false; 3];
    let mut wave = 0;
    let mut remaining = 7;
    for now in (0..=11000).step_by(20) {
        for (slot, t) in [20, 2400, 5400, 8000].into_iter().enumerate() {
            keys.primary
                .set_key(p.skill_environment.bindings.shortcuts[slot], t == now);
        }
        let input = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        p.update(now, &input, Some(map))?;
        p.apply_local_notifications()?;
        // 生产环境由 DELETE_ITEM 工作者消费，未取走的在途请求会阻止下一次有材料的施法。
        if let Some(items) = p.skill_environment.inventory.take_request() {
            let item = &items[0];
            assert_eq!(item.id, 3037);
            assert_eq!(item.amount, if now == 20 { 5 } else { 1 });
            remaining -= item.amount;
            p.skill_environment.inventory.refresh(false);
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: item.slot,
                    id: item.id,
                    additional: remaining,
                    ..Default::default()
                });
        }
        battle.update(&mut p, map, now, &[])?;
        battle.resolve_nen_flowers(&a, map, &mut p, now)?;
        for o in &p.objects.instances {
            if let Some(a) = &o.attack {
                match o.definition.index {
                    21005 => {
                        created[0] = true;
                        assert!(!a.elemental_properties.contains(&3));
                    }
                    21002 => {
                        created[1] = true;
                        assert!(a.elemental_properties.contains(&3));
                    }
                    21006 => {
                        created[2] = true;
                        assert!(a.elemental_properties.contains(&3));
                    }
                    _ => {}
                }
            }
        }
        if matches!(now, 5300 | 7900 | 11000) {
            let charge: i32 = battle.monsters.iter().map(Monster::nen_test_charge).sum();
            assert_eq!(battle.monsters.len(), 5);
            match now {
                5300 => {
                    assert!(
                        created[0],
                        "狮子吼未生成 MP={} remaining={remaining}",
                        p.usage.mp.value
                    );
                    assert_eq!(charge, 0);
                }
                7900 => {
                    assert!(created[1], "念气波未生成 MP={}", p.usage.mp.value);
                    assert!(charge > 0, "念气波未命中");
                    wave = charge;
                }
                _ => {
                    assert!(created[2], "螺旋念气场未生成 MP={}", p.usage.mp.value);
                    assert!(charge > wave, "螺旋念气场未命中");
                }
            }
        }
    }
    assert_eq!(remaining, 0);
    Ok(())
}

/// 真实快捷栏二次发动。未充能时不得提前起爆，13 的光属性接触后只保留有能量的花。
#[test]
fn fighter_nen_flower_shortcuts() -> Result<()> {
    use crate::action::Command;
    let mut disappearances = std::collections::BTreeSet::new();
    let (a, room, mut battle, _) = fixture()?;
    let map = &room.collision;
    battle.monsters.clear();
    battle.install_control(11, None, 0);
    let mut p = flower_actor(&a)?;
    let owner = p.runtime.network_identity.unwrap();
    let mut keys = crate::input::BindingInputContext::default();
    let mut blast = false;
    for now in (0..=9000).step_by(20) {
        keys.primary.set_key(
            p.skill_environment.bindings.shortcuts[0],
            matches!(now, 20 | 3200 | 3500),
        );
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        p.update(now, &held, Some(map))?;
        p.apply_local_notifications()?;
        battle.update(&mut p, map, now, &[])?;
        battle.resolve_nen_flowers(&a, map, &mut p, now)?;
        // 7D6C1F 的独立图形在本体死亡后继续播放。第 16 帧停留多次，每个实例只发声一次。
        for m in &mut battle.monsters {
            for (id, position, right, _) in m.objects.outputs.extract_if(.., |v| {
                matches!(&v.3, Command::MotionSound(-1, Some(tag)) if tag == "NENWHA_DISAPPEAR")
            }) {
                let effect = m.objects.effects.iter().find(|e| e.registration as u32 == id).unwrap();
                assert!(effect.path.ends_with("/disappear2.ani"));
                assert_eq!(effect.animation.frame, Some(16));
                assert_eq!((position, right), (effect.position, effect.right));
                assert!(disappearances.insert(id));
            }
        }
        if now == 3260 {
            assert_eq!(battle.monsters.len(), 5);
            assert!(battle.monsters.iter().all(|m| m.hp > 0
                && m.state_packet().state == 18
                && m.state_packet().arguments == [0]));
            let m = &mut battle.monsters[0];
            let before = m.hp;
            let [x, y, z] = m.position();
            let bounds = crate::collision::CollisionBox::from_bounds([x, y, z, 1, 1, 1]);
            let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
                &mut p,
                owner,
                m.identity(),
                bounds,
            );
            p.runtime.resources.motions.attack = crate::attack::AttackInfo {
                damage: 100000.,
                ..Default::default()
            };
            assert!(!m.receive_attack(
                &mut p,
                &packet,
                true,
                &battle.rules,
                &mut battle.effects,
                None
            )?);
            p.runtime
                .resources
                .motions
                .attack
                .elemental_properties
                .insert(3);
            assert!(m.receive_attack(
                &mut p,
                &packet,
                true,
                &battle.rules,
                &mut battle.effects,
                None
            )?);
            assert_eq!(m.hp, before);
        }
        if now == 3480 {
            assert_eq!(battle.monsters[0].state_packet().arguments, [1]);
        }
        if now == 3500 {
            assert_eq!(battle.monsters[0].state_packet().state, 19);
            assert!(battle.monsters[1..].iter().all(|m| m.hp == 0));
            assert!(battle.monsters[1..].iter().all(|m| {
                m.object_particles.is_none()
                    && m.objects.effects.iter().any(|a| {
                        a.path.ends_with("/disappear2.ani") && a.animation.frame == Some(14)
                    })
            }));
            assert!(!p.has_nen_flowers());
        }
        blast |= p
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 21021 && !o.dead);
    }
    assert!(blast);
    assert_eq!(disappearances.len(), 5);
    assert!(battle.monsters.is_empty());
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 施放运动、五次 16h、17→18→19、三批引爆、15h 回放和两端动画及粒子退场。
#[test]
fn fighter_nen_flower_lifecycle() -> Result<()> {
    use crate::jobs::fighter::FighterState;
    use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket};
    let (a, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let map = &room.collision;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    let mut owner = fighter(&a, true, true)?;
    let mut replica = fighter(&a, false, true)?;
    for p in [&mut owner, &mut replica] {
        p.particles.quality = 2;
        p.install_skills(&a, &[[67, 1]])?;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::NenFlower),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        assert_eq!(p.runtime.movement.rate_sources, [4, 4]);
        assert_eq!(p.effects.flashes.last().unwrap().spans, [200, 60000, 100]);
    }
    for now in (0..=3000).step_by(10) {
        owner.update(now, &Default::default(), Some(map))?;
        owner.apply_local_notifications()?;
        host.resolve_nen_flowers(&a, map, &mut owner, now)?;
        if host.summons.created.len() == 5 {
            break;
        }
    }
    let packets = std::mem::take(&mut host.summons.created);
    assert_eq!(packets.len(), 5);
    let mut ids = Vec::new();
    for (i, msg) in packets.into_iter().enumerate() {
        let packet = SummonPacket::decode_body(&msg.body)?;
        let row = &packet.monsters[0];
        assert_eq!(
            (row.index, row.level, row.factory_argument),
            (60012, 48, i as u32)
        );
        assert_eq!(row.parameters.unwrap().on_source_lost, 2);
        ids.push(row.identity);
        let mut bad = packet.clone();
        bad.monsters[0].factory_argument += 1;
        assert!(!peer.receive_summon(&a, map, &replica, bad, 0)?);
        assert!(peer.receive_summon(&a, map, &replica, packet.clone(), 0)?);
        assert!(!peer.receive_summon(&a, map, &replica, packet, 0)?);
    }
    for (id, [x, y]) in ids
        .iter()
        .zip([[468, 144], [292, 144], [238, 193], [380, 223], [522, 193]])
    {
        let m = host
            .monsters
            .iter_mut()
            .find(|m| m.identity() == *id)
            .unwrap();
        m.set_master(Some(11), 0);
        assert_eq!(m.state_packet().state, 17);
        m.advance_nen_flower(&mut owner, true, 4000)?;
        assert_eq!(m.position(), [x, y, 0]);
        assert_eq!(m.animation.flip_type, Some(1));
        assert_eq!(m.state_packet().state, 18);
        let other = peer
            .monsters
            .iter_mut()
            .find(|m| m.identity() == *id)
            .unwrap();
        assert!(other.receive_nen_phase(18, &[0], 4000)?);
        let mut samples = [99, 50, 99, 99].into_iter();
        m.charge_nen_flower(7920, 4000, || samples.next().unwrap())?;
        let hit = &m.attached.last().unwrap().0;
        assert_eq!(
            (hit.layer, hit.clock.frame, hit.clock.frame_end_ms),
            (11, Some(0), 70)
        );
        assert_eq!(hit.clock.rgb_override, Some([255, 255, 128]));
        assert_eq!(hit.clock.rotation.to_bits(), 0x40c8f5c3);
        assert_eq!(hit.scale, 1.2);
        m.charge_nen_flower(0, 4000, || 0)?;
        let rapid = &m.attached.last().unwrap().0;
        assert_eq!(
            (rapid.layer, rapid.clock.frame, rapid.clock.frame_end_ms),
            (11, Some(1), 70)
        );
        assert_eq!(rapid.clock.rgb_override, Some([255, 0, 0]));
        assert_eq!(m.attached.iter().filter(|(a, _)| a.layer == 10).count(), 1);
        for stage in 1..=3 {
            let t = 4000 + stage * 1000;
            m.advance_nen_flower(&mut owner, true, t - 999)?;
            assert_eq!(m.state_packet().arguments, [stage - 1]);
            m.animation.advance(t)?;
            m.advance_nen_flower(&mut owner, true, t)?;
            assert_eq!(m.state_packet().arguments, [stage]);
            assert!(other.receive_nen_phase(18, &[stage], t)?);
        }
    }
    host.resolve_nen_flowers(&a, map, &mut owner, 27000)?;
    let packets = owner.take_nen_notifications();
    assert_eq!(packets.len(), 1);
    let announce = SkillEffectPacket::<0>::decode_body(&packets[0].body)?;
    assert!(replica.receive_nen_blast(announce));
    assert!(!replica.receive_nen_blast(announce));
    let mut messages = Vec::new();
    for (id, batch) in ids.iter().zip([2, 2, 1, 0, 1]) {
        let m = host
            .monsters
            .iter_mut()
            .find(|m| m.identity() == *id)
            .unwrap();
        let packet = m.state_packet();
        assert_eq!(packet.state, 19);
        assert_eq!(packet.arguments, [batch]);
        let t = 27000 + 500 * batch;
        m.advance_nen_flower(&mut owner, true, t)?;
        assert_eq!(m.animation.flip_type, Some(1));
        assert!(m.attached.iter().any(|(l, _)| l.clock.flip_type == Some(3)));
        m.animation.advance(t + 3000)?;
        m.advance_nen_flower(&mut owner, true, t + 3000)?;
        assert_eq!(m.hp, 0);
        let d = m
            .objects
            .effects
            .iter()
            .find(|a| a.path.ends_with("/disappear2.ani"))
            .unwrap();
        assert_eq!(
            (
                d.animation.flip_type,
                d.animation.frame,
                d.attached[0].layer,
                d.attached[0].clock.flip_type
            ),
            (Some(1), Some(0), -1, Some(1))
        );
        let mut scene = crate::particle_scene::ParticleScene::default();
        scene.quality = 2;
        scene.advance_monster_particles(&a, &mut m.objects, &mut m.object_particles, t + 3000)?;
        assert!(m.object_particles.is_none());
        assert!(!scene.particles.is_empty());
        assert!(
            scene
                .particles
                .iter()
                .all(|p| (0.8..=1.1).contains(&p.scale))
        );
        scene.advance_instances(&mut m.objects, t + 8000)?;
        assert!(scene.particles.is_empty());
        owner.objects.publish_creations(0, &mut messages)?;
    }
    assert_eq!(messages.len(), 5);
    for msg in messages {
        let packet = StationaryObjectPacket::<3>::decode_body(&msg.body)?;
        assert_eq!(
            (packet.index, packet.parameter, packet.data),
            (21021, 7203, [238, 2, 100])
        );
        assert!(replica.receive_skill_object(packet.clone(), 0, 0)?);
        assert!(!replica.receive_skill_object(packet, 0, 0)?);
    }
    for actor in [&mut owner, &mut replica] {
        let now = actor.runtime.resources.now_ms;
        actor.particles.quality = 2;
        for dt in (0..=5000).step_by(20) {
            actor
                .objects
                .advance(now + dt, actor.runtime.position(), true)?;
            actor.particles.advance(&a, &mut actor.objects, now + dt)?;
            if dt == 300 {
                let a = actor.objects.instances[0].animation.as_ref().unwrap();
                assert_eq!(a.alpha_override, Some(152));
                for layer in &actor.objects.instances[0].attached {
                    assert_eq!(
                        layer.clock.alpha_override,
                        matches!(layer.layer, -1 | 1).then_some(152)
                    );
                }
            }
            if dt == 20 {
                assert!(
                    actor
                        .objects
                        .instances
                        .iter()
                        .all(|o| o.animation.as_ref().unwrap().flip_type == Some(1))
                );
                assert!(
                    actor
                        .objects
                        .instances
                        .iter()
                        .all(|o| o.attached.iter().any(|l| l.clock.flip_type == Some(3)))
                );
            }
        }
        assert!(actor.objects.instances.iter().all(|o| o.dead));
        assert!(actor.particles.particles.is_empty());
    }
    Ok(())
}

/// 6DEB00 在来源席强制发起 05。22 负责花的档位和注销，11 保留三个批次的攻击权。
#[test]
fn fighter_nen_flower_cross_master_orders() -> Result<()> {
    use crate::jobs::fighter::FighterState;
    use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket};

    let (a, room, mut host, mut group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let map = &room.collision;
    group.members[2] = Some(33);
    for (battle, actor) in [(&mut host, 11), (&mut peer, 22)] {
        battle.monsters.clear();
        battle.install_control(actor, Some(group.clone()), 0);
    }
    let mut owner = fighter(&a, true, true)?;
    let mut replica = fighter(&a, false, true)?;
    let mut viewer = actor(&a, 22, [150, 180, 0])?;
    for p in [&mut owner, &mut replica] {
        p.install_skills(&a, &[[67, 1]])?;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::NenFlower),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
    }
    for now in (0..=3000).step_by(20) {
        owner.update(now, &Default::default(), Some(map))?;
        owner.apply_local_notifications()?;
        host.resolve_nen_flowers(&a, map, &mut owner, now)?;
        if host.summons.created.len() == 5 {
            break;
        }
    }
    let source = [0x111, 11];
    let mut expected = std::collections::BTreeMap::new();
    for msg in std::mem::take(&mut host.summons.created) {
        let summon = SummonPacket::decode_body(&msg.body)?;
        let row = &summon.monsters[0];
        // 留两朵零档。其余三朵分别占一批，覆盖批次上限 0、1、2。
        let order = match row.factory_argument {
            0 => (19, 2),
            2 => (19, 1),
            3 => (19, 0),
            1 | 4 => (5, 0),
            _ => unreachable!(),
        };
        assert!(expected.insert(row.identity, order).is_none());
        assert!(peer.receive_summon(&a, map, &replica, summon, 0)?);
    }
    assert_eq!(expected.len(), 5);
    for m in host.monsters.iter_mut().chain(peer.monsters.iter_mut()) {
        assert_eq!(m.source(), Some(source));
        m.set_master(Some(22), 4000);
        m.last = Some(4000);
    }
    for m in &mut peer.monsters {
        m.advance_nen_flower(&mut viewer, true, 4000)?;
        assert!(host.receive_object(22, ObjectMessage::State(m.state_packet()), map)?);
        if expected[&m.identity()].0 == 19 {
            m.charge_nen_flower(7920, 4000, || 0)?;
            m.animation.advance(5000)?;
            m.advance_nen_flower(&mut viewer, true, 5000)?;
            assert_eq!(m.state_packet().arguments, [1]);
            assert!(host.receive_object(22, ObjectMessage::State(m.state_packet()), map)?);
        }
        m.last = Some(27000);
    }
    host.resolve_nen_flowers(&a, map, &mut owner, 27000)?;
    let notices = owner.take_nen_notifications();
    assert_eq!(notices.len(), 1);
    assert!(replica.receive_nen_blast(SkillEffectPacket::<0>::decode_body(&notices[0].body)?));
    assert!(peer.monsters.iter().all(|m| m.state_packet().state == 18));
    let mut sent = Vec::new();
    host.collect_peer(source, [0; 2], 27000, &mut sent)?;
    let mut seen = std::collections::BTreeSet::new();
    for raw in sent.iter().filter(|raw| raw.opcode == SET_STATE) {
        let p = SetStatePacket::decode_body(&raw.body)?;
        let id = [p.network_id, p.object_id];
        assert!(seen.insert(id));
        let (state, arg) = expected[&id];
        assert_eq!((p.state, &p.arguments[..]), (state, &[arg][..]));
        assert!(!peer.receive_object(33, ObjectMessage::State(p.clone()), map)?);
        assert!(!peer.receive_object(11, ObjectMessage::Destroy(id), map)?);
        for (state, arguments) in [
            (18, vec![3]),
            (p.state, vec![]),
            (p.state, vec![arg + 1]),
            (if p.state == 5 { 19 } else { 5 }, vec![0]),
        ] {
            let invalid = SetStatePacket {
                state,
                arguments,
                ..p.clone()
            };
            assert!(!peer.receive_object(11, ObjectMessage::State(invalid), map)?);
        }
        assert!(peer.receive_object(11, ObjectMessage::State(p.clone()), map)?);
        assert!(!peer.receive_object(11, ObjectMessage::State(p), map)?);
    }
    assert_eq!(seen.len(), expected.len());
    let mut objects = Vec::new();
    for (battle, player, master) in [
        (&mut host, &mut owner, false),
        (&mut peer, &mut viewer, true),
    ] {
        for m in &mut battle.monsters {
            assert_eq!(m.master(), Some(22));
            assert_eq!(m.source(), Some(source));
            let (state, batch) = expected[&m.identity()];
            if state == 19 {
                assert_eq!(m.state_packet().arguments, [batch]);
                let t = 27000 + 500 * batch;
                m.advance_nen_flower(player, master, t)?;
                m.animation.advance(t + 3000)?;
                m.advance_nen_flower(player, master, t + 3000)?;
                assert_eq!(m.hp == 0, master);
            } else {
                assert_eq!(m.hp, 0);
                assert_eq!(
                    m.objects
                        .effects
                        .iter()
                        .filter(|e| e.path.ends_with("/disappear2.ani"))
                        .count(),
                    1
                );
            }
            m.advance_death(33000, &mut Vec::new());
        }
        battle.finish_summons()?;
    }
    assert!(viewer.objects.instances.is_empty());
    owner.objects.publish_creations(0, &mut objects)?;
    assert_eq!(objects.len(), 3);
    for msg in objects {
        let p = StationaryObjectPacket::<3>::decode_body(&msg.body)?;
        assert_eq!((p.owner, p.index), (Some(source), 21021));
        assert!(replica.receive_skill_object(p, 0, 0)?);
    }
    assert!(host.summons.removed.is_empty());
    let mut retired = std::collections::BTreeSet::new();
    for msg in &peer.summons.removed {
        if msg.opcode == DESTROY_OBJECT {
            let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
            assert!(retired.insert(id));
            assert!(host.receive_object(22, ObjectMessage::Destroy(id), map)?);
            assert!(!host.receive_object(22, ObjectMessage::Destroy(id), map)?);
        }
    }
    assert_eq!(retired, seen);
    assert!(
        host.monsters
            .iter()
            .chain(&peer.monsters)
            .all(|m| m.acknowledged)
    );
    Ok(())
}

/// 验证 6F7975 出手等级、原攻击框、单次爆炸及 15h 的来源与两个附加字节。
#[test]
fn fighter_nen_illusion_blast_peer_and_cleanup() -> Result<()> {
    use dnf_protocol::peer::StationaryObjectPacket;
    let (pvf, room, mut host, group) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    let map = &room.collision;
    let mut owner = fighter(&pvf, true, true)?;
    let mut replica = fighter(&pvf, false, true)?;
    let mut viewer = actor(&pvf, 22, [150, 180, 0])?;
    // 首个接触前隔离地图原有的敌人，随后将它放回分身实际攻击框内。
    let mut enemy = host.monsters.remove(0);
    peer.monsters.clear();
    for p in [&mut owner, &mut replica] {
        p.install_skills(&pvf, &[[8, 4], [69, 3]])?;
        for (state, arguments) in [
            (CharacterState::Standing, vec![]),
            (CharacterState::Casting, vec![0, 0, 69, 600, 700, 2, 4, 4]),
            (CharacterState::Casting, vec![1]),
        ] {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
    }
    host.resolve_fighter_illusions(&pvf, map, &mut owner, 0)?;
    assert_eq!(host.summons.created.len(), 4);
    for msg in std::mem::take(&mut host.summons.created) {
        let packet = SummonPacket::decode_body(&msg.body)?;
        assert_eq!(packet.monsters[0].index, 60040);
        assert_eq!(packet.monsters[0].factory_argument, 3);
        let mut bad = packet.clone();
        bad.monsters[0].factory_argument = 4;
        assert!(!peer.receive_summon(&pvf, map, &replica, bad, 0)?);
        assert!(peer.receive_summon(&pvf, map, &replica, packet, 0)?);
    }
    for m in host.monsters.iter_mut().chain(peer.monsters.iter_mut()) {
        m.set_master(Some(11), 0);
    }
    for now in (0..=1000).step_by(20) {
        host.update(&mut owner, map, now, &[])?;
        peer.update(&mut viewer, map, now, &[&replica])?;
    }
    let m = &host.monsters[0];
    assert!(
        m.attack_body().body.ends_with("illusionbomb.ani"),
        "{} state {:?} hp {} pos {:?}",
        m.attack_body().body,
        m.state,
        m.hp,
        m.position()
    );
    assert!(!m.animation.current_frame().unwrap().attack_boxes.is_empty());
    let position = m.position();
    enemy.set_master(Some(11), 1000);
    host.monsters.insert(0, enemy);
    let mut impact = 0;
    for now in (1020..=1340).step_by(20) {
        host.monsters[0].set_attack_position(position);
        host.update(&mut owner, map, now, &[])?;
        if !owner.objects.instances.is_empty() {
            impact = now;
            break;
        }
    }
    let m = &mut host.monsters[1];
    assert_eq!(
        owner.objects.instances.len(),
        1,
        "state {:?} rank {} consumed {} position {:?}",
        m.state,
        m.illusion_rank,
        m.consumed,
        m.position()
    );
    assert!(!m.detonate_illusion(&mut owner, impact)?);
    assert_eq!(m.hp, 0);
    assert_eq!(m.objects.effects.len(), 2);
    let mut sent = vec![];
    owner.objects.publish_creations(0, &mut sent)?;
    assert_eq!(sent.len(), 1);
    let packet = StationaryObjectPacket::<2>::decode_body(&sent[0].body)?;
    assert_eq!(
        (packet.index, packet.parameter, packet.data),
        (46004, 537, 120u16.to_le_bytes())
    );
    assert_eq!(packet.position, [470, 180, 50]);
    let mut bad = packet.clone();
    bad.parameter += 1;
    assert!(!peer.receive_illusion_explosion(&mut replica, 0, bad, impact)?);
    assert!(peer.receive_illusion_explosion(&mut replica, 0, packet.clone(), impact)?);
    assert!(!peer.receive_illusion_explosion(&mut replica, 0, packet, impact)?);
    for p in [&mut owner, &mut replica] {
        let o = &p.objects.instances[0];
        assert_eq!(o.attack.as_ref().unwrap().damage, 537.);
        assert!((o.body_scale() - 1.2).abs() < 0.0001);
        p.particles.quality = 2;
        let mut emitted = false;
        // 控制端观察自然结束，接收端在爆炸仍在发射时过门，防止留下绑定旧对象的发射器。
        let end = impact + if p.runtime.controlling { 5000 } else { 160 };
        for now in (impact..=end).step_by(20) {
            p.runtime.resources.now_ms = now;
            p.objects.advance(now, p.runtime.position(), true)?;
            p.advance_particles(&pvf)?;
            emitted |= !p.particles.particles.is_empty();
        }
        assert!(emitted, "LightExplosion emitted no particles");
        if p.runtime.controlling {
            assert!(p.objects.instances.iter().all(|o| o.dead));
            assert!(p.particles.particles.is_empty());
        }
        p.leave_room_objects(end + 20)?;
        p.place_in_room(&room, end + 20, [380, 180])?;
        p.runtime.resources.now_ms = end + 100;
        p.advance_particles(&pvf)?;
        assert!(p.objects.instances.is_empty() && p.particles.particles.is_empty());
    }
    Ok(())
}
