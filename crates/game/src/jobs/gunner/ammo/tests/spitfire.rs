//! 真实装填、发射和网络子对象。改写读入的列，检查消费者随脚本变化。
use super::*;
use crate::collision::CollisionBox;
use dnf_protocol::peer::{
    PassiveObjectPacket, SkillEffectPacket, StationaryObjectPacket, passive_network,
};

/// 使用同一份游戏脚本及大将军的实际成长类型。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 装备指定枪型，控制席和观察席使用同一个网络域。
fn general(a: &Archive, kind: usize, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [300., 300., 0.], kind, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.runtime.controlling = !remote;
    p.objects
        .install_scene([0x111, 10000], remote, Arc::from([]));
    p.install_skills(
        a,
        &[
            [1, 1],
            [2, 2],
            [30, 1],
            [31, 2],
            [38, 2],
            [49, 2],
            [69, 1],
            [82, 1],
        ],
    )?;
    p.runtime.skills.skills.get_mut(&82).unwrap().sealed = true;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 从原状态十的准备、选择和确认三段接收，观察者没有施法者自己的封印数据。
fn cast_on(p: &mut PlayerCharacter, id: i32, target: Option<i32>) -> Result<()> {
    let args = arguments(
        &p.runtime.skills.skills[&id],
        &mut p.skill_environment,
        target.is_some(),
    );
    enter(p, CharacterState::Casting, &args)?;
    if let Some(id) = target {
        enter(p, CharacterState::Casting, &[2])?;
        enter(p, CharacterState::Casting, &[1, id])?;
    } else {
        enter(p, CharacterState::Casting, &[1])?;
    }
    enter(p, CharacterState::Standing, &[])
}

/// 按真实快捷键走读条。换房保留，换弹只替换同类，驱散只解除独立的两个限时附加。
#[test]
fn gunner_spitfire_reload() -> Result<()> {
    let a = archive()?;
    let mut p = general(&a, 0, false)?;
    for (i, id) in [38, 31, 30, 2, 1].into_iter().enumerate() {
        let start = i as i32 * 1600 + 1;
        p.runtime.skill_input.entries[0] = Some(id);
        let before = p.usage.mp.value;
        frame(&mut p, start, true)?;
        assert_eq!(p.runtime.action.state, CharacterState::Casting, "{id}");
        assert!(p.usage.mp.value < before);
        for t in (start + 10..start + 1599).step_by(10) {
            frame(&mut p, t, false)?;
        }
        assert!(p.runtime.common_skills.active(id), "{id}");
        if ELEMENTS.contains(&id) {
            assert_eq!(loaded(&p.runtime), Some(id));
        }
    }
    p.leave_room_objects(8000)?;
    assert_eq!(p.runtime.common_skills.parameters(31), Some([8, 0]));
    assert_eq!(p.runtime.common_skills.parameters(38), Some([14, 0]));
    p.runtime.common_skills.disenchant();
    assert!(!p.runtime.common_skills.active(31) && !p.runtime.common_skills.active(38));
    assert_eq!(variation(&p.runtime), 0);
    assert!(!p.runtime.common_skills.active(2) && !p.runtime.common_skills.active(30));
    Ok(())
}

/// 施法者改写冰冻等级、概率、时长和弹匣，女神枪手受援后按施法者的参数扣弹。
#[test]
fn gunner_spitfire_support() -> Result<()> {
    let a = archive()?;
    for arena in [false, true] {
        let mut p = general(&a, 0, false)?;
        if arena {
            let table = Arc::new(
                dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                    .pvp_equalization()?,
            );
            p.install_pvp_skills(&a, &table, &[])?;
        }
        let mut receiver = player_for(&a, 5)?;
        receiver.runtime.network_identity = Some([0x111, 10001]);
        p.runtime.skills.skills.get_mut(&82).unwrap().sealed = false;
        p.runtime.set_party_targets([
            ([0x111, 10000], [300, 300, 0]),
            ([0x111, 10001], [500, 300, 0]),
        ]);
        let s = p.runtime.skills.skills.get_mut(&2).unwrap();
        assert_eq!(s.data.level_info[0][1], if arena { 10 } else { 20 });
        for (col, value) in [(0, 3), (1, 53), (2, 250), (4, 1349)] {
            s.data.level_info[col][1] = value;
        }
        p.runtime
            .skills
            .skills
            .get_mut(&49)
            .unwrap()
            .data
            .level_info[0][1] = 7;
        for id in [31, 38, 2] {
            cast_on(&mut p, id, Some(10001))?;
            let gift = p.runtime.take_party_effect().context("队友未收到弹药")?;
            assert!(receiver.runtime.apply_party_effect(gift, 0));
            assert!(!p.runtime.common_skills.active(id));
        }
        let res = AmmoResources::load(&a, GunnerWeapon::Revolver)?;
        for n in 0..11 {
            receiver.objects.create_stationary(
                Arc::new(ObjectDefinition::load(&a, 22001)?),
                [300, 300, 80],
                true,
                n,
                0,
                (passive_network(1), None),
            )?;
            let o = receiver.objects.instances.last_mut().unwrap();
            res.install(
                o,
                &mut receiver.runtime,
                None,
                0,
                &mut receiver.skill_environment.modifier,
            )?;
            assert_eq!(o.elemental_bullet(), n < 10);
            if n < 9 {
                let ice = &o.attack.as_ref().unwrap().active_status[0];
                assert_eq!(
                    (ice.status, ice.level, ice.probability, ice.duration),
                    (1, 53, 25., 1349)
                );
            }
        }
    }
    Ok(())
}

/// 1A 只确定追加弹的序号，实际两次 15 在本地和观察席均各扣一次。核对五类枪械。
#[test]
fn gunner_spitfire_dual_flicker() -> Result<()> {
    let a = archive()?;
    for kind in 0..5 {
        let (mut p, mut peer) = (general(&a, kind, false)?, general(&a, kind, true)?);
        for actor in [&mut p, &mut peer] {
            let s = actor.runtime.skills.skills.get_mut(&69).unwrap();
            s.data.level_info[1][0] = 1000;
            s.data.level_info[0][0] = 500;
            s.data.static_data[kind] = 91;
            actor
                .runtime
                .skills
                .skills
                .get_mut(&2)
                .unwrap()
                .data
                .level_info[0][1] = 1;
            actor
                .runtime
                .skills
                .skills
                .get_mut(&49)
                .unwrap()
                .data
                .level_info[0][1] = 2;
            for id in [2, 31, 38] {
                cast_on(actor, id, None)?;
            }
            enter(actor, CharacterState::NormalAttack, &[0, 0])?;
        }
        let mut sent = Vec::new();
        p.apply_state_notification(Some(&mut sent))?;
        p.apply_state_notification(Some(&mut sent))?;
        assert_eq!(sent.len(), 1);
        let msg = sent.pop().context("未发送弹药主宰序号")?;
        let (header, numbers) = SkillEffectPacket::<0>::decode_shot_numbers(&msg.body)?;
        assert_eq!(header.skill, 69);
        assert!(peer.receive_advanced_bullet(numbers));
        assert!(!peer.receive_advanced_bullet(numbers));
        assert!(!p.receive_advanced_bullet(numbers));
        for actor in [&mut p, &mut peer] {
            enter(actor, CharacterState::NormalAttack, &[0, 0])?;
        }
        let mut ticks = vec![];
        for t in (1..550).step_by(5) {
            frame(&mut p, t, false)?;
            frame(&mut peer, t, false)?;
            for o in &mut p.objects.instances {
                if let Some(packet) = o.take_creation(passive_network(0)) {
                    ticks.push(t);
                    let doc = o.particle.as_ref().unwrap();
                    assert_eq!(
                        doc.axes[0].first,
                        packet.motion.speed.map(|n| n * 1500 / 1000)
                    );
                    assert_eq!(doc.life, Some(packet.motion.life));
                    let body = packet.encode_body()?;
                    peer.receive_passive(PassiveObjectPacket::decode_body(&body)?)?;
                    assert!(
                        peer.receive_passive(PassiveObjectPacket::decode_body(&body)?)
                            .is_err()
                    );
                }
            }
            if ticks.len() >= 2 {
                break;
            }
        }
        assert_eq!(ticks.len(), 2, "{kind}");
        assert!(
            (ticks[1] - ticks[0] - 91_000 / p.runtime.resources.attributes.attack_speed).abs() < 6
        );
        for actor in [&mut p, &mut peer] {
            assert_eq!(actor.objects.instances.len(), 2);
            let doc = |n: usize| {
                actor.objects.instances[n]
                    .particle
                    .as_ref()
                    .unwrap()
                    .clone()
            };
            assert!(Arc::ptr_eq(&doc(0), &doc(1)));
            for o in &actor.objects.instances {
                assert_eq!(
                    o.piercing_power,
                    Some(actor.gun_parameters().unwrap()[8] + 8)
                );
                assert!(o.elemental_bullet());
                let attack = o.attack.as_ref().unwrap();
                assert!(attack.elemental_properties.contains(&1));
                assert_eq!(attack.active_status[0].level, 25);
                assert!(
                    o.attached
                        .iter()
                        .any(|l| l.path.ends_with("/advancedbullet.ani"))
                        == (kind != 3)
                );
            }
            assert!(actor.runtime.common_skills.consume(2, 600).is_some());
            assert!(actor.runtime.common_skills.consume(2, 600).is_none());
        }
    }
    Ok(())
}

/// 同一颗贯穿弹连续接触三个目标，验证爆炸上限、类别只加成一次，以及控制帧和回放帧的一致性。
#[test]
fn gunner_spitfire_impact() -> Result<()> {
    let a = archive()?;
    for id in [1, 2] {
        let net = passive_network(1);
        let res = AmmoResources::load(&a, GunnerWeapon::Revolver)?;
        let (mut p, mut peer) = (general(&a, 0, false)?, general(&a, 0, true)?);
        for actor in [&mut p, &mut peer] {
            cast_on(actor, id, None)?;
            actor.objects.create_stationary(
                Arc::new(ObjectDefinition::load(&a, 22001)?),
                [350, 300, 100],
                true,
                0,
                0,
                (net, Some(55)),
            )?;
            res.install(
                &mut actor.objects.instances[0],
                &mut actor.runtime,
                None,
                0,
                &mut actor.skill_environment.modifier,
            )?;
        }
        for n in 0..3 {
            let t = i32::from(n) + 1;
            let target = [0x111, 120 + n];
            let bounds = CollisionBox::from_bounds([100 + t * 50, 200, 80, 20, 10, 4]);
            for actor in [&mut p, &mut peer] {
                actor.objects.instances[0].bullet_contact(
                    target,
                    [100, 202, 0],
                    bounds,
                    Some(&[0, 1, 2, 3, 19]),
                    t,
                    || 32,
                )?;
            }
            let mut out = vec![];
            p.objects.shoot_bullet_impact(0, target, t, &mut out)?;
            if id == 1 && n == 2 {
                assert!(out.is_empty());
                continue;
            }
            assert_eq!(out.len(), 1);
            if id == 1 {
                let msg = StationaryObjectPacket::<4>::decode_body(&out[0].body)?;
                assert_eq!(msg.index, 22213);
                assert_eq!(i16::from_le_bytes([msg.data[2], msg.data[3]]), -62);
                assert_eq!(peer.objects.receive_flame(&msg, net, t)?, Some(true));
                assert_eq!(peer.objects.receive_flame(&msg, net, t)?, Some(false));
            } else {
                let msg = StationaryObjectPacket::<21>::decode_body(&out[0].body)?;
                assert_eq!(msg.index, 42003);
                assert_eq!(
                    peer.objects.receive_bullet_contact(&msg, net, t)?,
                    Some(true)
                );
                assert_eq!(
                    peer.objects.receive_bullet_contact(&msg, net, t)?,
                    Some(false)
                );
            }
        }
    }
    Ok(())
}

/// 原始职业表、两个导师和 CHR 赠送逐项对读。偷学三项与本职冰冻弹的反向限制分别验证。
#[test]
fn gunner_spitfire_learning() -> Result<()> {
    use crate::skill::learning;
    let a = archive()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let matrix: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/gunner-spitfire.json"),
    )?)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 2)?;
    let branch = &doc.growtypes[&5];
    for (name, skills) in [
        ("initial", &doc.initial.as_ref().unwrap().skills),
        ("career", &branch.attributes.skills),
        ("awakening", &branch.awakenings[&1].awakening_skills),
    ] {
        let pairs = skills
            .as_ref()
            .unwrap()
            .iter()
            .map(|row| [row.skill, row.level])
            .collect::<Vec<_>>();
        assert_eq!(matrix["grants"][name], serde_json::to_value(pairs)?);
    }
    for item in matrix["skills"].as_array().unwrap() {
        let id = item["id"].as_u64().unwrap() as u8;
        let data = learning::load(&a, 2, id)?;
        let cap = item["cap"].as_i64().unwrap() as i32;
        let second = item["awake"].as_i64().unwrap() as i32;
        let steal = item["group"] == "偷学";
        assert_eq!(
            learning::teacher_limit(&data, 4).unwrap_or_default(),
            if steal { 0 } else { cap },
            "{id}"
        );
        assert_eq!(
            learning::teacher_limit(&data, 0x14).unwrap_or_default(),
            if steal { 0 } else { cap.max(second) },
            "{id}"
        );
        assert_eq!(
            learning::steal_limit(&data, 4),
            steal.then_some(cap),
            "{id}"
        );
        assert_eq!(
            item["prerequisites"],
            serde_json::to_value(&data.learning.pre_required_skill)?
        );
        if steal {
            assert!(learning::steal_offered(&a, 2, id)?);
        }
        if id == 2 {
            assert!(learning::steal_offered(&a, 2, id)?);
            for growth in [1, 2, 3] {
                assert_eq!(learning::steal_limit(&data, growth), Some(10));
            }
        }
        if second != 0 {
            for growth in [0, 1, 2, 3, 4, 0x11, 0x12, 0x13, 0x24] {
                assert_eq!(
                    learning::teacher_limit(&data, growth).unwrap_or_default(),
                    0,
                    "{id} {growth}"
                );
            }
        }
    }
    Ok(())
}

/// 61 优先于同一件皮甲的 185，损坏装备不再贡献专精。改动静态列只改变对应属性。
#[test]
fn gunner_spitfire_mastery() -> Result<()> {
    use dnf_protocol::player::EquippedItem;
    let a = archive()?;
    let mut p = general(&a, 0, false)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    for durability in [33, 0] {
        let worn = [EquippedItem {
            slot: 11,
            id: 10465,
            look: 10465,
            durability,
            additional: 0,
            attribute: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }];
        let mut gear = rules.collect(&a, &catalog, 2, &worn)?;
        let mut stats = |expert: bool, delta: i32| -> Result<[i32; 3]> {
            p.install_skills(
                &a,
                if expert {
                    &[[185, 1], [61, 1]]
                } else {
                    &[[185, 1]]
                },
            )?;
            if expert {
                p.runtime
                    .skills
                    .skills
                    .get_mut(&61)
                    .unwrap()
                    .data
                    .static_data[4] += delta;
            }
            gear.refresh_mastery(&mut p)?;
            let mut attr = p.runtime.attributes.clone();
            gear.apply(&mut attr)?;
            Ok([
                attr.integer("[physical attack]")?,
                attr.integer("[magical attack]")?,
                attr.integer("[cast speed]")?,
            ])
        };
        let base = stats(false, 0)?;
        let full = stats(true, 0)?;
        let changed = stats(true, 100)?;
        if durability == 0 {
            assert_eq!(base, full);
            assert_eq!(changed, base);
        } else {
            assert!(full[0] > base[0] && full[1] > base[1] && full[2] > base[2]);
            assert!(changed[0] > full[0]);
            assert_eq!(&changed[1..], &full[1..]);
        }
        assert_eq!(stats(true, -100)?, full);
    }
    Ok(())
}

/// 由跳射 PTL 穿过地面。两席共用父弹身份，首次落地只发尺寸，销毁与附加命中分开结算。
#[test]
fn gunner_spitfire_terrain() -> Result<()> {
    use crate::{
        jobs::{basic::BasicJob, gunner::Gunner},
        particle::Emitter,
    };
    let a = archive()?;
    let gun = Gunner::load(&a, BasicJob::Gunner, GunnerWeapon::Bowgun)?;
    // 左向把 S2 改为一次，右向沿用 SKL。后两次在贯穿后分别测试次数耗尽和 PTL 自然到期。
    for (right, pierced, expire, delayed) in [
        (false, false, false, false),
        (true, false, false, false),
        (false, true, false, false),
        (true, true, true, false),
        // 同一聚合包里的 15h 与父 17h 早于观察席下一次 PTL 推进。
        (true, false, false, true),
    ] {
        let (mut host, mut peer) = (general(&a, 4, false)?, general(&a, 4, true)?);
        for p in [&mut host, &mut peer] {
            cast_on(p, 1, None)?;
            if !right {
                p.runtime
                    .skills
                    .skills
                    .get_mut(&1)
                    .unwrap()
                    .data
                    .static_data[2] = 1;
            }
        }
        let emitter = &gun.emitters[2];
        let owner = host.runtime.network_identity.unwrap();
        emitter.emit(
            &mut Emitter::new(0),
            &mut host.objects,
            0,
            [200., 100., 80.],
            right,
            || 0,
        )?;
        let bullet = &mut host.objects.instances[0];
        gun.install_shot(
            bullet,
            &mut host.runtime,
            &mut host.skill_environment.modifier,
            2,
            None,
            false,
        )?;
        emitter.register_emission(bullet, owner)?;
        let mut out = vec![];
        host.objects.publish_creations(0, &mut out)?;
        let packet = PassiveObjectPacket::decode_body(&out[0].body)?;
        let id = packet.identity;
        let life = packet.motion.life;
        let copy = emitter.receive_emission(&mut peer.objects, 0, packet)?;
        gun.install_shot(
            copy,
            &mut peer.runtime,
            &mut peer.skill_environment.modifier,
            2,
            None,
            false,
        )?;
        if pierced {
            let target = [0x111, 201];
            let bounds = CollisionBox::from_bounds([200, 100, 80, 10, 10, 10]);
            for p in [&mut host, &mut peer] {
                p.objects.instances[0].bullet_contact(
                    target,
                    [200, 100, 0],
                    bounds,
                    Some(&[2]),
                    1,
                    || 0,
                )?;
            }
            let mut hits = vec![];
            host.objects.shoot_bullet_impact(0, target, 1, &mut hits)?;
            assert_eq!(hits.len(), 1);
            let hit = StationaryObjectPacket::<4>::decode_body(&hits[0].body)?;
            assert_eq!((hit.owner, hit.index), (Some(owner), 22213));
            assert_eq!(
                peer.objects.receive_flame(&hit, passive_network(0), 1)?,
                Some(true)
            );
            assert_eq!(
                peer.objects.receive_flame(&hit, passive_network(0), 1)?,
                Some(false)
            );
        }
        let now = if expire { life } else { 240 };
        host.objects.advance(now, host.runtime.position(), true)?;
        if !delayed {
            peer.objects.advance(now, peer.runtime.position(), true)?;
        }
        let emitted = host.objects.take_messages();
        let mut created = emitted
            .iter()
            .filter(|m| m.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT);
        if pierced {
            assert!(created.next().is_none(), "贯穿已耗尽 S2 或 PTL 自然到期");
            assert!(peer.objects.take_messages().is_empty());
            continue;
        }
        let blast = StationaryObjectPacket::<2>::decode_body(
            &created.next().context("地面未生成爆炸")?.body,
        )?;
        assert!(created.next().is_none());
        assert_eq!(
            (blast.owner, blast.index, blast.position[2]),
            (Some(owner), 22213, 0)
        );
        assert_eq!(blast.direction, right.into());
        assert!(peer.objects.take_messages().is_empty());
        // 观察席提前一帧进入落地。S2 为一时，15h 前的迟到命中已无可用次数。
        if !delayed {
            peer.objects.advance(250, peer.runtime.position(), true)?;
        }
        if !right {
            let target = [0x111, 251];
            let parent = peer
                .objects
                .instances
                .iter_mut()
                .find(|o| o.peer_id == Some(id))
                .unwrap();
            parent.bullet_contact(
                target,
                [200, 100, 0],
                CollisionBox::from_bounds([200, 100, 80, 10, 10, 10]),
                Some(&[2]),
                250,
                || 0,
            )?;
            let mut late = StationaryObjectPacket::<4> {
                owner: Some(owner),
                identity: blast.identity,
                index: 22213,
                parameter: 0,
                position: [205, 105, 85],
                direction: blast.direction,
                data: [blast.data[0], blast.data[1], 0, 0],
            };
            late.data[2..].copy_from_slice(&(-62i16).to_le_bytes());
            assert_eq!(
                peer.objects.receive_flame(&late, passive_network(0), 250)?,
                Some(false)
            );
        }
        let mut invalid = blast.clone();
        invalid.data[0] ^= 1;
        assert_eq!(
            peer.objects
                .receive_flame(&invalid, passive_network(0), 250)?,
            Some(false)
        );
        assert_eq!(
            peer.objects
                .receive_flame(&blast, passive_network(0), 250)?,
            Some(true)
        );
        assert_eq!(
            peer.objects
                .receive_flame(&blast, passive_network(0), 250)?,
            Some(false)
        );
        // 改用另一序号也不能再次消费已经用过的首次碰撞。
        let mut duplicate = blast.clone();
        duplicate.identity[1] ^= 0x4000;
        assert_eq!(
            peer.objects
                .receive_flame(&duplicate, passive_network(0), 250)?,
            Some(false)
        );
        peer.objects.receive_destroy(id)?;
        for p in [&mut host, &mut peer] {
            p.objects.advance(260, p.runtime.position(), true)?;
            assert_eq!(
                p.objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 22213)
                    .count(),
                1
            );
            assert!(
                !p.objects
                    .take_messages()
                    .iter()
                    .any(|m| m.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT)
            );
        }
    }
    Ok(())
}

/// 反坦克炮与枪械共用角色却不经过普通弹匣。双向核对偷学两端的 19、05、15 和实际攻击列。
#[test]
fn gunner_spitfire_cross_steyr() -> Result<()> {
    cross_steyr(|a, peer| general(a, 3, peer))
}

/// 换为机械师的 CHR 与武器，沿用同一套装弹、扣弹和两席反坦克炮验证。
#[test]
fn gunner_mechanic_cross_steyr() -> Result<()> {
    cross_steyr(|a, peer| {
        let mut p = PlayerCharacter::load_job(a, 2, [300., 300., 0.], 3, 0, 60, 3)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.runtime.controlling = !peer;
        p.objects.install_scene([0x111, 10000], peer, Arc::from([]));
        p.install_skills(a, &[[2, 1], [40, 1]])?;
        p.update(0, &Default::default(), None)?;
        Ok(p)
    })
}

/// 学习记录、转职和快捷键由实际角色提供，观察者只装入收到的 15。
fn cross_steyr(load: impl Fn(&Archive, bool) -> Result<PlayerCharacter>) -> Result<()> {
    use crate::character::skill_use::SkillUseNotification;
    use dnf_protocol::peer::{SET_STATE, SetStatePacket, USE_SKILL, UseSkillPacket};
    let a = archive()?;
    for rank in [1, 10] {
        let (mut p, mut q) = (load(&a, false)?, load(&a, true)?);
        for actor in [&mut p, &mut q] {
            actor.install_skills(&a, &[[2, 1], [40, rank]])?;
            actor.skill_environment.network_identity = actor.runtime.network_identity;
            actor.runtime.resources.facing = if rank == 1 {
                crate::character::movement::MovementDirection::Right
            } else {
                crate::character::movement::MovementDirection::Left
            };
            cast_on(actor, 2, None)?;
            let s = actor.runtime.skills.skills.get_mut(&40).unwrap();
            let column = s.static_data(2, None);
            s.data.level_info[column as usize][usize::from(rank - 1)] += 19;
        }
        p.runtime.skill_input.entries[0] = Some(40);
        let before = p.runtime.common_skills.remaining_stock(2, 0);
        let mut fired = false;
        let mut keys = BindingInputContext::default();
        for t in (1..2500).step_by(10) {
            q.update(t, &Default::default(), None)?;
            let b = &mut p.skill_environment.bindings;
            keys.primary.set_key(b.shortcuts[0], t == 1);
            let held = b.sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            let mut out = vec![];
            p.apply_notifications(Some(&mut out))?;
            for m in out {
                match m.opcode {
                    SET_STATE => {
                        let r = SetStatePacket::decode_body(&m.body)?;
                        enter(
                            &mut q,
                            CharacterState::from_native(r.state.into()),
                            &r.arguments,
                        )?;
                    }
                    USE_SKILL => {
                        let r = UseSkillPacket::decode_body(&m.body)?;
                        assert_eq!(r.skill, 40);
                        q.receive_skill_use(&SkillUseNotification {
                            skill: r.skill,
                            level: r.level,
                            remaining_mp: r.remaining_mp,
                            run_skill_hooks: r.run_skill_hooks,
                        })?;
                    }
                    _ => (),
                }
            }
            let mut objects = vec![];
            p.objects.publish_creations(0, &mut objects)?;
            if let Some(msg) = objects.first() {
                let packet =
                    PassiveObjectPacket::<dnf_protocol::peer::ParticleMovement>::decode_particle(
                        &msg.body,
                    )?;
                assert_eq!(packet.index, 22203);
                assert_eq!(packet.motion.landing, 3);
                assert!(!q.receive_steyr_projectile(packet.clone(), 1)?);
                assert!(q.receive_steyr_projectile(packet.clone(), 0)?);
                assert!(!q.receive_steyr_projectile(packet, 0)?);
                for actor in [&p, &q] {
                    let bullet = actor
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 22203)
                        .unwrap();
                    let s = &actor.runtime.skills.skills[&40];
                    assert_eq!(
                        bullet.attack.as_ref().unwrap().damage_bonus,
                        s.attack_percent(s.static_data(2, None), None) - 100
                    );
                    assert!(!bullet.elemental_bullet());
                    assert_eq!(actor.runtime.common_skills.remaining_stock(2, t), before);
                }
                fired = true;
                break;
            }
        }
        assert!(fired);
    }
    Ok(())
}
