//! 78CB01、79DAC1、79DC25。血气分流共用角色的目标施法和定时能力变化。
use crate::global::object::IsMyControlObject;
use crate::global::skill::GetCastTime;
use super::*;
use crate::{
    character::{
        casting::Casting,
        equipment_effects::Restore,
        state::CastingPhase,
    },
    jobs::common::PartyEffect,
};

/// 78CB01 血气分流按当前生命上限取整，预览、发动检查和实际扣血共用。
pub(super) fn cost(v: &mut Values<'_>, max_hp: i32) -> i32 {
    max_hp * v.fixed(23, 0) / 100
}

/// 78CC85 以范围的一半作为距离，第八、九下标分别为准备与出手的速度倍率。
pub(super) fn args(v: &mut Values<'_>) -> [i32; 11] {
    let time = GetCastTime(&v.skills.skills[&23], v.modifier);
    [
        0,
        0,
        23,
        time,
        v.fixed(23, 2),
        0,
        4,
        4,
        1000,
        1000,
        v.fixed(23, 1) / 2,
    ]
}

impl Techniques {
    /// 79DEA8 自身仍然付出生命，但不建立回复对象。目标的属性变化在同一次释放结算。
    pub(super) fn enter_sacrifice(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        req: &StateRequest,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&23) && v.rank(23) > 0 && !r.hp.dead,
            "unavailable sacrifice"
        );
        let expected = args(&mut v);
        let start = req.arguments.as_slice() == expected;
        let cost = cost(&mut v, r.attributes.integer("[hp max]")?);
        let target = match req.arguments.as_slice() {
            _ if start => None,
            [2] => None,
            [1] => r.network_identity,
            [1, object] => {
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
        let duration = v.level(23, 2);
        let restore = cost * v.level(23, 0) / 100;
        let mut changes = vec![crate::global::status::CreateChangeStatus(
            0,
            false,
            v.level(23, 1) as f32,
        )];
        if v.rank(63) > 0 {
            for (kind, col, percent) in
                [(10, 3, false), (11, 4, false), (5, 5, true), (32, 6, true)]
            {
                let n = v.level(23, col);
                changes.push(crate::global::status::CreateChangeStatus(
                    kind,
                    percent,
                    if percent { -n as f32 } else { n as f32 },
                ));
            }
        }
        if start && IsMyControlObject(r) {
            ensure!(r.hp.value > cost, "insufficient sacrifice hp");
            r.request_hp(r.hp.value - cost, true)?;
        }
        let cast = Casting::enter_with_rate(
            r,
            ActionEntryRequest {
                state: req.state,
                arguments: req.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
            4,
            0,
        )?;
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
                    skill: 23,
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
