use super::*;
use crate::jobs::at_gunner::at_mechanic::{g0_destination, g0_position, g0_overlay};
use crate::skill::{
    CNRDSkill, SkillDataSource, SkillDataTables, SkillModification, SkillModifierChain,
    SkillOwner,
};
use anyhow::Result;
use dnf_pvf::{Archive, skill::SkillDocument};

/// 同一组起点和角色坐标经原 66E166 指令在左右两个方向测得。
#[test]
fn at_mechanic_gseries_g0_coordinates() {
    for right in [false, true] {
        let from = [270, 215, 130];
        let end = g0_destination([300, 210, 2], right);
        assert_eq!(end, [if right { 340 } else { 260 }, 210, 88]);
        assert_eq!(g0_position(from, end, 0), from);
        assert_eq!(
            g0_position(from, end, 75),
            [if right { 287 } else { 267 }, 213, 119]
        );
        assert_eq!(g0_position(from, end, 150), end);
        assert_eq!(g0_overlay(0), None);
        assert_eq!(g0_overlay(75), Some((2, [255, 255, 255, 127])));
    }
}

/// 从实际 PVF 各自装入地下城或决斗场的四份技能表，所有者修正照常生效。
fn load(a: &Archive, level: i32, mode: i32) -> Result<(SkillCollection, SkillModifierChain)> {
    let mut skills = SkillCollection::default();
    for (id, name) in [(79, "g1"), (80, "g2"), (81, "g3"), (95, "gextension")] {
        let doc = SkillDocument::parse(&a.read(&format!("skill/atgunner/{name}.skl"))?)?;
        let mut skill = CNRDSkill::new(
            id,
            SkillDataTables::from_document(&doc, 5, mode.try_into()?)?,
        );
        skill.set_learned_level(if id == 95 { level } else { 1 });
        skills.skills.insert(id, skill);
    }
    Ok((
        skills,
        SkillModifierChain {
            job: 5,
            mode,
            slots: Default::default(),
            ai: None,
        },
    ))
}

/// 使用 tests/test_at_mechanic_gseries.py 中同一组 x86 消费点，观察延时、倍率和两种消耗。
fn sample(
    ext: &GExtension,
    skills: &SkillCollection,
    owner: &mut SkillModifierChain,
) -> (i32, i32, i32, i32, f32) {
    let g1 = &skills.skills[&79];
    let g2 = &skills.skills[&80];
    let g3 = &skills.skills[&81];
    let extension = crate::global::skill::GetIntData(g2, 2, Some(owner));
    let percent =
        100 + crate::global::skill::GetLevelData(g1, 3, g1.level, Some(owner)) + crate::global::skill::GetLevelData(g3, 3, g3.level, Some(owner));
    let interval = crate::global::skill::GetIntData(g1, 3, Some(owner));
    let amount = crate::global::skill::GetLevelData(g1, 5, g1.level, Some(owner));
    assert_eq!(g2.mp_cost_rate, g3.mp_cost_rate);
    (
        (15000 - ext.duration(skills, owner, extension)).max(0),
        ext.attack(skills, owner, percent),
        ext.cooldown(skills, owner, interval),
        ext.return_mp(skills, owner, amount),
        g2.mp_cost_rate,
    )
}

/// 对照原 CPU 的单精度常数取整、PVP 覆盖、MP 登记时机以及注销恢复。
#[test]
fn at_mechanic_gseries_extension() -> Result<()> {
    let a = crate::test_archive()?;
    for (level, count, mode, expected) in [
        (0, 1, 0, (5000, 110, 5000, 40, 1.)),
        (1, 1, 0, (4960, 110, 4979, 39, 0.996)),
        (1, 4, 0, (4840, 111, 4919, 39, 0.99)),
        (10, 1, 0, (4640, 113, 4819, 38, 0.952)),
        (10, 5, 0, (3200, 126, 4099, 35, 0.88)),
        (10, 9, 0, (3200, 126, 4099, 35, 0.88)),
        (10, 1, 4, (9820, 113, 4819, 38, 0.952)),
    ] {
        let (mut skills, mut owner) = load(&a, level, mode)?;
        let mut ext = GExtension::default();
        ext.on_cast(&mut skills, &mut owner, true);
        if level == 1 {
            assert_eq!(skills.skills[&80].mp_cost_rate, 0.998);
        }
        for _ in 0..count {
            ext.on_cast(&mut skills, &mut owner, false);
        }
        assert_eq!(sample(&ext, &skills, &mut owner), expected);
        ext.on_removed(&mut skills);
        assert_eq!(skills.skills[&80].mp_cost_rate, 1.);
        assert_eq!(skills.skills[&81].mp_cost_rate, 1.);
    }
    Ok(())
}

/// 修改静态及等级列后继续通过技能消耗、装备、附加效果和指令优惠计算。
#[test]
fn at_mechanic_gseries_modified() -> Result<()> {
    let a = crate::test_archive()?;
    let (mut skills, mut owner) = load(&a, 10, 0)?;
    let passive = &mut skills.skills.get_mut(&95).unwrap().data;
    passive.static_data[0] = 2;
    for (column, value) in passive.level_info.iter_mut().zip([15, 23, 37, 48]) {
        column[9] = value;
    }
    let mut ext = GExtension::default();
    ext.on_cast(&mut skills, &mut owner, true);
    ext.on_cast(&mut skills, &mut owner, false);
    assert_eq!(
        sample(&ext, &skills, &mut owner),
        (4850, 112, 4814, 36, 0.904)
    );
    for _ in 0..2 {
        ext.on_cast(&mut skills, &mut owner, false);
    }
    assert_eq!(
        sample(&ext, &skills, &mut owner),
        (4700, 115, 4629, 36, 0.904)
    );
    let rule = SkillModification {
        job: 5,
        skill: 95,
        index: 1,
        operation: 0,
        amount: 1,
        source: SkillDataSource::LevelInfo,
        mode: 0,
    };
    owner.slots[0].equipment.push(SkillModification {
        source: SkillDataSource::StaticData,
        index: 0,
        ..rule.clone()
    });
    owner.slots[0].appendage.push(rule);
    // 计数已超过旧上限。装备提升 S0 后立即使用三次，下一次登记前的 MP 倍率不变。
    assert_eq!(ext.attack(&skills, &mut owner, 110), 117);
    let g2 = skills.skills.get_mut(&80).unwrap();
    let mut cost = SkillOwner {
        skill_mp_multiplier: 1.,
        weapon_multipliers: [1., 1., 1.1, 1.],
        cool_time_multiplier: 1.,
        modifier: &mut owner,
    };
    // 女枪 80 的 [skill command advantage] 第二项为 MP 优惠，普通快捷键不扣这一项。
    assert_eq!(g2.mp_cost(-1, Some(&mut cost))?, 39);
    g2.command_advantage = true;
    assert_eq!(g2.mp_cost(-1, Some(&mut cost))?, 38);
    ext.on_cast(&mut skills, &mut owner, false);
    assert_eq!(skills.skills[&80].mp_cost_rate, 0.856);
    Ok(())
}
