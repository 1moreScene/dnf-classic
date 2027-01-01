//! 按 6D9650 原始字节、角色 05/1A、真实 OBJ 及两席 15 消息验证气功师的三种远程技能。
use super::*;
use crate::{
    character::{
        input::LogicalKey,
        state::{CastingPhase, PauseKind},
    },
    jobs::fighter::FighterState,
};
use dnf_protocol::peer::{DestroyObjectPacket, ObjectMessage};

/// 角色和观察端都装同一份原始技能表。控制权与对象注册交由正式场景入口。
fn nen(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [300., 220., 0.], 0, 0, 60, 1)?;
    p.runtime.resources.facing = MovementDirection::Right;
    p.runtime.network_identity = Some([0x111, 7]);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.objects.install_scene([0x111, 7], remote, [].into());
    p.install_skills(a, &[[12, 1], [15, 1], [16, 1], [78, 1], [90, 1]])?;
    p.runtime.resources.attributes.cast_speed = 1000;
    p.particles.quality = 2;
    Ok(p)
}
/// 读取实际游戏使用的资源包。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 定点物件的 05、17 不检查人物移动，仍经正式玩家入口验证席位、双标识及控制权。
fn receive_object(p: &mut PlayerCharacter, msg: ObjectMessage, seat: u8) -> Result<bool> {
    let map = crate::world::CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    p.receive_object(msg, seat, &map, &mut None)
}

/// 所有已发布的物件各有一次 17。注销后重放同一份销毁不应再次命中物件。
fn retire(p: &mut PlayerCharacter, q: &mut PlayerCharacter, count: usize) -> Result<()> {
    let mut outgoing = vec![];
    p.objects.publish_removals(&mut outgoing)?;
    p.objects.publish_removals(&mut outgoing)?;
    assert_eq!(outgoing.len(), count);
    for msg in outgoing {
        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
        assert!(!receive_object(q, ObjectMessage::Destroy(id), 1)?);
        assert!(receive_object(q, ObjectMessage::Destroy(id), 0)?);
        assert!(!receive_object(q, ObjectMessage::Destroy(id), 0)?);
    }
    assert!(q.objects.instances.iter().all(|o| o.dead));
    Ok(())
}

/// 逐个比较原 EXE 形成的 21 个字节。35 与 78 的运算顺序和 100% 临界值都须相同。
#[test]
fn fighter_nen_attack_charge_original() -> Result<()> {
    let a = archive()?;
    let mut p = nen(&a, false)?;
    let doc: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../../../docs/pvf-script/evidence/nen-attack.json"
    ))?;
    let rows = doc["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 36);
    for row in rows {
        let n = |key: &str| row[key].as_u64().unwrap() as u8;
        p.install_skills(
            &a,
            &[[12, n("rank")], [78, n("charge")], [35, n("passive")]],
        )?;
        let amount = n("amount").min(100);
        let (_, packet) = p.profession.fighter().unwrap().projectiles.charged_packet(
            &p.runtime,
            &mut p.skill_environment.modifier,
            [93, 0, 63],
            true,
            amount,
        )?;
        assert_eq!(packet.parameter, row["parameter"], "{row}");
        assert_eq!(packet.motion.life, row["life"], "{row}");
        assert_eq!(packet.motion.first[0][0], row["speed"], "{row}");
        assert_eq!(serde_json::json!(packet.data), row["bytes"], "{row}");
    }
    Ok(())
}

/// 六种武器快照同时验证施法倍率、魔法技能消耗及固定与武器百分比两种攻击来源。
#[test]
fn fighter_nen_attack_weapons() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::equipment::Catalog;
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    for (id, kind, mp, cool) in [
        (0, 0, 1.15f32, 1.05f32),
        (29001, 0, 1.15, 1.05),
        (29300, 1, 0.9, 1.),
        (29600, 2, 1., 1.),
        (30200, 3, 0.95, 1.),
        (29900, 5, 1., 1.),
    ] {
        let worn = (id != 0).then_some(EquippedItem {
            id,
            slot: 9,
            durability: 1,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let equip = rules.collect(&a, &catalog, 1, worn.as_slice())?;
        let mut p = PlayerCharacter::load_job(&a, 1, [300., 220., 0.], kind, 0, 60, 1)?;
        p.install_skills(&a, &[[12, 1], [78, 1], [15, 1], [16, 1], [90, 1]])?;
        p.runtime.controlling = true;
        p.runtime.network_identity = Some([0x111, 7]);
        p.objects.install_scene([0x111, 7], false, [].into());
        equip.install_modifiers(&mut p.skill_environment.modifier);
        equip.install_attacks(&mut p.runtime.resources);
        equip.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
        equip.apply(&mut p.runtime.attributes)?;
        p.refresh_attributes()?;
        let speed = p.runtime.resources.attributes.cast_speed;
        for (skill, cost, time) in [
            (12, 8., 1000.),
            (78, 10., 6000.),
            (15, 46., 15000.),
            (16, 67., 20000.),
            (90, 180., 45000.),
        ] {
            let value = &p.runtime.skills.skills[&skill];
            let mut owner = p.skill_environment.owner();
            // 90 的 SKL 没有 [weapon effect type]，技能职业为魔法也不取武器 MP 和冷却倍率。
            let (mp, cool) = if skill == 90 { (1., 1.) } else { (mp, cool) };
            assert_eq!(
                value.mp_cost(1, Some(&mut owner))?,
                (cost * f64::from(mp)) as i32,
                "MP {id}/{skill}"
            );
            assert_eq!(
                value.cool_time(1, Some(&mut owner))?,
                (time * f64::from(cool)) as i32,
                "CD {id}/{skill}"
            );
        }
        for (skill, args) in [
            (12, [0, 0, 12, 250, 500, 1, 4, 0]),
            (15, [0, 0, 15, 700, 800, 2, 4, 4]),
            (16, [0, 0, 16, 700, 1500, 1, 4, 0]),
        ] {
            cast(&mut p, &args)?;
            assert_eq!(p.runtime.movement.animation_rate, speed);
            cast(&mut p, if skill == 12 { &[1, 100] } else { &[1] })?;
            assert_eq!(
                p.runtime.movement.animation_rate,
                if skill == 15 { speed } else { 1000 }
            );
            let o = p.objects.instances.last().unwrap();
            let atk = o.attack.as_ref().unwrap();
            assert!(o.inherited_attack.is_some() && atk.weapon_damage_apply);
            assert_eq!(atk.attack_type, 1);
            assert_eq!(
                atk.hit_wav,
                match skill {
                    12 => "NEN_HIT",
                    15 => "ARCTICF_HIT",
                    _ => "ASTORM_HIT_LIGHT",
                }
            );
            cast(&mut p, &[])?;
        }
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::LightningDragon),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        assert_eq!(p.runtime.movement.animation_rate, speed);
        for now in (0..1600).step_by(30) {
            p.update(now, &Default::default(), None)?;
            if p.lightning_dragon_position().is_some() {
                break;
            }
        }
        let head = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 21041)
            .unwrap();
        let atk = head.attack.as_ref().unwrap();
        assert!(!atk.weapon_damage_apply);
        assert_eq!(atk.hit_wav, "ASTORM_HIT_LIGHT");
        assert!(atk.damage > 0.);
    }
    Ok(())
}

/// 1A 到达后观察端同样锁定施法、显示满蓄，但永远不自行发射。
#[test]
fn fighter_nen_attack_peer_charge() -> Result<()> {
    let a = archive()?;
    for right in [false, true] {
        let mut p = nen(&a, false)?;
        let mut q = nen(&a, true)?;
        for player in [&mut p, &mut q] {
            player.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            cast(player, &[0, 0, 12, 250, 500, 1, 4, 0])?;
        }
        let f = &mut p.profession.fighter_mut().unwrap().projectiles.nen;
        assert!(f.begin_charge(
            &mut p.runtime,
            &mut p.effects,
            &mut p.skill_environment.modifier
        )?);
        let notice = p.take_nen_effect().unwrap();
        assert!(p.take_nen_effect().is_none());
        assert!(q.receive_nen_effect(notice)?);
        assert!(!q.receive_nen_effect(notice)?);
        q.runtime.resources.now_ms = 700;
        q.advance_nen_attack(&Default::default(), None)?;
        assert_eq!(q.skill_hold(12).unwrap().progress, 1.);
        assert!(
            q.effects
                .animations
                .iter()
                .any(|l| l.attached && l.path.ends_with("fullcharge.ani"))
        );
        for player in [&mut p, &mut q] {
            cast(player, &[1, 117])?;
        }
        assert!(q.objects.instances.is_empty());
        let mut messages = Vec::new();
        p.objects.publish_creations(0, &mut messages)?;
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&messages[0].body)?;
        assert_eq!(
            packet.motion.position,
            [if right { 297 } else { 303 }, 220, 63]
        );
        assert_eq!(packet.data[0], 100);
        let mut invalid = packet.clone();
        invalid.data[0] = 101;
        assert!(!q.receive_fighter_moving(invalid, 0)?);
        let mut replay = packet.clone();
        replay.identity[1] += 1;
        assert!(q.receive_fighter_moving(packet, 0)?);
        assert!(!q.receive_fighter_moving(replay, 0)?);
        for player in [&mut p, &mut q] {
            let o = &mut player.objects.instances[0];
            assert_eq!(o.received_state, Some(4));
            assert_eq!(o.piercing_power, Some(100));
            let atk = o.attack.as_ref().unwrap();
            assert_eq!((atk.damage_bonus, atk.damage), (200, 20.));
            assert_eq!(atk.active_status[0].parameters, [46]);
            o.contact_effect(
                CollisionBox::from_bounds([300, 220, 50, 10, 10, 20]),
                ContactTarget {
                    position: [305, 225, 0],
                    height: 120,
                    identity: None,
                },
                player.runtime.resources.now_ms,
            )?;
            assert_eq!(o.received_state, Some(4));
            assert!(o.particle.is_some());
        }
        for now in [10, 250, 490, 730, 880, 920] {
            p.objects.advance(now, p.runtime.position(), true)?;
        }
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 快捷栏或原下前技能指令发动。中途松开、满蓄后继续等待和全停顿使用同一时钟。
#[test]
fn fighter_nen_attack_trigger() -> Result<()> {
    let a = archive()?;
    for by_command in [false, true] {
        let mut p = nen(&a, false)?;
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries.iter().position(|&v| v == Some(12)).unwrap();
        entries.swap(0, slot);
        let mut input = crate::input::BindingInputContext::default();
        let bind = |id: LogicalKey| p.skill_environment.bindings.keys[&(id as i32)].key;
        let keys = if by_command {
            vec![
                bind(LogicalKey::Down),
                bind(LogicalKey::Right),
                bind(LogicalKey::Skill),
            ]
        } else {
            vec![p.skill_environment.bindings.shortcuts[0]]
        };
        let mut tick = |p: &mut PlayerCharacter, at: i32, active: Option<i32>| -> Result<()> {
            for &key in &keys {
                input.primary.set_key(key, Some(key) == active);
            }
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(at, &held, None)?;
            p.apply_local_notifications()
        };
        tick(&mut p, 0, None)?;
        for (i, &key) in keys.iter().enumerate() {
            tick(&mut p, 20 * (i + 1) as i32, Some(key))?;
        }
        assert_eq!(
            p.runtime.casting.map(|c| c.skill),
            Some(12),
            "command {by_command}"
        );
        let key = keys.last().copied();
        tick(&mut p, 400, key)?;
        assert!(p.skill_hold(12).unwrap().active, "command {by_command}");
        let nen = &mut p.profession.fighter_mut().unwrap().projectiles.nen;
        p.runtime.movement.pause_kind = PauseKind::Full;
        nen.advance_charge(&mut p.runtime, &mut p.effects, false)?;
        p.runtime.movement.pause_kind = PauseKind::None;
        let release = if by_command { 1200 } else { 750 };
        tick(&mut p, release, key)?;
        assert_eq!(
            p.runtime.casting.map(|c| c.phase),
            Some(CastingPhase::Preparing)
        );
        tick(&mut p, release + 1, None)?;
        assert_eq!(
            p.runtime.casting.map(|c| c.phase),
            Some(CastingPhase::Casting)
        );
        assert_eq!(p.objects.instances.len(), usize::from(by_command));
        tick(&mut p, release + 181, None)?;
        assert_eq!(p.objects.instances.len(), 1);
        assert_eq!(
            p.objects.instances[0].received_state,
            Some(if by_command { 4 } else { 2 })
        );
    }
    Ok(())
}

/// 对比 21005、21006 的创建方向、附层、感电末击、伪造数据防护和打断清理。
#[test]
fn fighter_nen_attack_fields() -> Result<()> {
    let a = archive()?;
    for id in [15, 16] {
        let mut p = nen(&a, false)?;
        let mut q = nen(&a, true)?;
        for player in [&mut p, &mut q] {
            cast(
                player,
                if id == 15 {
                    &[0, 0, 15, 700, 800, 2, 4, 4]
                } else {
                    &[0, 0, 16, 700, 1500, 1, 4, 0]
                },
            )?;
            cast(player, &[1])?;
        }
        let mut msgs = vec![];
        p.objects.publish_creations(0, &mut msgs)?;
        assert_eq!(msgs.len(), 1);
        assert!(!q.receive_nen_object(&msgs[0].body, 1)?);
        let (mut extra, data) = StationaryObjectPacket::decode_fixed_data(&msgs[0].body, [u16::MAX, 0])?;
        assert_eq!(data.len(), if id == 15 { 0 } else { 10 });
        if id == 16 {
            let mut corrupt = data.to_vec();
            corrupt[0] ^= 1;
            assert!(!q.receive_nen_object(&extra.message_with_additional_data(&corrupt).body, 0)?);
        }
        assert!(q.receive_nen_object(&msgs[0].body, 0)?);
        assert!(!q.receive_nen_object(&msgs[0].body, 0)?);
        extra.identity[1] += 1;
        assert!(!q.receive_nen_object(&extra.message_with_additional_data(data).body, 0)?);
        for player in [&mut p, &mut q] {
            let o = &player.objects.instances[0];
            assert_eq!(
                o.position(),
                if id == 15 {
                    [300, 220, 0]
                } else {
                    [407, 221, 62]
                }
            );
            if id == 15 {
                assert_eq!(
                    o.attack.as_ref().unwrap().active_status[0].status,
                    crate::character::active_status::ActiveStatus::Stun as i32
                );
            } else {
                assert_eq!(
                    o.attached
                        .iter()
                        .map(|a| (a.layer, a.offset[0]))
                        .collect::<Vec<_>>(),
                    [(2, 0), (1, 0), (-1, 28), (-2, 55)]
                );
                let mut lightning = false;
                for t in (0..1500).step_by(15) {
                    player.objects.advance(t, player.runtime.position(), true)?;
                    player.runtime.resources.now_ms = t;
                    player.advance_nen_attack(&Default::default(), None)?;
                    if player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.attack.as_ref().unwrap().active_status[0].status == 6)
                    {
                        lightning = true;
                        break;
                    }
                }
                assert!(lightning);
            }
        }
        cast(&mut p, &[])?;
        p.advance_nen_attack(&Default::default(), None)?;
        assert!(p.objects.instances.iter().all(|o| o.dead));
        cast(&mut q, &[])?;
        retire(&mut p, &mut q, 1)?;
    }
    Ok(())
}

/// 一次更新同时跨过出手和收招时，先用角色的 05 比例创建一次念气波，再向观察者提交站立。
#[test]
fn fighter_nen_attack_release_order() -> Result<()> {
    let a = archive()?;
    let mut p = nen(&a, false)?;
    let mut q = nen(&a, true)?;
    for actor in [&mut p, &mut q] {
        cast(actor, &[0, 0, 12, 250, 500, 1, 4, 0])?;
        cast(actor, &[1, 50])?;
        actor.update(0, &Default::default(), None)?;
        actor.update(200, &Default::default(), None)?;
        actor.update(201, &Default::default(), None)?;
    }
    let stand = ObjectMessage::State(SetStatePacket {
        network_id: 0x111,
        object_id: 7,
        state: CharacterState::Standing.native_code().try_into()?,
        arguments: vec![],
    })
    .message()?;
    let mut messages = vec![stand.clone()];
    p.objects.publish_creations(0, &mut messages)?;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].opcode, stand.opcode);
    let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&messages[0].body)?;
    assert_eq!(packet.data[0], 50);
    assert!(q.receive_fighter_moving(packet, 0)?);
    cast(&mut q, &[])?;
    assert!(!q.objects.instances[0].dead);
    Ok(())
}

/// 格斗家主体随职业构造，雷龙在龙头生成前被打断也只能向原实例交还一次。
#[test]
fn phase10_dragon_exit_requires_owner() -> Result<()> {
    let a = archive()?;
    let mut player = nen(&a, false)?;
    player.runtime.action.state = CharacterState::for_job(FighterState::LightningDragon);
    let owner = std::ptr::from_ref(player.profession.fighter().unwrap());
    let stand = StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 1,
        sent: true,
    };
    player.receive_state(&stand)?;
    player.receive_state(&stand)?;
    assert!(std::ptr::eq(owner, player.profession.fighter().unwrap()));
    assert_eq!(player.runtime.resources.outputs.iter().filter(|event| {
        matches!(event, crate::character::runtime_resources::ActionOutput::StopSoundGroup(25))
    }).count(), 1);
    Ok(())
}

/// 雷龙首头创建后按 15 逐节交付，方向经 05，头身尾三个碰撞归属及退出时的释放均应相同。
#[test]
fn fighter_nen_attack_dragon() -> Result<()> {
    let a = archive()?;
    let mut p = nen(&a, false)?;
    let mut q = nen(&a, true)?;
    for player in [&mut p, &mut q] {
        player.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::LightningDragon),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
    }
    for now in (0..1500).step_by(20) {
        for player in [&mut p, &mut q] {
            player.update(now, &Default::default(), None)?;
        }
        let mut sent = vec![];
        p.objects.publish_creations(0, &mut sent)?;
        for packet in sent {
            assert!(q.receive_nen_object(&packet.body, 0)?);
        }
        if p.objects.instances.len() == 16 {
            break;
        }
    }
    for player in [&mut p, &mut q] {
        assert_eq!(player.objects.instances.len(), 16);
        let o = &player.objects.instances;
        assert_eq!(o[0].definition.index, 21041);
        assert!(o[1..15].iter().all(|o| o.definition.index == 21042));
        assert_eq!(o[15].definition.index, 21043);
        player.objects.instances[1].with_collision_history_mut(|h| h.objects.insert(7));
        for (i, o) in player.objects.instances.iter().enumerate() {
            assert_eq!(
                o.with_collision_history(|h| h.objects.contains(&7)),
                i > 0 && i < 15
            );
        }
    }
    let t = p.runtime.resources.now_ms + 101;
    p.runtime.resources.now_ms = t;
    p.runtime.resources.input_directions = [MovementDirection::Stopped, MovementDirection::Up];
    p.advance_nen_attack(&Default::default(), None)?;
    let messages = p.objects.take_messages();
    let turn = SetStatePacket::decode_body(&messages[0].body)?;
    assert_eq!(turn.arguments, [1]);
    // 64F86F 的空参数不能成为转向，状态零仍由 4AA9E0 写入。
    let mut empty = turn.clone();
    empty.arguments.clear();
    let before = q.objects.instances[0].getState();
    assert!(!receive_object(&mut q, ObjectMessage::State(empty.clone()), 0)?);
    assert_eq!(q.objects.instances[0].getState(), before);
    empty.state = 0;
    assert!(receive_object(&mut q, ObjectMessage::State(empty), 0)?);
    assert_eq!(q.objects.instances[0].getState(), Some(0));
    let mut invalid = turn.clone();
    invalid.arguments = vec![10];
    assert!(!receive_object(&mut q, ObjectMessage::State(invalid), 0)?);
    assert!(!receive_object(
        &mut q,
        ObjectMessage::State(turn.clone()),
        1
    )?);
    assert!(receive_object(&mut q, ObjectMessage::State(turn), 0)?);
    q.runtime.resources.now_ms = t;
    q.advance_nen_attack(&Default::default(), None)?;
    let origin = p.lightning_dragon_position().unwrap();
    assert_eq!(p.camera_position(), origin);
    p.update(
        t + 10,
        &std::collections::BTreeSet::from([LogicalKey::Jump as i32]),
        None,
    )?;
    p.apply_local_notifications()?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert_eq!(p.camera_position(), origin);
    assert!(p.objects.instances.iter().all(|o| o.dead));
    assert!(p.lightning_dragon_position().is_none());
    cast(&mut q, &[])?;
    for player in [&p, &q] {
        assert_eq!(
            player.runtime.resources.outputs.iter().filter(|event| {
                matches!(event, crate::character::runtime_resources::ActionOutput::StopSoundGroup(25))
            }).count(),
            1
        );
    }
    retire(&mut p, &mut q, 16)?;
    q.leave_room_objects(t)?;
    assert!(
        q.effects
            .animations
            .iter()
            .all(|l| !l.attached || !l.path.contains("/lightningdragon/"))
    );
    Ok(())
}

/// 两组 650930 原指令记录逐帧核对真实头部的单精度位置、动画方向、分节数及各节坐标。
#[test]
fn fighter_nen_attack_dragon_frames() -> Result<()> {
    let a = archive()?;
    let traces: Vec<Vec<Vec<i64>>> = serde_json::from_str(include_str!(
        "../../../../../../../../../docs/pvf-script/evidence/nen-dragon-frames.json"
    ))?;
    assert_eq!(traces.len(), 2);
    use MovementDirection::*;
    let directions = [Left, Right, Up, Down, Stopped];
    for (side, rows) in traces.into_iter().enumerate() {
        let mut p = nen(&a, false)?;
        p.runtime.resources.facing = if side == 0 { Right } else { Left };
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::LightningDragon),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        for now in (0..1500).step_by(20) {
            p.update(now, &Default::default(), None)?;
            if p.lightning_dragon_position().is_some() {
                break;
            }
        }
        let start = p.runtime.resources.now_ms;
        assert_eq!(p.lightning_dragon_position(), Some([300, 220, 60]));
        assert_eq!(rows.len(), 115);
        for row in rows {
            let t = row[0] as i32;
            p.runtime.resources.now_ms = start + t;
            p.runtime.resources.input_directions =
                [directions[row[1] as usize], directions[row[2] as usize]];
            p.advance_nen_attack(&Default::default(), None)?;
            let objects = &p.objects.instances;
            let head = &objects[0];
            let bits = head.motion.position.map(|v| i64::from(v.to_bits()));
            assert_eq!(&bits[..2], &row[3..5], "head {side}/{t}");
            assert!(
                head.animation_path()
                    .ends_with(&format!("head{}.ani", row[5])),
                "{side}/{t} {}",
                head.animation_path()
            );
            if objects.len() == 16 {
                assert!(
                    objects[15]
                        .animation_path()
                        .ends_with(&format!("tail{}.ani", row[6])),
                    "{side}/{t} {}",
                    objects[15].animation_path()
                );
            }
            let actual = objects
                .iter()
                .flat_map(|o| {
                    let [x, y, z] = o.position();
                    assert_eq!(z, 60);
                    [i64::from(x), i64::from(y)]
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, &row[7..], "parts {side}/{t}");
        }
    }
    Ok(())
}

/// 入场满一分钟后才进入状态 60，逐帧提交控制端通知，比较越界淡出和 16 个对象注销。
#[test]
fn fighter_nen_attack_dragon_late_cast() -> Result<()> {
    let a = archive()?;
    let mut p = nen(&a, false)?;
    for now in [0, 60000] {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
    }
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(FighterState::LightningDragon),
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    let rows: Vec<Vec<i32>> = serde_json::from_str(include_str!(
        "../../../../../../../../../docs/pvf-script/evidence/nen-dragon-fade.json"
    ))?;
    let mut start = None;
    let mut checked = 0;
    for now in (60020..65000).step_by(20) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if p.lightning_dragon_position().is_some() {
            start.get_or_insert(now);
        }
        let Some(at) = start else {
            assert_eq!(
                p.runtime.action.state.job::<FighterState>(),
                Some(FighterState::LightningDragon),
                "early exit {now}"
            );
            continue;
        };
        let elapsed = now - at;
        if elapsed != rows[checked][0] {
            continue;
        }
        let row = &rows[checked];
        assert_eq!(
            p.objects.instances.iter().filter(|o| !o.dead).count(),
            16 - row[1] as usize,
            "{elapsed}"
        );
        if row[1] == 0 {
            let alpha = p
                .objects
                .instances
                .iter()
                .map(|o| i32::from(o.motion.opacity()))
                .collect::<Vec<_>>();
            assert_eq!(alpha, &row[2..], "fade {elapsed}");
        }
        checked += 1;
        if checked == rows.len() {
            break;
        }
    }
    assert_eq!(checked, rows.len());
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    Ok(())
}
