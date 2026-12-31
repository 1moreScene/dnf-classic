//! 同一次射击的入口、动作附层与武器修正。状态 28 的第二项是输入技能，发射时 20 已转换为 5。
use crate::global::animation::CreateAnimation;
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState};
use crate::global::skill::{GetLevelData, GetSkill};
use super::{GunnerState, HEAD_SHOT, LIFT_SHOT};
use crate::{
    character::{
        StateRequestQueue, runtime::CharacterRuntime, skill_control::PlayerSkillInput,
        state::CharacterState, weapon::GunnerWeapon,
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::PassiveObject,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;

#[cfg(test)]
#[path = "skills_test.rs"]
mod tests;

/// 71AF7E、71AF77、71C278 的技能专属枪口和普攻读取同一发射点。
pub(super) fn flashes(a: &Archive) -> Result<[crate::passive_object::EffectClip; 3]> {
    use crate::passive_object::EffectClip;
    Ok([
        EffectClip::load(
            a,
            "character/gunner/effect/animation/reducerevolverdelayup.ani",
        )?,
        EffectClip::load(
            a,
            "character/gunner/effect/animation/reducerevolverdelaydown.ani",
        )?,
        EffectClip::load(
            a,
            "character/gunner/effect/animation/reducerevolverdelayjump.ani",
        )?,
    ])
}

pub(in crate::jobs) const FAST_SHOOT: i32 = 11;
pub(in crate::jobs) const TURNING_SHOOT: i32 = 20;
pub(in crate::jobs) const DEATH_BY_REVOLVER: i32 = 60;

/// 721ED4 用 20 做按键匹配，+78C 对 5 查询消耗、条件和联动冷却。快捷格和动作共用。
pub(in crate::jobs) fn use_index(binding: i32) -> i32 {
    if binding == TURNING_SHOOT {
        HEAD_SHOT
    } else {
        binding
    }
}

/// 721E05、721ED4、721FA1、722141 依次查询。回头一击匹配 20，但使用与冷却通知属于 5。
pub(in crate::jobs) fn request(
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    let state = CharacterState::for_job(GunnerState::NormalAttackSkill);
    for (binding, stage) in [
        (HEAD_SHOT, 1),
        (TURNING_SHOOT, 1),
        (LIFT_SHOT, 1),
        (FAST_SHOOT, 0),
    ] {
        if input.match_skill(binding)?.is_some()
            && basic::request_matched_skill(
                input,
                queue,
                use_index(binding),
                state,
                &[stage, binding],
            )?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 702EF8、702FF9、67914A 仅子类型零且已学时读本职业技能等级列。装备与增益经同一修正链。
pub(super) fn revolver_column(
    kind: GunnerWeapon,
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    id: i32,
    column: i32,
) -> i32 {
    if kind != GunnerWeapon::Revolver {
        return 0;
    }
    GetSkill(&r.skills, id)
        .filter(|s| s.level > 0)
        .map_or(0, |s| GetLevelData(s, column, s.level, Some(modifier)))
}

/// 6FF1D0 → 6FDBD0 在命中时查当前武器、附加对象以及攻击方的真实类型。
pub(crate) fn critical_rate(r: &CharacterRuntime, object: Option<&PassiveObject>) -> f32 {
    if r.resources.gunner_weapon != Some(GunnerWeapon::Revolver) {
        return 1.;
    }
    let applicable = match object {
        Some(o) => o.gunner_bullet || o.definition.index == 22254,
        None => GetState(&r.action).job::<GunnerState>() == Some(GunnerState::CounterShoot),
    };
    if applicable && let Some([bonus, ..]) = r.common_skills.parameters(DEATH_BY_REVOLVER) {
        return (1. + f64::from(bonus) * f64::from(0.01_f32)) as f32;
    }
    1.
}

/// 716D0F、717042 缓存同一角色的五个快速拔枪附层和两个转身附层；不占用近战动作下标。
pub(in crate::jobs) fn load(
    a: &Archive,
    r: &CharacterRuntime,
    fx: &mut PlayerEffects,
    female: bool,
) -> Result<()> {
    let start = fx.animations.len();
    let prefix = if female { "at" } else { "" };
    for (i, name) in [
        "normalstart",
        "normalup",
        "normaldown",
        "finishup",
        "finishdown",
        "turningshoot",
        "turningshootbody",
    ]
    .into_iter()
    .enumerate()
    {
        let name = if i < 5 {
            format!("fastshoot/{prefix}{name}")
        } else {
            name.to_owned()
        };
        let path = format!("character/gunner/effect/animation/{name}.ani");
        let ani = dnf_pvf::ani::Animation::parse(&a.read(&path)?)?;
        let clip = crate::animation::AnimationClip::from_animation(&ani)?;
        fx.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: if i == 6 { 2 } else { 1 },
            path,
            animation: CreateAnimation(std::sync::Arc::new(clip), r.resources.now_ms)?,
            attached: false,
            offset: [0; 2],
            scale: 1.,
        });
    }
    fx.ranger_layers = Some(start);
    Ok(())
}

/// 70BA31、70BA74 每次换快速拔枪阶段卸五层。转身两层保留到退出普通攻击。
pub(in crate::jobs) fn detach(fx: &mut PlayerEffects, next: CharacterState) {
    if let Some(start) = fx.ranger_layers {
        let count = if next == CharacterState::NormalAttack {
            5
        } else {
            7
        };
        for layer in &mut fx.animations[start..start + count] {
            layer.attached = false;
        }
    }
}

/// 按原 +104 重新启动角色附层。绑定的是角色实例，命中仍仅由 PTL 发射的对象消费。
pub(super) fn attach(
    fx: &mut PlayerEffects,
    r: &CharacterRuntime,
    index: usize,
    offset: i32,
) -> Result<()> {
    let start = fx.ranger_layers.context("missing gunner layers")? + index;
    PlayerEffects::start(&mut fx.animations[start..=start], r, 1., 0, [offset, 0])
}

/// 717018 仅在第一次准备时翻转角色。普通射击方向通知和 15 都不能再次转身。
pub(super) fn turn(r: &mut CharacterRuntime, fx: &mut PlayerEffects, female: bool) -> Result<()> {
    crate::global::motion::SetCurrentDirection(GetOppositeDirection(GetDirection(&r.resources)), &r.movement, &mut r.resources.facing);
    attach(fx, r, 5, 0)?;
    attach(fx, r, 6, if female { 25 } else { 0 })?;
    r.resources.play(if female {
        "R_FG_HSHOT"
    } else {
        "GN_WESTERN_FIRE"
    });
    r.resources.play("QUICK_TURN");
    Ok(())
}
