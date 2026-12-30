//! 同一洛兰房间的两个控制席，使用原始预警和攻击动作，观察 15、13、17。
use super::*;
use crate::character::{StateRequest, state::CharacterState};
use dnf_protocol::peer::{DESTROY_OBJECT, DestroyObjectPacket, HIT, HitPacket};

/// 两边收到相同 05，镜像席不在本地生成准星、15 或伤害。
fn launcher(pvf: &Archive, point: [i32; 3], local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 2, point.map(|x| x as f32), 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.controlling = local;
    p.objects.install_scene([0x111, 11], !local, Arc::from([]));
    p.install_skills(pvf, &[[54, 1]])?;
    p.update(0, &Default::default(), None)?;
    p.runtime.damage.clock = || 0;
    let s = &p.runtime.skills.skills[&54];
    let prepare = vec![
        0,
        0,
        54,
        s.static_data(0, None),
        s.static_data(1, None),
        1,
        3,
        3,
    ];
    for arguments in [prepare, vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 22211 击中一次和多次光束不是同一件事。每一个 13 都由同一份父实例发送，接收方按历史拒重。
#[test]
fn gunner_launcher_satellite_room_hit() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    for b in [&mut host, &mut guest] {
        let m = &mut b.monsters[0];
        m.next_think = 10000;
        m.hp = 1000000;
        m.set_master(Some(11), 0);
    }
    let [x, y, _] = host.monsters[0].position();
    let mut p = launcher(pvf, [x, y, 0], true)?;
    let mut mirror = launcher(pvf, [x, y, 0], false)?;
    let mut observer =
        PlayerCharacter::load_job(pvf, 2, [(x - 200) as f32, y as f32, 0.], 0, 0, 60, 0)?;
    observer.runtime.network_identity = Some([0x111, 22]);
    let mut wire = Vec::new();
    p.objects.publish_creations(0, &mut wire)?;
    assert_eq!(wire.len(), 1);
    assert!(mirror.receive_satellite(&wire.pop().unwrap().body, 0)?);
    let id = p.objects.instances[0].network_identity().unwrap();
    let target = host.monsters[0].identity();
    let mut times = vec![];
    let mut removed = false;
    let start = p.runtime.skills.skills[&54].static_data(4, None);
    for now in (10..=8000).step_by(10) {
        for actor in [&mut p, &mut mirror] {
            // 观察席的预警动画比控制席晚一帧，首个 13h 不应被显示进度挡住。
            let now = if actor.runtime.controlling { now } else { now - 10 };
            actor.runtime.resources.now_ms = now;
            actor.runtime.attributes.stuck_on_attack = -1000.;
            actor.objects.advance_on_map(
                now,
                actor.runtime.position(),
                true,
                Some(&room.collision),
            )?;
        }
        host.update(&mut p, &room.collision, now, &[&observer])?;
        host.collect_peer([0x111, 11], [0; 2], now, &mut wire)?;
        p.objects.publish_removals(&mut wire)?;
        for msg in wire.drain(..) {
            match msg.opcode {
                HIT => {
                    let hit = HitPacket::decode_body(&msg.body)?;
                    if hit.target != target || hit.attacker != id {
                        continue;
                    }
                    assert!(now >= start && !times.contains(&now));
                    assert!(guest.receive_hit(&mut mirror, hit.clone())?, "t={now} prior={times:?} hit={hit:?}");
                    assert!(!guest.receive_hit(&mut mirror, hit)?);
                    assert_eq!(p.objects.instances[0].attack.as_ref().unwrap().damage,
                        mirror.objects.instances[0].attack.as_ref().unwrap().damage);
                    times.push(now);
                }
                DESTROY_OBJECT if DestroyObjectPacket::decode_body(&msg.body)?.0 == id => {
                    mirror.objects.receive_destroy(id)?;
                    removed = true;
                }
                _ => {}
            }
        }
        if removed {
            break;
        }
    }
    assert!(
        removed && times.len() > 1,
        "removed={removed} times={times:?}"
    );
    let reports = host.monsters[0].take_damage_reports();
    assert!(
        reports
            .iter()
            .filter(|r| r.attacker == id && r.applied > 0)
            .count()
            > 1
    );
    assert!(guest.monsters[0].take_damage_reports().is_empty());
    assert_eq!(guest.monsters[0].hp, 1000000);
    assert!(host.monsters[0].hp < guest.monsters[0].hp);
    Ok(())
}

/// 两方扫描同一份实际房间库存。65 的等级列只改变敌人的最终回避率，转身后按周期恢复。
#[test]
fn gunner_launcher_satellite_radar_hit() -> Result<()> {
    use crate::character::equipment_effects::AuraActor;
    let (pvf, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    let owner = [0x111, 11];
    let chance =
        |m: &Monster| m.stuck_chance(&AttackInfo::default(), facing(true), 0, owner, true, 0., 0);
    for (battle, local) in [(&mut host, true), (&mut guest, false)] {
        let mut p = PlayerCharacter::load_job(pvf, 2, [200., 300., 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = local;
        p.install_skills(pvf, &[[65, 1]])?;
        p.update(0, &Default::default(), None)?;
        p.runtime.resources.facing = facing(true);
        let m = &mut battle.monsters[0];
        m.position = [700., 300., 0.];
        m.set_master(Some(11), 0);
        m.animation.advance(0)?;
        let base = chance(m);
        for (now, right, modifier) in [
            (0, true, -0.5),
            (249, false, -0.5),
            (250, false, 0.),
            (500, true, -1.5),
        ] {
            if now == 500 {
                p.runtime
                    .skills
                    .skills
                    .get_mut(&65)
                    .unwrap()
                    .data
                    .level_info[0][0] = 15;
            }
            p.runtime.resources.facing = facing(right);
            let mut actors = vec![AuraActor {
                identity: owner,
                team: 0,
                position: p.runtime.position(),
                excluded: false,
            }];
            battle.append_aura_actors(&mut actors);
            let fields = battle.object_aura_changes(now, &actors, std::iter::once(&mut p));
            battle.sync_equipment_auras(std::iter::empty(), &fields)?;
            let current = chance(&battle.monsters[0]);
            assert!(
                (current - base - modifier).abs() < 0.0001,
                "{now} {local} {current} {base}"
            );
        }
    }
    Ok(())
}

/// 同一批收件中的初击和持续伤害都应打到耐久物件，重传两份通知均不能二次扣血。
#[test]
fn gunner_launcher_satellite_durable_batch() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let (pvf, maps) = antberr_archive();
    let (_, mut battle, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    battle.install_control(11, Some(group), 0);
    let point = [300, 300, 0];
    let mut caster = launcher(pvf, point, true)?;
    let mut peer = launcher(pvf, point, false)?;
    let mut wire = vec![];
    caster.objects.publish_creations(0, &mut wire)?;
    assert!(peer.receive_satellite(&wire[0].body, 0)?);
    let beam = &peer.objects.instances[0];
    assert!(!beam.attack_enabled);
    let initial = beam.attack.as_ref().unwrap().damage;
    let mut p = HitPacket {
        attacker: beam.local_identity(),
        target: [MAP_OBJECT_NETWORK, 9],
        contact_x_bits: 300f32.to_bits(),
        contact_remaining: [300, 60, 12, 8, 10],
        stuck: false,
        random_seed: 9,
    };
    let mut def = ObjectDefinition::load(pvf, 5000)?;
    def.document.hp_max = Some(100000);
    def.document.hp_destroy = false;
    def.document.allow_friend_hit = true;
    let mut world = ObjectWorld::default();
    world.create_stationary(Arc::new(def), point, true, 0, 0, (MAP_OBJECT_NETWORK, Some(9)))?;
    for round in 0..2 {
        let before = world.instances[0].hp.unwrap();
        assert!(battle.receive_map_hit(&mut peer, &mut world, &p)?, "round={round}");
        let after = world.instances[0].hp.unwrap();
        assert!(after < before);
        assert!(!battle.receive_map_hit(&mut peer, &mut world, &p)?);
        assert_eq!(world.instances[0].hp, Some(after));
        p.random_seed += 1;
    }
    assert_ne!(peer.objects.instances[0].attack.as_ref().unwrap().damage, initial);
    peer.objects.receive_destroy(p.attacker)?;
    assert!(!battle.receive_map_hit(&mut peer, &mut world, &p)?);
    Ok(())
}
