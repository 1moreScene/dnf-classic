//! 沿已装入真实资料的角色入口驱动职业状态，测试输入和收包共同结果。
use super::*;
use crate::jobs::player::PlayerCharacter;
use dnf_pvf::KeyMaterial;

/// 使用真实学习记录。27 的被动加一级，不直接覆盖技能当前值。
fn player(a: &Archive, kind: usize, level: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [0.; 3], kind, 0, 60, 1)?;
    let id = crate::character::mastery::sword_skill(kind).unwrap();
    p.install_skills(
        a,
        &[
            [27, 1],
            [1, 1],
            [id as u8, level],
            [46, 1],
            [8, 1],
            [9, 1],
            [11, 1],
            [16, 1],
            [17, 1],
            [72, 1],
            [67, 1],
            [68, 1],
            [49, 1],
        ],
    )?;
    Ok(p)
}

/// 经过接收、清理、主体选择和攻击安装过程。
fn enter(p: &mut PlayerCharacter, state: Action, args: &[i32]) -> Result<usize> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })?;
    Ok(p.runtime.resources.current_motion().unwrap().0.index)
}

/// 所有 WeaponCombo 段必须能加载，站立后没有残留的叠层。
#[test]
fn mastery_actions_motion_tables() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for kind in [0, 1, 2, 3, 5] {
        let mut p = player(&a, kind, if kind == 5 { 7 } else { 6 })?;
        for (n, &(motion, _)) in COMBO[kind].iter().enumerate() {
            assert_eq!(
                enter(&mut p, Action::NormalAttack, &[n as i32, 67])?,
                motion
            );
            if std::env::var_os("DNF_MASTERY_COMPARE").is_some() {
                println!("combo {:?}", [kind, n, motion, COMBO[kind][n].1]);
            }
            assert_eq!(p.runtime.action.current_attack_skill, 67);
            assert_eq!(p.runtime.action.attack_index, n as i32);
        }
        assert!(p.effects.animations.iter().any(|a| a.attached));
        enter(&mut p, Action::Standing, &[])?;
        assert!(!p.effects.animations.iter().any(|a| a.attached));
        let triple = Action::for_job(State::TripleSlash);
        let limit = if matches!(kind, 1 | 5) { 5 } else { 3 };
        for n in 0..limit {
            assert_eq!(enter(&mut p, triple, &[n, 1])?, n as usize + 3);
            if std::env::var_os("DNF_MASTERY_COMPARE").is_some() {
                let atk = &p.runtime.resources.motions.attack;
                println!(
                    "triple {:?}",
                    [
                        kind as i32,
                        n,
                        atk.damage_bonus,
                        atk.damage as i32,
                        atk.lift_up
                    ]
                );
            }
        }
        let slash = Action::for_job(State::MomentarySlash);
        assert_eq!(enter(&mut p, slash, &[])?, 8);
        if matches!(kind, 1 | 5) {
            assert_eq!(enter(&mut p, slash, &[1])?, 8);
            let atk = &p.runtime.resources.motions.attack;
            assert_eq!(atk.active_status[0].status, if kind == 1 { 11 } else { 6 });
            assert!(atk.active_status[0].probability > 0.);
        }
        if kind == 0 {
            enter(&mut p, Action::for_job(State::NormalAttackSkill), &[2, 46])?;
            assert_eq!(
                enter(&mut p, Action::for_job(State::UpperSlashAfter), &[])?,
                16
            );
            assert_eq!(p.runtime.resources.motions.attack.lift_up, 300);
        }
        if matches!(kind, 2 | 3) {
            let charge = Action::for_job(State::ChargeCrash);
            for (args, motion) in [
                (&[0, 0][..], 43),
                (&[1, 0][..], 44),
                (&[2][..], 45),
                (&[3, 600][..], 45),
            ] {
                assert_eq!(enter(&mut p, charge, args)?, motion);
            }
            assert!(p.runtime.resources.motions.attack.damage_bonus > 0);
        }
        if kind == 1 {
            for n in 0..2 {
                assert_eq!(
                    enter(&mut p, Action::JumpAttack, &[17, n])?,
                    23 + n as usize
                );
            }
        }
        enter(&mut p, Action::Standing, &[])?;
        assert!(!p.effects.animations.iter().any(|a| a.attached));
    }
    Ok(())
}

/// 真实快捷栏的按下、松开和再次按下，追加拔刀不能二次使用技能。
#[test]
fn mastery_actions_keys() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (id, kind, first, second, frame) in [
        (67, 1, 31, 32, 3),
        (8, 1, 3, 4, 3),
        (9, 5, 8, 8, 8),
        (46, 0, 2, 16, 3),
        (68, 3, 43, 44, 0),
    ] {
        let mut p = player(&a, kind, 7)?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 1,
                ..Default::default()
            });
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries.iter().position(|e| *e == Some(id)).unwrap();
        entries.swap(index, 0);
        let key = p.skill_environment.bindings.shortcuts[0];
        let mut devices = crate::input::BindingInputContext::default();
        devices.primary.set_key(key, true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(10, &keys, None)?;
        p.apply_local_notifications()?;
        assert_eq!(
            p.runtime.resources.current_motion().unwrap().0.index,
            first,
            "id={id}"
        );
        let value = p.usage.mp.value;
        let mut recovery = p.runtime.regeneration;
        devices.primary.set_key(key, false);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(15, &keys, None)?;
        p.apply_local_notifications()?;
        if id != 68 {
            p.runtime.resources.motions.seek_frame(frame, 15)?;
        }
        devices.primary.set_key(key, true);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(if id == 68 { 1100 } else { 16 }, &keys, None)?;
        p.apply_local_notifications()?;
        assert_eq!(
            p.runtime.resources.current_motion().unwrap().0.index,
            second,
            "id={id}"
        );
        if id == 68 {
            for t in [2100,3100,3101] {
                let keys=p.skill_environment.bindings.sample(&mut devices,&mut p.runtime,true);
                p.update(t,&keys,None)?;
                p.apply_local_notifications()?;
            }
            assert_eq!(p.objects.instances.len(),1);
            assert_eq!(p.objects.instances[0].definition.index,20030);
            // 蓄力跨过多次回蓝。按同一角色时钟和起始余量独立计算，仍要求只扣一次 MP。
            let elapsed = p.runtime.regeneration.previous_ms.wrapping_sub(recovery.previous_ms);
            let rate = p.runtime.attributes.integer("[mp regen speed]")?;
            let restored = recovery.accumulate_mp(rate, elapsed as f32).unwrap_or_default();
            assert_eq!(p.usage.mp.value, value + restored);
        }
        if id == 9 || id == 46 {
            assert_eq!(p.usage.mp.value, value);
            if id == 9 {
                assert_eq!(
                    p.runtime.resources.motions.attack.active_status[0].status,
                    6
                );
            }
        }
    }
    Ok(())
}

/// 原创建入口只在控制端执行，远端沿用 15 的编号和归属。基础与附加动画结束后不保留碰撞。
#[test]
fn mastery_actions_objects() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for kind in [2, 3, 5] {
        let mut p = player(&a, kind, 7)?;
        let mut peer = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        peer.runtime.network_identity = p.runtime.network_identity;
        peer.runtime.controlling = false;
        let index = if kind == 5 {
            for actor in [&mut p, &mut peer] {
                assert_eq!(
                    enter(actor, Action::for_job(State::DashAttackMultiHit), &[])?,
                    11
                );
            }
            20020
        } else {
            let state = Action::for_job(State::ChargeCrash);
            for actor in [&mut p, &mut peer] {
                enter(actor, state, &[2])?;
                enter(actor, state, &[3, 1])?;
                actor.update(1, &BTreeSet::new(), None)?;
                assert!(actor.objects.instances.is_empty());
                enter(actor, state, &[2])?;
                enter(actor, state, &[3, 1000])?;
                actor.update(2, &BTreeSet::new(), None)?;
                actor.update(3, &BTreeSet::new(), None)?;
            }
            20030
        };
        assert_eq!(p.objects.instances.len(), 1);
        assert!(peer.objects.instances.is_empty());
        let mut messages = Vec::new();
        p.objects.publish_creations(1, &mut messages)?;
        p.objects.publish_creations(1, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let body = &messages[0].body;
        let mut bad = body.clone();
        bad[13] ^= 1;
        assert!(!peer.receive_mastery_object(&bad, 1, 3)?);
        assert!(!peer.receive_mastery_object(body, 0, 3)?);
        assert!(peer.receive_mastery_object(body, 1, 3)?);
        assert!(!peer.receive_mastery_object(body, 1, 3)?);
        for actor in [&p, &peer] {
            let o = &actor.objects.instances[0];
            assert_eq!(o.definition.index, index);
            let info = o.attack.as_ref().unwrap();
            if kind == 5 {
                assert!(info.damage_bonus < 0);
                assert_eq!(o.position(), [0, 1, 1]);
            } else {
                assert!(info.damage > 0.);
                assert_eq!(o.position()[0].abs(), 120);
                assert_eq!(o.attached.len(), 1);
            }
            assert_eq!(o.local_identity(), p.objects.instances[0].local_identity());
        }
        p.objects.advance_on_map(3000, [0; 3], true, None)?;
        assert!(p.objects.instances.iter().all(|o| o.dead));
        p.objects.publish_removals(&mut messages)?;
        assert_eq!(messages.len(), 2);
    }
    let mut p = player(&a, 5, 2)?;
    enter(&mut p, Action::for_job(State::DashAttackMultiHit), &[])?;
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 钝器只有登记过的目标第一次满足落地判定时生成攻击，超时和原受击者均受约束。
#[test]
fn mastery_actions_landing() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = player(&a, 2, 7)?;
    let mut peer = player(&a, 2, 7)?;
    p.runtime.network_identity = Some([0x111, 23]);
    peer.runtime.network_identity = p.runtime.network_identity;
    peer.runtime.controlling = false;
    let target = [0x222, 12];
    enter(&mut p, Action::JumpAttack, &[])?;
    assert_eq!(p.runtime.resources.motions.attack.bounce, 1);
    p.jump_contact(target, true, 10);
    p.check_landing(target, [1, 2, 0], true, 10)?;
    p.check_landing(target, [1, 2, 0], false, 20)?;
    p.check_landing([0x222, 13], [1, 2, 0], true, 21)?;
    assert!(p.objects.instances.is_empty());
    p.check_landing(target, [1, 2, 0], true, 30)?;
    p.check_landing(target, [1, 2, 0], true, 31)?;
    assert_eq!(p.objects.instances.len(), 1);
    let mut messages = vec![];
    p.objects.publish_creations(1, &mut messages)?;
    assert!(peer.receive_mastery_object(&messages[0].body, 1, 30)?);
    for actor in [&p, &peer] {
        let o = &actor.objects.instances[0];
        assert_eq!(o.definition.index, 20059);
        assert!(o.excludes_target(target));
        assert_eq!(o.position(), [1, 2, 0]);
        assert_eq!(o.attached.len(), 2);
        assert!(o.attack.as_ref().unwrap().damage > 0.);
    }
    enter(&mut p, Action::JumpAttack, &[])?;
    p.jump_contact(target, false, 0);
    p.check_landing(target, [1, 2, 0], true, 2000)?;
    assert_eq!(p.objects.instances.len(), 1);
    Ok(())
}

/// 后跳斩和普通跳跃攻击的解锁列不同。检查按键、消耗和远端冲击波。
#[test]
fn mastery_actions_back_step() -> Result<()> {
    use crate::character::state::{JumpMode,JumpPhase};
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&KeyMaterial::default())?;
    let mut p=player(&a,2,2)?;
    let mut peer=player(&a,2,2)?;
    p.runtime.network_identity=Some([0x111,23]);
    peer.runtime.network_identity=p.runtime.network_identity;
    peer.runtime.controlling=false;
    enter(&mut p,Action::JumpAttack,&[])?;
    assert_eq!(p.runtime.resources.motions.attack.bounce,0);
    enter(&mut p,Action::Standing,&[])?;
    enter(&mut p,Action::Jump,&JumpPhase::Airborne.arguments(JumpMode::Alternate,200))?;
    let before=p.usage.mp.value;
    p.update(10,&BTreeSet::from([LogicalKey::Attack as i32]),None)?;
    p.apply_local_notifications()?;
    assert_eq!(p.runtime.action.current_attack_skill,49);
    assert!(p.usage.mp.value<before);
    assert_eq!(p.runtime.resources.motions.attack.bounce,1);
    let target=[0x222,12];
    p.jump_contact(target,false,0);
    p.check_landing(target,[1,2,0],true,30)?;
    let mut messages=vec![];
    p.objects.publish_creations(1,&mut messages)?;
    assert_eq!(messages.len(),1);
    assert!(peer.receive_mastery_object(&messages[0].body,1,30)?);
    assert!(peer.objects.instances[0].excludes_target(target));
    Ok(())
}

/// 正面、背击、失败和超时各沿职业防御入口判定，后退结束才允许冲击波。
#[test]
fn mastery_actions_guard() -> Result<()> {
    use crate::combat::character_hit::HitCharacter;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let contact = crate::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]);
    let atk = crate::attack::AttackInfo {
        damage: 50.,
        attack_type: 0,
        ..Default::default()
    };
    let guard = Action::for_job(State::Guard);
    for kind in [0, 3, 1] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        assert_eq!(enter(&mut p, guard, &[0, 0, 0, 1])?, 0);
        p.before_defense(&atk, Direction::Left, contact, false);
        assert_ne!(p.defense_response(1)?.kind, 2);
        p.before_defense(&atk, Direction::Right, contact, true);
        assert_ne!(p.defense_response(1)?.kind, 2);
        p.before_defense(&atk, Direction::Right, contact, false);
        assert_eq!(p.defense_response(1)?.damage_percent, 60);
        p.hit_notification(crate::combat::hit_receive::HitCallback::TargetAfter, false)?;
        p.apply_local_notifications()?;
        assert!(p.objects.instances.is_empty());
        p.update(210, &BTreeSet::new(), None)?;
        if kind == 1 {
            assert!(p.objects.instances.is_empty());
        } else {
            assert_eq!(p.objects.instances.len(), 1);
            let o = &p.objects.instances[0];
            assert_eq!(o.definition.index, 20039);
            let info = o.attack.as_ref().unwrap();
            assert_eq!(info.active_status[0].status, 3);
            assert!(info.active_status[0].probability > 0.);
            let mut messages = vec![];
            p.objects.publish_creations(1, &mut messages)?;
            let mut peer = player(&a, kind, 7)?;
            peer.runtime.network_identity = p.runtime.network_identity;
            peer.runtime.controlling = false;
            assert!(peer.receive_mastery_object(&messages[0].body, 1, 210)?);
            assert_eq!(peer.objects.instances[0].definition.index, 20039);
        }
        enter(&mut p, Action::Standing, &[])?;
    }
    let mut p = player(&a, 3, 7)?;
    enter(&mut p, guard, &[0, 0, 0, 1])?;
    p.update(401, &BTreeSet::new(), None)?;
    p.before_defense(&atk, Direction::Right, contact, false);
    p.apply_local_notifications()?;
    p.update(611, &BTreeSet::new(), None)?;
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 78585E、7858F1 记录首击时的 ATK。延迟期间换动作、目标移动、消息重放都不能破坏副本。
#[test]
fn mastery_actions_dual() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (kind, n, direction) in [(5, 0, 1), (5, 1, 2), (5, 2, 1), (1, 0, 1), (1, 1, 0)] {
        let mut p = player(&a, kind, 7)?;
        let mut peer = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        peer.runtime.network_identity = p.runtime.network_identity;
        peer.runtime.controlling = false;
        let target = [0x222, 12];
        let contact = crate::collision::CollisionBox::from_bounds([10, 20, 30, 10, 12, 16]);
        for actor in [&mut p, &mut peer] {
            if kind == 5 {
                enter(actor, Action::NormalAttack, &[n, 67])?;
            } else {
                enter(actor, Action::JumpAttack, &[17, n])?;
            }
            actor.dual_contact(target, [10, 20, 0], contact)?;
            enter(actor, Action::Standing, &[])?;
        }
        let mut messages = vec![];
        p.objects.publish_creations(1, &mut messages)?;
        p.objects.publish_creations(1, &mut messages)?;
        assert_eq!(messages.len(), 2);
        assert!(peer.receive_mastery_object(&messages[0].body, 1, 0)?);
        let packet = dnf_protocol::peer::DualSwordHitPacket::decode_body(&messages[1].body)?;
        assert_eq!(packet.direction, direction);
        assert!(peer.receive_dual_hit(packet));
        assert!(!peer.receive_dual_hit(packet));
        for actor in [&mut p, &mut peer] {
            let o = &mut actor.objects.instances[0];
            assert!(o.next_dual(49, [0; 3], |_| Some([20, 20, 10])).is_none());
            let (id, point) = o.next_dual(50, [0; 3], |_| Some([20, 20, 10])).unwrap();
            assert_eq!(target, id);
            assert_eq!(point.origin, [25., 26., 48.]);
            assert!(!o.install_dual([0x222, 13]));
            assert!(o.install_dual(target));
            assert!(!o.install_dual(target));
            let attack = o.attack.as_ref().unwrap();
            assert_eq!(attack.attack_direction, i32::from(direction));
            assert!(attack.blood && attack.attack_enemy);
        }
    }
    Ok(())
}

/// 猛龙按实际武器切换第四或第五段收招，光剑写入空异常槽并经 1A 传递追击。
#[test]
fn mastery_actions_rapid() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let state = Action::for_job(State::RapidMoveSlash);
    for kind in [0, 1, 5] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        let count = if kind == 0 { 5 } else { 4 };
        for n in 0..count {
            let last = usize::from(n + 1 == count);
            assert_eq!(enter(&mut p, state, &[0, 1])?, 47 + last);
            assert_eq!(enter(&mut p, state, &[1, 4])?, 49 + last);
            let info = &p.runtime.resources.motions.attack;
            assert_eq!(info.active_status.iter().any(|a| a.status == 6), kind == 5);
            assert_eq!(info.damage_bonus, if last == 1 { 140 } else { 20 });
        }
        p.dual_contact(
            [0x222, 12],
            [20, 20, 0],
            crate::collision::CollisionBox::from_bounds([10, 10, 30, 10, 20, 10]),
        )?;
        let mut messages = Vec::new();
        p.objects.publish_creations(1, &mut messages)?;
        let hit = dnf_protocol::peer::DualSwordHitPacket::decode_body(&messages[1].body)?;
        assert!(hit.follow_owner);
        assert_eq!(hit.delay, 200);
        enter(&mut p, Action::Standing, &[])?;
    }
    Ok(())
}

/// 银光落刃从空中经过停顿、下落、巨剑重置和实际 Z 轴阻挡进入落地。
#[test]
fn mastery_actions_ashen() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (kind, height) in [(3, 400.), (1, 400.), (3, 60.)] {
        let mut p = player(&a, kind, 7)?;
        p.runtime.network_identity = Some([0x111, 23]);
        p.runtime.physics.axes[2].position = height;
        enter(&mut p, Action::for_job(State::AshenFork), &[])?;
        p.update(190, &BTreeSet::new(), None)?;
        assert_eq!(p.runtime.physics.axes[2].velocity, 0.);
        p.update(200, &BTreeSet::new(), None)?;
        assert!(p.runtime.physics.axes[2].velocity < 0.);
        p.runtime.resources.motions.hit_history.objects.insert(7);
        p.update(310, &BTreeSet::new(), None)?;
        if height > 100. {
            assert_eq!(
                p.runtime.resources.motions.hit_history.objects.is_empty(),
                kind == 3
            );
        }
        p.apply_local_notifications()?;
        p.update(850, &BTreeSet::new(), None)?;
        p.apply_local_notifications()?;
        assert_ne!(p.runtime.action.state, Action::for_job(State::AshenFork));
        if height > 100. {
            assert_eq!(p.objects.instances.len(), 1);
            let o = &p.objects.instances[0];
            assert_eq!(o.definition.index, 20016);
            assert!(o.attack.as_ref().unwrap().damage > 0.);
            assert_eq!(o.attached.len(), 2);
            p.objects.advance_on_map(5000,[0;3],true,None)?;
            assert!(p.objects.instances.iter().all(|o|o.dead));
        } else {
            assert!(p.objects.instances.is_empty());
        }
    }
    Ok(())
}
