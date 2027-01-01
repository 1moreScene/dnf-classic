//! 由原宠物各自的技能动作派发到队员的公共效果。
use super::*;

/// 技能表登记有效的组队效果，接收与控制方共用同一个判断。
pub(super) fn supports(species: u32, tier: usize) -> bool {
    matches!(
        (species, tier),
        (15..=17, 1) | (19 | 35 | 36, 0 | 1) | (37 | 38, 0 | 1) | (39 | 40 | 41, 0)
    )
}

/// 888770、88D240、885370。队员共用原有异常状态、属性投影、霸体受击门和到期处理。
pub(super) fn apply_party_skill(
    local: &mut ActiveCharacter,
    others: &mut [party::Member],
    owner: u16,
    pet: &Pet,
    tier: usize,
    owner_level: i32,
    now: i32,
) -> Result<()> {
    if !matches!(
        (pet.species, tier),
        (15..=17, 1) | (19, 0 | 1) | (37 | 38, 0) | (41, 1)
    ) {
        return Ok(());
    }
    let value = |index| {
        skill_value(&pet.info, tier, index, i32::from(pet.level), owner_level)
            .context("missing CRE skill value")
    };
    let amount = value(0)?;
    for target in std::iter::once(local).chain(others.iter_mut().map(|m| &mut m.active)) {
        let r = &mut target.player.runtime;
        if r.hp.dead {
            continue;
        }
        match pet.species {
            // 892475 → 8916E0 → 8917AB 只让 +198 返回的主人得到类别 74h。
            37 | 38 if target.actor_id == owner => {
                let (base, speed) = if pet.species == 37 {
                    (stat::STRENGTH, stat::ATTACK_SPEED)
                } else {
                    (stat::INTELLIGENCE, stat::CAST_SPEED)
                };
                for (kind, percent, value) in [(base, false, amount), (speed, true, value(1)?)] {
                    target.effects.apply_change(
                        &Effect::Stat(ChangeStatus {
                            kind,
                            percent,
                            value: value as f32,
                        }),
                        20_000,
                        now,
                    );
                }
            }
            // 886F70 → 8874E8 → 887678。普通技能在进入状态时替换主人已有的幻盾。
            19 if tier == 0 => {
                if target.actor_id == owner {
                    let duration = *pet.info.integers.get(5).context("missing guard duration")?;
                    r.common_skills.creature_damage_guard(now, duration, amount);
                }
            }
            // 886F76、887114 取本次终结技能的第一项，887204..8872C1 同时附加两种防御。
            19 => {
                let duration = *pet
                    .info
                    .integers
                    .get(4)
                    .context("missing defense duration")?;
                for kind in [stat::MAGICAL_DEFENSE, stat::PHYSICAL_DEFENSE] {
                    target.effects.apply_change(
                        &Effect::Stat(ChangeStatus {
                            kind,
                            percent: false,
                            value: amount as f32,
                        }),
                        duration,
                        now,
                    );
                }
            }
            // 88CD41 与饮奶共用 88C570，实际仍读普通技能第四项。
            41 if target.actor_id == owner => {
                let seconds = skill_value(&pet.info, 0, 3, i32::from(pet.level), owner_level)
                    .context("missing ox protection")?;
                target
                    .effects
                    .buffs
                    .apply("superarmor", now, seconds * 1000);
            }
            15 => {
                let source = ActiveStatusSource::character(r)?;
                r.set_active_status(
                    ActiveStatus::Haste,
                    1,
                    amount * 1000,
                    &[value(1)?, value(2)?],
                    source,
                )?;
            }
            16 => {
                for kind in [stat::PHYSICAL_ATTACK_BONUS, stat::MAGICAL_ATTACK_BONUS] {
                    target.effects.apply_change(
                        &Effect::Stat(ChangeStatus {
                            kind,
                            percent: true,
                            value: amount as f32,
                        }),
                        20_000,
                        now,
                    );
                }
            }
            17 => target.effects.buffs.apply("superarmor", now, amount * 1000),
            _ => {}
        }
    }
    Ok(())
}

/// 892620 按种类选能力。892D20 在离开 4、5 时通过 892760 给主人的同一类属性加固定点数。
pub(super) fn finish(
    pet: &mut Pet,
    owner: &mut ActiveCharacter,
    assets: &mut Assets,
    now: i32,
) -> Result<()> {
    let extra = pet.ended_extra.take();
    if pet.species == 41 {
        return drink(pet, owner, assets, now, extra);
    }
    if matches!(pet.species, 35 | 36) && extra == Some(0) {
        pet.extra_motion(assets, 1, None, now)?;
    }
    let Some(_) = pet.ended_skill.take() else {
        return Ok(());
    };
    let kind = match pet.species {
        35 => stat::STRENGTH,
        36 => stat::INTELLIGENCE,
        _ => return Ok(()),
    };
    let &[duration, amount, ..] = pet.info.integers.as_slice() else {
        anyhow::bail!("missing card data")
    };
    pet.extra_motion(assets, 0, Some(now.wrapping_add(duration)), now)?;
    owner.effects.apply_change(
        &Effect::Stat(ChangeStatus {
            kind,
            percent: false,
            value: amount as f32,
        }),
        duration,
        now,
    );
    Ok(())
}

/// 88CDE0 将八个额外动作写入 +7E0 起的表。88CA93 和 88CABD 分别以主动作和第六个额外动作的结束为界。
fn drink(
    pet: &mut Pet,
    owner: &mut ActiveCharacter,
    assets: &mut Assets,
    now: i32,
    extra: Option<usize>,
) -> Result<()> {
    let skill = pet.ended_skill.take();
    let value = |i| {
        skill_value(
            &pet.info,
            0,
            i,
            i32::from(pet.level),
            i32::from(owner.player.runtime.level),
        )
        .context("missing ox skill value")
    };
    if skill == Some(0) {
        // 88C360 对比 +198 的主人，581520 取最大 HP、MP 的两项固定加值。
        let duration = value(0)? * 1000;
        for (kind, amount) in [(stat::HP_MAX, value(1)?), (stat::MP_MAX, value(2)?)] {
            owner.effects.apply_change(
                &Effect::Stat(ChangeStatus {
                    kind,
                    percent: false,
                    value: amount as f32,
                }),
                duration,
                now,
            );
        }
        pet.extra_motion(assets, 5, None, now)?;
    } else if extra == Some(5) {
        // 88C570 → 4729C0。霸体持续秒数单独读取，不沿用最大值效果的时长。
        owner
            .effects
            .buffs
            .apply("superarmor", now, value(3)? * 1000);
        pet.extra_motion(assets, 6, None, now)?;
    } else if extra == Some(6) {
        pet.charge_started = now;
    }
    Ok(())
}

impl Pet {
    /// 88B840..88B8B8 按存活状态挂接或撤销。88B77B..88B798 以 D2D494 的单精度常数换算每分钟恢复。
    pub(crate) fn passive_change(&self, owner_level: i32) -> Option<ChangeStatus> {
        if self.species != 18 || self.level == 0 || !self.info.passive[0] {
            return None;
        }
        let amount = skill_value(&self.info, 0, 0, i32::from(self.level), owner_level)?;
        Some(ChangeStatus {
            kind: stat::MP_REGEN,
            percent: false,
            value: amount as f32 * (1.0_f32 / 3.0),
        })
    }
}
