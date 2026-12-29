use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    character::StateRequest,
};

const OWNER: [u16; 2] = [0x111, 7];
const TARGET: [u16; 2] = [0x112, 9];

/// 以实包角色和目标注册同一场景，控制席与接收席独立持有动作和对象。
fn actor(a: &Archive, weapon: usize, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [400., 230., 0.], weapon, 0, 60, 3)?;
    p.install_skills(a, &[[1, 1], [5, 1], [12, 5], [13, 5], [83, 1], [84, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.objects.install_scene(
        OWNER,
        remote,
        [Candidate {
            key: Key::Character(TARGET),
            network: Some(TARGET),
            kind: Kind::Character(3),
            team: Some(1),
            position: [470, 230, 0],
            right: false,
            level: 60,
            hp: Some(1000),
            max: Some(1000),
            mp: Some(1000),
            alive: true,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        }]
        .into(),
    );
    Ok(p)
}

/// 通过通用状态分派运行通知，不直接替换当前动画或职业状态。
fn receive(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 0,
        sent: true,
    })
}

/// 31 的各阶段分别验证独立形态启用时机。
fn change(p: &mut PlayerCharacter) -> Result<()> {
    for stage in 0..=2 {
        receive(
            p,
            CharacterState::for_job(MageState::ChangeBellatrix),
            vec![stage],
        )?;
        assert_eq!(active(&p.runtime), stage == 2);
    }
    receive(p, CharacterState::Standing, vec![])?;
    assert!(active(&p.runtime));
    Ok(())
}

/// 用同一设备历史在真实状态入口区分普通技能键、左右切换两种派生与独立冷却。
#[test]
fn battle_mage_teana_input_and_interrupt() -> Result<()> {
    use crate::character::input::LogicalKey;
    use crate::input::BindingInputContext;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (n, command) in [(3, false), (4, false), (5, true)] {
        let mut p = actor(&a, 0, false)?;
        let mut other = actor(&a, 0, true)?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 70,
                ..Default::default()
            });
        for _ in 0..n {
            receive(&mut p, CharacterState::NormalAttack, vec![2])?;
            p.chaser_hit(TARGET, false, 1)?;
        }
        receive(&mut p, CharacterState::Standing, vec![])?;
        assert_eq!(p.mage.as_ref().unwrap().chaser.count(), n);
        let entries = &mut p.runtime.skill_input.entries;
        let slot = entries
            .iter()
            .position(|v| *v == Some(83))
            .context("missing Bellatrix shortcut")?;
        entries.swap(slot, 0);
        assert_eq!(p.shortcut_status(83, 0).reason.is_none(), n >= 4);
        let bindings = &p.skill_environment.bindings;
        let [up, down, skill] = [LogicalKey::Up, LogicalKey::Down, LogicalKey::Skill]
            .map(|k| bindings.keys[&(k as i32)].key);
        let k = if command {
            skill
        } else {
            bindings.shortcuts[0]
        };
        let mut dev = BindingInputContext::default();
        let mut steps = vec![];
        let before = p.usage.mp.value;
        for now in (10..=6500).step_by(10) {
            dev.primary.set_key(up, command && matches!(now, 10 | 50));
            dev.primary
                .set_key(down, command && matches!(now, 90 | 130));
            dev.primary.set_key(k, now == 170);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            other.update(now, &Default::default(), None)?;
            if let Some(q) = p.runtime.pending_request().cloned() {
                if q.state.job::<MageState>() == Some(MageState::ChangeBellatrix) {
                    steps.push(q.arguments[0]);
                }
                other.receive_state(&q)?;
            }
            p.apply_local_notifications()?;
            assert_eq!(p.runtime.action.state, other.runtime.action.state);
            if now == 170 {
                if n < 4 {
                    assert!(steps.is_empty());
                    assert_eq!(p.usage.mp.value, before);
                    break;
                }
                assert_eq!(steps, [0], "command={command}");
            }
            if steps == [0, 1, 2] && p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        if n >= 4 {
            assert_eq!(steps, [0, 1, 2]);
            assert!(p.usage.mp.value < before);
            assert!(p.runtime.skills.skills[&83].is_in_cool_time(6500));
            assert!(active(&p.runtime) && active(&other.runtime));
            assert_eq!(p.runtime.position()[2], 0);
            assert_eq!(p.mage.as_ref().unwrap().chaser.count(), n - 4);
            assert!(!p.runtime.skills.skills[&13].enabled_for_state);
        }
    }
    for (keys, expected) in [
        (vec![4], MageState::BellatrixUpper),
        (vec![2, 3, 4], MageState::BellatrixSwing),
        (vec![3, 2, 4], MageState::BellatrixSwing),
    ] {
        let mut p = actor(&a, 0, false)?;
        change(&mut p)?;
        let mut now = 0;
        for key in keys {
            now += 10;
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            now += 10;
            p.update(now, &[key].into_iter().collect(), None)?;
            p.apply_local_notifications()?;
        }
        assert_eq!(p.runtime.action.state.job::<MageState>(), Some(expected));
        let commands = p.bellatrix_commands().unwrap();
        let active = usize::from(expected == MageState::BellatrixSwing);
        assert_eq!(commands[active].remaining_ms, [2000, 7000][active]);
        assert!(commands[1 - active].remaining_ms <= 0);
    }
    for through in 0..=1 {
        let mut p = actor(&a, 0, false)?;
        for stage in 0..=through {
            receive(
                &mut p,
                CharacterState::for_job(MageState::ChangeBellatrix),
                vec![stage],
            )?;
        }
        if through == 0 {
            receive(&mut p, CharacterState::Standing, vec![])?;
        } else {
            p.leave_room_objects(0)?;
            assert_eq!(p.runtime.action.gravity_mode, GravityMode::WeightAdjusted);
        }
        assert!(!active(&p.runtime));
        assert!(p.runtime.common_skills.gauge_ms.is_none());
        assert!(p.bellatrix_commands().is_none());
    }
    Ok(())
}

/// 用原 ETC、SKL 和公共属性投影核对决斗场换算，再由实伤或时长触发还原，检查 32 的两种出口。
#[test]
fn battle_mage_teana_pvp_status_return() -> Result<()> {
    use crate::character::equipment_effects::StatusProjection;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for exhausted in [false, true] {
        let mut p = actor(&a, 0, false)?;
        p.install_pvp_skills(&a, &table, &[])?;
        p.pvp_start_cool_times(0)?;
        let s = &p.runtime.skills.skills[&TEANA];
        assert_eq!(s.cool_time_duration_ms, 90000);
        assert_eq!(s.scaled_level_data(2, 48, 1, None), 3680);
        assert_eq!(s.scaled_level_data(2, 59, 1, None), 3232);
        assert_eq!(s.scaled_level_data(2, 60, 1, None), 3200);
        for (column, damage) in [
            (6, 341),
            (7, 682),
            (8, 853),
            (9, 599),
            (10, 751),
            (11, 784),
            (12, 1023),
            (14, 384),
            (15, 1535),
        ] {
            assert_eq!(s.fixed_damage(column, None), damage);
        }
        change(&mut p)?;
        let mut projection = StatusProjection::default();
        let mut attrs = p.runtime.attributes.clone();
        let before = attrs.equipment_defense.map(|v| v.base);
        projection.sync(
            &mut attrs,
            p.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert_eq!(
            attrs.equipment_defense.map(|v| v.base),
            before.map(|v| v + 3200)
        );
        let remaining = p.runtime.common_skills.substitute_hp.unwrap();
        assert_eq!(remaining, truncate_i32(f64::from(table.row(60)[2]) * 475.));
        let until = if exhausted {
            let hp = p.runtime.hp.value;
            let attack = p.runtime.resources.motions.attack.clone();
            p.runtime.apply_hit_damage(&attack, remaining + 1)?;
            assert_eq!(p.runtime.hp.value, hp);
            assert_eq!(p.runtime.common_skills.substitute_hp, Some(0));
            10000
        } else {
            for (now, alpha) in [
                (14999, None),
                (15000, Some(0)),
                (15250, Some(50)),
                (15500, Some(100)),
                (15750, Some(50)),
                (16000, Some(0)),
            ] {
                p.update(now, &Default::default(), None)?;
                assert_eq!(p.bellatrix_warning().map(|v| v.1[3]), alpha);
            }
            20000
        };
        p.update(until - 1, &Default::default(), None)?;
        assert!(p.runtime.pending_request().is_none());
        p.update(until, &Default::default(), None)?;
        let q = p.runtime.pending_request().context("缺少贝亚娜还原请求")?;
        assert_eq!(q.state.job::<MageState>(), Some(MageState::ReturnBellatrix));
        assert_eq!(q.arguments, [0]);
        assert_eq!(q.priority, 4);
        p.apply_local_notifications()?;
        p.update(until + 1, &Default::default(), None)?;
        assert!(!p.runtime.damage_box_enabled);
        if exhausted {
            receive(&mut p, CharacterState::Standing, vec![])?;
            assert!(p.runtime.damage_box_enabled);
        } else {
            let delay = p
                .mage
                .as_ref()
                .unwrap()
                .teana
                .loaded
                .as_ref()
                .unwrap()
                .return_ms;
            p.update(until + delay, &Default::default(), None)?;
            p.apply_local_notifications()?;
            assert!(p.runtime.damage_box_enabled);
            assert_eq!(
                p.runtime.action.state.job::<MageState>(),
                Some(MageState::ReturnBellatrix)
            );
            p.update(until + delay + 3000, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        let key = p.runtime.resources.current_motion().unwrap().0;
        assert!(
            p.runtime
                .resources
                .motions
                .independent_layers(key)
                .is_none()
        );
        assert!(!active(&p.runtime));
        assert!(p.bellatrix_warning().is_none());
        projection.sync(
            &mut attrs,
            p.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert_eq!(attrs.equipment_defense.map(|v| v.base), before);
    }
    Ok(())
}

/// 由原技能和转职表判定觉醒位、全部前置、SP 及六十级可学上限。
#[test]
fn battle_mage_teana_learning() -> Result<()> {
    use crate::skill::learning::{load, maximum, prepare, teacher_limit};
    use dnf_protocol::{Character, skill::SkillInfo};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 3,
        growth: 3,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for (id, max, cap, sp) in [(83, 20, 7, 50), (84, 10, 6, 30)] {
        let data = load(&a, 3, id)?;
        let mut info = SkillInfo {
            sp: 100,
            ..Default::default()
        };
        for growth in [0, 1, 2, 3, 4, 0x11, 0x12, 0x14] {
            c.growth = growth;
            assert_eq!(maximum(&data, id, &c), Ok(0));
            assert_eq!(prepare(&data, id, &c, &info), Err(1250));
        }
        c.growth = 0x13;
        assert_eq!(teacher_limit(&data, c.growth), Some(max));
        if id == 83 {
            for item in [[0, 12, 5], [1, 13, 5], [2, 5, 1]] {
                assert_eq!(prepare(&data, id, &c, &info), Err(13060));
                info.skills.push(item);
            }
        }
        assert_eq!(prepare(&data, id, &c, &info).unwrap().sp, 100 - sp);
        info.skills.push([5, id, cap - 1]);
        assert_eq!(prepare(&data, id, &c, &info).unwrap().level, cap);
        info.skills.last_mut().unwrap()[2] = cap;
        assert_eq!(prepare(&data, id, &c, &info), Err(1250));
    }
    Ok(())
}

/// 五种武器逐一换成独立主体并还原，确认动作、攻击和 HP 没有沿用普通形态。
#[test]
fn battle_mage_teana_motion_and_lifecycle() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for weapon in 0..5 {
        let mut p = actor(&a, weapon, false)?;
        change(&mut p)?;
        let r = &p.runtime;
        assert_eq!(r.resources.dash_attack_deceleration_frame, 6);
        assert_eq!(r.common_skills.linked_changes[&TEANA].len(), 5);
        let key = r.resources.current_motion().unwrap().0;
        assert!(r.resources.motions.independent_layers(key).unwrap()[0].ends_with("staynone.ani"));
        for (i, damage) in [636., 1271., 1589.].into_iter().enumerate() {
            receive(&mut p, CharacterState::NormalAttack, vec![i as i32])?;
            let r = &p.runtime;
            let key = r.resources.current_motion().unwrap().0;
            assert!(
                r.resources.motions.independent_layers(key).unwrap()[0]
                    .ends_with(&format!("attack{}none.ani", i + 1))
            );
            assert_eq!(r.resources.motions.attack.damage, damage);
        }
        receive(
            &mut p,
            CharacterState::for_job(MageState::BellatrixUpper),
            vec![],
        )?;
        assert_eq!(p.runtime.resources.motions.attack.damage, 1907.);
        assert_eq!(p.runtime.resources.motions.attack.lift_up, 500);
        receive(&mut p, CharacterState::Standing, vec![])?;
        let hp = p.runtime.hp.value;
        let pool = p.runtime.common_skills.substitute_hp.unwrap();
        assert!(pool > 0);
        p.runtime.request_hp(hp - 1, true)?;
        assert_eq!(p.runtime.hp.value, hp);
        assert_eq!(p.runtime.common_skills.substitute_hp, Some(pool - 1));
        p.leave_room_objects(0)?;
        assert!(active(&p.runtime));
        for stage in 0..=1 {
            receive(
                &mut p,
                CharacterState::for_job(MageState::ReturnBellatrix),
                vec![stage],
            )?;
            assert_eq!(active(&p.runtime), stage == 0);
        }
        receive(&mut p, CharacterState::Standing, vec![])?;
        assert!(!p.runtime.common_skills.linked_changes.contains_key(&TEANA));
        assert_eq!(
            p.runtime.resources.dash_attack_deceleration_frame,
            super::super::super::TABLE.dash
        );
        change(&mut p)?;
        p.runtime.hp.dead = true;
        p.update(10, &Default::default(), None)?;
        assert!(!active(&p.runtime));
    }
    Ok(())
}

/// 斗神意志跨阶和降阶、同一受体重复接触、15h 创建与重放均走真实角色接收入口。
#[test]
fn battle_mage_teana_peer_swing_and_combo() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut local = actor(&a, 1, false)?;
    let mut remote = actor(&a, 1, true)?;
    for (count, expected) in [(9, 0), (10, 1), (19, 1), (20, 2), (99, 5), (100, 6), (1, 0)] {
        let t = &mut local.mage.as_mut().unwrap().teana;
        let changed = t.groove != expected;
        t.update_combo(
            &mut local.runtime,
            &mut local.skill_environment.modifier,
            count,
        )?;
        let packets = local.take_teana_effects();
        assert_eq!(packets.len(), usize::from(changed));
        for msg in packets {
            let p = SkillEffectPacket::decode_body(&msg.body)?;
            assert!(remote.receive_skill_effect(p)?);
        }
        assert_eq!(remote.mage.as_ref().unwrap().teana.groove, expected);
        assert_eq!(
            remote
                .runtime
                .common_skills
                .linked_changes
                .contains_key(&GROOVE),
            expected > 0
        );
    }
    for p in [&mut local, &mut remote] {
        change(p)?;
        receive(
            p,
            CharacterState::for_job(MageState::BellatrixSwing),
            vec![],
        )?;
        assert_eq!(p.runtime.resources.motions.attack.damage, 953.);
    }
    for _ in 0..2 {
        local.teana_hit(TARGET, [470, 230, 0], 80)?;
    }
    let packets = local.take_teana_effects();
    assert_eq!(packets.len(), 1);
    let msg = &packets[0];
    assert!(remote.receive_bellatrix_swing(SkillEffectPacket::decode_body(&msg.body)?)?);
    assert!(!remote.receive_bellatrix_swing(SkillEffectPacket::decode_body(&msg.body)?)?);
    for p in [&mut local, &mut remote] {
        receive(p, CharacterState::Standing, vec![])?;
        p.update(10, &Default::default(), None)?;
    }
    let mut packets = Vec::new();
    local.objects.publish_creations(0, &mut packets)?;
    let msg = packets
        .iter()
        .find(|m| {
            dnf_protocol::peer::StationaryObjectPacket::<37>::decode_body(&m.body)
                .is_ok_and(|p| p.index == 23024)
        })
        .context("缺少横扫爆炸")?;
    let mut bad = msg.body.clone();
    *bad.last_mut().unwrap() = 1;
    assert!(!remote.receive_mage_stationary_body(&bad, 0, 10)?);
    assert!(remote.receive_mage_stationary_body(&msg.body, 0, 10)?);
    assert!(!remote.receive_mage_stationary_body(&msg.body, 0, 10)?);
    for p in [&local, &remote] {
        assert_eq!(
            p.objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 23024)
                .count(),
            1
        );
    }
    Ok(())
}
