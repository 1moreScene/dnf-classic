//! 76704A、774D12 处理圣骑士的施法。装备和等级都从本次技能所有者读取。
use dnf_protocol::peer::heal_wind;
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::priest as skill_id;
use crate::jobs::constants::priest::GRACE_OF_GOD;

use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
pub(crate) mod attacks;
pub(crate) mod awakening;
mod party;
pub(crate) mod protection;
pub(crate) use party::{Gift, deliver};
pub(super) use party::HEAVENLY_HARMONY;
#[cfg(test)]
#[path = "crusader_test.rs"]
mod tests;
mod visual;
mod wind;

use super::PriestState;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        active_status::ActiveStatus,
        casting::{Casting, PreparedCast},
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
    equipment::ItemAura,
};

/// FE8650 的主动祝福施放顺序。天籁之音成功使用后才检查被动的天堂谐音。
const CASTS: [i32; 6] = [
    skill_id::EMBLEM,
    skill_id::FOUNTAIN,
    skill_id::HEAVENLY_MELODY,
    skill_id::LIGHT,
    skill_id::REVENGE,
    skill_id::GLORY_BLESSING,
];

/// 75C3BE、76704A 和 76A21C 的普通施放门。武器种类不取代技能允许位。
pub(crate) fn availability(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    // 76A38B 的 +2308 是 4E831A 注册的跳跃键。守护真正生效后才响应按下沿。
    if s.state == CharacterState::for_job(PriestState::HealWind)
        && s.first_state_argument == Some(wind::RELEASE)
    {
        access.set_basic_enabled(
            crate::character::skill_availability::BasicCommand::Jump,
            true,
        )?;
    }
    if matches!(s.state, CharacterState::Standing | CharacterState::Running) {
        for skill in CASTS.into_iter().chain([skill_id::HEAL_WIND]) {
            access.set_optional_skill_enabled(skill, true)?;
        }
    }
    Ok(())
}

/// 77958D → 75E590 的异常抗性表、779EC6 和 77A007 的零期限能力行。在技能等级变化处重建。
pub(crate) fn refresh_passive(r: &mut CharacterRuntime, modifier: &mut SkillModifierChain) {
    let common = &mut r.common_skills;
    common.skill_resistances.clear();
    if let Some(s) = GetSkill(&r.skills, GRACE_OF_GOD).filter(|s| s.level > 0) {
        let amount = GetIntData(s, 0, Some(modifier));
        let count = GetIntData(s, 1, Some(modifier));
        for column in 0..count {
            // 75E72C 只认到灼伤、出血及束缚，其余值按 5ACC0A 落在最后一行之后。
            let id = GetIntData(s, column + 2, Some(modifier));
            let index = ActiveStatus::from_id(id)
                .ok()
                .filter(|&kind| {
                    kind <= ActiveStatus::Burn
                        || matches!(kind, ActiveStatus::Bleeding | ActiveStatus::Hold)
                })
                .and_then(ActiveStatus::resistance_index)
                .unwrap_or(dnf_pvf::character::STATUS_RESISTANCE_TAGS.len());
            common.skill_resistances.push((index, amount));
        }
    }
    common.passive.clear();
    for (id, kinds) in [
        (
            skill_id::GRACE_OF_COURAGE,
            [stat::STRENGTH, stat::INTELLIGENCE],
        ),
        (
            skill_id::GRACE_OF_PROTECTION,
            [stat::VITALITY, stat::SPIRIT],
        ),
    ] {
        if let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0) {
            for (col, kind) in kinds.into_iter().enumerate() {
                common.passive.push(crate::global::status::CreateChangeStatus(
                    kind,
                    false,
                    GetLevelData(s, col as i32, s.level, Some(modifier)) as f32,
                ));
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
    let change =
        crate::global::status::CreateChangeStatus(stat::ATTACK_SPEED, true, attack as f32 * 0.1);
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
                            crate::global::status::CreateChangeStatus(
                                stat::MOVE_SPEED,
                                true,
                                movement as f32 * 0.1,
                            ),
                        ],
                        Some(crate::global::status::CreateChangeStatus(
                            stat::HIT_RECOVERY,
                            false,
                            stun as f32,
                        )),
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
        let learned = |id| GetSkillLevel(&r.skills, id) > 0;
        let casting = CASTS.into_iter().any(learned);
        let wind = learned(skill_id::HEAL_WIND);
        let soul = learned(skill_id::SOUL_SACRIFICE);
        let protect = (skill_id::EMBLEM..=skill_id::REVENGE).any(learned);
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
            skill_id::HEAL_WIND,
            CharacterState::for_job(PriestState::HealWind),
            &[wind::PREPARE],
        )
    }

    /// 19 在使用成功后可由光环 24 接管，仍由同一个祝福实例交付。
    pub(super) fn casts(id: i32) -> bool {
        CASTS.contains(&id) || id == skill_id::HEAVENLY_HARMONY
    }

}

use super::cast::PersonalTarget;
use crate::{character::skill_use::SkillUseState, particle_scene::ParticleScene};

/// 本次出手交给角色的实际投递方式，不保留下一帧的副本。
enum Release {
    Group { id: i32, range: i32 },
    Personal { id: i32, target: PersonalTarget },
}

impl Blessings {
    /// 775568 个人受体在释放时解析。群体施法只传递范围，名单仍由控制席确定。
    fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        prepared: PreparedCast,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        particles: &mut ParticleScene,
    ) -> Result<Option<Release>> {
        let PreparedCast { cast, target } = prepared;
        let id = cast.skill;
        let group = matches!(id, skill_id::HEAVENLY_HARMONY | skill_id::GLORY_BLESSING);
        if cast.phase == CastingPhase::Recovery {
            // 776095、777447 为选人提示。圣光守护在 777FBC 对非出手阶段直接返回。
            match id {
                skill_id::HEAVENLY_MELODY..=skill_id::FOUNTAIN => r.resources.play("FOL_TING"),
                skill_id::REVENGE => r.resources.play("GET_02"),
                _ => {}
            }
        } else if cast.phase == CastingPhase::Preparing {
            self.visuals.cast(r, fx, particles, id, false)?;
        } else if cast.phase == CastingPhase::Casting {
            self.visuals.cast(r, fx, particles, id, true)?;

            return Ok(Some(if group {
                let range = GetIntData(&r.skills.skills[&id], 0, Some(modifier)) / 2;
                Release::Group { id, range }
            } else {
                Release::Personal { id, target }
            }));
        }
        Ok(None)
    }
}

impl PlayerCharacter {
    /// 交付祝福后才结算圣光守护的释放次数，未选中目标也保留原结算顺序。
    pub(crate) fn enter_blessing(&mut self, entry: ActionEntryRequest, prepared: Option<PreparedCast>) -> Result<()> {
        let b = self
            .priest_actions
            .blessings
            .as_mut()
            .context("missing blessing resources")?;
        if entry.state == CharacterState::for_job(PriestState::HealWind) {
            if let Some(radius) = b.onSetState_HealWind(
                &mut self.runtime,
                entry,
                &mut self.skill_environment,
                &mut self.effects,
                &mut self.usage,
            )? {
                self.send_blessing_list(skill_id::HEAL_WIND, heal_wind::RESTORE, radius)?;
            }
            return Ok(());
        }
        match b.enter(
            &mut self.runtime,
            prepared.context("missing blessing cast")?,
            &mut self.skill_environment.modifier,
            &mut self.effects,
            &mut self.particles,
        )? {
            None => {}
            Some(Release::Group { id, range }) => self.send_blessing_list(id, party::SINGLE_DELIVERY, range)?,
            Some(Release::Personal { id, target }) => {
                match target {
                    PersonalTarget::SelfCast => self.give_blessing(id, party::SINGLE_DELIVERY, None)?,
                    PersonalTarget::Member(key) => self.give_blessing(id, party::SINGLE_DELIVERY, Some(key))?,
                    PersonalTarget::Departed => {}
                }
                if id == skill_id::FOUNTAIN {
                    // 77725E 无受体时仍到 7773F1。+750 在 4DB556 查控制权，
                    // 777416 的 4F5F90 在该调用返回后执行，计次归施法者而非附加持有者。
                    if IsMyControlObject(&self.runtime) {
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
