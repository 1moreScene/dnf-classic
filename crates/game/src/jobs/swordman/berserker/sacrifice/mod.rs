//! 78CB01、79DAC1、79DC25。血气分流共用角色的目标施法和定时能力变化。
use dnf_pvf::equipment::change_status as stat;
use crate::character::casting::args::{CAST, CASTING, NORMAL, PREPARING, RECOVERY};
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::SACRIFICE;

use crate::global::object::IsMyControlObject;
use crate::global::skill::GetCastTime;
use super::*;
use crate::{
    character::{
        casting::{Casting, PersonalTarget, PreparedCast},
        equipment_effects::Restore,
        state::CastingPhase,
    },
    jobs::common::PartyEffect,
};

/// 78CB01 血气分流按当前生命上限取整，预览、发动检查和实际扣血共用。
pub(super) fn cost(v: &mut Values<'_>, max_hp: i32) -> i32 {
    max_hp * v.fixed(skill_id::SACRIFICE, 0) / 100
}

/// 78CC85 以范围的一半作为距离，第八、九下标分别为准备与出手的速度倍率。
pub(super) fn args(v: &mut Values<'_>) -> [i32; 11] {
    let time = GetCastTime(&v.skills.skills[&SACRIFICE], v.modifier);
    [
        PREPARING,
        NORMAL,
        SACRIFICE,
        time,
        v.fixed(skill_id::SACRIFICE, 2),
        0,
        CAST,
        CAST,
        1000,
        1000,
        v.fixed(skill_id::SACRIFICE, 1) / 2,
    ]
}

impl Techniques {
    /// 选人资格和扣血门槛在准备时确认，不因无效重发扣除生命。
    pub(super) fn resolve_sacrifice(
        &self, r: &CharacterRuntime, arguments: &[i32], modifier: &mut SkillModifierChain,
    ) -> Result<PreparedCast> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            !r.hp.dead,
            "unavailable sacrifice"
        );
        let expected = args(&mut v);
        let start = arguments == expected;
        let cost = cost(&mut v, r.attributes.integer("[hp max]")?);
        let target = match arguments {
            _ if start => None,
            [RECOVERY] => None,
            [CASTING] => r.network_identity,
            [CASTING, object] => {
                let (&identity, &pos) = r
                    .common_skills
                    .party_targets
                    .iter()
                    .find(|(id, _)| i32::from(id[1]) == *object)
                    .map(|(id, pos)| (id, pos))
                    .context("missing party target")?;
                ensure!(
                    crate::global::motion::GetDistanceObject(r.position(), pos, false) < expected[10],
                    "party target out of range"
                );
                Some(identity)
            }
            _ => anyhow::bail!("invalid sacrifice arguments"),
        };
        ensure!(!start || !IsMyControlObject(r) || r.hp.value > cost, "insufficient sacrifice hp");
        Ok(PreparedCast {
            cast: Casting::resolve_job(r, arguments)?,
            target: target.map_or(PersonalTarget::SelfCast, PersonalTarget::Member),
        })
    }

    /// 79DEA8 自身仍然付出生命，但不建立回复对象。目标的属性变化在同一次释放结算。
    pub(super) fn enter_sacrifice(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        req: &StateRequest,
        prepared: PreparedCast,
    ) -> Result<()> {
        let mut v = Values { skills: &r.skills, modifier };
        let start = prepared.cast.phase == CastingPhase::Preparing;
        let cost = cost(&mut v, r.attributes.integer("[hp max]")?);
        let target = match prepared.target {
            PersonalTarget::Member(key) => Some(key),
            _ => r.network_identity,
        };
        let duration = v.level(skill_id::SACRIFICE, 2);
        let restore = cost * v.level(skill_id::SACRIFICE, 0) / 100;
        let mut changes = vec![crate::global::status::CreateChangeStatus(
            stat::STRENGTH,
            false,
            v.level(skill_id::SACRIFICE, 1) as f32,
        )];
        if v.rank(skill_id::BLOODY_VIGOROUS) > 0 {
            for (kind, col, percent) in [
                (stat::ATTACK_SPEED, 3, false),
                (stat::MOVE_SPEED, 4, false),
                (stat::PHYSICAL_DEFENSE, 5, true),
                (stat::MAGICAL_DEFENSE, 6, true),
            ] {
                let n = v.level(skill_id::SACRIFICE, col);
                changes.push(crate::global::status::CreateChangeStatus(
                    kind,
                    percent,
                    if percent { -n as f32 } else { n as f32 },
                ));
            }
        }
        if start && IsMyControlObject(r) {
            r.request_hp(r.hp.value - cost, true)?;
        }
        let cast = prepared.cast.apply(r, ActionEntryRequest::from(req))?;
        let stage = match cast.phase {
            CastingPhase::Unrecognized(_) => anyhow::bail!("invalid casting phase"),
            CastingPhase::Preparing => {
                r.resources.play("SM_SACRIFICE_CAST");
                r.resources.play("SACRIFICE_BEGIN");
                "charge"
            }
            CastingPhase::Recovery => "charge",
            CastingPhase::Casting => {
                let now = r.resources.now_ms;
                let own = target == r.network_identity;
                let effect = PartyEffect {
                    priest: None,
                    nen: None,
                    recovery_visual: None,
                    bullets: None,
                    target: target.unwrap_or_default(),
                    skill: skill_id::SACRIFICE,
                    duration,
                    changes,
                    restore: (!own).then(|| Restore::new(true, false, restore, 0, 500, now)),
                    sound: "SACRIFICE_CURED",
                };
                if own {
                    if target.is_some() {
                        r.apply_personal_effect(effect, now, true);
                    } else {
                        r.common_skills
                            .personal_changes(0x36, 23, now, duration, effect.changes, true);
                    }
                } else {
                    r.common_skills.party_effect = Some(effect);
                }
                "shoot"
            }
        };
        for n in 1..=2 {
            self.attach(&r.resources, fx, &format!("giveblood{stage}{n}"), n, [0; 2])?;
        }
        Ok(())
    }
}
