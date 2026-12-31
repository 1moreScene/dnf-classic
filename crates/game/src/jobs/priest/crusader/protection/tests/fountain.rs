//! 生命源泉按真实受击帧和附加实例回放。技能量均从当前施法者的原表取得。
use super::*;
use crate::jobs::priest::crusader::{AuraActor, AuraChanges, fountain};

/// 受体按游戏帧推进状态、落地、施放反馈和天使动画。
fn frame(t: &mut PlayerCharacter, a: &Archive, now: i32) -> Result<()> {
    t.update(now, &Default::default(), None)?;
    t.apply_local_notifications()?;
    t.advance_particles(a)?;
    Ok(())
}

/// 使用普通倒地动作进入恢复，不写受击状态和动画时钟。
fn down(a: &Archive, weapon: usize) -> Result<PlayerCharacter> {
    let mut t = actor(a, 11, true)?;
    let (_, chr) = Document::for_job(a, 4)?;
    t.change_weapon(a, &chr, weapon)?;
    enter_recovery(t, a)
}

/// 两种场景都让真实动作入口建立落地标记。
fn enter_recovery(mut t: PlayerCharacter, a: &Archive) -> Result<PlayerCharacter> {
    t.runtime.physics.locally_controlled = true;
    frame(&mut t, a, 0)?;
    take(&mut t, FOUNTAIN)?.apply(&mut t.runtime, 0)?;
    t.receive_state(&crate::character::StateRequest {
        state: CharacterState::Damage,
        arguments: vec![4, 2, 0, 0, 0],
        priority: 3,
        sent: true,
    })?;
    assert_eq!(t.runtime.action.damage_phase, DamagePhase::Recovery);
    Ok(t)
}

/// 先用未受致死伤害的角色测得真实起身帧，再于该帧更新前提交致死请求。
#[test]
fn priest_fountain_rising_frame() -> Result<()> {
    let a = archive()?;
    let mut control = down(&a, 0)?;
    let mut end = None;
    for now in (10..=7000).step_by(10) {
        frame(&mut control, &a, now)?;
        if control.runtime.action.state != CharacterState::Damage {
            end = Some(now);
            break;
        }
    }
    let end = end.context("倒地未恢复")?;
    for trigger in [end, 10] {
        let mut t = down(&a, 0)?;
        let mut protected = false;
        for now in (10..=end + 7000).step_by(10) {
            if now == trigger {
                assert_eq!(t.runtime.action.state, CharacterState::Damage);
                assert_eq!(t.runtime.action.damage_phase, DamagePhase::Recovery);
                t.runtime.request_hp(-20, false)?;
                assert_eq!(t.runtime.hp.value, 1);
            }
            frame(&mut t, &a, now)?;
            protected |= t.runtime.fountain_protected();
        }
        let after = t.runtime.hp.value;
        t.runtime.request_hp(500, false)?;
        assert_eq!(
            t.runtime.hp.value, 500,
            "致死请求在 {trigger}，原起身帧 {end}，恢复后 HP {after}"
        );
        assert!(protected && after > 1);
        assert!(t.runtime.fountain_aura().is_none());
    }
    Ok(())
}

/// 决斗场 14h 已积累超过倒地保护门槛的实扣，4CCC0E 可提前起身，仍要等附加读完落地。
#[test]
fn priest_fountain_pvp_early_recovery() -> Result<()> {
    use dnf_protocol::peer::HpDamagePacket;
    let a = archive()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut t = actor(&a, 11, true)?;
    t.install_pvp_skills(&a, &table, &[])?;
    t.enter_pvp(&a)?;
    let mut t = enter_recovery(t, &a)?;
    let hp = t.runtime.attributes.integer("[hp max]")?;
    t.runtime.assign_hp(hp, true);
    assert!(t.runtime.action.damage_state_marked);
    assert!(t.runtime.request_hp(0, false)?);
    assert_eq!(t.runtime.hp.value, 1);
    t.runtime.record_damage_report(HpDamagePacket {
        target: t.runtime.network_identity.unwrap(),
        attacker: [0x111, 12],
        hp: 1,
        damage: hp,
        applied: hp - 1,
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        critical: false,
        additional: 0,
        response: 0,
    })?;
    assert_ne!(t.runtime.action.damage_state_started_ms, -1);
    frame(&mut t, &a, 10)?;
    assert_eq!(t.runtime.action.state, CharacterState::Damage);
    frame(&mut t, &a, 20)?;
    assert!(t.runtime.fountain_protected());
    for now in (30..=20 + LIFE_RECOVERY_MS).step_by(10) {
        frame(&mut t, &a, now)?;
    }
    assert!(t.runtime.hp.value > 1);
    assert!(!t.runtime.fountain_protected());
    assert!(t.runtime.fountain_aura().is_none());
    Ok(())
}

/// 一次扫描按目标交付最终能力行，检查旧成员和新进入者的三项数值。
fn scan(
    field: &mut AuraChanges,
    now: i32,
    owners: &mut [&mut PlayerCharacter],
    members: &[AuraActor],
) -> Vec<([u16; 2], dnf_pvf::equipment::ChangeStatus)> {
    field.begin(members);
    for p in owners {
        let owner = *members
            .iter()
            .find(|m| Some(m.identity) == p.runtime.network_identity)
            .unwrap();
        fountain(&mut p.runtime, now, owner, members, field);
    }
    let mut rows = vec![];
    field.append_to(&mut rows);
    rows
}

/// 只取指定成员的完整三项能力，不接受分别来自不同持有者的行。
fn check(rows: &[([u16; 2], dnf_pvf::equipment::ChangeStatus)], id: [u16; 2], values: [i32; 3]) {
    let actual: Vec<_> = rows
        .iter()
        .filter(|(target, _)| *target == id)
        .map(|(_, c)| (c.kind, c.percent, c.value))
        .collect();
    let [a, m, h] = values;
    assert_eq!(
        actual,
        [
            (10, true, a as f32 * 0.1),
            (11, true, m as f32 * 0.1),
            (34, false, h as f32)
        ],
        "{id:?}"
    );
}

/// 同一持有者被另一施法者覆盖，原圈内的自己和队友都必须与新进入者一致。
#[test]
fn priest_fountain_aura_override() -> Result<()> {
    let a = archive()?;
    let mut low = actor(&a, 11, true)?;
    let mut high = actor(&a, 12, true)?;
    high.install_skills(&a, &[[21, 5]])?;
    let mut carrier = actor(&a, 13, true)?;
    let mut field = AuraChanges::default();
    let mut members = [13, 11, 12].map(|id| AuraActor {
        identity: [0x111, id],
        position: [0; 3],
        team: 0,
        excluded: false,
    });
    for (now, caster) in [(0, &mut low), (1000, &mut high)] {
        take(caster, FOUNTAIN)?.apply(&mut carrier.runtime, now)?;
        let (radius, values) = carrier.runtime.fountain_aura().unwrap();
        members[2].position[0] = if now == 0 { radius + 1 } else { 0 };
        let rows = scan(&mut field, now, &mut [&mut carrier], &members);
        for member in &members[..if now == 0 { 2 } else { 3 }] {
            check(&rows, member.identity, values);
        }
    }
    Ok(())
}

/// 致死后的落地仍由控制端请求，恢复末帧强制切到站立后，不能留下永远等不来的阶段。
#[test]
fn priest_fountain_interrupted_landing() -> Result<()> {
    let a = archive()?;
    for weapon in 0..5 {
        let mut t = down(&a, weapon)?;
        let (_, chr) = Document::for_job(&a, 4)?;
        t.runtime.request_hp(0, false)?;
        frame(&mut t, &a, 10)?;
        assert!(t.runtime.common_skills.awaiting_damage_landing());
        t.receive_state(&crate::character::StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 3,
            sent: true,
        })?;
        t.change_weapon(&a, &chr, (weapon + 1) % 5)?;
        t.runtime.resources.motions.setCarryWeapon(weapon % 2 != 0);
        let mut requests = 0;
        let mut restored = false;
        for now in (20..=8000).step_by(10) {
            t.update(now, &Default::default(), None)?;
            if t.runtime.queue.pending.as_ref().is_some_and(|s| {
                s.state == CharacterState::Damage && s.arguments == [4, 0, 1, 400, 400]
            }) {
                requests += 1;
            }
            t.apply_local_notifications()?;
            t.advance_particles(&a)?;
            if t.runtime.fountain_aura().is_some() {
                assert_eq!(t.runtime.hp.value, 1);
            } else {
                assert!(t.runtime.hp.value > 1);
                restored = true;
                break;
            }
        }
        assert_eq!(requests, 1);
        assert!(restored);
        assert!(!t.runtime.fountain_protected());
        assert!(t.runtime.request_hp(250, true)?);
        assert_eq!(t.runtime.hp.value, 250);
    }
    Ok(())
}

/// 受体在落地帧和天使完成帧各推进一次，覆盖对等端先后接到 0C 的两种顺序。
#[test]
fn priest_fountain_peer_clock() -> Result<()> {
    use dnf_protocol::peer::{HpDamagePacket, HpPacket};
    let a = archive()?;
    for early in [false, true] {
        let mut t = down(&a, 1)?;
        let mut other = actor(&a, 11, false)?;
        let gift = take(&mut t, FOUNTAIN)?;
        let Kind::Fountain(_, f) = gift.effect else {
            unreachable!()
        };
        gift.apply(&mut other.runtime, 0)?;
        other.receive_state(&crate::character::StateRequest {
            state: CharacterState::Damage,
            arguments: vec![4, 2, 0, 0, 0],
            priority: 3,
            sent: true,
        })?;
        let id = t.runtime.network_identity.unwrap();
        let report = HpDamagePacket {
            target: id,
            attacker: [0x111, 15],
            hp: 1,
            damage: 1000,
            applied: 999,
            contact_x_bits: 0,
            contact_remaining: [0; 5],
            critical: false,
            additional: 0,
            response: 0,
        };
        other.runtime.record_damage_report(report.clone())?;
        other.runtime.assign_hp(1, true);
        t.runtime.request_hp(0, false)?;
        for p in [&mut t, &mut other] {
            step(p, 10)?;
            assert!(!p.runtime.fountain_protected());
            assert!(p.runtime.queue.pending.is_none());
            step(p, 20)?;
            assert!(p.runtime.fountain_protected());
            step(p, 1020)?;
            step(p, 1021)?;
            step(p, 20 + LIFE_RECOVERY_MS - 1)?;
            assert!(p.runtime.fountain_protected());
            assert_eq!(p.runtime.hp.value, 1);
        }
        assert!(t.runtime.request_hp(999, false)?);
        assert_eq!(t.runtime.hp.value, 1);
        assert!(!other.runtime.request_hp(999, false)?);
        step(&mut t, 20 + LIFE_RECOVERY_MS)?;
        assert_eq!(t.runtime.hp.value, 1 + f.restore);
        if !early {
            step(&mut other, 20 + LIFE_RECOVERY_MS)?;
            assert_eq!(other.runtime.hp.value, 1);
        }
        let packet = HpPacket {
            identity: id,
            requested: t.runtime.hp.value,
            decrease: 0,
        };
        other.runtime.receive_hp(&packet)?;
        other.runtime.receive_hp(&packet)?;
        for p in [&mut t, &mut other] {
            step(p, 20 + 2 * LIFE_RECOVERY_MS)?;
            assert_eq!(p.runtime.hp.value, 1 + f.restore);
            assert!(!p.runtime.fountain_protected());
            assert!(p.runtime.fountain_aura().is_none());
            assert_eq!(
                p.runtime
                    .resources
                    .outputs
                    .iter()
                    .filter(|o| matches!(o,ActionOutput::SoundResource(tag) if tag=="FOL_OUT_02"))
                    .count(),
                1
            );
        }
        assert!(
            !other
                .runtime
                .hp_outputs
                .iter()
                .any(|o| matches!(o, crate::character::hp::HpOutput::Synchronize(_)))
        );
        assert!(t.runtime.request_hp(t.runtime.hp.value + 1, true)?);
        assert_eq!(t.runtime.hp.value, 2 + f.restore);
    }
    Ok(())
}

/// 落地回调稀疏时，天使仍有单独的生成帧。保护事件不能延长到下一个更新。
#[test]
fn priest_fountain_late_angel() -> Result<()> {
    let a = archive()?;
    let mut t = down(&a, 2)?;
    t.runtime.request_hp(0, false)?;
    step(&mut t, 10)?;
    step(&mut t, 20)?;
    let deadline = 20 + LIFE_RECOVERY_MS;
    step(&mut t, deadline)?;
    assert!(!t.runtime.fountain_protected());
    assert_eq!(t.runtime.hp.value, 1);
    assert!(t.runtime.fountain_aura().is_some());
    step(&mut t, deadline + 1)?;
    assert_eq!(t.runtime.hp.value, 1);
    step(&mut t, deadline + 2)?;
    assert!(t.runtime.hp.value > 1);
    assert!(t.runtime.fountain_aura().is_none());
    Ok(())
}

/// 竞争者先后顺序由本地席位决定。强来源降级时，另一席既有实例接管全部三行。
#[test]
fn priest_fountain_same_carrier_competition() -> Result<()> {
    use crate::character::equipment_effects::StatusProjection;
    let a = archive()?;
    for reverse in [false, true] {
        let mut carrier = actor(&a, 11, !reverse)?;
        let mut other = actor(&a, 12, reverse)?;
        let mut caster = actor(&a, 13, true)?;
        let mut target = actor(&a, 14, false)?;
        let mut field = AuraChanges::default();
        let mut members = [11, 12, 14].map(|id| AuraActor {
            identity: [0x111, id],
            position: [0; 3],
            team: 0,
            excluded: false,
        });
        let id = members[2].identity;
        let mut projection = StatusProjection::default();
        let base = target.runtime.attributes.clone();
        caster.install_skills(&a, &[[21, 3]])?;
        take(&mut caster, FOUNTAIN)?.apply(&mut other.runtime, 0)?;
        for (now, level, who) in [
            (0, 5, 0),
            (250, 1, 1),
            (260, 5, 0),
            (270, 1, 0),
            (500, 1, 1),
        ] {
            // 270 仍在另一个来源的两次扫描之间，500 才重新竞争。
            caster.install_skills(&a, &[[21, level]])?;
            take(&mut caster, FOUNTAIN)?.apply(&mut carrier.runtime, now)?;
            let rows = if reverse {
                scan(&mut field, now, &mut [&mut other, &mut carrier], &members)
            } else {
                scan(&mut field, now, &mut [&mut carrier, &mut other], &members)
            };
            let winner = if who == 0 { &carrier } else { &other };
            let (_, values) = winner.runtime.fountain_aura().unwrap();
            assert_eq!(
                field.installed_source(id, 0x28).unwrap().actor,
                winner.runtime.network_identity.unwrap()
            );
            check(&rows, id, values);
            let changes = rows
                .into_iter()
                .filter_map(|(k, c)| (k == id).then_some(c))
                .collect();
            projection.sync_character(&mut target, changes)?;
            for (i, tag) in ["[attack speed]", "[move speed]"].into_iter().enumerate() {
                let diff =
                    target.runtime.attributes.get(tag)?.multiplier - base.get(tag)?.multiplier;
                assert!((diff - values[i] as f32 * 0.001).abs() < 1e-6);
            }
            let tag = "[hit recovery]";
            assert_eq!(
                target.runtime.attributes.integer(tag)? - base.integer(tag)?,
                values[2]
            );
        }
        // 换房清理成员与扫描时钟，下一帧立刻处理新坐标与相同双标识。
        let radius = carrier.runtime.fountain_aura().unwrap().0;
        carrier.leave_room_objects(510)?;
        other.leave_room_objects(510)?;
        field.clear_installed();
        members[2].position[0] = radius + 1;
        let rows = scan(&mut field, 510, &mut [&mut carrier, &mut other], &members);
        assert!(!rows.iter().any(|(k, _)| *k == id));
        members[2].position[0] = radius;
        let rows = scan(&mut field, 759, &mut [&mut carrier, &mut other], &members);
        assert!(!rows.iter().any(|(k, _)| *k == id));
        let rows = scan(&mut field, 760, &mut [&mut carrier, &mut other], &members);
        check(&rows, id, other.runtime.fountain_aura().unwrap().1);
        other.runtime.assign_hp(0, true);
        let rows = scan(&mut field, 1010, &mut [&mut carrier, &mut other], &members);
        check(&rows, id, carrier.runtime.fountain_aura().unwrap().1);
        members[2].team = 1;
        let rows = scan(&mut field, 1260, &mut [&mut carrier, &mut other], &members);
        assert!(!rows.iter().any(|(k, _)| *k == id));
    }
    Ok(())
}
