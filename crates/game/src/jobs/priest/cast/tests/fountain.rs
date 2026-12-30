//! 生命源泉首次使用只交付 MP 与材料，冷却和次数等待 777406、777416 的出手。
use super::*;

/// 按实际消耗表备足材料，避免把审阅现场的道具编号或每次消耗固化到用例中。
fn stock(p: &mut PlayerCharacter) -> Result<()> {
    let s = &p.runtime.skills.skills[&21];
    for (i, item) in s.data.consume_items.iter().enumerate() {
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: (73 + i).try_into()?,
                id: item.item.try_into()?,
                additional: item
                    .first_level_amount
                    .max(item.maximum_level_amount)
                    .try_into()?,
                ..Default::default()
            });
    }
    Ok(())
}

/// 重现统一审阅第 2 项。实际快捷键发动，在本人首次挂上附加的同一帧核对冷却与消耗次数。
#[test]
fn priest_common_fountain_use() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 21, 1, 0)?;
    stock(&mut p)?;
    frame(&mut p, 10, true)?;
    let now = advance(&mut p, CastingPhase::Casting)?;
    let s = &p.runtime.skills.skills[&21];
    let cd = s.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
    assert!(p.runtime.fountain_aura().is_some());
    assert_eq!(
        (
            s.remaining_cool_time(now),
            p.usage.use_counts.get(&21).copied().unwrap_or_default()
        ),
        (cd, 1),
        "出手时刻 {now}，有效等级 {}，次数上限 {}",
        s.level,
        s.limit_count(-1)?
    );
    Ok(())
}

/// 准备被打断、选择时被打断及没有材料的失败请求都不扣次数；已提交的一次材料请求不会重复。
#[test]
fn priest_common_fountain_interrupted() -> Result<()> {
    let a = archive()?;
    for step in 0..3 {
        let mut p = actor(&a, 21, 1, 2)?;
        p.usage.has_inventory = true;
        if step != 0 {
            stock(&mut p)?;
        }
        let pos = p.runtime.position();
        p.runtime.set_party_targets([(OWNER, pos), (OTHER, pos)]);
        let mp0 = p.usage.mp.value;
        let expected =
            p.runtime.skills.skills[&21].mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
        frame(&mut p, 10, true)?;
        let debit = p.skill_environment.inventory.take_request();
        if step == 0 {
            assert!(debit.is_none());
            assert_eq!(p.usage.mp.value, mp0);
            assert!(p.runtime.casting.is_none());
        } else {
            assert_eq!(p.usage.mp.value, mp0 - expected);
            let debit = debit.context("生命源泉未提交材料")?;
            assert_eq!(
                debit.len(),
                p.runtime.skills.skills[&21].data.consume_items.len()
            );
            if step == 2 {
                advance(&mut p, CastingPhase::Recovery)?;
            }
            assert!(p.runtime.casting.is_some());
            let now = p.runtime.resources.now_ms;
            p.leave_room_objects(now + 10)?;
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(p.receive_state(&request(vec![1])).is_err());
        }
        assert!(p.runtime.fountain_aura().is_none());
        assert!(!p.runtime.has_party_effect());
        assert!(p.skill_environment.inventory.take_request().is_none());
        assert!(!p.usage.use_counts.contains_key(&21));
        assert!(!p.runtime.skills.skills[&21].is_in_cool_time(p.runtime.resources.now_ms));
    }
    Ok(())
}

/// 真实快捷键在冷却期间和耗尽次数后均不可再次使用。装备提高等级后按新等级的实际次数继续。
#[test]
fn priest_common_fountain_limit() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 21, 1, 3)?;
    p.usage.has_inventory = true;
    stock(&mut p)?;
    let s = &p.runtime.skills.skills[&21];
    let limit = s.limit_count(-1)?;
    let level = s
        .data
        .limit_count
        .iter()
        .position(|&v| v > limit)
        .context("原表无次数成长")? as i32
        + 1;
    p.usage.use_counts.insert(21, limit - 1);
    frame(&mut p, 10, true)?;
    assert!(p.skill_environment.inventory.take_request().is_some());
    assert_eq!(p.usage.use_counts[&21], limit - 1);
    let now = advance(&mut p, CastingPhase::Casting)?;
    let end = p.runtime.skills.skills[&21].cool_time_end_ms;
    assert!(end > now);
    assert_eq!(p.usage.use_counts[&21], limit);
    assert!(p.skill_environment.inventory.take_request().is_none());
    assert!(p.receive_state(&request(vec![1])).is_err());
    assert_eq!(p.usage.use_counts[&21], limit);
    assert_eq!(p.runtime.skills.skills[&21].cool_time_end_ms, end);
    frame(&mut p, end - 2, false)?;
    let action = p.skill_shortcut(21).0;
    assert_eq!(p.shortcut_reason(21, action).0, Some("cooldown"));
    frame(&mut p, end - 1, true)?;
    assert!(p.runtime.casting.is_none());
    frame(&mut p, end, false)?;
    let action = p.skill_shortcut(21).0;
    assert_eq!(p.shortcut_reason(21, action).0, Some("limit"));
    frame(&mut p, end + 10, true)?;
    assert!(p.runtime.casting.is_none());
    assert_eq!(p.usage.use_counts[&21], limit);
    assert!(p.skill_environment.inventory.take_request().is_none());
    p.equipment_skill_level("priest", 21, level - 1);
    assert_eq!(p.runtime.skills.skills[&21].level, level);
    frame(&mut p, end + 20, false)?;
    frame(&mut p, end + 30, true)?;
    assert!(p.runtime.casting.is_some());
    assert!(p.skill_environment.inventory.take_request().is_some());
    advance(&mut p, CastingPhase::Casting)?;
    assert_eq!(p.usage.use_counts[&21], limit + 1);
    Ok(())
}

/// 在准备阶段换武器与装备等级，出手时读取新等级、关联技能、武器与角色倍率。两种开关各自独立。
#[test]
fn priest_common_fountain_switches() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    for (auto_cd, auto_count) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let mut p = actor(&a, 21, 1, 0)?;
        p.install_skills(&a, &[[21, 1], [1, 1]])?;
        let slots = &mut p.runtime.skill_input.entries;
        let slot = slots
            .iter()
            .position(|e| *e == Some(21))
            .context("生命源泉未登记")?;
        slots.swap(0, slot);
        frame(&mut p, 1, false)?;
        stock(&mut p)?;
        let s = p.runtime.skills.skills.get_mut(&21).unwrap();
        s.data.auto_cooltime_apply = auto_cd;
        s.data.auto_limit_count_reduce = auto_count;
        s.data.cool_time[0] = 9137;
        s.data.cool_time[1] = 7171;
        s.data.linked_cooltime_skills.push(1);
        let initial = s.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
        frame(&mut p, 10, true)?;
        assert_eq!(
            p.usage.use_counts.get(&21).copied().unwrap_or(0),
            auto_count
        );
        assert_eq!(
            p.runtime.skills.skills[&21].is_in_cool_time(10),
            auto_cd != 0
        );
        p.change_weapon(&a, &doc, 4)?;
        p.equipment_skill_level("priest", 21, 1);
        // 内存中模拟换装和附加修正。逐项修改值后再用角色倍率，防止只读取冷却原列。
        let modifier = &mut p.skill_environment.modifier;
        let rule = |amount| crate::skill::SkillModification {
            job: 4,
            skill: 21,
            index: 0,
            operation: 0,
            amount,
            source: crate::skill::SkillDataSource::CoolTime,
            mode: modifier.mode,
        };
        modifier.slots[9].equipment.push(rule(47));
        modifier.slots[9].appendage.push(rule(-31));
        p.runtime.attributes.cool_time_multiplier = 0.75;
        let now = advance(&mut p, CastingPhase::Casting)?;
        let s = &p.runtime.skills.skills[&21];
        assert_eq!(s.level, 2);
        let changed = s.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
        assert_ne!(initial, changed);
        assert_eq!(changed, (s.cool_time(-1, None)? + 47 - 31) * 3 / 4);
        let end = if auto_cd == 0 {
            now + changed
        } else {
            10 + initial
        };
        assert_eq!(s.cool_time_end_ms, end);
        assert_eq!(p.runtime.skills.skills[&1].cool_time_end_ms, end);
        assert_eq!(p.usage.use_counts.get(&21), Some(&1));
    }
    Ok(())
}

/// 77725E 对于离场的目标也走出手。4DB550 只让控制席启动冷却，4F5F90 仍由施法者两份副本计次。
#[test]
fn priest_common_fountain_remote() -> Result<()> {
    let a = archive()?;
    for left in [false, true] {
        let mut p = actor(&a, 21, 1, 4)?;
        stock(&mut p)?;
        let pos = p.runtime.position();
        p.runtime.set_party_targets([(OWNER, pos), (OTHER, pos)]);
        frame(&mut p, 10, true)?;
        let now = advance(&mut p, CastingPhase::Recovery)?;
        p.runtime.controlling = false;
        p.runtime.physics.locally_controlled = false;
        p.skill_environment.controlling = false;
        if left {
            p.runtime.set_party_targets([(OWNER, pos)]);
        }
        let state = request(vec![1, i32::from(OTHER[1])]);
        p.receive_state(&state)?;
        assert_eq!(p.usage.use_counts[&21], 1);
        assert!(!p.runtime.skills.skills[&21].is_in_cool_time(now));
        assert!(p.runtime.fountain_aura().is_none());
        let delivery = p.take_party_delivery(now);
        assert_eq!(delivery.is_some(), !left);
        if let Some((target, apply)) = delivery {
            assert_eq!(target, OTHER);
            let mut member = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 0)?;
            member.runtime.network_identity = Some(OTHER);
            apply(&mut member)?;
            assert!(member.runtime.fountain_aura().is_some());
            assert!(!member.usage.use_counts.contains_key(&21));
        }
        assert!(p.receive_state(&state).is_err());
        assert_eq!(p.usage.use_counts[&21], 1);
        assert!(!p.runtime.has_party_effect());
    }
    Ok(())
}

/// 决斗场开场只装 [start cool time]。届满后正常按快捷键出手，首次计次并从该帧重算冷却。
#[test]
fn priest_common_fountain_pvp() -> Result<()> {
    let a = archive()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut p = actor(&a, 21, 1, 1)?;
    p.install_pvp_skills(&a, &table, &[])?;
    p.usage.has_inventory = true;
    stock(&mut p)?;
    let start = p.runtime.skills.skills[&21].start_cool_time_ms(-1);
    assert!(start > 0);
    p.pvp_start_cool_times(0)?;
    frame(&mut p, start - 1, true)?;
    assert!(p.runtime.casting.is_none());
    assert!(!p.usage.use_counts.contains_key(&21));
    assert_eq!(p.runtime.skills.skills[&21].cool_time_end_ms, start);
    frame(&mut p, start, false)?;
    frame(&mut p, start + 10, true)?;
    assert!(!p.usage.use_counts.contains_key(&21));
    let now = advance(&mut p, CastingPhase::Casting)?;
    let s = &p.runtime.skills.skills[&21];
    assert_eq!(
        s.remaining_cool_time(now),
        s.cool_time(-1, Some(&mut p.skill_environment.owner()))?
    );
    assert_eq!(p.usage.use_counts[&21], 1);
    Ok(())
}

/// 方向按下前失去队友时维持选人。已确认后离场或死亡则丢弃附加，不再向施法者补发或重复结算。
#[test]
fn priest_common_fountain_target_lost() -> Result<()> {
    use crate::character::input::LogicalKey;
    use crate::jobs::priest::crusader::deliver;
    let a = archive()?;
    for (before, dead) in [(true, false), (false, false), (false, true)] {
        let mut p = actor(&a, 21, 1, 2)?;
        stock(&mut p)?;
        let pos = p.runtime.position();
        p.runtime.set_party_targets([(OWNER, pos), (OTHER, pos)]);
        frame(&mut p, 10, true)?;
        let now = advance(&mut p, CastingPhase::Recovery)? + 10;
        if before {
            p.runtime.set_party_targets([(OWNER, pos)]);
        }
        let mut keys = BindingInputContext::default();
        let bindings = &mut p.skill_environment.bindings;
        keys.primary
            .set_key(bindings.keys[&(LogicalKey::Right as i32)].key, true);
        let held = bindings.sample(&mut keys, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        if before {
            assert!(p.runtime.personal_cast().is_some());
            assert!(!p.runtime.has_party_effect());
            assert!(!p.runtime.skills.skills[&21].is_in_cool_time(now));
            assert!(!p.usage.use_counts.contains_key(&21));
            continue;
        }
        assert!(p.runtime.has_party_effect());
        let end = p.runtime.skills.skills[&21].cool_time_end_ms;
        assert!(end > now);
        assert_eq!(p.usage.use_counts[&21], 1);
        if dead {
            let mut member = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 0)?;
            member.runtime.network_identity = Some(OTHER);
            member.runtime.assign_hp(0, true);
            assert!(member.runtime.hp.dead);
            deliver(&mut [&mut p, &mut member])?;
            assert!(member.runtime.fountain_aura().is_none());
            assert!(!member.usage.use_counts.contains_key(&21));
        } else {
            p.runtime.set_party_targets([(OWNER, pos)]);
            deliver(&mut [&mut p])?;
        }
        assert!(!p.runtime.has_party_effect());
        assert!(p.runtime.fountain_aura().is_none());
        assert_eq!(p.runtime.skills.skills[&21].cool_time_end_ms, end);
        assert_eq!(p.usage.use_counts[&21], 1);
    }
    Ok(())
}
