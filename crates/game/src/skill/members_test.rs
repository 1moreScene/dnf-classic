//! 技能成员的状态与所有者边界。数值只用来区分不同读写顺序。
use super::*;
use crate::{
    command::{CNCommandChecker, KeyCommand},
    global::skill::{GetSkillLevel, SetStartCoolTime},
};
use dnf_protocol::skill::{QUICK_SLOTS, SKILL_SLOT_COUNT, SkillInfo};

/// 两个等级和有区别的 MP、冷却、开场表，使错误的下标或读取顺序显式可见。
fn skill(index: i32) -> CNRDSkill {
    let data = serde_json::from_value(serde_json::json!({
        "maximum_level": 4, "seal_enable": true,
        "static_data": [], "level_info": [], "consume_mp": [8, 16],
        "cool_time": [200, 400], "start_cool_time": [11, 22],
        "consume_items": [], "linked_cooltime_skills": [],
        "weapon_effect_type": "Physical",
        "command_cool_time_reduction": 250, "command_mp_reduction": 125
    }))
    .unwrap();
    let mut skill = CNRDSkill::new(index, data);
    skill.set_learned_level(1);
    skill
}

/// 同一编号按槽位和按技能号得到不同实例。失效通知不能覆盖已有绑定。
#[test]
fn slot_identity_and_shortcut_boundaries() -> Result<()> {
    let mut skills = SkillCollection::default();
    skills.skills.insert(9, skill(9));
    skills.skills.insert(1, skill(1));
    let mut manager = CNRDSkillManager::default();
    let mut info = SkillInfo {
        skills: vec![[1, 9, 1], [216, 1, 1]],
        ..Default::default()
    };
    manager.install_slots(&info)?;
    assert!(std::ptr::eq(
        manager.getSkill(1, &skills).unwrap(),
        GetSkill(&skills, 9).unwrap()
    ));
    assert_eq!(GetSkill(&skills, 1).unwrap().index, 1);
    assert!(manager.getSkill(9, &skills).is_none());
    assert!(manager.getSkill(SKILL_SLOT_COUNT, &skills).is_none());
    let before = manager.entries.clone();
    for row in [[1, 2, 1], [7, 1, 1], [2, 2, 0], [222, 2, 1]] {
        info.skills.push(row);
        assert!(manager.install_slots(&info).is_err());
        assert_eq!(before, manager.entries);
        info.skills.pop();
    }
    let mut other = CNRDSkillManager::default();
    other.entries.resize(SKILL_SLOT_COUNT, None);
    for (key, &slot) in QUICK_SLOTS.iter().enumerate() {
        let id = 100 + i32::from(slot);
        other.setSkill(slot, id)?;
        assert_eq!(other.getQuickSlotNumber(id), Some(key));
    }
    for slot in [6, 198, 203, 204, 215] {
        other.setSkill(slot, 9)?;
        assert_eq!(other.getQuickSlotNumber(9), None);
    }
    assert!(other.setSkill(222, 9).is_err());
    manager.setSkill(6, 1)?;
    assert_eq!(manager.getSlotNumber(1), Some(6));
    assert_eq!(manager.getSlotNumber(99), None);
    Ok(())
}

/// 失学清除本次优惠与待触发。重学复用原句柄，恢复时封印与状态允许各自生效。
#[test]
fn removal_and_relearning_keep_the_same_checker() -> Result<()> {
    let mut checker = CNCommandChecker::new([]);
    let handle = checker.register(KeyCommand::new());
    let mut known = skill(1);
    known.command_bindings.commands.push(handle);
    checker.commands[handle].state = 2;
    known.setCommandEnable(false, &mut checker)?;
    known.setCommandEnable(true, &mut checker)?;
    assert_eq!(checker.commands[handle].state, 2);
    known.set_command_blocked(true, &mut checker)?;
    assert!(known.isSealFunction() && !known.isSealActiveFunction());
    assert!(known.setSealActiveFunction(true));
    assert!(!known.setSealActiveFunction(true));
    known.data.seal_enable = None;
    assert!(!known.setSealActiveFunction(false));
    known.command_advantage = true;
    assert!(known.match_commands(&checker)?.is_none());
    assert!(known.command_advantage);
    known.set_cool_time(70, 30);
    let mut skills = SkillCollection::default();
    skills.skills.insert(1, known);
    let mut manager = CNRDSkillManager::default();
    manager.install_initial(&skills, [1].into_iter())?;
    manager.pending_skill = Some(1);
    manager.install_levels(&mut skills, &mut checker, &[], |_, _| unreachable!())?;
    assert_eq!(manager.pending_skill, None);
    assert_eq!(manager.getSlotNumber(1), None);
    assert_eq!(checker.commands[handle].state, 0);
    assert!(!checker.commands[handle].enabled);
    assert!(!skills.skills[&1].command_advantage);
    manager.install_levels(&mut skills, &mut checker, &[[1, 2]], |_, _| unreachable!())?;
    assert_eq!(manager.getSlotNumber(1), Some(6));
    let restored = skills.skills.get_mut(&1).unwrap();
    assert_eq!(restored.command_bindings.commands, [handle]);
    assert_eq!(restored.levels().learned_level, 2);
    assert_eq!(restored.remaining_cool_time(40), 60);
    assert_eq!(checker.commands.len(), 1);
    restored.setCommandEnable(true, &mut checker)?;
    assert!(!checker.commands[handle].enabled);
    restored.set_command_blocked(false, &mut checker)?;
    assert!(checker.commands[handle].enabled && restored.isSealActiveFunction());
    Ok(())
}

/// 新指令解析失败、坏句柄、未知技能或重复通知都不能破坏已装入的角色。
#[test]
fn invalid_refresh_does_not_commit() -> Result<()> {
    let mut checker = CNCommandChecker::new([]);
    let mut skills = SkillCollection::default();
    skills.skills.insert(1, skill(1));
    let mut unlearned = skill(9);
    unlearned.set_learned_level(0);
    skills.skills.insert(9, unlearned);
    let mut manager = CNRDSkillManager::default();
    manager.install_initial(&skills, [1].into_iter())?;
    let slots = manager.entries.clone();
    for rows in [vec![[1, 2], [1, 3]], vec![[99, 1]]] {
        assert!(
            manager
                .install_levels(&mut skills, &mut checker, &rows, |_, _| unreachable!())
                .is_err()
        );
    }
    assert!(
        manager
            .install_levels(&mut skills, &mut checker, &[[9, 1]], |ids, staged| {
                assert_eq!(ids, &[9]);
                staged.register(KeyCommand::new());
                anyhow::bail!("broken document")
            })
            .is_err()
    );
    skills
        .skills
        .get_mut(&1)
        .unwrap()
        .command_bindings
        .commands
        .push(999);
    assert!(
        manager
            .install_levels(&mut skills, &mut checker, &[], |_, _| unreachable!())
            .is_err()
    );
    assert_eq!(manager.entries, slots);
    assert!(checker.commands.is_empty());
    assert_eq!(GetSkillLevel(&skills, 1), 1);
    assert_eq!(GetSkillLevel(&skills, 9), 0);
    Ok(())
}

/// 穿戴与临时等级逐条限幅。未学技能无加成，清临时值后恢复穿戴快照。
#[test]
fn learned_equipment_and_temporary_ranks() {
    let mut skills = SkillCollection::default();
    skills.skills.insert(1, skill(1));
    let mut other = skill(9);
    other.set_learned_level(0);
    skills.skills.insert(9, other);
    let row = |job, skill, amount| SkillLevelAdjustment { job, skill, amount };
    let mut chain = SkillModifierChain {
        job: 1,
        mode: 0,
        slots: std::array::from_fn(|_| Default::default()),
        ai: None,
    };
    skills.recalculate_levels(
        1,
        &BTreeMap::from([(1, 4), (9, 4)]),
        &[
            row(1, 1, 5),
            row(SkillLevelAdjustment::COMMON_JOB, 1, -2),
            row(1, 9, 1),
            row(2, 1, 2),
        ],
        &[row(1, 1, 1)],
        &mut chain,
    );
    assert_eq!(GetSkillLevel(&skills, 1), 3);
    assert_eq!(skills.skills[&1].levels().learned_level, 1);
    assert_eq!(GetSkillLevel(&skills, 9), 0);
    skills.clear_temporary_levels();
    assert_eq!(GetSkillLevel(&skills, 1), 2);
}

#[derive(Default)]
struct Log(Vec<(SkillDataSource, i32)>);
impl SkillValueModifier for Log {
    /// 记录截断后的输入以区分武器倍率、指令优惠与最终属性倍率。
    fn modify(&mut self, value: i32, _: i32, source: SkillDataSource, _: i32) -> i32 {
        self.0.push((source, value));
        value + 3
    }
}

/// 成功检查与扣费各自查询。临时折扣不能污染后续调用。无所有者的说明只读原表。
#[test]
fn owner_cost_and_duration_order() -> Result<()> {
    let mut s = skill(1);
    s.command_advantage = true;
    s.level = 2;
    let mut log = Log::default();
    let mut owner = SkillOwner {
        skill_mp_multiplier: 1.,
        weapon_multipliers: [1.5, 1.25, 2., 3.],
        cool_time_multiplier: 0.5,
        modifier: &mut log,
    };
    assert_eq!(s.getSpendMp(-1, Some(&mut owner), None)?, 25);
    assert_eq!(s.getSpendMp(-1, Some(&mut owner), None)?, 25);
    assert_eq!(s.getSpendMp(-1, Some(&mut owner), Some(50))?, 13);
    assert_eq!(s.mp_cost_rate, 1.);
    assert_eq!(s.getCoolTime(-1, &mut owner)?, 201);
    assert_eq!(s.cool_time(1, None)?, 200);
    s.set_learned_level(0);
    assert!(s.getCoolTime(-1, &mut owner).is_err());
    assert_eq!(s.getSpendMp(-1, Some(&mut owner), None)?, 0);
    assert_eq!(
        log.0,
        [
            (SkillDataSource::ConsumeMp, 22),
            (SkillDataSource::ConsumeMp, 22),
            (SkillDataSource::ConsumeMp, 10),
            (SkillDataSource::CoolTime, 400)
        ]
    );
    Ok(())
}

/// 负一锁定逐项读时钟并保留重复引用。开场冷却按编号覆盖，显式归零与自然到期有别。
#[test]
fn linked_clocks_lock_expiry_and_explicit_zero() -> Result<()> {
    let mut skills = SkillCollection::default();
    let mut first = skill(1);
    first.data.linked_cooltime_skills = vec![2, 99, 2, 1];
    skills.skills.insert(1, first);
    let mut second = skill(2);
    second.level = 2;
    skills.skills.insert(2, second);
    SetStartCoolTime(&mut skills, 5)?;
    assert_eq!(skills.skills[&1].remaining_cool_time(5), 11);
    assert_eq!(skills.skills[&2].remaining_cool_time(5), 22);
    let mut now = 100;
    skills.reset_cool_time(1, &mut || {
        now += 1;
        now
    })?;
    assert_eq!(now, 104);
    assert_eq!(skills.skills[&1].cool_time_end_ms, 103);
    assert_eq!(skills.skills[&2].cool_time_end_ms, 102);
    let s = skills.skills.get_mut(&1).unwrap();
    s.resetCurrentCoolTime(105);
    assert!(s.isInCoolTime(200));
    let request = CoolTimeRequest {
        level: -1,
        multiplier: 1.,
        duration_override_ms: Some(0),
        now_ms: 200,
    };
    assert_eq!(skills.start_cool_time(1, request, None)?, 0);
    assert_eq!(skills.skills[&2].cool_time_end_ms, 200);
    assert_eq!(
        skills.start_cool_time(
            1,
            CoolTimeRequest {
                duration_override_ms: Some(-1),
                ..request
            },
            None
        )?,
        200
    );
    let s = skills.skills.get_mut(&1).unwrap();
    s.resetCurrentCoolTime(350);
    assert_eq!(s.cool_time_end_ms, 350);
    s.resetCurrentCoolTime(360);
    assert_eq!(s.remaining_cool_time(360), -10);
    s.set_cool_time(3, i32::MAX - 1);
    assert!(s.isInCoolTime(i32::MIN));
    assert!(!s.isInCoolTime(i32::MIN + 1));
    assert!(
        skills
            .start_cool_time(
                1,
                CoolTimeRequest {
                    multiplier: f32::NAN,
                    ..request
                },
                None
            )
            .is_err()
    );
    Ok(())
}

/// 缺失分类时即使技能面板有缺省页，元素精通与念气类判定仍然不能通过。
#[test]
fn skill_class_uses_declared_value() {
    let mut s = skill(1);
    for class in [None, Some(CNRDSkill::ELEMENTAL_SKILL_CLASS), Some(CNRDSkill::NEN_SKILL_CLASS)] {
        s.data.skill_class = class;
        assert_eq!(s.isSkillClassType(CNRDSkill::ELEMENTAL_SKILL_CLASS), class == Some(0));
        assert_eq!(s.isSkillClassType(CNRDSkill::NEN_SKILL_CLASS), class == Some(1));
    }
}

/// 状态允许技能时仍能单独封印指令。取消封印不应绕过动作窗口，也不能抹掉长按记录。
#[test]
fn state_gate_is_independent_of_command_seal() -> Result<()> {
    let mut checker = CNCommandChecker::new([]);
    let handle = checker.register(KeyCommand::new());
    let mut known = skill(1);
    known.command_bindings.commands.push(handle);
    checker.commands[handle].state = 2;
    known.setCommandEnable(true, &mut checker)?;
    known.set_command_blocked(true, &mut checker)?;
    assert!(known.IsCommandEnable());
    assert!(!checker.commands[handle].enabled);
    known.setCommandEnable(false, &mut checker)?;
    known.set_command_blocked(false, &mut checker)?;
    assert!(!known.IsCommandEnable());
    assert!(!checker.commands[handle].enabled);
    known.setCommandEnable(true, &mut checker)?;
    assert!(known.IsCommandEnable());
    assert!(checker.commands[handle].enabled);
    assert_eq!(checker.commands[handle].state, 2);
    Ok(())
}
