//! 真实技能表、职业状态、装备动作、OBJ 和协议的回放。
use super::*;
use crate::{character::StateRequest, jobs::player::PlayerCharacter};
use std::collections::BTreeSet;

/// 只读取本版原始归档。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 双方使用相同网络号和等级，原始状态码共享角色入口。
fn actor(a: &Archive, weapon: usize, id: u8, local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [350., 230., 0.], weapon, 0, 60, 4)?;
    p.install_skills(a, &[[id, 1]])?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = local;
    p.objects.install_scene([0x111, 7], !local, [].into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 20,
            ..Default::default()
        });
    Ok(p)
}

/// 逐个执行原始职业通知，保留普通施法的独立释放阶段。
fn enter(p: &mut PlayerCharacter, id: u8, grade: i32) -> Result<()> {
    let state = match id {
        103 => AntiGravityStarter,
        105 => FluoreColliderCast,
        106 => HeatingFurnaceCast,
        109 => FusionCraft,
        104 => {
            for arguments in [
                vec![0, 0, 104, 500, -1, 1, 4, 0, 1000, 1000, -1, 0, 0, grade],
                vec![1],
            ] {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
            return Ok(());
        }
        _ => unreachable!(),
    };
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(state),
        arguments: if id == 109 { vec![0] } else { vec![0, grade] },
        priority: 1,
        sent: true,
    })
}

/// 角色自身推进时钟与收招，读取实际对象而非测试专用构造器。
#[test]
fn witch_devices_lifecycle() -> Result<()> {
    let a = archive()?;
    for (id, main, end) in [
        (103, 23047, 23050),
        (104, 23052, 23051),
        (105, 23054, 23055),
        (106, 23056, 23061),
        (109, 23062, 23067),
    ] {
        let mut p = actor(&a, 4, id, true).with_context(|| format!("载入技能 {id}"))?;
        enter(&mut p, id, 2).with_context(|| format!("进入技能 {id}"))?;
        let mut seen = BTreeSet::new();
        let mut scans = 0;
        for now in (10..=19000).step_by(20) {
            p.update(now, &Default::default(), None)
                .with_context(|| format!("推进技能 {id} {now}"))?;
            if p.runtime.action.state.job::<MageState>() == Some(MageState::HeatingFurnace) {
                assert!(p.runtime.skill_effects.ungrabbable);
            }
            p.apply_local_notifications()
                .with_context(|| format!("切换技能 {id} {now}"))?;
            for o in &p.objects.instances {
                seen.insert(o.definition.index);
                scans += usize::from(o.gravity_direct() && o.attack_enabled);
            }
        }
        assert_eq!(scans, usize::from(id == 103), "688678 只能提交一次范围攻击");
        assert!(
            seen.contains(&main) && seen.contains(&end),
            "技能 {id} 已见 {seen:?}"
        );
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "技能 {id}"
        );
        assert!(
            !p.objects
                .instances
                .iter()
                .any(|o| o.definition.index == main && !o.dead),
            "装置滞留 {id}"
        );
    }
    Ok(())
}

/// 跨过整段第十二帧与结束帧后仍先让直接接触可用一次，再交付 1Ah 和 23050。
#[test]
fn witch_gravity_slow_frame() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 4, 103, true)?;
    enter(&mut p, 103, 2)?;
    for now in (10..3000).step_by(10) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if !p.objects.instances.iter().any(|o| o.gravity_direct()) {
            continue;
        }
        p.objects.publish_creations(0, &mut vec![])?;
        let mut scans = 0;
        let mut notices = 0;
        let mut blast = false;
        for dt in [5000, 5010, 5020, 5030] {
            p.update(now + dt, &Default::default(), None)?;
            for msg in p.take_device_effects() {
                assert_eq!(msg.body.len(), 9);
                notices += 1;
            }
            p.apply_local_notifications()?;
            for o in &p.objects.instances {
                scans += usize::from(o.gravity_direct() && o.attack_enabled);
                if o.definition.index == 23050 {
                    assert_eq!(scans, 1);
                    blast = true;
                }
            }
        }
        assert_eq!((scans, notices, blast), (1, 1, true));
        return Ok(());
    }
    anyhow::bail!("未进入反重力装置")
}

/// 发送真实 15h 与 17h，观察席检查创建者和完整附加数据，并拒收错席、重放。
#[test]
fn witch_devices_peer() -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ParticleMovement,
        PassiveObjectHeader, PassiveObjectPacket,
    };
    let a = archive()?;
    for id in [103, 104, 105, 106, 109] {
        for grade in 0..if id == 109 { 1 } else { 3 } {
            let mut p = actor(&a, 4, id, true)?;
            let mut other = actor(&a, 4, id, false)?;
            enter(&mut p, id, grade)?;
            enter(&mut other, id, grade)?;
            let mut sent = BTreeSet::new();
            let mut created = 0;
            let mut sizes = BTreeSet::new();
            let mut gravity_bursts = 0;
            for now in (10..=19000).step_by(40) {
                p.update(now, &Default::default(), None)?;
                other.update(now, &Default::default(), None)?;
                let mut gravity_end = false;
                for effect in p.take_device_effects() {
                    sizes.insert(effect.body.len() - 9);
                    let mut invalid = effect.body.clone();
                    invalid[0] ^= 1;
                    assert!(!other.receive_device_effect(&invalid)?);
                    assert!(
                        other.receive_device_effect(&effect.body)?,
                        "动作通知 {id} {now} {grade} {:?}",
                        effect.body
                    );
                    assert!(!other.receive_device_effect(&effect.body[1..])?);
                    if id == 103 {
                        assert!(!other.receive_device_effect(&effect.body)?);
                        gravity_end = true;
                    }
                }
                if let Some(mut q) = p.runtime.pending_request().cloned() {
                    q.sent = true;
                    other.receive_state(&q)?;
                }
                p.apply_local_notifications()?;
                let mut packets = Vec::new();
                p.objects.publish_creations(1, &mut packets)?;
                p.objects.publish_removals(&mut packets)?;
                for msg in packets {
                    match msg.opcode {
                        CREATE_PASSIVE_OBJECT => {
                            let header = PassiveObjectHeader::decode(&msg.body)?;
                            let index = header.index;
                            sent.insert(index);
                            created += 1;
                            if header.moving {
                                let packet =
                                    PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                        &msg.body,
                                    )?;
                                assert!(!other.receive_mage_moving(packet.clone(), 2, now)?);
                                assert!(
                                    other.receive_mage_moving(packet.clone(), 1, now)?,
                                    "移动物件 {id} {index} {now}"
                                );
                                assert!(!other.receive_mage_moving(packet, 1, now)?);
                            } else {
                                assert!(!other.receive_mage_stationary_body(&msg.body, 2, now)?);
                                assert!(
                                    other.receive_mage_stationary_body(&msg.body, 1, now)?,
                                    "静止物件 {id} {index} {now} {grade}"
                                );
                                assert!(!other.receive_mage_stationary_body(&msg.body, 1, now)?);
                            }
                        }
                        DESTROY_OBJECT => {
                            other
                                .objects
                                .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
                        }
                        _ => {}
                    }
                }
                // 1Ah 和 17h 同一轮抵达。移除 23047 后仍应看到 688230 已交给场景的两份碎片。
                if gravity_end {
                    for actor in [&mut p, &mut other] {
                        actor.particles.quality = 2;
                        actor.runtime.damage.clock = || 0;
                        actor.advance_particles(&a)?;
                        for group in ["parts_particle_1_", "parts_particle_2_"] {
                            assert!(
                                actor.particles.particles.iter().any(|pt| {
                                    pt.document
                                        .objects
                                        .iter()
                                        .any(|(name, _)| name.to_lowercase().contains(group))
                                }),
                                "控制端={} 缺少 {group}",
                                actor.runtime.controlling
                            );
                        }
                    }
                    gravity_bursts += 1;
                }
                if id == 109 {
                    for effect in p
                        .objects
                        .take_messages()
                        .into_iter()
                        .filter(|m| m.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT)
                    {
                        assert!(sent.contains(&23066));
                        sizes.insert(effect.body.len() - 9);
                        let mut bad = effect.body.clone();
                        bad[0] ^= 1;
                        assert!(!other.receive_device_effect(&bad)?);
                        assert!(other.receive_device_effect(&effect.body)?);
                    }
                }
                let mut back = Vec::new();
                other.objects.publish_creations(2, &mut back)?;
                assert!(back.is_empty(), "观察席重复发包 {id} {now}");
            }
            assert!(created > 0, "无创建通知 {id}");
            if id == 103 {
                assert_eq!(gravity_bursts, 1);
                assert_eq!(sizes, BTreeSet::from([0]));
            }
            if id == 104 {
                assert_eq!(
                    sizes,
                    if grade == 0 {
                        BTreeSet::from([7])
                    } else {
                        BTreeSet::from([5, 7])
                    }
                );
            }
            if id == 105 {
                assert_eq!(
                    sizes,
                    if grade == 0 {
                        BTreeSet::new()
                    } else {
                        BTreeSet::from([4])
                    }
                );
            }
            if id == 106 {
                assert_eq!(sizes, BTreeSet::from([5, 19]));
            }
            if id == 106 {
                assert!(sent.contains(&23058));
                if grade != 0 {
                    assert!(sent.contains(&(23058 + grade as u16)));
                }
            }
            if id == 109 {
                assert_eq!(sizes, BTreeSet::from([1]));
                assert!(sent.contains(&23066));
            }
            assert!(!other.runtime.skill_effects.ungrabbable);
            assert_eq!(other.runtime.action.state, p.runtime.action.state);
        }
    }
    Ok(())
}

/// 690850 已连上的低生命对象仍占名额。退场后新目标先加入，才通知移除旧目标。
#[test]
fn witch_devices_collider_targets() -> Result<()> {
    use crate::{
        action::{Candidate, Key, Kind},
        passive_object::HoldTarget,
    };
    use dnf_protocol::peer::SkillTargetPacket;
    let a = archive()?;
    let mut p = actor(&a, 4, 105, true)?;
    let mut observer = actor(&a, 4, 105, false)?;
    for actor in [&mut p, &mut observer] {
        enter(actor, 105, 1)?;
    }
    let owner = p.runtime.network_identity.unwrap();
    let me = Candidate {
        key: Key::Character(owner),
        network: Some(owner),
        kind: Kind::Character(3),
        team: Some(0),
        position: p.runtime.position(),
        right: true,
        level: 60,
        hp: Some(p.runtime.hp.value),
        max: None,
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let mut all = vec![me];
    for n in 1..=4 {
        let id = [0x112, n];
        all.push(Candidate {
            key: Key::Monster(id),
            network: Some(id),
            kind: Kind::Monster(1),
            team: Some(1),
            position: [420, 230, 0],
            hp: Some(i32::from(n) * 100),
            ..me
        });
    }
    let mut changes = Vec::new();
    for now in (10..6500).step_by(20) {
        for (actor, remote) in [(&mut p, false), (&mut observer, true)] {
            actor
                .objects
                .install_scene(owner, remote, all.clone().into());
            actor.objects.hold_targets = all
                .iter()
                .map(|c| HoldTarget {
                    key: c.key,
                    height: 80,
                    hittable: true,
                    grabbable: true,
                    grabbable_without_flag: true,
                })
                .collect();
            actor.update(now, &Default::default(), None)?;
        }
        if let Some(mut q) = p.runtime.pending_request().cloned() {
            q.sent = true;
            observer.receive_state(&q)?;
        }
        for msg in p.take_device_effects() {
            assert!(observer.receive_device_effect(&msg.body)?);
            if msg.body[4] < 2 {
                let effect = SkillTargetPacket::decode_byte_count(&msg.body)?;
                assert!(!observer.receive_device_effect(&msg.body)?);
                assert!(
                    SkillTargetPacket::decode_byte_count(&msg.body[..msg.body.len() - 1]).is_err()
                );
                changes.push((effect.skill, effect.targets));
                all[1].hp = Some(1000);
                all[4].alive = false;
            }
        }
        p.apply_local_notifications()?;
        let mut created = vec![];
        p.objects.publish_creations(1, &mut created)?;
        for msg in created {
            assert!(observer.receive_mage_stationary_body(&msg.body, 1, now)?);
        }
        if changes.len() >= 3 {
            break;
        }
    }
    assert_eq!(
        changes,
        vec![
            (0, vec![[0x112, 4], [0x112, 3], [0x112, 2]]),
            (0, vec![[0x112, 1]]),
            (1, vec![[0x112, 4]])
        ]
    );
    Ok(())
}

/// 73A252 使用 PE32 实际输出检查两档、S14 临界值和 S8 以上饱和速度。
#[test]
fn witch_devices_drill_control() -> Result<()> {
    let a = archive()?;
    let v: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/witch-devices.json"
    ))?;
    for grade in [1, 2] {
        let mut p = actor(&a, 4, 104, true)?;
        enter(&mut p, 104, grade)?;
        let o = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 23052)
            .context("没有钻孔车")?;
        let flash = o
            .attached
            .iter()
            .find(|a| a.layer == 4)
            .context("没有闪光")?;
        assert_eq!(flash.offset, [-22, -29]);
        for now in (10..8000).step_by(20) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if p.runtime.action.state.job::<MageState>() == Some(MegaDrill) {
                break;
            }
        }
        assert_eq!(p.runtime.action.state.job::<MageState>(), Some(MegaDrill));
        assert_eq!(p.needs_pull_targets(), p.has_device_pull());
        let d = &mut p.profession.mage_mut().unwrap().devices;
        for row in v["drill"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["grade"] == grade)
        {
            d.drill_speed(
                &p.runtime,
                &mut p.skill_environment.modifier,
                &mut p.effects,
                row["rate"].as_f64().unwrap() as f32,
            )?;
            let speed = row["speed"].as_f64().unwrap() as f32;
            let mut t = d.drill_hits.clone().unwrap();
            t.resetInstant(0);
            let expected = row["interval"].as_i64().unwrap() as i32;
            assert!(!t.isOnEvent(expected - 1));
            assert!(t.isOnEvent(expected));
            let pull = d
                .pull
                .as_ref()
                .map_or_else(Vec::new, |f| vec![f.radius, f.speed[0], f.speed[1]]);
            assert_eq!(row["pull"], serde_json::json!(pull));
            let wind = p
                .effects
                .animations
                .iter()
                .filter(|a| a.path.contains("/megadrill/attract"))
                .collect::<Vec<_>>();
            assert_eq!(wind.len(), 4);
            assert!(
                wind.iter()
                    .all(|a| a.animation.speed_percent == speed && a.attached == d.pull.is_some())
            );
            assert!(
                p.effects
                    .animations
                    .iter()
                    .filter(|a| a.path.contains("/megadrill/drill"))
                    .all(|a| a.animation.speed_percent == speed)
            );
        }
        d.leave_room(&mut p.runtime, &mut p.effects)?;
        assert!(!p.has_device_pull());
        assert!(!p.needs_pull_targets());
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|a| a.attached && a.path.contains("/megadrill/"))
        );
    }
    Ok(())
}

/// 697290 命中回调先于 STUCK。第一枚尚在空中时碰撞只派生一次，失败档只销毁。
#[test]
fn witch_devices_stone_contact() -> Result<()> {
    let a = archive()?;
    for grade in [0, 1, 2] {
        let mut p = actor(&a, 4, 106, true)?;
        enter(&mut p, 106, grade)?;
        let mut impact = None;
        for now in (10..8000).step_by(20) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if let Some(at) = impact {
                let blasts = p
                    .objects
                    .instances
                    .iter()
                    .filter(|o| matches!(o.definition.index, 23059 | 23060))
                    .collect::<Vec<_>>();
                assert_eq!(blasts.len(), usize::from(grade != 0));
                if grade != 0 {
                    assert_eq!(blasts[0].position(), at);
                }
                break;
            }
            if let Some(o) = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 23058 && o.position()[2] > 0)
            {
                let mut pos = o.position();
                pos[2] += 20;
                impact = Some(pos);
                o.complete_hit(true, true)?;
                if !o.dead {
                    o.complete_hit(false, false)?;
                }
            }
        }
        assert!(impact.is_some());
    }
    Ok(())
}

/// 73E927 双通知、696510 调速和 B2FA40 发射间隔按原指令逐行复核。
#[test]
fn witch_devices_furnace_control() -> Result<()> {
    let a = archive()?;
    let v: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/witch-devices.json"
    ))?;
    let mut p = actor(&a, 4, 106, true)?;
    enter(&mut p, 106, 2)?;
    for now in (10..8000).step_by(20) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if p.runtime.action.state.job::<MageState>() == Some(HeatingFurnace) {
            break;
        }
    }
    let id = p
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == 23056)
        .context("没有加热炉")?
        .id;
    let d = &mut p.profession.mage_mut().unwrap().devices;
    for row in v["control"].as_array().unwrap() {
        let dirs = std::array::from_fn(|i| row["directions"][i].as_u64().unwrap() as u8);
        let data = control::furnace_data(
            &p.runtime,
            &mut p.skill_environment.modifier,
            row["rate"].as_f64().unwrap() as f32,
            dirs,
        );
        assert_eq!(
            data.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            row["bytes"]
        );
        d.furnace_speed(&mut p.runtime, &mut p.objects, &data, None)?;
        d.furnace_speed(&mut p.runtime, &mut p.objects, &data, Some(id))?;
        let o = p.objects.instances.iter().find(|o| o.id == id).unwrap();
        let speed = row["speed"].as_u64().unwrap() as f32;
        assert_eq!(o.animation.as_ref().unwrap().speed_percent, speed);
        assert!(o.attached.iter().all(|a| a.clock.speed_percent == speed));
        let mut t = d.furnace.volley.clone().unwrap();
        t.resetInstant(0);
        let expected = row["interval"].as_i64().unwrap() as i32;
        assert!(!t.isOnEvent(expected - 1));
        assert!(t.isOnEvent(expected));
    }
    Ok(())
}

/// 697180、696F70、697200 只对同一炉体同一批石块的同一敌人实施次数限制。
#[test]
fn witch_devices_volley() -> Result<()> {
    let a = archive()?;
    for grade in [1, 2] {
        let mut p = actor(&a, 4, 106, true)?;
        enter(&mut p, 106, grade)?;
        let mut tested = false;
        for now in (10..9000).step_by(20) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            let group = p
                .objects
                .instances
                .iter_mut()
                .filter(|o| matches!(o.definition.index, 23059 | 23060))
                .collect::<Vec<_>>();
            if group.is_empty() {
                continue;
            }
            let target = [0x112, 7];
            let limit = p.runtime.skills.skills[&106].static_data(14, None) as usize;
            assert_eq!(group.len(), 8);
            for (n, o) in group.into_iter().enumerate() {
                assert!(!o.excludes_target(target));
                let attack = o.shock_attack(target).or_else(|| o.attack.clone()).unwrap();
                assert_eq!(attack.damage > 0., n < limit);
                if n >= limit {
                    assert_eq!(attack.damage_reaction, 0);
                }
                assert!(o.shock_attack([0x112, 8]).is_none());
                o.record_group_hit(target, false);
            }
            tested = true;
            break;
        }
        assert!(tested);
    }
    Ok(())
}

/// 690502、69051A 启动和 690029、69280C 停止按物件分组。五组警告烟必须各自可见。
#[test]
fn witch_devices_collider_warning() -> Result<()> {
    let a = archive()?;
    for room_exit in [false, true] {
        let mut p = actor(&a, 4, 105, true)?;
        enter(&mut p, 105, 2)?;
        let mut sounds = vec![];
        let mut offsets = BTreeSet::new();
        for now in (10..=18000).step_by(20) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            for (_, _, _, cmd) in p.objects.outputs.drain(..) {
                if let crate::action::Command::MotionSound(group, tag) = cmd {
                    sounds.push((group, tag));
                }
            }
            if let Some(o) = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 23054 && !o.dead)
            {
                for smoke in o.attached.iter().filter(|a| a.layer == 12) {
                    assert!(smoke.path.contains("/fluorecollider/smoke"));
                    assert_eq!(
                        smoke.clock.image_rate,
                        (smoke.offset[0] > 0).then_some([-1., 1.])
                    );
                    offsets.insert(smoke.offset);
                }
                if room_exit && sounds.len() == 2 {
                    p.leave_room_objects(now)?;
                    p.objects.reset_for_room();
                    for (_, _, _, cmd) in p.objects.outputs.drain(..) {
                        if let crate::action::Command::MotionSound(group, tag) = cmd {
                            sounds.push((group, tag));
                        }
                    }
                    break;
                }
            }
        }
        assert_eq!(
            sounds,
            vec![
                (10000, Some("THUNDERC_LIGHTNING".into())),
                (10001, Some("THUNDERC_ELEC_LOOP".into())),
                (10000, None),
                (10001, None),
            ]
        );
        if !room_exit {
            assert_eq!(
                offsets,
                BTreeSet::from([[25, -109], [29, -24], [-29, -9], [-39, -53], [-15, -103]])
            );
        }
    }
    Ok(())
}

/// 742983 经实际设备采样，分别只按攻击、只重复快捷键、二者同帧。按住的其余帧不额外入队。
#[test]
fn witch_fusion_keys() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = archive()?;
    for (attack, skill) in [(true, false), (false, true), (true, true)] {
        let mut p = actor(&a, 4, 109, true)?;
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries.iter().position(|v| *v == Some(109)).unwrap();
        entries.swap(0, slot);
        let key = p.skill_environment.bindings.shortcuts[0];
        let x = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
        let mut dev = crate::input::BindingInputContext::default();
        let mut seen = BTreeSet::new();
        for now in (10..=6500).step_by(10) {
            let held = now >= 2010 && (now - 2010) % 500 < 200;
            dev.primary.set_key(key, now == 10 || held && skill);
            dev.primary.set_key(x, held && attack);
            let h = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &h, None)?;
            p.apply_local_notifications()?;
            p.objects.publish_creations(1, &mut Vec::new())?;
            let mut messages = p.objects.take_messages();
            messages.extend(p.take_lantern_runners().into_iter().filter_map(|v| v.2));
            for msg in messages
                .into_iter()
                .filter(|m| m.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT)
            {
                let rate = dnf_protocol::peer::SkillEffectPacket::<1>::decode_body(&msg.body)?;
                let kind = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.network_identity() == Some(rate.identity))
                    .unwrap()
                    .definition
                    .index;
                let n = (2010..=now)
                    .step_by(500)
                    .filter(|&at| now - at <= 1000)
                    .count();
                assert_eq!(
                    rate.data,
                    [n as u8 * 20],
                    "时刻 {now} 攻击 {attack} 快捷键 {skill} 装置 {kind}"
                );
                seen.insert(kind);
            }
        }
        assert_eq!(seen, BTreeSet::from([23063, 23065]));
    }
    Ok(())
}

/// 23067 的第二帧请求角色倒地。各自停止装置声组，检查解体流坐标、灯笼工厂缩放及最终收招。
#[test]
fn witch_fusion_sound_exit() -> Result<()> {
    let a = archive()?;
    for direction in [MovementDirection::Left, MovementDirection::Right] {
        let mut p = actor(&a, 4, 109, true)?;
        p.runtime.resources.facing = direction;
        enter(&mut p, 109, 1)?;
        let mut sounds = BTreeMap::new();
        let mut shards = BTreeMap::new();
        let mut offsets = BTreeSet::new();
        let mut scaled = false;
        let mut recoil = None;
        let mut spin = false;
        for now in (10..=19000).step_by(20) {
            p.update(now, &Default::default(), None)?;
            if let Some(q) = p.runtime.pending_request()
                && q.state == CharacterState::Damage
                && recoil.is_none()
            {
                assert_eq!(q.arguments, [direction.opposite() as i32, 0, 1, 600, 400]);
                assert_eq!(q.priority, 3);
                assert_eq!(p.runtime.position(), [350, 230, 0]);
                assert_eq!(p.effects.zoom_frame(now + 50).unwrap().scale, 1.05);
                recoil = Some(now);
            }
            p.apply_local_notifications()?;
            if p.runtime.action.state == CharacterState::Damage
                && let Some((_, motion)) = p.runtime.resources.motions.getCurrentAnimation()
                && motion.rotation > 0.
            {
                assert_eq!(
                    motion.frame,
                    Some(p.runtime.damage.frames.airborne_end as usize)
                );
                spin = true;
            }
            p.advance_particles(&a)?;
            for pt in p
                .particles
                .particles
                .iter()
                .filter(|pt| pt.motion.spawn.at == now)
            {
                let Some((name, _)) = pt.document.objects.first() else {
                    continue;
                };
                let name = name.to_ascii_lowercase();
                let Some((index, dz)) = [
                    ("fluorerasa", 23062, 30),
                    ("lanternfactory", 23063, 50),
                    ("frostspin", 23065, 75),
                ]
                .into_iter()
                .find_map(|(folder, id, dz)| {
                    name.contains(&format!("/{folder}/expparticle"))
                        .then_some((id, dz))
                }) else {
                    continue;
                };
                let o = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == index)
                    .unwrap();
                let z = pt.motion.spawn.position[2] as i32 - o.position()[2] - dz;
                assert!(z.abs() <= pt.document.area[2] / 2, "{index}: Z 偏差 {z}");
                *shards.entry(index).or_insert(0) += 1;
            }
            for (id, _, _, cmd) in p.objects.outputs.drain(..) {
                if let crate::action::Command::MotionSound(10000, tag) = cmd {
                    sounds.entry(id).or_insert_with(Vec::new).push(tag);
                }
            }
            for o in &p.objects.instances {
                let kind = o.definition.index;
                if !matches!(kind, 23062 | 23063 | 23065) {
                    continue;
                }
                if kind == 23063
                    && o.attached.len() == 4
                    && o.attached[0].clock.image_rate.is_some_and(|v| v[1] > 1.)
                {
                    let v = o.attached[0].clock.image_rate;
                    assert!(o.attached[..3].iter().all(|l| l.clock.image_rate == v));
                    assert_ne!(o.attached[3].clock.image_rate, v);
                    scaled = true;
                }
                let [x, y, z] = o.position();
                for emitter in &o.motion_emitters {
                    let [a, b, c] = emitter.point;
                    offsets.insert((
                        kind,
                        if o.motion.right { a - x } else { x - a },
                        b - y,
                        c - z,
                        (emitter.scale * 10.).round() as i32,
                    ));
                }
            }
        }
        assert_eq!(shards, BTreeMap::from([(23062, 8), (23063, 6), (23065, 6)]));
        assert!(
            scaled && recoil.is_some() && spin,
            "灯笼={scaled} 倒地={recoil:?} 旋转={spin}"
        );
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(
            p.objects
                .instances
                .iter()
                .all(|o| o.dead || !matches!(o.definition.index, 23062 | 23063 | 23065 | 23067))
        );
        assert_eq!(sounds.len(), 3);
        for tag in [
            "FCRAFT_CIRCLE_LOOP",
            "HFURNACE_SUCC_LOOP",
            "FCRAFT_FROST_LOOP",
        ] {
            assert!(
                sounds.values().any(|seq| seq == &[Some(tag.into()), None]),
                "{sounds:?}"
            );
        }
        assert_eq!(
            offsets,
            BTreeSet::from([
                (23062, 130, 30, 10, 11),
                (23062, 20, -50, 10, 12),
                (23062, -130, -20, 10, 13),
                (23062, -20, 45, 10, 14),
                (23063, 50, 5, 20, 11),
                (23063, -30, 5, 80, 12),
                (23065, 20, 5, 100, 12),
                (23065, -20, 5, 20, 13),
            ])
        );
    }
    Ok(())
}

/// 4AC520 正耐久物件的归属和受击门不能依赖角色受击，破坏后应立即退出操作。
#[test]
fn witch_devices_break() -> Result<()> {
    let a = archive()?;
    for (skill, kind, blast) in [
        (104, 23052, 23051),
        (105, 23054, 23055),
        (106, 23056, 23061),
    ] {
        let mut p = actor(&a, 4, skill, true)?;
        enter(&mut p, skill, 2)?;
        let mut broken = None;
        let mut bursts = BTreeSet::new();
        let mut indices = BTreeSet::new();
        for now in (10..12000).step_by(20) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            p.advance_particles(&a)?;
            for particle in &p.particles.particles {
                if let Some((_, frame)) = &particle.image {
                    indices.insert(*frame);
                }
            }
            let mut packets = Vec::new();
            p.objects.publish_creations(1, &mut packets)?;
            if broken.is_none()
                && let Some(o) = p
                    .objects
                    .instances
                    .iter_mut()
                    .find(|o| o.definition.index == kind && o.machine_ready() && !o.dead)
            {
                let hp = o.hp.unwrap();
                assert!(hp > 0 && o.player_guard() && o.map_target());
                assert!(!o.damage_boxes().is_empty(), "无受击框 {kind} {now}");
                assert!(o.peer_id.is_some());
                o.damage(hp, true, now)?;
                assert_eq!(o.hp, Some(0));
                broken = Some(now);
            }
            for o in &p.objects.instances {
                if o.definition.index == blast {
                    bursts.insert(o.id);
                }
            }
        }
        assert!(broken.is_some());
        assert_eq!(
            indices,
            (0..if skill == 104 { 7 } else { 6 }).collect(),
            "装置残片 {skill}"
        );
        assert_eq!(
            bursts.len(),
            if skill == 106 { 1 } else { 3 },
            "技能 {skill}"
        );
        assert!(!p.runtime.skill_effects.ungrabbable);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 五种装备均需能够通过快捷键使用魔道装置并实际扣除技能消耗。
#[test]
fn witch_devices_input() -> Result<()> {
    let a = archive()?;
    for id in [103, 104, 105, 106, 109] {
        for weapon in 0..5 {
            let mut p = actor(&a, weapon, id, true)?;
            let entries = &mut p.runtime.skill_input.entries;
            let index = entries
                .iter()
                .position(|v| *v == Some(i32::from(id)))
                .context("缺装置快捷键")?;
            entries.swap(0, index);
            let key = p.skill_environment.bindings.shortcuts[0];
            let mut dev = crate::input::BindingInputContext::default();
            dev.primary.set_key(key, true);
            let h = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(10, &h, None)?;
            let q = p
                .runtime
                .pending_request()
                .with_context(|| format!("未发动 {id} 武器 {weapon}"))?;
            assert_eq!(
                q.arguments.len(),
                match id {
                    104 => 14,
                    109 => 1,
                    _ => 2,
                }
            );
            p.apply_local_notifications()?;
            assert!(p.runtime.skills.skills[&i32::from(id)].isInCoolTime(10));
            p.leave_room_objects(10)?;
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|v| v.attached && v.animation.flip_type == Some(3))
            );
        }
    }
    Ok(())
}
