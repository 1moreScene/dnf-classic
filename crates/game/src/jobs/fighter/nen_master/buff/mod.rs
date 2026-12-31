//! 气功师的常驻抗性、投掷选人和念兽范围附加。沿用公共的等级修正、附加时钟和目标身份。
use dnf_pvf::equipment::change_status as stat;
use crate::character::casting::args as cast_arg;
use crate::jobs::constants::fighter as skill_id;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    character::{
        casting::{Casting, PersonalTarget, PreparedCast},
        mastery::PassiveDefense,
        runtime::CharacterRuntime,
        state::CastingPhase,
    },
    jobs::common::{AreaChange, ICON_SOUND, PartyEffect},
    numeric::truncate_i32,
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use super::{Fighter, nen_aura::WHITE_TIGER};
use crate::passive_object::ObjectWorld;
use dnf_protocol::peer::SkillTargetPacket;

/// 6DD2FA、6DD4C2 分别经 5AE5B0 和 5AD390 写入元素、异常抗性，技能消失时一同重算。
pub(crate) fn passive_defense(
    skills: &SkillCollection,
    modifier: &mut SkillModifierChain,
) -> PassiveDefense {
    let mut result = PassiveDefense::default();
    for (skill, col, tag) in [
        (skill_id::LIGHT_FRIENDSHIP, 0, "[light resistance]"),
        (skill_id::LIGHT_FRIENDSHIP, 1, "[dark resistance]"),
        (skill_id::BLIND_TOLERANCE_UP, 0, "[blind resistance]"),
    ] {
        if let Some(s) = GetSkill(skills, skill).filter(|s| s.level > 0) {
            result
                .resistances
                .push((tag, GetIntData(s, col, Some(modifier))));
        }
    }
    result
}

/// 6F7410 选人时在旧状态核对距离，提交时只使用已确认的受体。
pub(super) fn resolve_cast(
    r: &CharacterRuntime, args: &[i32], id: i32, m: &mut SkillModifierChain,
) -> Result<PreparedCast> {
    ensure!(matches!(args, [cast_arg::PREPARING, cast_arg::NORMAL, _, _, _, 2, cast_arg::CAST, cast_arg::CAST, 1000, 1000, _] | [cast_arg::CASTING] | [cast_arg::CASTING, _] | [cast_arg::RECOVERY]),
        "invalid personal casting");
    let s = GetSkill(&r.skills, id)
        .filter(|s| s.level > 0)
        .context("unlearned personal skill")?;
    let range = GetIntData(s, 1, Some(m)) / 2;
    if args.len() == 11 {
        ensure!(args[10] == range, "invalid personal range");
    }
    let target = if let [cast_arg::CASTING, seat] = args {
        let &(key, pos) = r
            .common_skills
            .party_targets
            .iter()
            .find(|(key, _)| i32::from(key[1]) == *seat)
            .context("missing party member")?;
        ensure!(
            crate::global::motion::GetDistanceObject(r.position(), pos, false) < range,
            "party member out of range"
        );
        Some(key)
    } else {
        None
    };
    Ok(PreparedCast {
        cast: Casting::resolve_job(r, args)?,
        target: target.map_or(PersonalTarget::SelfCast, PersonalTarget::Member),
    })
}

/// 6F7410..6F783C 出手按施放者本次等级读取各列，后续换装不改变已交付的效果。
pub(super) fn enter(
    r: &mut CharacterRuntime, cast: Casting, target: PersonalTarget, m: &mut SkillModifierChain,
) -> Result<()> {
    let id = cast.skill;
    if cast.phase == CastingPhase::Preparing {
        match id {
            skill_id::LIGHT_TOLERANCE_UP => r.resources.play("FT_SUN_CURTAIN"),
            skill_id::ATTACK_SPEED_UP => r.resources.play("FT_FAST_FIST_BUFF"),
            _ => {}
        }
    } else if cast.phase == CastingPhase::Casting {
        let skill = &r.skills.skills[&id];
        let mut col = |c| GetLevelData(skill, c, skill.level, Some(m));
        let buff = match id {
            // 5B7C64 原调用者只传等级，5658E0 从本职业技能表重新查值，没有第二次角色修正。
            skill_id::LIGHT_ENCHANT_WEAPON => Personal::Light {
                power: GetLevelData(skill, 0, skill.level, None) - 100,
                duration: GetLevelData(skill, 1, skill.level, None),
            },
            skill_id::ATTACK_SPEED_UP => Personal::Breath {
                attack: col(0),
                duration: col(1),
                cast: col(2),
            },
            skill_id::LIGHT_TOLERANCE_UP => Personal::Sun {
                duration: col(0),
                resistance: col(1),
                defense: col(2),
            },
            _ => anyhow::bail!("invalid personal skill"),
        };
        if let PersonalTarget::Member(target) = target && Some(target) != r.network_identity {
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
        let flat = |kind, value: f32| crate::global::status::CreateChangeStatus(kind, false, value);
        let (category, id, duration, changes, icon, sound) = match self {
            Self::Light { power, duration } => (
                1,
                30,
                duration,
                vec![crate::global::status::CreateChangeStatus(
                    stat::PHYSICAL_ATTACK,
                    true,
                    power as f32,
                )],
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
                    flat(stat::ATTACK_SPEED, attack as f32),
                    flat(stat::EXTRA_SPEED_RATE, attack as f32 * 0.001),
                    flat(stat::CAST_SPEED, cast as f32),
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
                vec![
                    flat(stat::LIGHT_RESISTANCE, resistance as f32),
                    flat(stat::MAGICAL_DEFENSE, defense as f32),
                ],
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
fn tiger_effect(r: &mut CharacterRuntime, m: &mut SkillModifierChain, target: [u16; 2]) -> Result<()> {
    let skill = GetSkill(&r.skills, WHITE_TIGER)
        .filter(|s| s.level > 0)
        .context("missing WhiteTiger")?;
    let mut col = |i| GetLevelData(skill, i, skill.level, Some(m));
    let effect = AreaChange {
        target,
        skill: WHITE_TIGER,
        kind: 0xa1,
        change: crate::global::status::CreateChangeStatus(stat::MOVE_SPEED, true, col(12) as f32 * 0.1),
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

impl Fighter {
    /// 6F9F88 仅控制端调用 4EA230，包含本人和同队活动对象，1A 一次发送完整名单。
    pub(super) fn begin_tiger(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &ObjectWorld,
    ) -> Result<()> {
        self.awaiting_tiger = !IsMyControlObject(r);
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let Some(identity) = r.network_identity else {
            return tiger_effect(r, m, [0; 2]);
        };
        let range = GetIntData(
            GetSkill(&r.skills, WHITE_TIGER).context("missing WhiteTiger")?,
            0,
            Some(m),
        ) / 2;
        let mut targets = world
            .collect_area(identity, r.position(), range, true, |c, ally| {
                if ally { c.network } else { None }
            });
        if !targets.contains(&identity) && !r.hp.dead {
            targets.push(identity);
        }
        for &id in &targets {
            tiger_effect(r, m, id)?;
        }
        r.common_skills.area_packet = Some(SkillTargetPacket {
            identity,
            skill: WHITE_TIGER as u8,
            targets,
        });
        Ok(())
    }

    /// 4EA520 不用接收时的位置重新圈选。校验同队及身份唯一性，已注销的对象跳过。
    pub(super) fn receive_tiger(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &ObjectWorld,
        packet: SkillTargetPacket,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || !self.awaiting_tiger
            || i32::from(packet.skill) != WHITE_TIGER
            || r.network_identity != Some(packet.identity)
            || !packet.targets.contains(&packet.identity)
        {
            return Ok(false);
        }
        let Some(targets) = world.live_area_targets(&packet, |other, team| {
            team.is_some() && other.team == team
        }) else {
            return Ok(false);
        };
        self.awaiting_tiger = false;
        for id in targets {
            tiger_effect(r, m, id)?;
        }
        Ok(true)
    }
}
