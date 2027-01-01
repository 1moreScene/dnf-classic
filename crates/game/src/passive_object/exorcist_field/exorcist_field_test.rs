//! 以同一份技能表和角色场景分别驱动发送和接收端，不让远端自产物件。
use super::*;
use crate::{
    character::{equipment::EquipmentRules, player_skill_environment::PlayerSkillEnvironment},
    jobs::player::PlayerCharacter,
    skill::{SkillDataSource, SkillModification},
    world::CNRDMap,
};
use dnf_protocol::peer::ObjectMessage;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectHeader};
use dnf_pvf::{equipment::Catalog, parameter::EtcParameterDocument};
const CASTER: Identity = [0x111, 11];
const TARGET: Identity = [0x112, 15];

/// 玩家及场景怪物使用真实对象的双标识，角色用于查找物件的活动归属。
fn scene(at: [i32; 3]) -> Arc<[Candidate]> {
    let parent = Candidate {
        key: Key::Character(CASTER),
        network: Some(CASTER),
        kind: Kind::Character(4),
        team: Some(0),
        position: at,
        right: true,
        level: 60,
        hp: Some(500),
        max: Some(500),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let monster = Candidate {
        key: Key::Monster(TARGET),
        network: Some(TARGET),
        kind: Kind::Monster(1),
        team: Some(1),
        ..parent
    };
    [parent, monster].into()
}

/// 同版一级 SKL 和职业 CHR，接收席持有相同装备。
fn player(a: &Archive, peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [800., 300., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(CASTER);
    p.runtime.controlling = !peer;
    p.objects.install_scene(CASTER, peer, scene([900, 300, 0]));
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(a, &[[39, 1], [40, 1], [69, 1], [70, 1]])?;
    Ok(p)
}

/// 原包的有效级别、朝向和场景均在请求这一帧读取。
fn cast(p: &mut PlayerCharacter, id: i32, now: i32) -> Result<()> {
    p.runtime.resources.now_ms = now;
    if matches!(id, 39 | 40) {
        p.priest_actions.exorcist
            .as_mut()
            .unwrap()
            .fields
            .expect_talisman(&p.runtime, id);
    }
    p.priest_actions.exorcist
        .as_mut()
        .context("missing Exorcist job")?
        .fields
        .cast(&mut p.runtime, &mut p.skill_environment, &mut p.objects, id)
}

/// 独立测试不依赖客户端资源包。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 依次核对附加区边界、控制席、来源、重复投递及控制端与远端一致的初始状态。
#[test]
fn priest_field_wire() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    for (id, index, len) in [
        (39, OPPRESSION, 15),
        (40, THUNDER, 13),
        (69, HYUNMOO, 32),
        (70, BAEKHO, 33),
    ] {
        cast(&mut src, id, 0)?;
        if matches!(id, 39 | 40) {
            peer.priest_actions.exorcist
                .as_mut()
                .unwrap()
                .fields
                .expect_talisman(&peer.runtime, id);
        } else {
            cast(&mut peer, id, 0)?;
        }
        let mut wire = vec![];
        src.objects.publish_creations(0, &mut wire)?;
        assert_eq!(wire.len(), 1);
        let body = &wire[0].body;
        let (p, data) = StationaryObjectPacket::<0>::decode_stationary_data(body)?;
        assert_eq!((p.index, p.owner, data.len()), (index, Some(CASTER), len));
        let mut corrupt = data.to_vec();
        *corrupt.last_mut().unwrap() ^= 1;
        assert!(!peer.receive_priest_field(
            &p.message_with_additional_data(&corrupt).body,
            0,
            0
        )?);
        let mut wrong = p.clone();
        wrong.owner = Some(TARGET);
        assert!(!peer.receive_priest_field(
            &wrong.message_with_additional_data(data).body,
            0,
            0
        )?);
        assert!(!peer.receive_priest_field(body, 1, 0)?);
        assert!(peer.receive_priest_field(body, 0, 0)?);
        assert!(!peer.receive_priest_field(body, 0, 0)?);
        if matches!(id, 39 | 40) {
            peer.priest_actions.exorcist.as_mut().unwrap().fields.cast(
                &mut peer.runtime,
                &mut peer.skill_environment,
                &mut peer.objects,
                id,
            )?;
        }
        wrong.owner = Some(CASTER);
        wrong.identity[1] += 1;
        assert!(!peer.receive_priest_field(
            &wrong.message_with_additional_data(data).body,
            0,
            20
        )?);
        let l = src.objects.instances.last().unwrap();
        let r = peer.objects.instances.last().unwrap();
        assert_eq!(
            (l.position(), l.peer_id, l.hp, l.received_state),
            (r.position(), r.peer_id, r.hp, Some(2))
        );
        assert!(!l.remote && r.remote && l.hp.unwrap() > 0);
        assert_eq!(l.attached.len(), r.attached.len());
        for o in [l, r] {
            let flipped = o
                .attached
                .iter()
                .filter(|a| a.clock.flip_type == Some(3))
                .count();
            assert_eq!(
                flipped,
                match id {
                    39 => 4,
                    40 => 5,
                    _ => 0,
                }
            );
        }
    }
    assert!(peer.objects.take_messages().is_empty());
    Ok(())
}

/// 分类快照只供当前仍存活的压制符和玄武，已学技能和其他同系场地都不能单独开启。
#[test]
fn exorcist_field_target_kinds() -> Result<()> {
    let a = archive()?;
    for (id, needed) in [(39, true), (40, false), (69, true), (70, false)] {
        let mut p = player(&a, false)?;
        assert!(!p.needs_field_target_kinds());
        cast(&mut p, id, 0)?;
        assert_eq!(p.needs_field_target_kinds(), needed);
        p.objects.instances.last_mut().unwrap().dead = true;
        assert!(!p.needs_field_target_kinds());
    }
    Ok(())
}

/// 快捷键和 APC 的间距边界共用 S1。全部武器子类、离手和已在场的物件都读取相同的参数区。
#[test]
fn priest_field_weapons_and_spacing() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let ids = [39, 40, 69, 70];
    let default = EquipmentRules::load(&a)?
        .collect(&a, &Catalog::load_runtime(&a)?, 4, &[])?
        .weapon_index()?;
    let table = Arc::new(
        EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?.pvp_equalization()?,
    );
    for pvp in [false, true] {
        if pvp {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        let reference = ids.map(|id| {
            p.priest_actions.exorcist
                .as_ref()
                .unwrap()
                .fields
                .delivery(&p.runtime, &mut p.skill_environment, id)
                .unwrap()
                .bytes
        });
        assert_eq!(p.can_place_baekho(), Some(true));
        cast(&mut p, 70, 0)?;
        let start = p.objects.instances[0].position();
        let hp = p.objects.instances[0].hp;
        for kind in (0..5).chain([default]) {
            p.change_weapon(&a, &doc, kind)?;
            for away in [false, true] {
                p.runtime.resources.motions.setCarryWeapon(!away);
                for (id, data) in ids.into_iter().zip(&reference) {
                    let d = p.priest_actions.exorcist.as_ref().unwrap().fields.delivery(
                        &p.runtime,
                        &mut p.skill_environment,
                        id,
                    )?;
                    assert_eq!(&d.bytes, data);
                }
            }
            assert_eq!(
                (p.objects.instances[0].position(), p.objects.instances[0].hp),
                (start, hp)
            );
        }
        let radius =
            p.runtime.skills.skills[&70].static_data(1, Some(&mut p.skill_environment.modifier));
        for d in [0, radius, radius + 1] {
            p.objects.instances[0].motion.position[0] = (start[0] + d) as f32;
            assert_eq!(p.can_place_baekho(), Some(d > radius));
        }
        p.objects.reset_for_room();
        assert_eq!(p.can_place_baekho(), Some(true));
    }
    Ok(())
}

/// 房间投影先按成员表再按实际受体投影，未扫描到的同队人与敌人不可互换。
fn scan(
    p: &mut PlayerCharacter,
    now: i32,
    a: &mut AuraChanges,
    actors: &[AuraActor],
) -> Vec<(Identity, ChangeStatus)> {
    a.begin(actors);
    a.source(&p.runtime, 3);
    a.character(CASTER, &p.runtime);
    let mut nodes = p.objects.baekho_nodes(0).collect::<Vec<_>>();
    Node::order(&mut nodes);
    p.objects.connect_baekho(0, &nodes);
    p.objects.scan_object_auras(now, 0, actors, a);
    let mut rows = vec![];
    for o in &p.objects.instances {
        o.collect_hyunmoo_defense(&mut rows, a);
    }
    a.append_to(&mut rows);
    p.runtime.sync_baekho(a.has_installed(CASTER, 0x31), now);
    rows
}

/// 标记场内三种可能的受体。
fn actors(position: [i32; 3]) -> [AuraActor; 3] {
    [(CASTER, 0), ([0x111, 12], 0), (TARGET, 1)].map(|(identity, team)| AuraActor {
        identity,
        team,
        position,
        excluded: false,
    })
}

/// 进入、离开、耐久归零和对象退场都实际收回受体上的三行变化。
#[test]
fn oppression_receivers() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    cast(&mut p, 39, 0)?;
    let mut fields = AuraChanges::default();
    let mut points = actors(p.objects.instances[0].position());
    let rows = scan(&mut p, 0, &mut fields, &points);
    assert_eq!(
        rows.iter()
            .map(|(id, row)| (*id, row.kind, row.percent, row.value))
            .collect::<Vec<_>>(),
        [
            (TARGET, 11, true, -15.),
            (TARGET, 8, true, -7.),
            (TARGET, 33, false, 7.)
        ]
    );
    points[2].position[0] += 1000;
    assert_eq!(scan(&mut p, 249, &mut fields, &points).len(), 3);
    assert!(scan(&mut p, 250, &mut fields, &points).is_empty());
    points[2].position[0] -= 1000;
    assert_eq!(scan(&mut p, 500, &mut fields, &points).len(), 3);
    let o = &mut p.objects.instances[0];
    o.damage(o.hp.unwrap(), true, 500)?;
    p.objects.advance(501, p.runtime.position(), true)?;
    assert!(scan(&mut p, 501, &mut fields, &points).is_empty());
    for t in (510..3000).step_by(50) {
        p.objects.advance(t, p.runtime.position(), true)?;
    }
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 以项目发送顺序逐包送到第二个独立世界，所有 05h 和 15h 都走真实接收函数。
fn send(src: &mut PlayerCharacter, peer: &mut PlayerCharacter, now: i32) -> Result<Vec<u16>> {
    let mut wire = vec![];
    src.objects.publish_creations(0, &mut wire)?;
    wire.extend(src.objects.take_messages());
    let mut ids = vec![];
    for msg in wire {
        match msg.opcode {
            CREATE_PASSIVE_OBJECT => {
                let h = PassiveObjectHeader::decode(&msg.body)?;
                ids.push(h.index);
                if h.moving {
                    assert!(
                        peer.receive_baekho(&msg.body, 0, now)?,
                        "missing moving {} at {now}",
                        h.index
                    );
                    assert!(!peer.receive_baekho(&msg.body, 0, now)?);
                } else {
                    assert!(
                        peer.receive_priest_field(&msg.body, 0, now)?,
                        "missing stationary {} at {now}",
                        h.index
                    );
                }
            }
            SET_STATE => {
                peer.runtime.resources.now_ms = now;
                let state = SetStatePacket::decode_body(&msg.body)?;
                assert!(
                    peer.receive_object(
                        ObjectMessage::State(state.clone()),
                        0,
                        &empty_map(),
                        &mut None
                    )?,
                    "{state:?} at {now}"
                );
                if state.state != 1 {
                    assert!(!peer.receive_object(
                        ObjectMessage::State(state),
                        0,
                        &empty_map(),
                        &mut None
                    )?);
                }
            }
            _ => {}
        }
    }
    Ok(ids)
}

/// 落雷符产生的实际预警与子落雷都保留父物件，接收席无自主抽取。
#[test]
fn thunder_warning_and_bolt() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    cast(&mut src, 40, 0)?;
    cast(&mut peer, 40, 0)?;
    send(&mut src, &mut peer, 0)?;
    let points = actors(src.objects.instances[0].position());
    let mut fields = [AuraChanges::default(), AuraChanges::default()];
    let mut created = vec![];
    for now in (0..2200).step_by(20) {
        for (p, f) in [&mut src, &mut peer].into_iter().zip(&mut fields) {
            assert!(scan(p, now, f, &points).is_empty());
            p.objects.advance(now, p.runtime.position(), true)?;
        }
        created.extend(send(&mut src, &mut peer, now)?);
        if created.contains(&BOLT) {
            break;
        }
    }
    assert!(
        created.contains(&(warning::MAGIC_TARGET_WARNING as u16)) && created.contains(&BOLT),
        "{created:?}"
    );
    for p in [&src, &peer] {
        let o = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == u32::from(BOLT))
            .unwrap();
        assert_eq!(o.position()[..2], points[2].position[..2]);
        assert_eq!(
            o.attack.as_ref().unwrap().damage_bonus,
            p.runtime.skills.skills[&40].attack_percent(1, None) - 100
        );
    }
    assert!(peer.objects.take_messages().is_empty());
    Ok(())
}

/// 追踪阶段排除不可抓目标，STUCK 不触发抓取，真正命中后只扣被抓者的两项防御。
#[test]
fn hyunmoo_grab_and_release() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    cast(&mut p, 69, 0)?;
    let points = actors(p.objects.instances[0].position());
    let mut fields = AuraChanges::default();
    let mut target = HoldTarget {
        key: Key::Monster(TARGET),
        height: 80,
        hittable: false,
        grabbable: false,
        grabbable_without_flag: false,
    };
    p.objects
        .install_scene(CASTER, false, scene(points[2].position));
    p.objects.hold_targets = [target].into();
    for t in (0..1300).step_by(20) {
        p.objects.advance(t, p.runtime.position(), true)?;
    }
    assert_eq!(p.objects.instances[0].received_state, Some(3));
    let buffs = scan(&mut p, 1300, &mut fields, &points);
    assert_eq!(buffs.len(), 2);
    assert!(buffs.iter().all(|(id, c)| *id != TARGET && c.kind == 29));
    target.hittable = true;
    p.objects.hold_targets = [target].into();
    let mut now = 1300;
    while p.objects.instances[0].received_state != Some(4) && now < 3500 {
        p.objects.advance(now, p.runtime.position(), true)?;
        now += 20;
    }
    assert_eq!(p.objects.instances[0].received_state, Some(4));
    let o = &mut p.objects.instances[0];
    o.record_monster_hit(TARGET);
    o.hit_result(now, true)?;
    assert!(p.body_hold(TARGET).is_none());
    p.objects.instances[0].hit_result(now, false)?;
    assert!(p.body_hold(TARGET).is_some());
    let rows = scan(&mut p, now, &mut fields, &points);
    assert_eq!(
        rows.iter()
            .filter(|(id, c)| *id == TARGET && matches!(c.kind, 5 | 32) && c.value < 0.)
            .count(),
        2
    );
    p.objects
        .install_scene(CASTER, false, Arc::from(&scene(points[0].position)[..1]));
    for t in (now..now + 1800).step_by(20) {
        p.objects.advance(t, p.runtime.position(), true)?;
    }
    assert!(p.body_hold(TARGET).is_none());
    assert!(
        !scan(&mut p, now + 1800, &mut fields, &points)
            .iter()
            .any(|(id, _)| *id == TARGET)
    );
    Ok(())
}

/// 真实运动轴走完一次扑空和一次空中命中。两次落地后都须由原实例继续追敌，寿命到期才退场。
#[test]
fn hyunmoo_lands_and_attacks_again() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    for p in [&mut src, &mut peer] {
        p.objects
            .install_scene(CASTER, !p.runtime.controlling, scene([1000, 300, 0]));
        p.objects.hold_targets = [HoldTarget {
            key: Key::Monster(TARGET),
            height: 80,
            hittable: true,
            grabbable: true,
            grabbable_without_flag: true,
        }]
        .into();
        cast(p, 69, 0)?;
    }
    send(&mut src, &mut peer, 0)?;
    let first = &src.objects.instances[0];
    let id = first.id;
    let duration = first.additional.priest_field.as_ref().unwrap().duration;
    let mut sequence = vec![];
    let mut airborne = [false; 3];
    for now in (0..duration + 3000).step_by(10) {
        for p in [&mut src, &mut peer] {
            p.objects.advance(now, p.runtime.position(), true)?;
        }
        let Some(o) = src.objects.instances.first_mut().filter(|o| !o.dead) else {
            assert!(now >= duration, "玄武提前消失 {now}ms {sequence:?}");
            break;
        };
        assert_eq!(o.id, id);
        let state = o.received_state.unwrap();
        if sequence.last() != Some(&state) {
            sequence.push(state);
        }
        let attempts = sequence.iter().filter(|&&s| s == 4).count();
        if o.position()[2] > 0 {
            assert_eq!(o.attached.iter().filter(|layer| layer.ground).count(), 2);
            for layer in o.attached.iter().filter(|layer| layer.ground) {
                assert!(layer.clock.ignore_parent_direction && !layer.clock.detach_on_finish);
            }
            match (state, attempts) {
                (4, 1) => airborne[0] = true,
                (4, 2) if !o.attack_boxes().is_empty() => {
                    airborne[1] = true;
                    o.record_monster_hit(TARGET);
                    o.hit_result(now, false)?;
                }
                (6, _) => airborne[2] = true,
                _ => {}
            }
        }
        let expected = o.received_state;
        send(&mut src, &mut peer, now)?;
        let other = peer
            .objects
            .instances
            .first()
            .filter(|o| !o.dead)
            .with_context(|| format!("观察席玄武提前消失 {now}ms {sequence:?}"))?;
        assert_eq!(other.received_state, expected, "{now}ms {sequence:?}");
        if state == 7 {
            assert!(now >= duration);
        }
    }
    assert!(
        sequence.starts_with(&[2, 3, 4, 3, 4, 5, 6, 3, 4]),
        "{sequence:?}"
    );
    assert_eq!(airborne, [true; 3]);
    assert_eq!(sequence.last(), Some(&7));
    assert!(src.objects.instances.iter().all(|o| o.dead));
    Ok(())
}

/// 单只给予同队移动、跳跃及光附魔，第二只进场后撤下。两端按同一 05h 顺序生成一枚 PTL。
#[test]
fn baekho_ring_and_orb() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    for p in [&mut src, &mut peer] {
        cast(p, 70, 0)?;
    }
    send(&mut src, &mut peer, 0)?;
    let points = actors(src.objects.instances[0].position());
    let mut fields = [AuraChanges::default(), AuraChanges::default()];
    let mut created = vec![];
    for now in (0..6500).step_by(20) {
        if now == 1500 {
            for p in [&mut src, &mut peer] {
                p.runtime.resources.facing = MovementDirection::Left;
                cast(p, 70, now)?;
            }
            send(&mut src, &mut peer, now)?;
        }
        for (p, f) in [&mut src, &mut peer].into_iter().zip(&mut fields) {
            let rows = scan(p, now, f, &points);
            if now == 1480 {
                assert_eq!(rows.len(), 4);
                assert!(
                    rows.iter()
                        .all(|(id, c)| *id != TARGET && matches!(c.kind, 8 | 11))
                );
                assert!(p.runtime.has_baekho());
            }
            p.objects.advance(now, p.runtime.position(), true)?;
        }
        created.extend(send(&mut src, &mut peer, now)?);
        if created.contains(&ORB) {
            break;
        }
    }
    assert!(
        created.contains(&ORB),
        "no orb, states {:?}",
        src.objects
            .instances
            .iter()
            .map(|o| o.received_state)
            .collect::<Vec<_>>()
    );
    for p in [&src, &peer] {
        assert!(!p.runtime.has_baekho());
        let orb = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == u32::from(ORB))
            .unwrap();
        assert!(orb.particle.is_some() && orb.attack.is_some() && !orb.motion_emitters.is_empty());
    }
    Ok(())
}

/// 状态包不附带坐标，挣脱检查则使用同一空碰撞地图。
fn empty_map() -> CNRDMap {
    CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    }
}

/// 直接比较出手包和已经创建的实例，证明装备与附加的修改只作用于之后的施法。
#[test]
fn exorcist_field_modifiers() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    for (id, column, at) in [(39, 1, 6), (40, 1, 10), (69, 3, 22), (70, 2, 27)] {
        let fields = &p.priest_actions.exorcist.as_ref().unwrap().fields;
        let read =
            |e: &mut PlayerSkillEnvironment| fields.delivery(&p.runtime, e, id).unwrap().bytes;
        let first = read(&mut p.skill_environment);
        let modification = |amount| SkillModification {
            job: 4,
            skill: id,
            index: column,
            operation: 0,
            amount,
            source: SkillDataSource::LevelInfo,
            mode: 3,
        };
        p.skill_environment.modifier.slots[9]
            .equipment
            .push(modification(7));
        let second = read(&mut p.skill_environment);
        p.skill_environment.modifier.slots[9]
            .appendage
            .push(modification(3));
        let third = read(&mut p.skill_environment);
        assert_ne!(first[at..at + 2], second[at..at + 2], "skill {id}");
        assert_ne!(second[at..at + 2], third[at..at + 2], "skill {id}");
    }
    Ok(())
}

/// 6AACDD 以完整身份排除自身，6AB73D 面对不同控制席同号物件时也按 +44 执行松口分支。
#[test]
fn hyunmoo_concurrent_captors() {
    let mut room = HyunMooTargets::default();
    let own = [passive_network(0), 7];
    room.held.insert(TARGET, vec![own]);
    assert!(!room.releases_for_other(TARGET, own));
    for (slot, release) in [(6, true), (7, true), (8, false)] {
        room.held
            .insert(TARGET, vec![own, [passive_network(1), slot]]);
        assert_eq!(room.releases_for_other(TARGET, own), release);
    }
}

/// 玄武抓住角色后，受体自己的 21h 输入计数生效，场上其余式神不共享该次挣脱。
#[test]
fn hyunmoo_receiver_shake() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    let mut victim = player(&a, false)?;
    victim.runtime.network_identity = Some(TARGET);
    let mut actors = scene([900, 300, 0]).to_vec();
    actors[1].kind = Kind::Character(4);
    actors[1].key = Key::Character(TARGET);
    for p in [&mut src, &mut peer] {
        p.objects
            .install_scene(CASTER, !p.runtime.controlling, actors.clone().into());
        cast(p, 69, 0)?;
    }
    send(&mut src, &mut peer, 0)?;
    for (state, args) in [(3, vec![]), (4, vec![]), (5, vec![field::packed(TARGET)])] {
        src.objects.instances[0].request_priest_state(state, &args, 20)?;
        send(&mut src, &mut peer, 20)?;
    }
    let room = Arc::new(HyunMooTargets::default());
    for p in [&mut src, &mut peer] {
        p.objects.instances[0].update_hyunmoo_targets(&room, Some(&victim.runtime), &empty_map());
        assert!(!p.body_hold(TARGET).flatten().unwrap().shakeable);
        for t in (40..=1200).step_by(20) {
            p.objects.advance(t, p.runtime.position(), true)?;
        }
        let o = &p.objects.instances[0];
        assert!(
            o.attached
                .iter()
                .any(|a| a.path.to_ascii_lowercase().ends_with("hyunmoohold3.ani"))
        );
        assert_eq!(o.position()[1], victim.runtime.position()[1] + 1);
    }
    for n in 0..=3 {
        if n > 0 {
            victim.runtime.input_shake();
        }
        for p in [&mut src, &mut peer] {
            let o = &mut p.objects.instances[0];
            o.update_hyunmoo_targets(&room, Some(&victim.runtime), &empty_map());
            let Mode::HyunMoo(h) = &o.additional.priest_field.as_ref().unwrap().mode else {
                unreachable!()
            };
            assert_eq!(h.escape_count(), n / 3);
            let binding = p.body_hold(TARGET).unwrap().unwrap();
            assert!(binding.shakeable);
            victim.runtime.follow_suspension(Some(binding));
        }
    }
    Ok(())
}

/// 6A9C4E 只有控制席计算追踪轴，观察席接收全量或增量的 04h。拒绝相同对象号的其他席位。
#[test]
fn hyunmoo_native_motion() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    for p in [&mut src, &mut peer] {
        p.objects
            .install_scene(CASTER, !p.runtime.controlling, scene([1140, 300, 0]));
        p.objects.hold_targets = [HoldTarget {
            key: Key::Monster(TARGET),
            height: 80,
            hittable: true,
            grabbable: true,
            grabbable_without_flag: true,
        }]
        .into();
        cast(p, 69, 0)?;
    }
    send(&mut src, &mut peer, 0)?;
    let mut moved = false;
    for now in (0..2300).step_by(20) {
        for p in [&mut src, &mut peer] {
            p.objects.advance(now, p.runtime.position(), true)?;
        }
        send(&mut src, &mut peer, now)?;
        let mut messages = vec![];
        peer.objects
            .collect_native_motion(CASTER, [0, 0], 0, now, &mut messages);
        assert!(messages.is_empty());
        src.objects
            .collect_native_motion(CASTER, [0, 0], 0, now, &mut messages);
        for message in messages {
            let Some(ObjectMessage::Motion(m)) =
                ObjectMessage::decode(&message, [0, 0], CASTER, |id| {
                    peer.objects.native_motion(id)
                })?
            else {
                anyhow::bail!("missing motion")
            };
            assert_eq!(
                peer.objects.receive_native_motion(CASTER[1], 1, &m)?,
                Some(false)
            );
            assert_eq!(
                peer.objects.receive_native_motion(CASTER[1], 0, &m)?,
                Some(true)
            );
            assert_eq!(peer.objects.instances[0].motion.velocity, m.velocity);
            moved |= m.velocity[0] != 0.;
        }
        if moved {
            break;
        }
    }
    assert!(moved);
    Ok(())
}

/// 从玩家按下技能栏进入 10 或投符状态，接收端逐个消费真实 05h 和 15h，不补造施法阶段。
#[test]
fn field_shortcuts_and_peer_actions() -> Result<()> {
    let a = archive()?;
    for (id, object) in [(39, OPPRESSION), (40, THUNDER), (69, HYUNMOO), (70, BAEKHO)] {
        let mut src = player(&a, false)?;
        let mut peer = player(&a, true)?;
        for p in [&mut src, &mut peer] {
            p.runtime.physics.locally_controlled = p.runtime.controlling;
            let entries = &mut p.runtime.skill_input.entries;
            let idx = entries
                .iter()
                .position(|v| *v == Some(id))
                .context("missing field shortcut")?;
            entries.swap(0, idx);
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 73,
                    id: 3037,
                    additional: 99,
                    ..Default::default()
                });
            p.update(0, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        // 按 record_mp_consumption 核对扣蓝，施放结束时已有可能经过角色的恢复周期。
        let before = src.skill_environment.consumed_mp;
        let cost =
            src.runtime.skills.skills[&id].mp_cost(-1, Some(&mut src.skill_environment.owner()))?;
        let mut keys = crate::input::BindingInputContext::default();
        let mut created = false;
        for now in (10..=3800).step_by(20) {
            let bindings = &mut src.skill_environment.bindings;
            keys.primary.set_key(bindings.shortcuts[0], now == 10);
            let held = bindings.sample(&mut keys, &mut src.runtime, true);
            src.update(now, &held, None)?;
            peer.update(now, &Default::default(), None)?;
            let mut wire = vec![];
            src.apply_notifications(Some(&mut wire))?;
            src.objects.publish_creations(0, &mut wire)?;
            for msg in wire {
                match msg.opcode {
                    SET_STATE => {
                        let state = SetStatePacket::decode_body(&msg.body)?;
                        assert!(peer.receive_object(
                            ObjectMessage::State(state),
                            0,
                            &empty_map(),
                            &mut None
                        )?);
                    }
                    CREATE_PASSIVE_OBJECT => {
                        assert_eq!(PassiveObjectHeader::decode(&msg.body)?.index, object);
                        assert!(
                            peer.receive_priest_field(&msg.body, 0, now)?,
                            "rejected {id} at {now}"
                        );
                        assert!(!created);
                        created = true;
                    }
                    _ => {}
                }
            }
            if created
                && src.runtime.action.state == crate::character::state::CharacterState::Standing
            {
                break;
            }
        }
        assert!(
            created,
            "shortcut {id}, state {:?}",
            src.runtime.action.state
        );
        assert_eq!(
            src.skill_environment.consumed_mp - before,
            cost,
            "usage {id}"
        );
        assert_eq!(peer.objects.instances.len(), 1);
        assert_eq!(
            src.objects.instances[0].peer_id,
            peer.objects.instances[0].peer_id
        );
        assert_eq!(
            src.runtime.action.state,
            crate::character::state::CharacterState::Standing
        );
        assert!(peer.objects.take_messages().is_empty());
    }
    Ok(())
}

/// 第三只白虎的 S7 攻击增益保留到球，S4 至 S6 的长距离衰减按实际 PTL 速度换算到达毫秒。
#[test]
fn baekho_long_distance_decay() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    let s = &src.runtime.skills.skills[&70];
    let source = &src.priest_actions.exorcist.as_ref().unwrap().fields.sources.0[&BAEKHO];
    let velocity = source.particle.as_ref().unwrap().axes[0].first[0];
    let initial = source.sd.floats["bh init size rate"];
    let reduced = source.sd.floats["bh reduced size rate"];
    let [first, last] = [4, 5].map(|col| s.static_data(col, None) * 1000 / velocity);
    let base = s.attack_percent(3, None) * (100 + s.static_data(7, None)) / 100;
    let low = base * s.static_data(6, None) / 100;
    let segment = s.static_data(5, None) * 2;
    let mut fields = [AuraChanges::default(), AuraChanges::default()];
    for now in [0, 20, 40] {
        for p in [&mut src, &mut peer] {
            cast(p, 70, now)?;
            p.runtime.physics.axes[0].position += segment as f32;
        }
        send(&mut src, &mut peer, now)?;
    }
    let points = actors(src.objects.instances[0].position());
    for now in (60..7000).step_by(20) {
        for (p, f) in [&mut src, &mut peer].into_iter().zip(&mut fields) {
            scan(p, now, f, &points);
            p.objects.advance(now, p.runtime.position(), true)?;
        }
        if send(&mut src, &mut peer, now)?.contains(&ORB) {
            break;
        }
    }
    for p in [&mut src, &mut peer] {
        let orb = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.definition.index == u32::from(ORB))
            .context("missing third BaekHo orb")?;
        let start = orb.motion.spawn.at;
        for (ms, scale, percent) in [(first, initial, base), (last, reduced, low)] {
            orb.advance_baekho_orb(start + ms);
            assert_eq!(orb.body_scale(), scale);
            assert_eq!(orb.attack.as_ref().unwrap().damage_bonus, percent - 100);
            assert!(orb.attached.iter().all(|layer| layer.scale == scale));
        }
    }
    Ok(())
}

/// 两端均本机优先，同帧两个新节点可以先于或晚于另一席的创建通知到达。
#[test]
fn exorcist_simultaneous_baekho() -> Result<()> {
    let a = archive()?;
    for (delay, fourth) in [
        ([0, 0], false),
        ([60, 0], false),
        ([0, 60], false),
        ([40, 20], true),
        ([140, 0], true),
        ([0, 140], true),
        ([400, 0], true),
        ([0, 400], true),
    ] {
        replay_baekho(&a, delay, fourth)?;
    }
    Ok(())
}

/// 逐份交付两个席位的 05h、15h，发送方与接收方独立维护创建顺序和发射目标。
fn replay_baekho(a: &Archive, delay: [i32; 2], fourth: bool) -> Result<()> {
    trace_baekho(a, delay, fourth, None, 12000, false).map(|_| ())
}

/// 记录真实 05h、15h 与 17h 的时刻和身份。飞行时间直接来自本次 24021 的 PTL。
#[derive(Default)]
struct RelayTrace {
    wire: Vec<(i32, u8, dnf_protocol::nudp::PeerMessage)>,
    fired: Vec<(i32, i32, i32)>,
    shots: Vec<(i32, i32, i32)>,
    catches: Vec<(i32, i32, i32)>,
    waiting: Vec<(i32, i32, i32)>,
    bodies: Vec<Identity>,
    retired: Vec<Identity>,
}

/// second_x 只放两只；其余回放保留原三、四节点同帧及交错交付场景。死亡回放从同一时刻撤下两个控制者。
fn trace_baekho(
    a: &Archive,
    delay: [i32; 2],
    fourth: bool,
    second_x: Option<i32>,
    until: i32,
    death: bool,
) -> Result<RelayTrace> {
    trace_with_start(a, delay, fourth, second_x, until, death, false)
}

/// 观察席和发射席只改变控制权，共用完整的角色网络身份与场景。
fn relay_actor(a: &Archive, id: u16, remote: bool, x: i32) -> Result<PlayerCharacter> {
    let mut p = player(a, remote)?;
    p.runtime.network_identity = Some([0x111, id]);
    p.runtime.physics.axes[0].position = x as f32;
    let mut people = scene([x, 300, 0]).to_vec();
    people[0].key = Key::Character([0x111, id]);
    people[0].network = Some([0x111, id]);
    p.objects.install_scene([0x111, id], remote, people.into());
    Ok(p)
}

/// 同步第一批创建时场地为空，后续同席消息仍保持控制席发出的顺序。
fn trace_with_start(
    a: &Archive,
    delay: [i32; 2],
    fourth: bool,
    second_x: Option<i32>,
    until: i32,
    death: bool,
    together: bool,
) -> Result<RelayTrace> {
    let new_actor = |id, remote, x| relay_actor(a, id, remote, x);
    let mut a0 = new_actor(11, false, 800)?;
    let mut a1 = new_actor(11, true, 800)?;
    let mut b0 = new_actor(12, true, second_x.unwrap_or(1200))?;
    let mut b1 = new_actor(12, false, second_x.unwrap_or(1200))?;
    let mut fired = [0; 2];
    let mut received = [0; 2];
    let mut removed = 0;
    let mut trace = RelayTrace::default();
    let mut sync = |p: &mut PlayerCharacter,
                    q: &mut PlayerCharacter,
                    seat: u8,
                    now: i32|
     -> Result<()> {
        let mut wire = vec![];
        p.objects.publish_creations(seat, &mut wire)?;
        wire.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut wire)?;
        for msg in wire {
            trace.wire.push((now, seat, msg.clone()));
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let h = PassiveObjectHeader::decode(&msg.body)?;
                    if h.moving {
                        let orb = dnf_protocol::peer::PassiveObjectPacket::<
                            dnf_protocol::peer::ParticleMovement,
                        >::decode_particle(&msg.body)?;
                        assert_eq!(orb.index, ORB);
                        trace
                            .shots
                            .push((now, field::packed(orb.owner), orb.motion.life));
                        assert!(!q.receive_baekho(&msg.body, 1 - seat, now)?);
                        assert!(
                            q.receive_baekho(&msg.body, seat, now)?,
                            "missing orb seat {seat} t={now}"
                        );
                        assert!(!q.receive_baekho(&msg.body, seat, now)?);
                        received[usize::from(seat)] += 1;
                    } else {
                        assert_eq!(h.index, BAEKHO);
                        trace.bodies.push(h.identity);
                        assert!(
                            q.receive_priest_field(&msg.body, seat, now)?,
                            "creation seat {seat} t={now}"
                        );
                    }
                }
                SET_STATE => {
                    q.runtime.resources.now_ms = now;
                    let s = SetStatePacket::decode_body(&msg.body)?;
                    let mut accept = |s| {
                        q.receive_object(ObjectMessage::State(s), seat, &empty_map(), &mut None)
                    };
                    let source = field::packed([s.network_id, s.object_id]);
                    if let (5, [wait]) = (s.state, s.arguments.as_slice()) {
                        trace.waiting.push((now, source, *wait));
                    }
                    if s.state == 7 {
                        trace.catches.push((now, source, s.arguments[0]));
                        let mut forged = s.clone();
                        forged.arguments[0] += 1;
                        assert!(!accept(forged)?);
                    }
                    if s.state == 6 {
                        trace.fired.push((now, source, s.arguments[0]));
                        fired[usize::from(seat)] += 1;
                        for arguments in [
                            vec![],
                            vec![field::packed([s.network_id, s.object_id])],
                            vec![field::packed([0x111, 11])],
                            vec![s.arguments[0], 0],
                            vec![-1],
                        ] {
                            assert!(!accept(SetStatePacket {
                                arguments,
                                ..s.clone()
                            })?);
                        }
                    }
                    assert!(
                        accept(s.clone())?,
                        "state refused seat {seat} t={now} {s:?}"
                    );
                    if matches!(s.state, 6 | 7) {
                        assert!(!accept(s)?);
                    }
                }
                dnf_protocol::peer::DESTROY_OBJECT => {
                    let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                    let mut erase = |seat| {
                        q.receive_object(ObjectMessage::Destroy(id), seat, &empty_map(), &mut None)
                    };
                    assert!(!erase(1 - seat)?);
                    assert!(erase(seat)?, "17h {id:?} t={now}");
                    assert!(!erase(seat)?);
                    if trace.bodies.contains(&id) {
                        assert!(!trace.retired.contains(&id));
                        trace.retired.push(id);
                    }
                    removed += 1;
                }
                _ => {}
            }
        }
        Ok(())
    };
    for now in (0..until).step_by(20) {
        if now == 0 && !together || now == 5000 && (second_x.is_none() || together) {
            for p in [&mut a0, &mut a1] {
                if now > 0 && !together {
                    p.runtime.physics.axes[0].position = 400.;
                }
                cast(p, 70, now)?;
            }
        }
        if now == 5000 || fourth && now == 2000 {
            for p in [&mut b0, &mut b1] {
                if fourth && now == 5000 {
                    p.runtime.physics.axes[0].position = 1600.;
                }
                cast(p, 70, now)?;
            }
        }
        let deliver = |seat: usize| now < 5000 || now >= 5000 + delay[seat];
        if deliver(0) {
            sync(&mut a0, &mut a1, 0, now)?;
        }
        if deliver(1) {
            sync(&mut b1, &mut b0, 1, now)?;
        }
        for (p, q) in [(&mut a0, &mut b0), (&mut b1, &mut a1)] {
            let mut nodes = p
                .objects
                .baekho_nodes(0)
                .chain(q.objects.baekho_nodes(0))
                .collect::<Vec<_>>();
            Node::order(&mut nodes);
            p.objects.connect_baekho(0, &nodes);
            q.objects.connect_baekho(0, &nodes);
            p.objects
                .advance(now, p.runtime.position(), !death || now < 10000)?;
            q.objects
                .advance(now, q.runtime.position(), !death || now < 10000)?;
        }
        if deliver(0) {
            sync(&mut a0, &mut a1, 0, now)?;
        }
        if deliver(1) {
            sync(&mut b1, &mut b0, 1, now)?;
        }
    }
    if together && delay == [0, 0] {
        // 6A45ED 同龄时两个本机优先表的首只均回到自身，6A490F 排除自连。
        assert_eq!(fired, [0, 0]);
        return Ok(trace);
    }
    assert!(
        fired[0] > 1 && (!fourth || fired[1] > 0),
        "{delay:?} {fired:?}"
    );
    assert_eq!(fired, received);
    assert!(removed > 0);
    assert_eq!(trace.shots.len(), trace.fired.len());
    Ok(trace)
}

/// 观察者必须拒绝异队、退场、死亡和错域同号的白虎，重新加入合法名单后才能消费状态。
#[test]
fn exorcist_baekho_live_team() -> Result<()> {
    let a = archive()?;
    let mut src = player(&a, false)?;
    let mut peer = player(&a, true)?;
    for now in [0, 1500] {
        for p in [&mut src, &mut peer] {
            cast(p, 70, now)?;
        }
        send(&mut src, &mut peer, now)?;
    }
    for o in &mut peer.objects.instances {
        o.received_state = Some(5);
    }
    let [network_id, object_id] = peer.objects.instances[0].network_identity().unwrap();
    let dest = peer.objects.instances[1].network_identity().unwrap();
    let shot = SetStatePacket {
        network_id,
        object_id,
        state: 6,
        arguments: vec![field::packed(dest)],
    };
    for (team, state, dead, accepted) in [
        (1, 5, false, false),
        (0, 2, false, false),
        (0, 4, false, false),
        (0, 8, false, false),
        (0, 5, true, false),
        (0, 5, false, true),
    ] {
        peer.objects.instances[1].received_state = Some(state);
        peer.objects.instances[1].dead = dead;
        let mut nodes = peer.objects.baekho_nodes(team).collect::<Vec<_>>();
        Node::order(&mut nodes);
        peer.objects.connect_baekho(0, &nodes);
        let mut wrong = shot.clone();
        wrong.arguments[0] ^= 1 << 16;
        assert!(!peer.receive_object(ObjectMessage::State(wrong), 0, &empty_map(), &mut None)?);
        assert_eq!(
            peer.receive_object(
                ObjectMessage::State(shot.clone()),
                0,
                &empty_map(),
                &mut None
            )?,
            accepted
        );
    }
    Ok(())
}

/// 两席相距 240 和 800。每一发的目标、状态七时长、回传、等待与下一发均由当次 PTL 和 S10 推导。
#[test]
fn exorcist_baekho_flight_schedule() -> Result<()> {
    let a = archive()?;
    let mut actor = player(&a, false)?;
    let interval = actor.runtime.skills.skills[&70]
        .static_data(10, Some(&mut actor.skill_environment.modifier));
    for distance in [240, 800] {
        let t = trace_baekho(&a, [0, 0], false, Some(800 + distance), 12000, false)?;
        assert_eq!(
            t.fired.len(),
            t.catches.len(),
            "range={distance} {:?}",
            t.catches
        );
        assert!(!t.waiting.is_empty());
        let mut delays = t.waiting.iter();
        let first = field::packed(t.bodies[0]);
        for (i, &(at, src, dst)) in t.fired.iter().enumerate() {
            let (created, parent, life) = t.shots[i];
            let (received, recipient, duration) = t.catches[i];
            assert_eq!((created, parent, recipient, duration), (at, src, dst, life));
            assert!(received >= at && received <= at + 20);
            // 6A57EA → 6A574F 读取的是提交状态七的本地时钟，参数不扣减上一席已经过的帧。
            let arrive = (received + life + 19) / 20 * 20;
            let next = if dst == first {
                if arrive >= 12000 {
                    continue;
                }
                assert_eq!(delays.next(), Some(&(arrive, dst, interval)));
                (arrive + interval + 19) / 20 * 20
            } else {
                arrive
            };
            if next < 12000 {
                assert_eq!(
                    t.fired.get(i + 1),
                    Some(&(next, dst, src)),
                    "range={distance}, shot={i}"
                );
            }
        }
        assert_eq!(delays.next(), None);
        eprintln!(
            "distance={distance}, shots={:?}, catches={:?}, wait={:?}",
            t.shots, t.catches, t.waiting
        );
    }
    Ok(())
}

/// 既有同帧三只、四只白虎延长到自然消失；施法者死亡时也应保留唯一的控制席注销机会。
#[test]
fn exorcist_baekho_body_retirement() -> Result<()> {
    let a = archive()?;
    for (fourth, death) in [(false, false), (true, false), (false, true)] {
        let t = trace_baekho(
            &a,
            [0, 0],
            fourth,
            None,
            if death { 14000 } else { 38000 },
            death,
        )?;
        assert_eq!(t.bodies.len(), if fourth { 4 } else { 3 });
        assert_eq!(
            t.retired.len(),
            t.bodies.len(),
            "{:?} missing {:?}",
            t.bodies,
            t.retired
        );
        assert!(t.bodies.iter().all(|id| t.retired.contains(id)));
    }
    Ok(())
}

/// 不再扫描房间。只通过实际控制席的 05h 使目标在 3→5 时可连，5→8、17h 或换房时立即失效。
#[test]
fn exorcist_baekho_live_dispatch() -> Result<()> {
    let a = archive()?;
    let spawn = |owner: u16, seat: u8| -> Result<PlayerCharacter> {
        let mut src = player(&a, false)?;
        let mut q = player(&a, true)?;
        for p in [&mut src, &mut q] {
            let id = [0x111, owner];
            p.runtime.network_identity = Some(id);
            p.objects
                .install_scene(id, !p.runtime.controlling, scene([800, 300, 0]));
            cast(p, 70, 0)?;
        }
        let mut wire = vec![];
        src.objects.publish_creations(seat, &mut wire)?;
        assert!(q.receive_priest_field(&wire[0].body, seat, 0)?);
        Ok(q)
    };
    let submit =
        |p: &mut PlayerCharacter, id: Identity, seat: u8, state: u8, arguments: Vec<i32>| {
            p.receive_object(
                ObjectMessage::State(SetStatePacket {
                    network_id: id[0],
                    object_id: id[1],
                    state,
                    arguments,
                }),
                seat,
                &empty_map(),
                &mut None,
            )
        };
    for separate in [false, true] {
        for transition in [5, 8, 17, 0] {
            let mut source = spawn(11, 0)?;
            let mut other = spawn(12, 1)?;
            let from = source.objects.instances[0].network_identity().unwrap();
            let seat = u8::from(separate);
            if !separate {
                let mut origin = player(&a, false)?;
                cast(&mut origin, 70, 0)?;
                let mut sent = vec![];
                origin.objects.publish_creations(0, &mut sent)?;
                cast(&mut origin, 70, 1500)?;
                cast(&mut source, 70, 1500)?;
                send(&mut origin, &mut source, 1500)?;
            }
            let to = if separate {
                other.objects.instances[0].network_identity().unwrap()
            } else {
                source.objects.instances[1].network_identity().unwrap()
            };
            assert!(submit(&mut source, from, 0, 3, vec![0])?);
            assert!(submit(&mut source, from, 0, 5, vec![])?);
            let dest = if separate { &mut other } else { &mut source };
            assert!(submit(dest, to, seat, 3, vec![0])?);
            if transition != 5 {
                assert!(submit(dest, to, seat, 5, vec![])?);
            }
            let mut nodes = source.objects.baekho_nodes(0).collect::<Vec<_>>();
            if separate {
                nodes.extend(other.objects.baekho_nodes(0));
            }
            Node::order(&mut nodes);
            source.objects.connect_baekho(0, &nodes);
            other.objects.connect_baekho(0, &nodes);
            let dest = if separate { &mut other } else { &mut source };
            match transition {
                5 | 8 => assert!(submit(dest, to, seat, transition, vec![])?),
                17 => assert!(dest.receive_object(
                    ObjectMessage::Destroy(to),
                    seat,
                    &empty_map(),
                    &mut None
                )?),
                _ if separate => dest.objects.reset_for_room(),
                _ => {
                    dest.objects.instances.remove(1);
                }
            }
            assert_eq!(
                submit(&mut source, from, 0, 6, vec![field::packed(to)])?,
                transition == 5,
                "separate={separate} transition={transition}"
            );
        }
    }
    Ok(())
}

/// 单只处于光环状态的白虎退场时，延后控制席注销或在到达前过门。动画播放完不能替观察席注销。
#[test]
fn exorcist_baekho_late_removal() -> Result<()> {
    let a = archive()?;
    for leave_room in [false, true] {
        let mut src = player(&a, false)?;
        let mut peer = player(&a, true)?;
        cast(&mut src, 70, 0)?;
        cast(&mut peer, 70, 0)?;
        assert_eq!(send(&mut src, &mut peer, 0)?, [BAEKHO]);
        let id = peer.objects.instances[0].network_identity().unwrap();
        let mut removal = vec![];
        let mut stop = None;
        for now in (0..5000).step_by(20) {
            let alive = src.objects.instances[0].received_state != Some(4);
            for p in [&mut src, &mut peer] {
                p.objects.advance(now, p.runtime.position(), alive)?;
            }
            send(&mut src, &mut peer, now)?;
            src.objects.publish_removals(&mut removal)?;
            if !removal.is_empty() {
                stop = Some(now);
                break;
            }
        }
        let end = stop.context("missing controller 17h")?;
        assert_eq!(removal.len(), 1);
        assert_eq!(removal[0].opcode, dnf_protocol::peer::DESTROY_OBJECT);
        let packet = dnf_protocol::peer::DestroyObjectPacket::decode_body(&removal[0].body)?;
        assert_eq!(packet.0, id);
        for now in (end..end + 400).step_by(20) {
            peer.objects.advance(now, peer.runtime.position(), false)?;
            assert_eq!(peer.objects.baekho_nodes(0).count(), 0);
            let waiting = &peer.objects.instances[0];
            assert_eq!(waiting.network_identity(), Some(id));
            assert!(!waiting.dead && !waiting.damage_box_enabled);
            assert_eq!(waiting.received_state, Some(8));
        }
        assert!(
            peer.objects.instances[0]
                .animation
                .as_ref()
                .unwrap()
                .finished
        );
        let mut echo = vec![];
        peer.objects.publish_removals(&mut echo)?;
        assert!(echo.is_empty());
        if leave_room {
            peer.objects.reset_for_room();
        }
        let mut receive = |seat| {
            peer.receive_object(
                ObjectMessage::Destroy(packet.0),
                seat,
                &empty_map(),
                &mut None,
            )
        };
        assert!(!receive(1)?);
        assert_eq!(receive(0)?, !leave_room);
        assert!(!receive(0)?);
        peer.objects.publish_removals(&mut echo)?;
        assert!(echo.is_empty());
    }
    Ok(())
}

/// 控制端保留扫描时生成的次序，但每次选取都要沿 +8C8 检查实际阶段，不能跳过刚转入 5 的第二只。
#[test]
fn exorcist_baekho_controller_lookup() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    for now in [0, 1500, 3000] {
        cast(&mut p, 70, now)?;
    }
    p.objects.publish_creations(0, &mut Vec::new())?;
    let mut ids = vec![];
    for (index, o) in p.objects.instances.iter_mut().enumerate() {
        ids.push(field::packed(o.network_identity().unwrap()));
        o.request_priest_state(3, &[0], 4000)?;
        if index != 1 {
            o.request_priest_state(5, &[], 4500)?;
        }
    }
    let mut nodes = p.objects.baekho_nodes(0).collect::<Vec<_>>();
    Node::order(&mut nodes);
    p.objects.connect_baekho(0, &nodes);
    for (change, expected) in [(None, 2), (Some(5), 1), (Some(8), 2)] {
        if let Some(state) = change {
            p.objects.instances[1].request_priest_state(state, &[], 4600)?;
        }
        for candidate in 0..3 {
            assert_eq!(
                p.objects.instances[0].accepts_priest_field_state(6, &[ids[candidate]]),
                Some(candidate == expected)
            );
        }
    }
    p.objects.instances[0].request_priest_state(6, &[ids[2]], 4620)?;
    assert_eq!(p.objects.instances[0].received_state, Some(6));
    Ok(())
}

/// 先让首只在另一只切换时设定等待。发射后移除来源，接球者只能在原定到达时转回光环。
#[test]
fn exorcist_baekho_in_flight_exit() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, false)?;
    for (x, now) in [(800., 0), (1040., 1500)] {
        p.runtime.physics.axes[0].position = x;
        cast(&mut p, 70, now)?;
    }
    p.objects.publish_creations(0, &mut Vec::new())?;
    p.objects.instances[0].request_priest_state(3, &[0], 2000)?;
    p.objects.instances[0].request_priest_state(5, &[], 2450)?;
    // 目标于设定初始等待的这一帧进入切换阶段，避免起手动画自动结束后再次提交 5。
    p.objects.instances[1].request_priest_state(3, &[0], 2500)?;
    let initial = p.objects.instances[0]
        .additional
        .priest_field
        .as_ref()
        .unwrap()
        .res
        .sd
        .int("bh init delay")?;
    let link = |p: &mut PlayerCharacter| {
        let mut nodes = p.objects.baekho_nodes(0).collect::<Vec<_>>();
        Node::order(&mut nodes);
        p.objects.connect_baekho(0, &nodes);
    };
    link(&mut p);
    p.objects.advance(2500, p.runtime.position(), true)?;
    assert_eq!(p.objects.instances[1].received_state, Some(3));
    let fire = 2500 + initial;
    p.objects.instances[1].request_priest_state(5, &[], fire - 1)?;
    p.objects.advance(fire - 1, p.runtime.position(), true)?;
    assert_eq!(p.objects.instances[0].received_state, Some(5));
    p.objects.advance(fire, p.runtime.position(), true)?;
    assert_eq!(p.objects.instances[0].received_state, Some(6));
    assert_eq!(p.objects.instances[1].received_state, Some(7));
    let mut wire = vec![];
    p.objects.publish_creations(0, &mut wire)?;
    let orb = wire
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing orb")?;
    let flight=dnf_protocol::peer::PassiveObjectPacket::<dnf_protocol::peer::ParticleMovement>::decode_particle(&orb.body)?;
    let arrive = fire + flight.motion.life;
    assert!(flight.motion.life > 1);
    p.objects.instances[0].request_priest_state(8, &[], fire + 1)?;
    link(&mut p);
    p.objects.advance(arrive - 1, p.runtime.position(), true)?;
    assert_eq!(p.objects.instances[1].received_state, Some(7));
    p.objects.advance(arrive, p.runtime.position(), true)?;
    assert_eq!(p.objects.instances[1].received_state, Some(3));
    Ok(())
}

/// 同席两只，较新的第二只把球传回第一只。角色和物件在同一帧各推进一次时，收集顺序必须保留。
#[test]
fn exorcist_baekho_collected_order() -> Result<()> {
    let a = archive()?;
    let mut owner = player(&a, false)?;
    let mut peer = player(&a, true)?;
    for (x, now) in [(800., 0), (1040., 1500)] {
        for p in [&mut owner, &mut peer] {
            p.runtime.physics.axes[0].position = x;
            cast(p, 70, now)?;
        }
        send(&mut owner, &mut peer, now)?;
    }
    for o in &mut owner.objects.instances {
        o.request_priest_state(3, &[0], 2200)?;
        o.request_priest_state(5, &[], 2600)?;
    }
    send(&mut owner, &mut peer, 2600)?;
    for p in [&mut owner, &mut peer] {
        let mut nodes = p.objects.baekho_nodes(0).collect::<Vec<_>>();
        Node::order(&mut nodes);
        p.objects.connect_baekho(0, &nodes);
    }
    let first = owner.objects.instances[0].network_identity().unwrap();
    owner.objects.instances[1].request_priest_state(6, &[field::packed(first)], 3000)?;
    owner.objects.collect_outputs();
    owner
        .objects
        .advance(3000, owner.runtime.position(), true)?;
    let mut wire = vec![];
    owner.objects.publish_creations(0, &mut wire)?;
    let mut states = vec![];
    for message in &wire {
        if message.opcode == SET_STATE {
            states.push(SetStatePacket::decode_body(&message.body)?.state);
        }
    }
    assert_eq!(states, [6, 7]);
    assert_eq!(wire.last().unwrap().opcode, CREATE_PASSIVE_OBJECT);
    peer.runtime.resources.now_ms = 3000;
    for m in wire {
        if m.opcode == SET_STATE {
            let s = SetStatePacket::decode_body(&m.body)?;
            assert!(peer.receive_object(ObjectMessage::State(s), 0, &empty_map(), &mut None)?);
        } else {
            assert!(peer.receive_baekho(&m.body, 0, 3000)?);
        }
    }
    assert!(owner.objects.take_messages().is_empty());
    Ok(())
}

/// 首次互放时目标的本地朝向可能已经被它自己的状态六改变。两边的 15h 均须完整验证并只消费一次。
#[test]
fn exorcist_baekho_cross_fire() -> Result<()> {
    let a = archive()?;
    for x in [1040, 560] {
        for lag in [0, 20, 60] {
            let trace = trace_with_start(&a, [lag, lag], false, Some(x), 12000, false, true)?;
            if lag > 0 {
                assert_eq!(
                    trace
                        .shots
                        .iter()
                        .filter(|s| s.0 == trace.shots[0].0)
                        .count(),
                    2
                );
                assert_eq!(trace.shots.len(), trace.fired.len());
                assert!(!trace.catches.is_empty());
            }
        }
    }
    Ok(())
}

/// 第三席重放两控制席的原始消息。每席分别有序，目标的接收通知可先于来源发射到达。
#[test]
fn exorcist_baekho_third_seat() -> Result<()> {
    let a = archive()?;
    let trace = trace_baekho(&a, [0, 0], false, Some(1040), 12000, false)?;
    let first = trace.fired[0].0;
    for lag in [0, 60, 140, 400] {
        let mut ca = relay_actor(&a, 11, true, 800)?;
        let mut cb = relay_actor(&a, 12, true, 1040)?;
        let mut catches = 0;
        for t in (0..12000 + lag).step_by(20) {
            if t == 0 {
                cast(&mut ca, 70, t)?;
            }
            if t == 5000 {
                cast(&mut cb, 70, t)?;
            }
            for (at, seat, msg) in &trace.wire {
                if t != *at + if *at >= first && *seat == 0 { lag } else { 0 } {
                    continue;
                }
                let q = if *seat == 0 { &mut ca } else { &mut cb };
                q.runtime.resources.now_ms = t;
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        if h.moving {
                            assert!(q.receive_baekho(&msg.body, *seat, t)?);
                        } else {
                            assert!(q.receive_priest_field(&msg.body, *seat, t)?);
                        }
                    }
                    SET_STATE => {
                        let st = SetStatePacket::decode_body(&msg.body)?;
                        let mut deliver = |s| {
                            q.receive_object(
                                ObjectMessage::State(s),
                                *seat,
                                &empty_map(),
                                &mut None,
                            )
                        };
                        if st.state == 7 {
                            let mut bad = st.clone();
                            bad.arguments[0] += 1;
                            assert!(!deliver(bad)?);
                            catches += 1;
                        }
                        assert!(deliver(st.clone())?, "lag={lag} t={t} {st:?}");
                        if matches!(st.state, 6 | 7) {
                            assert!(!deliver(st)?);
                        }
                    }
                    dnf_protocol::peer::DESTROY_OBJECT => {
                        let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert!(q.receive_object(
                            ObjectMessage::Destroy(id),
                            *seat,
                            &empty_map(),
                            &mut None
                        )?);
                    }
                    _ => {}
                }
            }
            let mut nodes = ca
                .objects
                .baekho_nodes(0)
                .chain(cb.objects.baekho_nodes(0))
                .collect::<Vec<_>>();
            Node::order(&mut nodes);
            for p in [&mut ca, &mut cb] {
                p.objects.connect_baekho(0, &nodes);
                p.objects.advance(t, p.runtime.position(), true)?;
            }
        }
        assert_eq!(catches, trace.catches.len());
    }
    Ok(())
}

/// 在第三只进入或退出连线后立即发射。拒绝另一人数的原始攻击参数，重扫与不重扫必须一致。
#[test]
fn exorcist_baekho_live_count() -> Result<()> {
    let a = archive()?;
    let mut prior = None;
    for (rescan, retire) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut owner = player(&a, false)?;
        let mut peer = player(&a, true)?;
        for (x, now) in [(800., 0), (1040., 5000), (1280., 10000)] {
            for p in [&mut owner, &mut peer] {
                p.runtime.physics.axes[0].position = x;
                cast(p, 70, now)?;
            }
            send(&mut owner, &mut peer, now)?;
        }
        for o in &mut owner.objects.instances[..2] {
            o.request_priest_state(3, &[0], 10200)?;
            o.request_priest_state(5, &[], 10600)?;
        }
        if retire {
            owner.objects.instances[2].request_priest_state(3, &[0], 10600)?;
        }
        send(&mut owner, &mut peer, 10600)?;
        let scan = |p: &mut PlayerCharacter| {
            let mut nodes = p.objects.baekho_nodes(0).collect::<Vec<_>>();
            Node::order(&mut nodes);
            p.objects.connect_baekho(0, &nodes);
        };
        scan(&mut peer);
        if retire {
            owner.objects.instances[2].request_priest_state(8, &[], 10620)?;
        } else {
            owner.objects.instances[2].request_priest_state(3, &[0], 10620)?;
        }
        owner.objects.collect_outputs();
        scan(&mut owner);
        let second = owner.objects.instances[1].network_identity().unwrap();
        owner.objects.instances[0].request_priest_state(6, &[field::packed(second)], 10640)?;
        owner.objects.collect_outputs();
        owner
            .objects
            .advance(10640, owner.runtime.position(), true)?;
        let mut wire = vec![];
        owner.objects.publish_creations(0, &mut wire)?;
        wire.extend(owner.objects.take_messages());
        peer.runtime.resources.now_ms = 10640;
        let mut got = 0;
        for m in wire {
            if m.opcode == SET_STATE {
                let s = SetStatePacket::decode_body(&m.body)?;
                let st = s.state;
                assert!(peer.receive_object(
                    ObjectMessage::State(s),
                    0,
                    &empty_map(),
                    &mut None
                )?);
                if rescan && matches!(st, 3 | 8) {
                    scan(&mut peer);
                }
            } else if m.opcode == CREATE_PASSIVE_OBJECT {
                let pkt = dnf_protocol::peer::PassiveObjectPacket::<
                    dnf_protocol::peer::ParticleMovement,
                >::decode_particle(&m.body)?;
                let mut malformed = pkt.clone();
                malformed.parameter += 1;
                assert!(!peer.receive_baekho(&malformed.encode_particle()?, 0, 10640)?);
                if let Some(other) = prior {
                    assert_ne!(other, pkt.parameter);
                    malformed.parameter = other;
                    assert!(!peer.receive_baekho(&malformed.encode_particle()?, 0, 10640)?);
                }
                prior = Some(pkt.parameter);
                assert!(peer.receive_baekho(&m.body, 0, 10640)?);
                got += 1;
            }
        }
        assert_eq!(got, 1);
    }
    Ok(())
}
