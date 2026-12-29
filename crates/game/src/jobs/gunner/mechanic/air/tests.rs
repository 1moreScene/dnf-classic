//! 真正的绑定入口、角色施法、对象工厂和 15h→16h 交付边界。
use super::*;
use crate::{character::StateRequest, input::BindingInputContext};

/// 两席各自加载脚本，测试时只改技能实例，保留安装档原样。
fn actor(
    pvf: &Archive,
    job: u8,
    skill: i32,
    peer: bool,
    direction: MovementDirection,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, job, [800., 300., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.objects.install_scene([0x111, 11], peer, [].into());
    p.runtime.controlling = !peer;
    p.install_skills(pvf, &[[skill as u8, 3]])?;
    p.runtime.skill_input.entries[0] = Some(skill);
    p.runtime.resources.facing = direction;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 桌面和触控绑定都交给实际快捷栏采样器，出手前后走 19、05 和公共施法时钟。
fn frame(p: &mut PlayerCharacter, now: i32, press: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], press);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()?;
    p.objects.advance(now, p.runtime.position(), true)
}

/// 对端仅执行收状态，不再扣材料。
fn enter(p: &mut PlayerCharacter, args: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: args,
        priority: 1,
        sent: true,
    })
}

/// 83 和 59 由输入施放，验证静态和等级列在真正出手时读取、双向、收发和换房。
#[test]
fn gunner_mechanic_air_shortcut_and_peer() -> Result<()> {
    shortcut_and_peer(2)
}

/// 用女枪原表重复运行 59 和 83 的左右朝向、资源及对象通知检查。
#[test]
fn at_mechanic_air_shortcut_and_peer() -> Result<()> {
    shortcut_and_peer(5)
}

/// 男枪和女枪加载各自的原表，施法后只替换需要验证的列。
fn shortcut_and_peer(job: u8) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (skill, face) in [
        (AIR, MovementDirection::Right),
        (AIR, MovementDirection::Left),
        (SPARROW, MovementDirection::Right),
        (SPARROW, MovementDirection::Left),
    ] {
        let mut owner = actor(&a, job, skill, false, face)?;
        let mut peer = actor(&a, job, skill, true, face)?;
        // 观察席沿用上一份位置，空投和工厂的 15h 仍须按施法席的三轴生成。
        peer.runtime.physics.axes[0].position -= 3.;
        peer.runtime.physics.axes[1].position += 2.;
        assert_eq!(owner.shortcut_status(skill, 0).reason, Some("materials"));
        owner
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 9,
                ..Default::default()
            });
        let prepare = arguments(
            &peer.runtime.skills.skills[&skill],
            &mut peer.skill_environment,
        );
        enter(&mut peer, prepare.to_vec())?;
        let mp = owner.usage.mp.value;
        frame(&mut owner, 1, true)?;
        assert_eq!(
            owner.runtime.casting.context("cast not accepted")?.skill,
            skill
        );
        assert!(owner.usage.mp.value < mp);
        assert_eq!(
            owner.skill_environment.inventory.take_request().unwrap()[0].amount,
            2
        );
        for actor in [&mut owner, &mut peer] {
            let s = actor.runtime.skills.skills.get_mut(&skill).unwrap();
            if skill == AIR {
                s.data.static_data[..4].copy_from_slice(&[0, 7, 0, 0]);
                s.data.static_data[8] = 107;
                s.data.static_data[9] = 2;
                for (i, v) in [660, 140, 5, 2, 51].into_iter().enumerate() {
                    s.data.level_info[i][2] = v;
                }
            } else {
                s.data.static_data[1..5].copy_from_slice(&[537, 3, 809, 997]);
                for (i, v) in [9001, 12000, 47, 20, 100, 76].into_iter().enumerate() {
                    s.data.level_info[i][2] = v;
                }
            }
        }
        let mut now = 1;
        while now < 3000 && owner.objects.instances.is_empty() {
            now += 10;
            frame(&mut owner, now, false)?;
        }
        let mut messages = vec![];
        owner.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let body = &messages[0].body;
        assert!(!peer.receive_mechanic_air(body, 0, now)?);
        enter(&mut peer, vec![1])?;
        assert!(!peer.receive_mechanic_air(body, 1, now)?);
        assert!(!peer.receive_mechanic_air(&body[..body.len() - 1], 0, now)?);
        let mut changed = body.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(!peer.receive_mechanic_air(&changed, 0, now)?);
        assert_ne!(peer.runtime.position(), owner.runtime.position());
        assert!(peer.receive_mechanic_air(body, 0, now)?);
        assert_eq!(peer.objects.instances[0].position(), owner.objects.instances[0].position());
        assert!(!peer.receive_mechanic_air(body, 0, now)?);
        let right = face == MovementDirection::Right;
        if skill == AIR {
            let p = StationaryObjectPacket::<12>::decode_body(body)?;
            assert_eq!(
                (p.index, p.parameter, p.position),
                (DROP, 107, [800, 300, 0])
            );
            assert_eq!(p.data, [0, 7, 0, 0, 148, 2, 140, 0, 5, 2, 51, 2]);
        } else {
            let p = StationaryObjectPacket::<13>::decode_body(body)?;
            assert_eq!(
                (p.index, p.parameter, p.position),
                (FACTORY, 12000, [if right { 950 } else { 650 }, 300, 0])
            );
            assert_eq!(p.data, [25, 2, 3, 148, 1, 242, 1, 41, 35, 47, 0, 232, 255]);
            assert_eq!(
                owner.objects.instances[0]
                    .attack
                    .as_ref()
                    .unwrap()
                    .damage_bonus,
                -24
            );
        }
        let mut delivered = vec![];
        for t in (now + 10..now + 6000).step_by(10) {
            for actor in [&mut owner, &mut peer] {
                actor.objects.advance(t, actor.runtime.position(), true)?;
            }
            let field = owner.objects.instances[0].mechanic_air.as_mut().unwrap();
            let recv = peer.objects.instances[0].mechanic_air.as_ref().unwrap();
            assert!(recv.pending.is_empty());
            for f in field.pending.drain(..) {
                assert_eq!(f.right, right);
                assert_eq!(f.level, if skill == AIR { 51 } else { 47 });
                assert!(
                    recv.accept(f.index, f.position, f.level + 1, right, false)
                        .is_none()
                );
                assert_eq!(
                    recv.accept(f.index, f.position, f.level, right, true),
                    Some(f.range)
                );
                delivered.push(f);
            }
            if delivered.len() == if skill == AIR { 5 } else { 3 } {
                break;
            }
        }
        if skill == AIR {
            assert_eq!(delivered.len(), 5);
            assert_eq!(delivered.iter().filter(|f| f.index == 60015).count(), 2);
            let x = if right { 700 } else { 900 };
            assert!(delivered[0].position[0].abs_diff(x) <= 10);
        } else {
            assert_eq!(delivered.len(), 3);
            assert!(
                delivered
                    .iter()
                    .all(|f| f.index == 60025 && f.range == [404, 498])
            );
        }
        // 550997 在离场时只登记随行物件。真正的清理在 550C45 安装新场景时进行。
        peer.leave_room_objects(now + 6100)?;
        assert!(!peer.receive_mechanic_air(body,0,now+6100)?);
        peer.place_in_scene(1,now+6101,[410,275])?;
        assert!(peer.objects.instances.is_empty());
        assert!(!peer.receive_mechanic_air(body,0,now+6101)?);
    }
    Ok(())
}

/// 真实装备环境下改写原等级行和发射参数，验证 63 快照不会随着技能后续改写而变化。
#[test]
fn gunner_mechanic_air_tempester() -> Result<()> {
    tempester_columns(2, 60018)
}

/// 60041 只读 63 女枪快照，攻击值不从 60018 复制。
#[test]
fn at_mechanic_air_gail_force() -> Result<()> {
    tempester_columns(5, 60041)
}

/// 核对创建者职业、实际模板和修改后的伤害列。
fn tempester_columns(job: u8, template: u16) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = actor(&a, job, 63, false, MovementDirection::Left)?;
    let original = tempester(&p.runtime, &mut p.skill_environment.modifier)?;
    assert_eq!(original.template, template);
    let s = p.runtime.skills.skills.get_mut(&63).unwrap();
    s.data.static_data[..9].copy_from_slice(&[95, 7, 128, 4, 310, 4700, 243, 11, 13]);
    for (c, value) in [0, 555, 666, 777, 888, 999].into_iter().enumerate() {
        s.data.level_info[c][2] = value;
    }
    let v = tempester(&p.runtime, &mut p.skill_environment.modifier)?;
    assert_eq!(
        [v.gun, v.missile, v.blast, v.self_destruct, v.lifetime],
        [555, 666, 777, 888, 999]
    );
    assert_eq!(
        (
            v.gun_timer,
            v.missile_timer,
            v.distance,
            v.cooldown,
            v.radius,
            v.spread
        ),
        ([95, 7], [128, 4], 310, 4700, 121, [11, 13])
    );
    assert_ne!(original, v);
    Ok(())
}

/// 4E2F70 的装备和临时等级依次叠加。决斗场重新载入 SKL 后用实际角色施放，比较原版 15h。
#[test]
fn gunner_mechanic_air_arena_equipment() -> Result<()> {
    use crate::character::character_entry::SkillLevelAdjustment;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let evidence: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/gunner-mechanic-air.json"
    )))?;
    for skill in [59, 83] {
        let mut p = actor(&a, 2, skill, false, MovementDirection::Right)?;
        p.install_skills(&a, &[[skill as u8, 1], [63, 1]])?;
        p.install_pvp_skills(&a, &table, &[])?;
        let initial = tempester(&p.runtime, &mut p.skill_environment.modifier)?;
        let bonus = [skill, 63].map(|skill| SkillLevelAdjustment {
            job: 2,
            skill,
            amount: 1,
        });
        for expected in [2, 3] {
            if expected == 3 {
                p.runtime.character.temporary_skill_levels = bonus.to_vec();
            }
            p.install_pvp_skills(&a, &table, &bonus)?;
            for id in [skill, 63] {
                let levels = p.runtime.skills.skills[&id].levels();
                assert_eq!((levels.learned_level, levels.level), (1, expected));
            }
        }
        let updated = tempester(&p.runtime, &mut p.skill_environment.modifier)?;
        assert_eq!(
            updated.lifetime,
            p.runtime.skills.skills[&63].data.level_info[5][2]
        );
        assert_ne!(initial, updated);
        let args = arguments(&p.runtime.skills.skills[&skill], &mut p.skill_environment);
        enter(&mut p, args.to_vec())?;
        enter(&mut p, vec![1])?;
        let mut packets = vec![];
        p.objects.publish_creations(0, &mut packets)?;
        assert_eq!(packets.len(), 1);
        let (packet, data) = StationaryObjectPacket::<0>::decode_stationary_data(&packets[0].body)?;
        let row = evidence["casts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["skill"] == skill && r["mode"] == "pvp" && r["level"] == 3)
            .unwrap();
        assert_eq!(row["index"], packet.index);
        assert_eq!(row["parameter"], packet.parameter);
        let raw = row["data"].as_str().unwrap();
        let mut reference = (0..raw.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        if skill == 83 {
            // 718CCA 先取决斗场换算后的百分比。PE 隔离测试只替换了技能查询，故在此使用正式换算入口。
            let pct = p.runtime.skills.skills[&83]
                .attack_percent(5, Some(&mut p.skill_environment.modifier));
            reference[11..].copy_from_slice(&((pct - 100) as i16).to_le_bytes());
        }
        assert_eq!(data, reference);
    }
    Ok(())
}
