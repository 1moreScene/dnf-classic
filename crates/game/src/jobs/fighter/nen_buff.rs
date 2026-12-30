//! 气功师的常驻抗性、投掷选人和念兽范围附加。沿用公共的等级修正、附加时钟和目标身份。
use crate::{
    character::{
        action_entry::ActionEntryRequest,
        casting::Casting,
        equipment_effects::object_distance,
        mastery::PassiveDefense,
        runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState},
    },
    jobs::{
        common::{AreaChange, ICON_SOUND, PartyEffect},
        player::PlayerCharacter,
    },
    numeric::truncate_i32,
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::SkillTargetPacket;
use dnf_pvf::equipment::ChangeStatus;
use std::collections::BTreeSet;

/// 6DD2FA、6DD4C2 分别经 5AE5B0 和 5AD390 写入元素、异常抗性，技能消失时一同重算。
pub(crate) fn passive_defense(
    skills: &SkillCollection,
    modifier: &mut SkillModifierChain,
) -> PassiveDefense {
    let mut result = PassiveDefense::default();
    for (skill, col, tag) in [
        (29, 0, "[light resistance]"),
        (29, 1, "[dark resistance]"),
        (35, 0, "[blind resistance]"),
    ] {
        if let Some(s) = skills.skills.get(&skill).filter(|s| s.level > 0) {
            result
                .resistances
                .push((tag, s.static_data(col, Some(modifier))));
        }
    }
    result
}

/// 准备段按技能，方向选择与出手按已建立的施法实例识别。
pub(in crate::jobs) fn handles(r: &CharacterRuntime, entry: &ActionEntryRequest) -> bool {
    entry.state == CharacterState::Casting
        && (matches!(entry.arguments.as_slice(), [0, 0, 30 | 31 | 36, ..])
            || matches!(entry.arguments.as_slice(), [1] | [1, _] | [2])
                && r.casting
                    .is_some_and(|c| c.item_style == 0 && matches!(c.skill, 30 | 31 | 36)))
}

/// 6F7410..6F783C，目标的附加状态保存施放者本次等级列，后续换装不会令已交付的效果重新取值。
pub(in crate::jobs) fn enter(
    r: &mut CharacterRuntime,
    entry: ActionEntryRequest,
    m: &mut SkillModifierChain,
) -> Result<()> {
    let args = entry.arguments.as_slice();
    let id = match args {
        [0, 0, id, _, _, 2, 4, 4, 1000, 1000, _] => *id,
        [1] | [1, _] | [2] => r.casting.context("missing personal casting")?.skill,
        _ => anyhow::bail!("invalid personal casting"),
    };
    let s = r
        .skills
        .skills
        .get(&id)
        .filter(|s| s.level > 0)
        .context("unlearned personal skill")?;
    let range = s.static_data(1, Some(m)) / 2;
    if args.len() == 11 {
        ensure!(args[10] == range, "invalid personal range");
    }
    let target = if let [1, seat] = args {
        let &(key, pos) = r
            .common_skills
            .party_targets
            .iter()
            .find(|(key, _)| i32::from(key[1]) == *seat)
            .context("missing party member")?;
        ensure!(
            object_distance(r.position(), pos) < range,
            "party member out of range"
        );
        Some(key)
    } else {
        None
    };
    let cast = Casting::enter_with_rate(r, entry, 4, 2)?;
    if cast.phase == CastingPhase::Preparing {
        match id {
            36 => r.resources.play("FT_SUN_CURTAIN"),
            31 => r.resources.play("FT_FAST_FIST_BUFF"),
            _ => {}
        }
    } else if cast.phase == CastingPhase::Casting {
        let skill = &r.skills.skills[&id];
        let mut col = |c| skill.level_data(c, skill.level, Some(m));
        let buff = match id {
            // 5B7C64 原调用者只传等级，5658E0 从本职业技能表重新查值，没有第二次角色修正。
            30 => Personal::Light {
                power: skill.level_data(0, skill.level, None) - 100,
                duration: skill.level_data(1, skill.level, None),
            },
            31 => Personal::Breath {
                attack: col(0),
                duration: col(1),
                cast: col(2),
            },
            36 => Personal::Sun {
                duration: col(0),
                resistance: col(1),
                defense: col(2),
            },
            _ => anyhow::bail!("invalid personal skill"),
        };
        if let Some(target) = target.filter(|k| Some(*k) != r.network_identity) {
            r.common_skills.party_effect = Some(PartyEffect {
                priest: None,
                target,
                skill: id,
                nen: Some(buff),
                recovery_visual: None,
                bullets: None,
                changes: vec![],
                duration: 0,
                restore: None,
                sound: "",
            });
        } else {
            buff.apply(r, r.resources.now_ms, true)?;
        }
    }
    Ok(())
}

pub(in crate::jobs) enum Personal {
    Light {
        power: i32,
        duration: i32,
    },
    Breath {
        attack: i32,
        cast: i32,
        duration: i32,
    },
    Sun {
        resistance: i32,
        defense: i32,
        duration: i32,
    },
}

impl Personal {
    /// 578F40 依据附加类别替换旧对象，保留目标职业中编号相同的技能。
    pub(in crate::jobs) fn apply(self, r: &mut CharacterRuntime, now: i32, own: bool) -> Result<()> {
        let flat = |kind, value: f32| ChangeStatus {
            kind,
            percent: false,
            value,
        };
        let (category, id, duration, changes, icon, sound) = match self {
            Self::Light { power, duration } => (
                1,
                30,
                duration,
                vec![ChangeStatus {
                    kind: 4,
                    percent: true,
                    value: power as f32,
                }],
                2,
                None,
            ),
            Self::Breath {
                attack,
                cast,
                duration,
            } => (
                2,
                31,
                duration,
                vec![
                    flat(10, attack as f32),
                    flat(30, attack as f32 * 0.001),
                    flat(12, cast as f32),
                ],
                3,
                Some("BUFF_FASTFIST"),
            ),
            Self::Sun {
                resistance,
                defense,
                duration,
            } => (
                4,
                36,
                duration,
                vec![flat(23, resistance as f32), flat(32, defense as f32)],
                11,
                Some("BUFF_SUNCURTAIN"),
            ),
        };
        let effect = r
            .common_skills
            .replace_foreign(category, id, now, duration, changes);
        let source = own.then_some(id);
        match self {
            // 6F7639 只创建 CNEnchantWeapon，5B7D50 将增幅作用于武器。
            Self::Light { .. } => {
                let order = effect.order;
                r.enchant_light(duration, now, order);
            }
            // 6F7763、6F780C 将三行一并挂接给目标。
            Self::Breath { .. } => effect.register_status(category, source, 0),
            // 6F74ED 的光抗走 D2028C，仅 6F759C 的魔防另走分类零的 CNChangeStatus。
            Self::Sun { .. } => effect.register_status(0, source, 1),
        }
        r.common_skills.show_timed_icon(id, icon, now, r.height)?;
        r.resources.play(ICON_SOUND);
        if let Some(tag) = sound {
            r.resources.play(tag);
        }
        Ok(())
    }
}

/// 6E29C3..6E2ACF 的两个附加共享期限，速度按千分数折算，减伤先截断为整数百分比。
fn tiger_effect(p: &mut PlayerCharacter, target: [u16; 2]) -> Result<()> {
    let r = &mut p.runtime;
    let skill = r
        .skills
        .skills
        .get(&79)
        .filter(|s| s.level > 0)
        .context("missing WhiteTiger")?;
    let mut col = |i| skill.level_data(i, skill.level, Some(&mut p.skill_environment.modifier));
    let effect = AreaChange {
        target,
        skill: 79,
        kind: 0xa1,
        change: ChangeStatus {
            kind: 11,
            percent: true,
            value: col(12) as f32 * 0.1,
        },
        reduction: Some(truncate_i32(f64::from(col(13)) * f64::from(0.1_f32))),
        start: r.resources.now_ms,
        duration: col(7),
        icon: 0,
        sound: "",
    };
    if r.network_identity.is_none() || r.network_identity == Some(target) {
        effect.apply(r)?;
    } else {
        r.common_skills.area_changes.push(effect);
    }
    Ok(())
}

/// 6F9F88 仅控制端调用 4EA230，包含本人和同队活动对象，1A 一次发送完整名单。
pub(in crate::jobs) fn begin_tiger(p: &mut PlayerCharacter) -> Result<()> {
    let r = &mut p.runtime;
    r.common_skills.awaiting_tiger = !r.controlling;
    if !r.controlling {
        return Ok(());
    }
    let Some(identity) = r.network_identity else {
        return tiger_effect(p, [0; 2]);
    };
    let range = r.skills.skills[&79].static_data(0, Some(&mut p.skill_environment.modifier)) / 2;
    let mut targets = p
        .objects
        .collect_area(identity, r.position(), range, true, |c, ally| {
            if ally { c.network } else { None }
        });
    if !targets.contains(&identity) && !r.hp.dead {
        targets.push(identity);
    }
    for &id in &targets {
        tiger_effect(p, id)?;
    }
    p.runtime.common_skills.area_packet = Some(SkillTargetPacket {
        identity,
        skill: 79,
        targets,
    });
    Ok(())
}

/// 4EA520 不用接收时的位置重新圈选。校验同队及身份唯一性，已注销的对象跳过。
pub(in crate::jobs) fn receive_tiger(
    p: &mut PlayerCharacter,
    packet: SkillTargetPacket,
) -> Result<bool> {
    let r = &p.runtime;
    if r.controlling
        || !r.common_skills.awaiting_tiger
        || packet.skill != 79
        || r.network_identity != Some(packet.identity)
        || !packet.targets.contains(&packet.identity)
    {
        return Ok(false);
    }
    let scene = p.objects.action_scene();
    let team = scene
        .iter()
        .find(|c| c.network == Some(packet.identity))
        .and_then(|c| c.team);
    let mut seen = BTreeSet::new();
    let mut targets = vec![];
    for id in packet.targets {
        if !seen.insert(id) {
            return Ok(false);
        }
        if id != packet.identity {
            let Some(c) = scene.iter().find(|c| c.network == Some(id)) else {
                continue;
            };
            if team.is_none() || c.team != team || matches!(c.kind, crate::action::Kind::Passive(_))
            {
                return Ok(false);
            }
            if !c.alive {
                continue;
            }
        }
        targets.push(id);
    }
    p.runtime.common_skills.awaiting_tiger = false;
    for id in targets {
        tiger_effect(p, id)?;
    }
    Ok(true)
}
