//! 22254 的普通攻击由战斗判交生成 13。互换投掷者和怪物控制者，逐次核对 14 与 17。
use super::{at_ranger_dance::transfer_hits, *};
use crate::{character::movement::MovementDirection, input::BindingInputContext};
use std::collections::BTreeSet;

/// 同一施放者在两个客户端使用相同技能数据。仅成员施放时改写首投的 SKL 命中间隔。
fn ranger(
    a: &Archive,
    job: u8,
    owner: [u16; 2],
    point: [i32; 3],
    right: bool,
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, point.map(|n| n as f32), 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(owner, remote, Arc::from([]));
    p.install_skills(a, &[[51, 1], [4, 5]])?;
    let slots = &mut p.runtime.skill_input.entries;
    let slot = slots
        .iter()
        .position(|v| *v == Some(51))
        .context("missing DoubleGunhawk")?;
    slots.swap(0, slot);
    if !right {
        p.runtime.skills.skills.get_mut(&51).unwrap().data.static_data[11] = 130;
    }
    p.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
        slot: 169,
        id: 3037,
        additional: 5,
        ..Default::default()
    });
    p.runtime.damage.clock = || 0;
    p.runtime.attributes.weapon_attack[0].base = 100;
    p.refresh_attributes()?;
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 受击后 advance_reaction 会从物理轴写回横坐标和高度。两套坐标同步摆放，保留速度、受击状态和 ANI。
fn place_target(m: &mut Monster, [x, y, z]: [i32; 3]) {
    m.set_attack_position([x, y, z - 25]);
    if let Some(axes) = &mut m.reaction.axes {
        for (axis, value) in axes.iter_mut().zip(m.position) {
            axis.position = value;
        }
    }
}

/// 命中包由实际 ANI 交框产生。两向均检查连续两期、脱离后回程再次判交、生命回执和注销后的迟包。
#[test]
fn gunner_ranger_hawk_party_hits() -> Result<()> {
    hawk_party_hits(2)
}

/// 女漫游的两种朝向、攻击高度和 51 静态列必须走本人的动作表与投掷坐标。
#[test]
fn at_ranger_hawk_party_hits() -> Result<()> {
    hawk_party_hits(5)
}

/// 男女漫游共用控制端、对方席位和 13、14 的逐包校验。
fn hawk_party_hits(job: u8) -> Result<()> {
    let (a, maps) = antberr_archive();
    for (seat, source, other) in [(0, 11, 22), (1, 22, 11)] {
        let (room, mut from, group) = placement_with_maps(a, maps, 3, 0, 60)?;
        let mut to = Battle::load(a, maps, &room, false, 0)?;
        from.install_control(source, Some(group), 0);
        to.install_control(other, Some(group), 0);
        for b in [&mut from, &mut to] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.next_think = i32::MAX;
            m.animation.advance(0)?;
        }
        let target = from.monsters[0].identity();
        let [x, y, _] = from.monsters[0].position();
        let owner = [0x111, source];
        let right = seat == 0;
        let at = [x + if right { -80 } else { 80 }, y, 0];
        let mut caster = ranger(a, job, owner, at, right, false)?;
        let mut replica = ranger(a, job, owner, at, right, true)?;
        let mut observer =
            PlayerCharacter::load_job(a, 2, [(x - 150) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        observer.runtime.network_identity = Some([0x111, other]);
        let interval = caster.runtime.skills.skills[&51].static_data(11, None);
        let mut ids = BTreeSet::new();
        let mut retired = BTreeSet::new();
        let mut cycles = BTreeSet::new();
        let key = from.monsters[0].hit_key();
        let mut return_hit = false;
        let mut created = None;
        let mut first = None;
        let mut late: Option<HitPacket> = None;
        let mut wire = vec![];
        for now in (1..=8001).step_by(10) {
            let mut input = BindingInputContext::default();
            let b = &mut caster.skill_environment.bindings;
            input.primary.set_key(b.shortcuts[0], now == 1);
            let held = b.sample(&mut input, &mut caster.runtime, true);
            caster.update(now, &held, Some(&room.collision))?;
            caster.apply_notifications(Some(&mut wire))?;
            caster.objects.publish_creations(seat, &mut wire)?;
            wire.extend(caster.objects.take_messages());
            // 同一帧先给队友安装 15，再推进本帧物件时钟。两边首次计时均在出生帧。
            for msg in wire.drain(..) {
                if msg.opcode == CREATE_PASSIVE_OBJECT {
                    let p = StationaryObjectPacket::<20>::decode_body(&msg.body)?;
                    assert_eq!(p.index, 22254);
                    assert_eq!(p.identity[0], passive_network(seat));
                    assert!(ids.insert(p.identity));
                    if p.data[0] == 0 {
                        first = Some((p.identity, p.position.map(i32::from)));
                        created = Some(now);
                    }
                    assert!(replica.receive_skill_object(p, seat, now)?);
                } else if let Some(packet) = ObjectMessage::decode(&msg, [0; 2], owner, |_| None)? {
                    // 4A5DD0 可由 +170 本帧直接发出，也可随帧末回收表发出。合起来只允许一次。
                    if msg.opcode == DESTROY_OBJECT {
                        assert!(ids.contains(&packet.identity()) && retired.insert(packet.identity()));
                    }
                    assert!(replica.receive_object(packet, seat, &room.collision, &mut None)?);
                }
            }
            replica.update(now, &Default::default(), Some(&room.collision))?;
            if let (Some((id, origin)), Some(start)) = (first, created)
                && !return_hit
                && let Some(gun) = caster
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.network_identity() == Some(id))
            {
                let cycle = (now - start) / interval;
                let returning = gun.received_state == Some(3);
                // 本帧战斗更新之前，两个实例必须分别按 SKL 的周期清空同一真实怪物的命中记录。
                for player in [&caster, &replica] {
                    let o = player.objects.instances.iter()
                        .find(|o| o.network_identity() == Some(id)).context("missing 22254")?;
                    assert_eq!(o.received_state, gun.received_state);
                    assert_eq!(
                        o.with_collision_history(|h| h.objects.contains(&key)),
                        cycles.contains(&cycle),
                        "seat {seat}, controlling {}, elapsed {}", player.runtime.controlling, now - start
                    );
                }
                // 持续交框到第二轮。随后只在出枪原点等待回程，不能把悬停中的枪当成新的命中。
                let point = if cycles.len() < 2 { gun.position() } else { origin };
                for b in [&mut from, &mut to] {
                    place_target(&mut b.monsters[0], point);
                }
                // 上一帧的 13 即便延迟到下次网络轮询，只要仍在同一轮也不能二次结算。
                if now - start < interval && let Some(p) = &late {
                    assert!(!to.receive_hit(&mut replica, p.clone())?, "late 13 at {now}");
                }
                caster.runtime.attributes.stuck_on_attack = -1000.;
                from.update(&mut caster, &room.collision, now, &[&observer])?;
                from.collect_peer(owner, [0; 2], now, &mut wire)?;
                let hits = transfer_hits(&mut to, &mut replica, &mut wire)?;
                for hit in &hits {
                    assert!(ids.contains(&hit.attacker));
                    assert_eq!(hit.target, target);
                    if hit.attacker == id {
                        if returning {
                            assert_eq!(point, origin);
                            assert_eq!(cycles, BTreeSet::from([0, 1]), "seat {seat}");
                            return_hit = true;
                        } else {
                            assert!(cycles.insert(cycle), "duplicate 13 at {now}");
                            assert!(cycle <= 1, "unexpected outgoing contact at {now}");
                        }
                        late = Some(hit.clone());
                    }
                }
                let (master, peer) = if source == 11 {
                    (&mut from, &mut to)
                } else {
                    (&mut to, &mut from)
                };
                let reports = master.monsters[0].take_damage_reports();
                assert_eq!(reports.len(), hits.len(), "seat {seat} at {now}");
                assert!(peer.monsters[0].take_damage_reports().is_empty());
                for report in reports {
                    let p = HpDamagePacket::decode_body(&report.message().body)?;
                    assert_eq!(p.target, target);
                    assert!(p.applied > 0 && p.hp > 0);
                    assert!(!peer.receive_damage(22, p, &room.collision)?);
                    assert!(peer.receive_damage(11, p, &room.collision)?);
                }
                assert_eq!(master.monsters[0].hp, peer.monsters[0].hp);
            }
            caster.objects.publish_removals(&mut wire)?;
            for msg in wire.drain(..).filter(|m| m.opcode == DESTROY_OBJECT) {
                let packet = ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?.unwrap();
                assert!(ids.contains(&packet.identity()) && retired.insert(packet.identity()));
                assert!(replica.receive_object(packet, seat, &room.collision, &mut None)?);
            }
            if retired.len() == 2
                && replica.objects.instances.is_empty()
                && caster.objects.instances.is_empty()
            {
                break;
            }
        }
        assert_eq!(ids.len(), 2);
        assert_eq!(ids, retired);
        assert!(return_hit, "no return contact for seat {seat}");
        assert_eq!(cycles, BTreeSet::from([0, 1]), "seat {seat}");
        assert!(caster.objects.instances.is_empty() && replica.objects.instances.is_empty());
        assert!(!to.receive_hit(&mut replica, late.context("missing 22254 contact")?)?);
        assert!(to.monsters[0].take_damage_reports().is_empty());
    }
    Ok(())
}
