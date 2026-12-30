//! 4D4FA0 → 4CFF50 的装配顺序。角色技能实例、命令和装备修正沿用玩家入口。
use super::*;
use dnf_pvf::monster::ai::character::Profile;

/// 4D5045 先装快捷表，再装普通表。等级为零的声明在两表装完后重新读取，最后应用区间覆盖。
pub(super) fn prepare(
    pvf: &Archive,
    player: &mut PlayerCharacter,
    profile: &Profile,
) -> Result<Vec<[u8; 2]>> {
    let rows = profile.quick_skills.iter().chain(&profile.skills);
    player.load_skill_instances(pvf, rows.clone().map(|r| r[0]))?;
    let skills = &player.runtime.skills.skills;
    let mut levels = BTreeMap::new();
    for &[id, rank] in rows.clone() {
        let data = &skills[&id].data;
        levels.insert(
            id,
            if rank > 0 {
                rank.min(data.maximum_level)
            } else {
                1
            },
        );
    }
    let level = i32::from(player.runtime.level);
    for &[id, rank] in rows {
        if rank == 0 {
            let learning = &skills[&id].data.learning;
            levels.insert(
                id,
                learning
                    .level_for_apc(level)
                    .with_context(|| format!("invalid APC level interval for skill {id}"))?,
            );
        }
    }
    for &[id, rank, low, high] in &profile.custom_levels {
        if (low..=high).contains(&level)
            && let Some(current) = levels.get_mut(&id)
        {
            *current = rank;
        }
    }
    // 4D5160…4D5189 只给主动技能分配前六个空格。其它已学技能仍会安装指令。
    player.runtime.skill_input.entries = profile
        .quick_skills
        .iter()
        .map(|r| r[0])
        .filter(|id| skills[id].data.skill_type == crate::skill::SkillType::Active)
        .take(player.runtime.skill_input.shortcuts_pressed.len())
        .map(Some)
        .collect();
    levels
        .into_iter()
        .map(|(id, rank)| Ok([id.try_into()?, rank.try_into()?]))
        .collect()
}
