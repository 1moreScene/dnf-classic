//! 快捷键经过真实允许表、05 入口、15 运动物件及附加数据校验。
use super::*;
use crate::{character::StateRequest, input::BindingInputContext};

/// 载入原技能及同一席位的副本。
fn player(
    a: &Archive,
    id: u8,
    level: u8,
    peer: bool,
    direction: Direction,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [300., 300., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.install_skills(a, &[[id, level]])?;
    p.runtime.skill_input.entries[0] = Some(id.into());
    p.objects.install_scene([0x111, 11], peer, [].into());
    p.runtime.controlling = !peer;
    p.runtime.resources.facing = direction;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}
/// 推进真实角色动作、快捷键和场景实例。
fn frame(p: &mut PlayerCharacter, now: i32, down: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    keys.primary
        .set_key(p.skill_environment.bindings.shortcuts[0], down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}
/// 回放同一原始请求，观察端不执行发射和消耗。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}
/// 两席消费同一份 13，受体控制席独自计算伤害，两席均在第一回调写回实际距离。
fn cross_hit(a: &Archive, actor: &mut PlayerCharacter, now: i32, want: i32) -> Result<()> {
    use crate::combat::{character_hit::receive_attack_hit, damage::DamageRules};
    use dnf_protocol::peer::HitPacket;
    let mut victim = PlayerCharacter::load_job(a, 2, [365., 300., 0.], 0, 0, 60, 4)?;
    let target = [0x111, 22];
    victim.runtime.network_identity = Some(target);
    victim.runtime.controlling = !actor.runtime.controlling;
    victim
        .objects
        .install_scene(target, actor.runtime.controlling, [].into());
    victim.update(now, &Default::default(), None)?;
    let mut bullet = actor.objects.instances.remove(0);
    let packet = HitPacket {
        attacker: bullet.network_identity().unwrap(),
        target,
        contact_x_bits: (bullet.position()[0] as f32).to_bits(),
        contact_remaining: [300, 85, 20, 0, 10],
        stuck: false,
        random_seed: 123,
    };
    let result = receive_attack_hit(
        &packet,
        actor,
        &mut victim,
        &DamageRules::load(a)?,
        Some(&mut bullet),
    )?;
    assert!(result.received);
    assert_eq!(result.damage.is_some(), victim.runtime.controlling);
    assert!((bullet.attack.as_ref().unwrap().damage_bonus + 100 - want).abs() <= 2);
    actor.objects.instances.insert(0, bullet);
    Ok(())
}

/// 反向、正向、多等级及多个目标的接触距离不能互相累乘。
#[test]
fn spitfire_squad_cross_shoot() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (level, direction) in [(1, Direction::Right), (10, Direction::Left)] {
        let mut host = player(&a, 48, level, false, direction)?;
        let mut peer = player(&a, 48, level, true, direction)?;
        // 角色位置同步与发射分包，接收席的 04h 故意相差一个位置步长。
        peer.runtime.physics.axes[0].position += 7.;
        peer.runtime.physics.axes[1].position -= 3.;
        if level == 10 {
            for actor in [&mut host, &mut peer] {
                actor.install_skills(&a, &[[48, level], [23, 1]])?;
                let skill = actor.runtime.skills.skills.get_mut(&48).unwrap();
                skill.data.static_data[..4].copy_from_slice(&[750, 150, 60, 3]);
                skill.data.level_info[0][9] = 640;
                skill.data.level_info[1][9] = 155;
                actor
                    .runtime
                    .skills
                    .skills
                    .get_mut(&23)
                    .unwrap()
                    .data
                    .level_info[0][0] = 30;
            }
        }
        let state = CharacterState::for_job(GunnerState::CrossShoot);
        frame(&mut host, 1, true)?;
        assert_eq!(host.runtime.action.state, state);
        enter(&mut peer, state, vec![])?;
        let mut count = 0;
        // 7116F9 在出手前依据 702FB0 和 S0 定下收招期限。测试角色的武器下标 0 为左轮枪。
        let rate = host
            .gunner
            .as_ref()
            .unwrap()
            .reload_rate(&host.runtime, &mut host.skill_environment.modifier);
        let start = host
            .runtime
            .resources
            .current_motion()
            .unwrap()
            .1
            .GetFrameStartTime(3);
        let cooldown = host.runtime.skills.skills[&48].static_data(0, None) * 1000 / rate;
        assert_eq!(
            host.gunner_actions.spitfire_squad.as_ref().unwrap().finish,
            start + cooldown
        );
        let mut hits = 0;
        for now in (11..=2201).step_by(10) {
            frame(&mut host, now, false)?;
            peer.update(now, &Default::default(), None)?;
            let mut out = vec![];
            if let Some(o) = host
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == u32::from(BULLET))
            {
                // 每轮两个不同目标都只能写一次，下一轮两份历史一起清空。
                if o.history.objects.insert(41) {
                    assert!(o.history.objects.insert(42));
                    hits += 1;
                }
                assert!(!o.history.objects.insert(42));
            }
            host.objects.publish_creations(0, &mut out)?;
            for msg in out {
                if msg.opcode != dnf_protocol::peer::CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let (p, body) = StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                assert_eq!(p.index, BULLET);
                assert_eq!(body.len(), 7);
                let mut bad = body.to_vec();
                bad[1] ^= 1;
                assert!(!peer.receive_spitfire_stationary(
                    &p.message_with_additional_data(&bad).body,
                    0,
                    now
                )?);
                assert!(peer.receive_spitfire_stationary(&msg.body, 0, now)?);
                assert!(!peer.receive_spitfire_stationary(&msg.body, 0, now)?);
                assert_eq!(peer.objects.instances[0].position(), p.position.map(i32::from));
                let skill = &host.runtime.skills.skills[&CROSS];
                let base = skill.attack_percent(0, None);
                let range = skill.static_data(1, None);
                let bonus = skill.static_data(2, None);
                for member in [&mut host, &mut peer] {
                    let obj = &mut member.objects.instances[0];
                    assert_eq!(obj.object_layers().len(), 2);
                    let attack = obj.attack.as_ref().unwrap();
                    assert_eq!(attack.damage_bonus, base - 100);
                    assert_eq!(
                        attack.hit_scale,
                        member.runtime.skills.skills[&CROSS].level_data(1, i32::from(level), None)
                            as f32
                            * 0.01
                    );
                    let x = obj.position()[0];
                    for dist in [0, range, range / 2, range] {
                        let contact = crate::collision::CollisionBox::from_bounds([
                            x + if direction == Direction::Right {
                                dist
                            } else {
                                -dist
                            },
                            0,
                            0,
                            1,
                            1,
                            1,
                        ]);
                        obj.adjust_contact_distance(&contact);
                        let want = base * (100 + bonus * (range - dist) / range) / 100;
                        assert!(
                            (obj.attack.as_ref().unwrap().damage_bonus + 100 - want).abs() <= 2
                        );
                    }
                }
                // 模拟同一网络批次到达，多个受体各自有创建资料规定的次数。重传不占用下一轮。
                let o = &mut peer.objects.instances[0];
                for key in [41, 42] {
                    for n in 0..=body[4] {
                        let hit = dnf_protocol::peer::HitPacket {
                            attacker: p.identity,
                            target: [0x211, key],
                            contact_x_bits: (o.position()[0] as f32).to_bits(),
                            contact_remaining: [300, 85, 20, 0, 10],
                            stuck: false,
                            random_seed: n.into(),
                        };
                        assert_eq!(o.register_monster_contact(key.into(), &hit), n < body[4]);
                        assert!(!o.register_monster_contact(key.into(), &hit));
                    }
                }
                if level == 1 {
                    for actor in [&mut host, &mut peer] {
                        cross_hit(&a, actor, now, base * (100 + bonus) / 100)?;
                    }
                }
                count += 1;
            }
        }
        assert_eq!(count, 1);
        assert_eq!(hits, host.runtime.skills.skills[&48].static_data(3, None));
        assert_eq!(host.runtime.action.state, CharacterState::Standing);
        assert!(host.objects.instances.is_empty());
        peer.leave_room_objects(2201)?;
        peer.place_in_scene(9, 2201, [320, 300])?;
        assert!(peer.objects.instances.is_empty());
    }
    Ok(())
}

/// 70 单独装入时必须可以使用。完整传递 05 和 15，集中火力只消费续按，队员独立发射。
#[test]
fn spitfire_squad_black_rose() -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ObjectMessage,
        ParticleMovement, PassiveObjectHeader, PassiveObjectPacket, SET_STATE, SetStatePacket,
    };
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    for (level, direction, seat) in [(1u8, Direction::Right, 0u8), (5, Direction::Left, 1)] {
        let mut host = player(&a, 70, level, false, direction)?;
        let mut peer = player(&a, 70, level, true, direction)?;
        // 角色位置同步与发射分包，接收席的 04h 故意相差一个位置步长。
        peer.runtime.physics.axes[0].position += 7.;
        peer.runtime.physics.axes[1].position -= 3.;
        assert_eq!(host.shortcut_status(70, 0).reason, Some("materials"));
        host.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        if level == 5 {
            for actor in [&mut host, &mut peer] {
                let skill = actor.runtime.skills.skills.get_mut(&70).unwrap();
                skill.data.static_data[16] = 1350;
                for (i, value) in [2200, 876, 234, 218, 1657, 310, 435, 63, 2345]
                    .into_iter()
                    .enumerate()
                {
                    skill.data.level_info[i][4] = value;
                }
            }
        }
        let mut by_slot = [0; 4];
        let mut manager = None;
        let mut retired = false;
        let mut bombs = 0;
        let mut stationary = [0; 5];
        let mut focused = false;
        let mut spent = 0;
        let mut states = vec![];
        let mut keys = BindingInputContext::default();
        for now in (10..=11000).step_by(10) {
            if now == 3600 {
                for actor in [&mut host, &mut peer] {
                    let keep = actor
                        .objects
                        .instances
                        .iter()
                        .filter(|o| (22229..=22233).contains(&o.definition.index))
                        .map(|o| (o.id, o.network_identity()))
                        .collect::<Vec<_>>();
                    assert_eq!(keep.len(), 5);
                    actor.leave_room_objects(now)?;
                    actor.place_in_scene(19, now, [450, 315])?;
                    assert_eq!(actor.objects.instances.len(), 5);
                    for (o, old) in actor.objects.instances.iter().zip(&keep) {
                        assert_eq!((o.id, o.network_identity()), *old);
                        assert_eq!(&o.position()[..2], &[450, 315]);
                    }
                    assert!(actor.objects.black_rose_available());
                }
            }
            let focus = now == 3900;
            if focus {
                assert!(host.objects.black_rose_available());
                let preview = host.shortcut_status(70, 0);
                assert_eq!((preview.reason, preview.mp), (None, 0));
            }
            keys.primary.set_key(
                host.skill_environment.bindings.shortcuts[0],
                now == 10 || focus || now == 4400,
            );
            let held = host
                .skill_environment
                .bindings
                .sample(&mut keys, &mut host.runtime, true);
            host.update(now, &held, None)?;
            peer.update(now, &Default::default(), None)?;
            let mut out = vec![];
            host.apply_notifications(Some(&mut out))?;
            if let Some(items) = host.skill_environment.inventory.take_request() {
                for item in items {
                    assert_eq!(item.id, 3037);
                    spent += item.amount;
                }
            }
            host.objects.publish_creations(seat, &mut out)?;
            host.objects.publish_removals(&mut out)?;
            let mut echoes = vec![];
            peer.objects.publish_creations(seat, &mut echoes)?;
            peer.objects.publish_removals(&mut echoes)?;
            assert!(echoes.is_empty());
            for msg in out {
                match msg.opcode {
                    SET_STATE => {
                        let s = SetStatePacket::decode_body(&msg.body)?;
                        if Some([s.network_id, s.object_id]) == host.runtime.network_identity {
                            let state = CharacterState::from_native(i32::from(s.state));
                            if state == CharacterState::for_job(GunnerState::BlackRose) {
                                assert!(focus);
                                focused = true;
                            }
                            assert!(peer.receive_object(
                                ObjectMessage::State(s),
                                seat,
                                &map,
                                &mut None
                            )?);
                        } else {
                            if host.objects.instances.iter().any(|o| {
                                o.definition.index == 22229
                                    && o.network_identity() == Some([s.network_id, s.object_id])
                            }) {
                                states.push((s.state, s.arguments.len(), now));
                            }
                            let id = [s.network_id, s.object_id];
                            assert!(peer.receive_object(
                                ObjectMessage::State(s),
                                seat,
                                &map,
                                &mut None
                            )?);
                            let obj = peer
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.network_identity() == Some(id))
                                .unwrap();
                            if obj.definition.index == 22236 {
                                assert_eq!(obj.received_state, Some(2));
                                let skill = &peer.runtime.skills.skills[&70];
                                assert_eq!(
                                    obj.attack.as_ref().unwrap().damage,
                                    skill.fixed_damage(4, None) as f32
                                );
                                let scale =
                                    skill.level_data(5, i32::from(level), None) as f32 / 168.;
                                assert!((obj.object_layers()[0].scale - scale).abs() < 0.001);
                                bombs += 1;
                            }
                        }
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert!(!peer.receive_object(
                            ObjectMessage::Destroy(id),
                            seat ^ 1,
                            &map,
                            &mut None
                        )?);
                        let removed =
                            peer.receive_object(ObjectMessage::Destroy(id), seat, &map, &mut None)?;
                        if Some(id) == manager {
                            assert!(removed);
                            retired = true;
                        }
                        assert!(!peer.receive_object(
                            ObjectMessage::Destroy(id),
                            seat,
                            &map,
                            &mut None
                        )?);
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        if !h.moving {
                            assert!((22229..=22233).contains(&h.index));
                            let (packet, data) =
                                StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                            let mut altered = packet.clone();
                            altered.parameter += 1;
                            assert!(!peer.receive_spitfire_stationary(
                                &altered.message_with_additional_data(data).body,
                                seat,
                                now
                            )?);
                            assert!(peer.receive_spitfire_stationary(&msg.body, seat, now)?);
                            assert!(!peer.receive_spitfire_stationary(&msg.body, seat, now)?);
                            if h.index == 22229 {
                                manager = Some(packet.identity);
                                assert_eq!(
                                    packet.direction,
                                    (direction == Direction::Right).into()
                                );
                                assert_eq!(data.len(), 62);
                                if level == 5 {
                                    assert_eq!(h.parameter, 2200);
                                    assert_eq!(&data[48..50], &1350u16.to_le_bytes());
                                }
                            }
                            stationary[usize::from(h.index - 22229)] += 1;
                        } else {
                            let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                &msg.body,
                            )?;
                            let owner = host
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.network_identity() == Some(packet.owner))
                                .context("missing BlackRose member")?;
                            let i = (owner.definition.index - 22230) as usize;
                            let skill = &host.runtime.skills.skills[&70];
                            assert_eq!(packet.parameter, skill.fixed_damage(i as i32 + 1, None));
                            assert_eq!(packet.index, [22234, 22235, 22235, 22236][i]);
                            assert_eq!(packet.data.len(), [10, 0, 0, 2][i]);
                            let mut altered = packet.clone();
                            altered.parameter += 1;
                            assert!(!peer.receive_rose_projectile(altered, seat, now)?);
                            assert!(
                                peer.receive_rose_projectile(packet.clone(), seat, now)?,
                                "slot {i} time {now}"
                            );
                            assert!(!peer.receive_rose_projectile(packet.clone(), seat, now)?);
                            if i == 1 && by_slot[i] == 0 {
                                // 同一步枪手的两发 15h 可以合并到达。同样模板和运动仍按网络号分别注销。
                                let mut next = packet.clone();
                                next.identity[1] ^= 0x4000;
                                let id = next.identity;
                                assert!(!peer.receive_rose_projectile(next.clone(), seat ^ 1, now)?);
                                assert!(peer.receive_rose_projectile(next.clone(), seat, now)?);
                                assert!(!peer.receive_rose_projectile(next, seat, now)?);
                                assert!(peer.receive_object(
                                    ObjectMessage::Destroy(id),
                                    seat,
                                    &map,
                                    &mut None,
                                )?);
                            }
                            by_slot[i] += 1;
                            let obj = peer
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.network_identity() == Some(packet.identity))
                                .unwrap();
                            let creator = peer
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.network_identity() == Some(packet.owner))
                                .unwrap();
                            assert_eq!(obj.candidate().master, Some(creator.candidate().key));
                            if i != 3 {
                                assert_eq!(
                                    obj.attack.as_ref().unwrap().damage,
                                    packet.parameter as f32
                                );
                            }
                            if i == 0 && level == 5 {
                                let stun = &obj.attack.as_ref().unwrap().active_status[0];
                                assert_eq!(
                                    (stun.probability, stun.level, stun.duration),
                                    (43.5, 63, 2345)
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(spent, 5);
        assert!(retired);
        assert!(bombs > 0);
        assert!(focused);
        assert_eq!(stationary, [1; 5]);
        assert!(by_slot.iter().all(|&c| c > 1), "{by_slot:?}");
        assert_eq!(
            states.iter().map(|&(s, n, _)| (s, n)).collect::<Vec<_>>(),
            vec![(2, 1), (3, 1), (3, 2), (5, 1)]
        );
        let delay = states[3].2 - states[2].2;
        if level == 5 {
            // 660A19 在命令到达后跳过自然退场，L0 特意改为在发令和第 8 帧之间到期。
            let expiry = states[1].2 + host.runtime.skills.skills[&70].level_data(0, 5, None);
            assert!((3901..states[2].2).contains(&expiry));
        }
        let focus_time = host.runtime.skills.skills[&70].static_data(16, None);
        assert!((focus_time..focus_time + 10).contains(&delay));
        assert!(!host.objects.black_rose_available());
        for actor in [&mut host, &mut peer] {
            let remaining: Vec<_> = actor
                .objects
                .instances
                .iter()
                .filter(|o| (22229..=22233).contains(&o.definition.index))
                .map(|o| (o.definition.index, o.received_state))
                .collect();
            assert!(remaining.is_empty(), "{remaining:?}");
            actor.leave_room_objects(11001)?;
            actor.place_in_scene(11, 11001, [320, 300])?;
            assert!(actor.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 6609CD、660B22、660C65。修改追踪阈值，让同一角色沿相同路线先待机后追踪，角色死亡立即请求退场。
#[test]
fn spitfire_squad_trace_and_death() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = player(&a, 70, 1, false, Direction::Right)?;
    let skill = p.runtime.skills.skills.get_mut(&ROSE).unwrap();
    skill.data.static_data[14] = 240;
    skill.data.static_data[15] = 35;
    let args = vec![
        0,
        0,
        ROSE,
        skill.static_data(0, None),
        skill.static_data(1, None),
        1,
        3,
        3,
    ];
    enter(&mut p, CharacterState::Casting, args)?;
    enter(&mut p, CharacterState::Casting, vec![1])?;
    let mut states = Vec::new();
    let mut first = None;
    for now in (10..=6400).step_by(10) {
        if now == 2600 {
            p.runtime.physics.axes[0].position = 540.;
        }
        if now == 3100 {
            p.runtime.physics.axes[0].position = 660.;
        }
        if now == 5000 {
            p.runtime.hp.dead = true;
        }
        frame(&mut p, now, false)?;
        if let Some(o) = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 22229)
        {
            if let Some(state) = o.received_state
                && states.last().copied() != Some(state)
            {
                states.push(state);
                if state == 4 {
                    assert_eq!(now, 3100);
                }
                if state == 5 {
                    assert_eq!(now, 5000);
                }
            }
        }
        if let Some(leader) = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 22230)
        {
            let x = leader.position()[0];
            let start = first.get_or_insert(x);
            if now == 3000 {
                assert_eq!(x, *start);
            }
            if now == 4900 {
                assert!(x > *start && (660 - x).abs() < 35);
            }
        }
    }
    assert_eq!(states, [2, 3, 4, 3, 5]);
    assert!(
        p.objects
            .instances
            .iter()
            .all(|o| !(22229..=22233).contains(&o.definition.index))
    );
    Ok(())
}

/// 6FD891 → 5619D0。两性共享 48/90，普通攻击以外不额外打开取消资格。
#[test]
fn spitfire_squad_cancel() -> Result<()> {
    use crate::character::skill_availability::SkillAvailabilityContext;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut p = PlayerCharacter::load_job(&a, job, [300., 300., 0.], 0, 0, 60, 4)?;
        p.runtime.network_identity = Some([0x111, 11]);
        for rank in [0, 1] {
            p.install_skills(&a, &[[48, 5], [90, rank]])?;
            p.update(i32::from(rank), &Default::default(), None)?;
            let r = &mut p.runtime;
            for state in [
                CharacterState::Standing,
                CharacterState::NormalAttack,
                CharacterState::Jump,
            ] {
                let mut availability = r.availability_state();
                availability.state = state;
                let mut context = SkillAvailabilityContext {
                    skills: &mut r.skills,
                    entries: &[Some(CROSS)],
                    checker: &mut r.checker,
                    bindings: &mut r.bindings,
                    modifier: Some(&mut p.skill_environment.modifier),
                };
                if job == 2 {
                    availability.refresh(&crate::jobs::gunner::CNGunner, &mut context)?;
                } else {
                    availability.refresh(&crate::jobs::at_gunner::CNAtGunner, &mut context)?;
                }
                assert_eq!(
                    r.skills.skills[&CROSS].enabled_for_state,
                    state == CharacterState::Standing
                        || state == CharacterState::NormalAttack && rank > 0
                );
            }
        }
    }
    Ok(())
}

/// 决斗场 70 首次起手被打断不创建物件。第二次出手读取决斗场等级与当前有效倍率。
#[test]
fn spitfire_squad_pvp_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut p = player(&a, 70, 1, false, Direction::Left)?;
    p.install_skills(&a, &[[48, 5], [70, 1]])?;
    p.install_pvp_skills(&a, &table, &[])?;
    let s = &p.runtime.skills.skills[&ROSE];
    let args = vec![
        0,
        0,
        ROSE,
        s.static_data(0, None),
        s.static_data(1, None),
        1,
        3,
        3,
    ];
    let damage = s.fixed_damage(1, Some(&mut p.skill_environment.modifier));
    assert_eq!(s.level_data(0, 1, None), 20000);
    assert_eq!(s.start_cool_time_ms(-1), 90000);
    enter(&mut p, CharacterState::Casting, args.clone())?;
    enter(&mut p, CharacterState::Standing, vec![])?;
    assert!(p.objects.instances.is_empty());
    enter(&mut p, CharacterState::Casting, args)?;
    enter(&mut p, CharacterState::Casting, vec![1])?;
    let mut messages = vec![];
    p.objects.publish_creations(0, &mut messages)?;
    let (packet, data) = StationaryObjectPacket::<0>::decode_stationary_data(&messages[0].body)?;
    assert_eq!((packet.index, packet.parameter), (22229, 20000));
    assert_eq!(data[7..11], damage.to_le_bytes());
    assert_eq!(p.runtime.skills.skills[&CROSS].level_data(0, 1, None), 192);
    p.leave_room_objects(1)?;
    p.place_in_scene(10, 1, [300, 300])?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(p.objects.instances.is_empty());
    assert!(!p.objects.black_rose_available());
    Ok(())
}
