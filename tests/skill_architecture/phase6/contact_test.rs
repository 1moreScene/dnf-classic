// 从洛兰实战取 05h、15h、13h 和施法席可见的怪物位置。使用两版相同的房间、物件与碰撞入口。
use super::*;
use crate::collision::intersect_animation_boxes;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, HIT};
use serde_json::Value;

/// 仅还原录制文件的十六进制文本，协议字段仍由 Rust 入口解析。
fn body(row: &Value) -> Result<Vec<u8>> {
    let s = row[5].as_str().unwrap();
    Ok((0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16))
        .collect::<Result<_, _>>()?)
}

/// 在采样原点按实录施法。角色控制席与观察席使用同一组原始 05h 参数。
fn mage(
    a: &Archive,
    owner: [u16; 2],
    pos: [i32; 3],
    local: bool,
    states: &[SetStatePacket],
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, pos.map(|v| v as f32), 4, 0, 60, 1)?;
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.skill_environment.controlling = local;
    p.skill_environment.network_identity = Some(owner);
    p.runtime.resources.facing = MovementDirection::Left;
    p.runtime.damage.clock = || 0;
    p.install_skills(a, &[[17, 1]])?;
    p.objects.install_scene(owner, !local, Arc::from([]));
    assert_eq!(states.len(), 2);
    for state in states {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: state.arguments.clone(),
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 洛兰哥布林动作、帧号和位置来自实录。快照不含怪物朝向，保留朝左、朝右两次判交。
#[test]
fn phase6_followup_fluorescent_trace() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for name in [
        "a-before", "a-after", "d-before", "d-after", "h-before", "h-after",
    ] {
        let path = std::path::PathBuf::from(std::env::var("PHASE6_CAPTURE")?)
            .join("live")
            .join(name)
            .join("session.json");
        let data: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let frames = data["frames"].as_array().unwrap();
        let first = &frames[0][1];
        let map: u16 = serde_json::from_value(first[1]["map_index"].clone())?;
        let actor: u16 = serde_json::from_value(first[0]["others"][0]["actor"].clone())?;
        let owner = [0x111, actor];
        let (room, world, group) = placement_with_maps(&pvf, &maps, map, 0, 1)?;
        let mob = &world.monsters[0];
        let mut states = vec![];
        let mut recorded = vec![];
        let mut contacts = vec![];
        for row in data["packets"].as_array().unwrap() {
            if row[0].as_i64().unwrap() < 0 || row[1] != 1 || row[7] != false {
                continue;
            }
            match serde_json::from_value::<u16>(row[4].clone())? {
                SET_STATE => {
                    let packet = SetStatePacket::decode_body(&body(row)?)?;
                    if [packet.network_id, packet.object_id] == owner && packet.state == 10 {
                        states.push(packet);
                    }
                }
                CREATE_PASSIVE_OBJECT => recorded.push(body(row)?),
                HIT => contacts.push(HitPacket::decode_body(&body(row)?)?),
                _ => {}
            }
        }
        let first_cast = frames
            .iter()
            .position(|r| {
                r[1][1]["passive_objects"]
                    .as_array()
                    .unwrap()
                    .contains(&Value::from(23010))
            })
            .unwrap();
        let position: [i32; 3] =
            serde_json::from_value(frames[first_cast][1][1]["position"].clone())?;
        let mut caster = mage(&pvf, owner, position, true, &states)?;
        let mut peer = mage(&pvf, owner, position, false, &states)?;
        let mut sent = vec![];
        caster.objects.publish_creations(1, &mut sent)?;
        assert_eq!(sent.len(), 3);
        for (msg, bytes) in sent.iter().zip(&recorded) {
            assert_eq!(msg.body, *bytes, "{name}");
            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(bytes)?;
            assert!(peer.receive_mage_moving(p, 1, 0)?);
        }
        assert_eq!(recorded.len(), 3);
        let mut matching = std::collections::BTreeSet::new();
        let mut seen = std::collections::BTreeSet::new();
        let start = frames[first_cast][0].as_i64().unwrap();
        for row in &frames[first_cast..] {
            let t = row[0].as_i64().unwrap();
            let age = (t - start) as i32;
            if age >= 3000 {
                break;
            }
            if age > 0 {
                for p in [&mut caster, &mut peer] {
                    p.objects.advance(age, position, true)?;
                }
            }
            assert_eq!(caster.objects.instances.len(), 3);
            assert_eq!(peer.objects.instances.len(), 3);
            for (o, other) in caster.objects.instances.iter().zip(&peer.objects.instances) {
                assert_eq!(o.position(), other.position());
                assert_eq!(o.attack_boxes(), other.attack_boxes());
                assert_eq!(o.peer_id, other.peer_id);
                let id = o.peer_id.unwrap();
                let mut intersections = vec![];
                for m in row[1][1]["battle"]["monsters"].as_array().unwrap() {
                    if m["hp"] == 0 {
                        continue;
                    }
                    assert_eq!(m["index"], mob.info.monster_index);
                    let state = match m["state"].as_str().unwrap() {
                        "Waiting" => State::Waiting,
                        "Moving" => State::Moving,
                        other => panic!("{other}"),
                    };
                    let f =
                        &mob.data.motion(state).clip.frames[m["frame"].as_u64().unwrap() as usize];
                    let target: [u16; 2] = serde_json::from_value(m["identity"].clone())?;
                    let at: [i32; 3] = serde_json::from_value(m["position"].clone())?;
                    for right in [false, true] {
                        if let Some(hit) = intersect_animation_boxes(
                            o.attack_box_slice(),
                            o.position(),
                            o.motion.right,
                            &f.damage_boxes,
                            at,
                            right,
                        ) {
                            for packet in &contacts {
                                let [_, y, z, width, depth, height] = hit.temporary_contact();
                                if packet.attacker == id
                                    && packet.target == target
                                    && hit.origin[0].to_bits() == packet.contact_x_bits
                                    && [y, z, width, depth, height] == packet.contact_remaining
                                {
                                    matching.insert((id, target));
                                }
                            }
                            if seen.insert((id, target, right)) {
                                intersections.push((target, right, hit));
                            }
                        }
                    }
                }
                println!(
                    "PROBE frames {name} {t} {id:?} {:?} {:?} {intersections:?}",
                    o.position(),
                    o.attack_box_slice()
                );
            }
        }
        println!("PROBE summary {name} {seen:?} wire={}", contacts.len());
        // 固定位置的几何相交不等于正式命中。非命中记录的两种朝向均须没有交集。
        if contacts.is_empty() {
            assert!(seen.is_empty(), "{name}");
        }
        for packet in &contacts {
            assert!(
                seen.iter()
                    .any(|&(id, target, _)| id == packet.attacker && target == packet.target)
            );
        }
        if name == "h-before" {
            assert_eq!(matching.len(), 2);
            assert_eq!(contacts.len(), 2);
            let master: u16 = serde_json::from_value(first[1]["others"][0]["actor"].clone())?;
            for packet in contacts {
                let wire = data["packets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|p| p[1] == 1 && p[4] == HIT && body(p).unwrap() == packet.encode_body())
                    .unwrap();
                let now = wire[0].as_i64().unwrap();
                let frame = frames.iter().find(|r| r[0] == now).unwrap();
                let target = frame[1][1]["battle"]["monsters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|m| m["identity"] == serde_json::json!(packet.target))
                    .unwrap();
                assert_eq!(target["master"], master);
                let pos: [i32; 3] = serde_json::from_value(target["position"].clone())?;
                // 每次独立装载同地图的一级哥布林。改用实录身份，防止复用上一只怪的命中历史。
                let mut team = group.clone();
                team.members = [Some(master), Some(actor), None, None];
                let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
                let mut other = Battle::load(&pvf, &maps, &room, false, 0)?;
                for (w, s) in [(&mut host, master), (&mut other, actor)] {
                    w.install_control(s, Some(team.clone()), 0);
                    let m = &mut w.monsters[0];
                    m.info.monster_unique_id = packet.target[1];
                    m.position = pos.map(|v| v as f32);
                    m.set_master(Some(master), 0);
                    m.animation.advance(0)?;
                    assert_eq!(m.identity(), packet.target);
                    assert_eq!(target["hp"], m.hp);
                }
                let mut observer = mage(&pvf, owner, position, false, &states)?;
                for b in &recorded {
                    assert!(observer.receive_mage_moving(
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(b)?,
                        1,
                        0
                    )?);
                }
                for age in (40..=(now - start) as i32).step_by(40) {
                    observer.runtime.resources.now_ms = age;
                    observer.objects.advance(age, position, true)?;
                }
                let before = host.monsters[0].hp;
                assert!(host.receive_hit(&mut observer, packet.clone())?);
                assert!(!host.receive_hit(&mut observer, packet.clone())?);
                let reports = host.monsters[0].take_damage_reports();
                assert_eq!(reports.len(), 1);
                let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
                assert_eq!(report.message().body[..22], packet.encode_body()[..22]);
                assert_eq!(report.applied, before - host.monsters[0].hp);
                assert_eq!(report.hp, 0);
                assert_eq!(other.monsters[0].hp, before);
                assert!(!other.receive_damage(actor, report, &room.collision)?);
                assert_eq!(other.monsters[0].hp, before);
                assert!(other.receive_damage(master, report, &room.collision)?);
                assert_eq!(other.monsters[0].hp, report.hp);
                println!(
                    "PROBE damage {name} t={now} actor={actor} master={master} before={before} {report:?}"
                );
            }
        }
    }
    Ok(())
}
