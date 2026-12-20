//! CNSwordman 的施法语音、等级列与附加效果。施法中断、重放、图标和寿命沿用公共状态 14。
use crate::{
    character::{
        player_skill_environment::PlayerSkillEnvironment, runtime_resources::CharacterResources,
    },
    jobs::common::TimedEffect,
    skill::CNRDSkill,
};
use anyhow::Result;
use dnf_pvf::equipment::ChangeStatus;

pub(crate) const AUTO_GUARD: i32 = 3;
pub(crate) const RECKLESS: i32 = 40;
pub(super) const OVERDRIVE: i32 = 38;

/// 783F90 极鬼剑术（斩铁式）。同类上限来自静态列零，防御变化按触发时的生效等级保存。
pub(crate) fn critical(
    skills: &crate::skill::SkillCollection,
    env: &mut PlayerSkillEnvironment,
) -> Option<crate::jobs::SkillStatusChange> {
    let s = skills.skills.get(&91).filter(|s| s.level > 0)?;
    Some(crate::jobs::SkillStatusChange {
        kind: 0x42,
        duration: s.static_data(1, Some(env)),
        change: ChangeStatus {
            kind: 5,
            percent: false,
            value: s.level_data(0, s.level, Some(env)).wrapping_neg() as f32,
        },
        limit: s.static_data(0, Some(env)),
        dispellable: true,
    })
}

#[cfg(test)]
mod tests;

/// 78C554 和 78DE3D 分开检查输入，接收端同样限定职业与已接入技能。
pub(crate) fn accepts(id: i32) -> bool {
    matches!(id, AUTO_GUARD | OVERDRIVE | RECKLESS)
}

/// 79F9FC 按当前施法技能选取语音。自动格挡在成功挂接时才播放效果音。
pub(crate) fn start(id: i32, resources: &mut CharacterResources) {
    if id == RECKLESS {
        resources.play("SM_CONGESTION");
    } else if id == OVERDRIVE {
        resources.play("SM_OVERDRIVE");
    }
}

/// 792110 在回到站立时按实际等级取值。破极兵刃的两个能力共用一个期限和图标槽。
pub(crate) fn finish(
    skill: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    effect: &mut TimedEffect,
    resources: &mut CharacterResources,
) -> Result<()> {
    let mut value = |column| skill.level_data(column, skill.level, Some(env));
    match skill.index {
        AUTO_GUARD => {
            effect.duration = value(1);
            effect.icon = 48;
            resources.play("AUTO_GUARD");
        }
        // 792347、5C8AE0、5C8A10。装备防御按百分数减少，速度由公共投影按千分值处理。
        RECKLESS => {
            effect.duration = value(0);
            effect.icon = 12;
            for (kind, percent, amount) in [
                (0, false, value(1)), (5, true, -value(2)), (32, true, -value(3)),
                (1, false, -value(4)), (11, false, value(5)), (10, false, value(6)),
            ] {
                effect.changes.push(ChangeStatus { kind, percent, value: amount as f32 });
            }
            effect.changes.push(ChangeStatus { kind: 26, percent: false, value: value(7) as f32 });
            resources.play("BUFF_CONGESTION");
        }
        OVERDRIVE => {
            effect.duration = value(0);
            effect.changes = vec![
                ChangeStatus {
                    kind: 4,
                    percent: false,
                    value: value(2) as f32,
                },
                ChangeStatus {
                    kind: 15,
                    percent: false,
                    value: value(3) as f32 * 0.1,
                },
            ];
            effect.icon = 7;
            effect.weapon_wear_percent = Some(value(1));
            resources.play("BUFF_OVERDRIVE");
        }
        _ => anyhow::bail!("unknown swordman buff"),
    }
    Ok(())
}

/// 791C61 按当前有效技能等级重写 +3B74，未学习时撤销原有数值。
pub(crate) fn refresh_wear(
    r: &mut crate::character::runtime::CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
) {
    r.resources.statuses.wear.weapon_reduction = r
        .skills
        .skills
        .get(&39)
        .filter(|s| s.level > 0)
        .map_or(0, |s| s.level_data(0, s.level, Some(env)));
}
