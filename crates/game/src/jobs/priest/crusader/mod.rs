//! 76704A、774D12 处理圣骑士的施法。装备和等级都从本次技能所有者读取。
pub(crate) mod attacks;
pub(crate) mod awakening;
mod party;
pub(crate) mod protection;
pub(crate) use party::{Gift, deliver};
#[cfg(test)]
mod tests;
mod visual;
mod wind;

use super::PriestState;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule},
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::PlayerSkillControl,
        state::{CastingPhase, CharacterState},
    },
    jobs::{
        basic,
        player::{PlayerCharacter, PlayerEffects},
    },
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive,
    equipment::{ChangeStatus, ItemAura},
};

// FE8650 中 19 会在成功使用后再检查 24，不能让被动直接响应指令。
const CASTS: [i32; 6] = [20, 21, 19, 22, 23, 45];

/// 75C3BE、76704A 和 76A21C 的普通施放门。武器种类不取代技能允许位。
pub(crate) fn availability(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    // 76A38B 的 +2308 是 4E831A 注册的跳跃键。守护真正生效后才响应按下沿。
    if s.state == CharacterState::for_job(PriestState::HealWind)
        && s.first_state_argument == Some(1)
    {
        access.set_basic_enabled(
            crate::character::skill_availability::BasicCommand::Jump,
            true,
        )?;
    }
    if matches!(s.state, CharacterState::Standing | CharacterState::Running) {
        for skill in CASTS.into_iter().chain([26]) {
            access.set_optional_skill_enabled(skill, true)?;
        }
    }
    Ok(())
}

/// 77958D → 75E590 的异常抗性表、779EC6 和 77A007 的零期限能力行。在技能等级变化处重建。
pub(crate) fn refresh_passive(r: &mut CharacterRuntime, modifier: &mut SkillModifierChain) {
    let common = &mut r.common_skills;
    common.skill_resistances.clear();
    if let Some(s) = r.skills.skills.get(&54).filter(|s| s.level > 0) {
        let amount = s.static_data(0, Some(modifier));
        let count = s.static_data(1, Some(modifier));
        for column in 0..count {
            let index = match s.static_data(column + 2, Some(modifier)) {
                // 75E72C 的转换表，16 号定身落在 +E8 数组的第 15 项。
                id @ (0..=9 | 11) => id as usize,
                16 => 15,
                _ => 17,
            };
            common.skill_resistances.push((index, amount));
        }
    }
    common.passive.clear();
    for (id, kinds) in [(97, [0, 1]), (98, [3, 2])] {
        if let Some(s) = r.skills.skills.get(&id).filter(|s| s.level > 0) {
            for (col, kind) in kinds.into_iter().enumerate() {
                common.passive.push(ChangeStatus {
                    kind,
                    percent: false,
                    value: s.level_data(col as i32, s.level, Some(modifier)) as f32,
                });
            }
        }
    }
}

/// 5DE950 以生命源泉的持有者为圆心，任何职业均可携带。三行由 5DE8F0 比较首行后整体替换。
pub(crate) fn fountain(
    r: &mut CharacterRuntime,
    now: i32,
    owner: AuraActor,
    actors: &[AuraActor],
    changes: &mut AuraChanges,
) {
    let Some((order, radius, [attack, movement, stun])) = r.fountain_instance().filter(|_| !owner.excluded)
    else {
        r.common_skills.fountain = None;
        return;
    };
    let change = ChangeStatus {
        kind: 10,
        percent: true,
        value: attack as f32 * 0.1,
    };
    let source = AuraSource {
        actor: owner.identity,
        object: None,
    };
    let field = CNRDAuraModule::for_appendage(
        &mut r.common_skills.fountain,
        order,
        source,
        0x28,
        changes,
        || ItemAura { radius, change: change.clone() },
    );
    if field.scan_field(now, 250, owner, actors, false, 0x28, source, changes) {
        for &id in &field.members {
            changes.maintain_group(
                source,
                id,
                0x28,
                true,
                |old| old >= change.value,
                |_| {
                    (
                        [
                            change.clone(),
                            ChangeStatus {
                                kind: 11,
                                percent: true,
                                value: movement as f32 * 0.1,
                            },
                        ],
                        Some(ChangeStatus {
                            kind: 34,
                            percent: false,
                            value: stun as f32,
                        }),
                    )
                },
            );
        }
    }
}

#[derive(Default)]
pub(crate) struct Blessings {
    visuals: visual::Visuals,
    wind: wind::HealWind,
    party: party::Party,
}

impl Blessings {
    /// 只为有实际技能的施法者保留投掷动作、圣愈之风动作及向受体传递的模板。
    pub(crate) fn load(
        slot: &mut Option<Box<Self>>,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let learned = |id| r.skills.skills.get(&id).is_some_and(|s| s.level > 0);
        let casting = CASTS.into_iter().any(learned);
        let wind = learned(26);
        let soul = learned(25);
        let protect = (20..=23).any(learned);
        if !casting && !wind && !soul {
            // 重新学习时复用已经分配的动画槽，既不保留待交付参数，也不反复追加相同动画。
            if let Some(previous) = slot {
                previous.leave_room(fx);
            }
            return Ok(());
        }
        let this = slot.get_or_insert_with(Default::default);
        if casting {
            Casting::load_pair(a, r, 2)?;
            Casting::load_pair(a, r, 3)?;
        }
        if wind || protect {
            protection::load(a, r)?;
        }
        if (wind || soul) && r.common_skills.blessing_templates.is_none() {
            super::blessing::load(a, r)?;
        }
        if wind {
            wind::load(a, r)?;
        }
        this.visuals.load(a, r, fx)
    }

    /// 状态 10 的首段由 76704A 处理。此处只请求 76A21C 的圣愈之风。
    pub(crate) fn process(
        &self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !basic::ground_skill_allowed(control) || control.state == CharacterState::NormalAttack {
            return Ok(false);
        }
        basic::request_skill(
            input,
            queue,
            26,
            CharacterState::for_job(PriestState::HealWind),
            &[0],
        )
    }

    /// 初段读取第 3 项技能号，选人及释放阶段读取已经通过校验的准备状态。
    pub(crate) fn accepts(r: &CharacterRuntime, state: CharacterState, args: &[i32]) -> bool {
        state == CharacterState::for_job(PriestState::HealWind)
            || state == CharacterState::Casting
                && (if matches!(args, [0, 0, _, ..]) {
                    args.get(2).copied()
                } else if args.first() == Some(&0) {
                    None
                } else {
                    r.casting.filter(|c| c.item_style == 0).map(|c| c.skill)
                })
                .is_some_and(|id| CASTS.contains(&id) || id == 24)
    }
}

impl PlayerCharacter {
    /// 775568 的个人受体在释放时解析。远端群体动作等待控制端的名单，不能按当前坐标自行重选。
    pub(crate) fn enter_blessing(&mut self, entry: ActionEntryRequest) -> Result<()> {
        if entry.state == CharacterState::for_job(PriestState::HealWind) {
            return self.enter_heal_wind(entry);
        }
        let r = &mut self.runtime;
        let id = if entry.arguments.first() == Some(&0) {
            entry.arguments[2]
        } else {
            r.casting.context("missing blessing preparation")?.skill
        };
        let group = matches!(id, 24 | 45);
        let skill = r
            .skills
            .skills
            .get(&id)
            .filter(|s| s.level > 0)
            .context("missing blessing")?;
        let range = match entry.arguments.as_slice() {
            [0, 0, _, _, _, 3, 4, 4] | [1] if group => {
                skill.static_data(0, Some(&mut self.skill_environment.modifier)) / 2
            }
            [0, 0, _, _, _, 2, 4, 4, 1000, 1000, received] if !group => {
                let range = skill.static_data(0, Some(&mut self.skill_environment.modifier)) / 2;
                ensure!(*received == range, "invalid blessing range");
                range
            }
            [1] | [1, _] | [2] if !group => r
                .casting
                .and_then(|cast| cast.target_range)
                .context("missing priest range")?,
            _ => anyhow::bail!("invalid blessing entry"),
        };
        use super::cast::PersonalTarget;
        let target = if group {
            PersonalTarget::SelfCast
        } else {
            super::cast::personal_target(r, &entry.arguments, range)?
        };
        let cast = Casting::enter_with_rate(r, entry, 4, if group { 3 } else { 2 })?;
        let b = self
            .blessings
            .as_mut()
            .context("missing blessing resources")?;
        if cast.phase == CastingPhase::Recovery {
            // 776095、777447 为选人提示。圣光守护在 777FBC 对非出手阶段直接返回。
            match id {
                19..=21 => r.resources.play("FOL_TING"),
                23 => r.resources.play("GET_02"),
                _ => {}
            }
        } else if cast.phase == CastingPhase::Preparing {
            b.visuals
                .cast(r, &mut self.effects, &mut self.particles, id, false)?;
        } else if cast.phase == CastingPhase::Casting {
            b.visuals
                .cast(r, &mut self.effects, &mut self.particles, id, true)?;
            if group {
                self.send_blessing_list(id, 0, range)?;
            } else {
                match target {
                    PersonalTarget::SelfCast => self.give_blessing(id, 0, None)?,
                    PersonalTarget::Member(key) => self.give_blessing(id, 0, Some(key))?,
                    PersonalTarget::Departed => {}
                }
                if id == 21 {
                    // 77725E 无受体时仍到 7773F1。+750 在 4DB556 查控制权，
                    // 777416 的 4F5F90 在该调用返回后执行，计次归施法者而非附加持有者。
                    if self.runtime.controlling {
                        super::cast::start_release_cool_time(
                            &mut self.runtime,
                            &mut self.skill_environment,
                            id,
                        )?;
                    }
                    super::cast::count_release(&self.runtime, &mut self.usage, id)?;
                }
            }
        }
        Ok(())
    }
}
