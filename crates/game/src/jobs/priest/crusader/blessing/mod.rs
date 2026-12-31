//! 7756DC、75D390、778DB5、75D0B0。施放者产生参数快照，实际受体安装附加并负责控制端请求。
use dnf_pvf::equipment::change_status as stat;
use crate::character::runtime::skill_on::buff_category;
use crate::jobs::constants::priest as skill_id;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    character::{
        active_status::ActiveStatus,
        equipment_effects::{ChangeHpEffect, Restore},
        recovery::CNRemoveActiveStatus,
        runtime::CharacterRuntime,
    },
    jobs::common::ICON_SOUND,
    numeric::truncate_i32,
    random::{interpolate_range, next_time_random},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::equipment::ChangeStatus;
use std::sync::Arc;

mod visual;
pub(crate) use visual::load;
pub(in crate::jobs) use visual::{Layers, Templates};

#[cfg(test)]
#[path = "blessing_test.rs"]
mod tests;

/// 4E1900 将 1 + 四维值 / 分母先写回单精度。分母为零时跳过四维读取。
pub(super) fn rate(r: &CharacterRuntime, kind: i32, divisor: i32) -> Result<f32> {
    if divisor == 0 {
        return Ok(1.);
    }
    let stat = *r
        .attributes
        .primary_stats()?
        .get(usize::try_from(kind)?)
        .context("invalid primary stat")?;
    Ok((1. + f64::from(stat) / f64::from(divisor)) as f32)
}

/// 4E19F4 无随机幅度的公共分支，调用者通过 C5C294 截断。
pub(crate) fn scale(r: &CharacterRuntime, base: i32, kind: i32, divisor: i32) -> Result<i32> {
    Ok(truncate_i32(
        f64::from(base as f32) * f64::from(rate(r, kind, divisor)?),
    ))
}

/// 4E19A3…4E19EB 从 priest.sd 读取完整百分比跨度，两端先分别写回单精度。
pub(super) fn variation(r: &CharacterRuntime, range: f32) -> f64 {
    if range == 0. {
        return 1.;
    }
    let half = range * 0.005_f32;
    let mut clock = r.damage.clock;
    let roll = next_time_random(None, &mut r.damage.random.borrow_mut(), &mut clock);
    interpolate_range(1. - half, 1. + half, (roll % 100) as i32, 99)
}

#[derive(Clone, Debug, PartialEq)]
enum Data {
    Striking {
        attack: i32,
        stuck: f32,
        vitality: f32,
    },
    Bless {
        values: [i32; 4],
        spirit: [f32; 2],
    },
    Heal {
        base: i32,
        multiplier: f64,
        effect: ChangeHpEffect,
    },
    Cure {
        kinds: Vec<ActiveStatus>,
        limit: i32,
        maximum: i32,
    },
}

/// 562716 的分子来自施法者，分母在交付时查询受体的登记等级。换装不再回读技能。
#[derive(Clone, Debug)]
pub(crate) struct Blessing {
    skill: i32,
    caster: Option<[u16; 2]>,
    level: i8,
    duration: i32,
    attack_rate: Option<f32>,
    templates: Arc<Templates>,
    data: Data,
}

/// 只在释放阶段采样有效技能和施法者属性。范围净化共用这份顺序表，名额按受体独立计算。
pub(crate) fn prepare(
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    skill: i32,
) -> Result<Blessing> {
    let s = GetSkill(&r.skills, skill)
        .filter(|s| s.level > 0)
        .context("unlearned priest blessing")?;
    let templates = r
        .common_skills
        .blessing_templates
        .clone()
        .context("missing priest blessing templates")?;
    let first = GetLevelData(s, 0, s.level, Some(modifier));
    let mut level = |index| GetLevelData(s, index, s.level, Some(modifier));
    let data = match skill {
        skill_id::STRIKING => Data::Striking {
            attack: level(1),
            stuck: level(2) as f32 * -0.1_f32,
            vitality: rate(r, 2, GetIntData(s, 2, Some(modifier)))?,
        },
        skill_id::BLESS => Data::Bless {
            values: std::array::from_fn(|i| level(i as i32 + 1)),
            spirit: [
                rate(r, 3, GetIntData(s, 2, Some(modifier)))?,
                rate(r, 3, GetIntData(s, 3, Some(modifier)))?,
            ],
        },
        skill_id::SLOW_HEAL | skill_id::FAST_HEAL => Data::Heal {
            effect: if skill == skill_id::SLOW_HEAL {
                ChangeHpEffect::SlowHeal
            } else {
                ChangeHpEffect::FastHeal
            },
            base: level(1),
            multiplier: f64::from(rate(r, 2, GetIntData(s, 2, Some(modifier)))?)
                * variation(r, templates.heal_range),
        },
        skill_id::CURE => {
            let maximum = level(1);
            let count = GetIntData(s, 2, Some(modifier));
            ensure!(
                count >= 0 && count as usize <= crate::global::skill::GetCustomIntDataSize(s).saturating_sub(3),
                "invalid cure list"
            );
            let kinds = (0..count)
                .map(|i| ActiveStatus::from_id(GetIntData(s, 3 + i, Some(modifier))))
                .collect::<Result<Vec<_>>>()?;
            Data::Cure {
                kinds,
                limit: first,
                maximum,
            }
        }
        _ => anyhow::bail!("unknown priest blessing"),
    };
    Ok(Blessing {
        skill,
        caster: r.network_identity,
        level: r.level,
        duration: if matches!(data, Data::Cure { .. }) {
            0
        } else {
            first
        },
        templates,
        data,
        attack_rate: r.attributes.pvp.map(|row| row[0]),
    })
}

/// 472690 的 2 和 5 分别来自 55、25、26 和 51。5AEEC6 只由实际控制端交付累计差额。
pub(super) fn restore_hp(
    target: &mut CharacterRuntime,
    templates: &Templates,
    effect: ChangeHpEffect,
    amount: i32,
    now: i32,
    duration: i32,
) -> Result<()> {
    target
        .damage
        .delayed
        .push(Restore::attached_recovery(true, amount, duration, now));
    visual::heal(target, templates, effect, now, duration)
}

/// 4770B0、4F5920 的四项均为固定值。零行也要经过 5B5FC0 的图标登记。
fn flat(kind: i32, value: i32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, false, value as f32)
}

impl Blessing {
    /// 578F40 以受体和附加类别判重。受体自己的同号职业技能独立于外来附加。
    pub(crate) fn apply(self, target: &mut CharacterRuntime, now: i32) -> Result<()> {
        if target.hp.dead {
            return Ok(());
        }
        let own = self.caster == target.network_identity;
        let skill = self.skill;
        let duration = self.duration;
        let target_level = target.level;
        let receiver = target.attributes.pvp.map(|row| row[0]);
        // 562716…56274D，场景 4 只换算两项祝福的首个攻击列，其他列使用类别 13。
        let attack_value = |base: i32, multiplier: f32| {
            let value = match (self.attack_rate, receiver) {
                (Some(a), Some(b)) if self.level != target_level => {
                    CNRDSkill::scale_between(base, a, b)
                }
                _ => base,
            };
            truncate_i32(f64::from(value as f32) * f64::from(multiplier))
        };
        let sound = match self.data {
            Data::Striking {
                attack,
                stuck,
                vitality,
            } => {
                let physical = attack_value(attack, vitality);
                let order = target
                    .common_skills
                    .personal_changes(buff_category::STRIKING, skill, now, duration, vec![flat(stat::PHYSICAL_ATTACK, physical)], own)
                    .order;
                target
                    .common_skills
                    .show_timed_icon(skill, 41, now, target.height)?;
                target.resources.play(ICON_SOUND);
                visual::striking(target, &self.templates, order, now, duration, stuck)?;
                "STRIKING_GET"
            }
            Data::Bless { values, spirit } => {
                let changes = vec![
                    flat(stat::MAGICAL_ATTACK, attack_value(values[0], spirit[0])),
                    flat(
                        stat::INTELLIGENCE,
                        truncate_i32(f64::from(values[1] as f32) * f64::from(spirit[1])),
                    ),
                    flat(stat::VITALITY, values[2]),
                    flat(stat::SPIRIT, values[3]),
                ];
                target
                    .common_skills
                    .personal_changes(buff_category::BLESS, skill, now, duration, changes, own);
                "BLESS_GET"
            }
            Data::Heal {
                base,
                multiplier,
                effect,
            } => {
                let amount = truncate_i32(f64::from(base as f32) * multiplier);
                restore_hp(target, &self.templates, effect, amount, now, duration)?;
                if effect == ChangeHpEffect::SlowHeal {
                    "SLOWHEAL_GET"
                } else {
                    "FASTHEAL_GET"
                }
            }
            Data::Cure {
                kinds,
                limit,
                maximum,
            } => {
                // 75D24E…75D295 另查目标持有的符文。它不占异常等级和数量名额。
                target.common_skills.purify_runes_at = Some(now);
                let selected = CNRemoveActiveStatus::select(target, kinds, limit, maximum);
                visual::cure(target, &self.templates, now, selected)?;
                "CURE_GET"
            }
        };
        target.resources.play(sound);
        Ok(())
    }
}
