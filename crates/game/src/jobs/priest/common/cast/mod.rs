//! 76704A、76756B → 775568。通用施法状态使用 CHR 投掷动作及本次选定的个人受体。
use crate::character::casting::args::{CAST, CASTING, NORMAL, PREPARING, RECOVERY};
use crate::jobs::constants::priest as skill_id;
use crate::jobs::constants::priest::CHANGE_HP_TO_MP;

use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::blessing;
use crate::{
    character::{
        StateRequestQueue,
        actions::CommonActionControl,
        casting::{Casting, PreparedCast},
        equipment_effects::Restore,
        player_skill_environment::{PlayerSkillEnvironment, PlayerSkillOutput},
        runtime::CharacterRuntime,
        skill_control::{
            CastingSkillValues, PlayerSkillControl, PlayerSkillInput, PlayerSkillValues,
        },
        skill_use::{SkillUseOptions, SkillUseState},
        state::{CastingPhase, CharacterState},
    },
    jobs::{
        basic,
        common::PartyEffect,
        player::{EffectAnimation, PlayerEffects},
    },
    numeric::truncate_i32,
    passive_object::ObjectWorld,
    skill::{CNRDSkill, CoolTimeRequest, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

/// 76704A…767305 的施法指令匹配顺序。白虎的落点和化魔的生命检查另有输入入口。
const CASTS: [i32; 18] = [
    skill_id::STRIKING,
    skill_id::EMBLEM,
    skill_id::FOUNTAIN,
    skill_id::HEAVENLY_MELODY,
    skill_id::LIGHT,
    skill_id::JUDGEMENT_SKILL,
    skill_id::BOXER,
    skill_id::AREA,
    skill_id::BIRDS,
    skill_id::FLASH_GLOBE,
    skill_id::SLOW_HEAL,
    skill_id::CURE,
    skill_id::BLESS,
    skill_id::FAST_HEAL,
    skill_id::HAND,
    skill_id::REVENGE,
    skill_id::GLORY_BLESSING,
    skill_id::HYUNMOO,
];

/// 775568 中使用圣职者共用施法动作的技能。转职专属附层由各自的状态入口管理。
pub(in crate::jobs) const SPELLS: [i32; 8] = [
    skill_id::STRIKING,
    skill_id::AREA,
    skill_id::SLOW_HEAL,
    skill_id::CURE,
    skill_id::BLESS,
    skill_id::FAST_HEAL,
    skill_id::HAND,
    skill_id::CHANGE_HP_TO_MP,
];

/// 75C53B、75C5EF、75C7F7。普攻取消不再被站立状态的允许表覆盖。
pub(super) fn availability(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    if matches!(
        state.state,
        CharacterState::Standing | CharacterState::Running
    ) {
        for id in SPELLS {
            access.set_optional_skill_enabled(id, true)?;
        }
    }
    Ok(())
}

/// 7675B2 和 7776AD 分别读取有效等级的 L0，经场景体力倍率向零截断。
pub(in crate::jobs) fn hp_cost(
    skill: &CNRDSkill,
    modifier: &mut SkillModifierChain,
    scale: f64,
) -> i32 {
    truncate_i32(f64::from(GetLevelData(skill, 0, skill.level, Some(modifier))) * scale)
}

/// 76717F 的 S0 表示直径，不能按半径直接交给个人选择器。
fn personal(id: i32) -> bool {
    matches!(id, skill_id::STRIKING
        | skill_id::HEAVENLY_MELODY..=skill_id::REVENGE
        | skill_id::SLOW_HEAL
        | skill_id::BLESS
        | skill_id::FAST_HEAL)
}

/// 7671BC 的攻击出手为 S0，7671A9、7671DF 及个人技能为 S1。
fn release_column(id: i32) -> i32 {
    i32::from(personal(id) || matches!(id, skill_id::BOXER | skill_id::GLORY_BLESSING | skill_id::CURE))
}

/// 76B624 的动作下标对应 CHR 各自的一对准备与出手。
fn motion(id: i32) -> i32 {
    match id {
        skill_id::HYUNMOO | skill_id::BAEKHO_SKILL => 1,
        skill_id::CHANGE_HP_TO_MP | skill_id::HEAVENLY_HARMONY | skill_id::BOXER | skill_id::GLORY_BLESSING => 3,
        _ => 2,
    }
}

/// 先匹配公共指令或快捷键，化魔的首次生命检查早于消耗及冷却通知。
pub(in crate::jobs) fn process(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
    hp: i32,
    scale: f64,
    baekho: Option<crate::character::runtime::skill_on::BaekhoPlacement>,
    world: &ObjectWorld,
) -> Result<bool> {
    if !basic::ground_skill_allowed(control) {
        return Ok(false);
    }
    let mut requested = false;
    for mut id in CASTS.into_iter().chain([skill_id::BAEKHO_SKILL, skill_id::CHANGE_HP_TO_MP]) {
        // 56B360 会消费待发输入，不能先按转职模块顺序抢读同一组按键。
        if (control.state == CharacterState::NormalAttack && id != skill_id::AREA)
            || (id == skill_id::BAEKHO_SKILL && queue.pending.is_some())
            || !GetSkill(input.skills, id).is_some_and(|s| s.level > 0 && s.IsCommandEnable())
            || input.match_skill(id)?.is_none()
        {
            continue;
        }
        // 76732C、7673FE 和 767427。只有白虎须无待发动作，按下时落点被占用走原提示。
        if id == skill_id::BAEKHO_SKILL
            && !baekho.as_ref().is_some_and(|point| {
                point.available(
                    world,
                    &input.skills.skills[&id],
                    &mut input.environment.modifier,
                ) == Some(true)
            })
        {
            input
                .environment
                .outputs
                .push(PlayerSkillOutput::SummonNotice(0xdf0));
            continue;
        }
        if id == skill_id::CHANGE_HP_TO_MP
            && hp
                <= hp_cost(
                    &input.skills.skills[&id],
                    &mut input.environment.modifier,
                    scale,
                )
        {
            input
                .environment
                .outputs
                .push(PlayerSkillOutput::SummonNotice(0xe0f));
            return Ok(requested);
        }
        if !input.use_skill(id, SkillUseOptions::STANDARD)? {
            continue;
        }
        let mut prepare = input.casting_time(id)?;
        // 7670EE…767177 单体技能已成功才检查光环。第二次使用不成功时仍保留单体。
        if id == skill_id::HEAVENLY_MELODY
            && GetSkill(input.skills, crate::jobs::priest::crusader::HEAVENLY_HARMONY).is_some_and(|s| s.level > 0 && !s.sealed)
            && input.use_skill(skill_id::HEAVENLY_HARMONY, SkillUseOptions::STANDARD)?
        {
            id = skill_id::HEAVENLY_HARMONY;
            prepare = input.casting_time(id)?;
        }
        let release = if channelled(id) {
            // 7671CF 由持续技能的结束事件控制，不能用 SKL 中其他列作为计时。
            -1
        } else {
            input.static_skill_data(id, release_column(id))?
        };
        let mut args = Casting::arguments(id, prepare, release, motion(id)).to_vec();
        if personal(id) {
            args.extend([1000, 1000, input.static_skill_data(id, 0)? / 2]);
        }
        requested |= AddSetStatePacketActiveObject(queue, CharacterState::Casting, args, 1, true);
    }
    Ok(requested)
}

/// 777406、778FA7、771C77 共用 +750。首次使用已自动冷却时不重启时钟。
pub(super) fn start_release_cool_time(
    r: &mut CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
    id: i32,
) -> Result<()> {
    let s = GetSkill(&r.skills, id).context("missing released skill")?;
    if s.data.auto_cooltime_apply == 0 {
        r.skills.start_cool_time(
            id,
            CoolTimeRequest::standard(s.level, r.resources.now_ms),
            Some(&mut env.owner()),
        )?;
    }
    Ok(())
}

/// 4F5F90 与 771C81…771C8C 的读取、加一、写回。4EEEA2 已处理自动计次的技能。
pub(super) fn count_release(
    r: &CharacterRuntime,
    usage: &mut SkillUseState,
    id: i32,
) -> Result<()> {
    let s = GetSkill(&r.skills, id).context("missing released skill")?;
    if s.data.auto_limit_count_reduce == 0 && s.limit_count(s.level)? != 0 {
        let count = usage.use_counts.entry(id).or_default();
        *count = count.wrapping_add(1);
    }
    Ok(())
}

pub(super) use crate::character::casting::PersonalTarget;

/// 4E8F24 固定方向对应的身份。4ED814 在选择帧按当前坐标复查距离。
pub(super) fn personal_target(
    r: &CharacterRuntime,
    args: &[i32],
    range: i32,
) -> Result<PersonalTarget> {
    let [CASTING, seat] = args else {
        return Ok(PersonalTarget::SelfCast);
    };
    let snapshot = r.personal_cast().context("missing personal selection")?;
    ensure!(snapshot.range == range, "invalid priest cast range");
    let seat = u16::try_from(*seat)?;
    let Some((id, distance)) = snapshot
        .targets
        .into_iter()
        .flatten()
        .find(|(id, _)| id[1] == seat)
    else {
        // 4E8EAE 的 51CCE0 可能在收包前失去对象。7756E7、777A39、778DC6 跳过附加，
        // 仍照常出手和结算治疗冷却，不能把空指针解释成本人。
        ensure!(!r.controlling, "missing party member");
        return Ok(PersonalTarget::Departed);
    };
    ensure!(
        !r.controlling || distance < range,
        "party member out of range"
    );
    Ok(if Some(id) == r.network_identity {
        PersonalTarget::SelfCast
    } else {
        PersonalTarget::Member(id)
    })
}

/// 76717F、7671CF 普通祝福与个人施法共用同一距离列，先查个人身份，再提交角色动作。
pub(super) fn resolve_cast(
    r: &CharacterRuntime, args: &[i32], id: i32, env: &mut PlayerSkillEnvironment,
) -> Result<PreparedCast> {
    let skill = GetSkill(&r.skills, id)
        .filter(|s| s.level > 0)
        .context("unlearned priest skill")?;
    let target = if personal(id) {
        let range = match args {
            [PREPARING, NORMAL, _, _, _, 2, CAST, CAST, 1000, 1000, received] => {
                let range = GetIntData(skill, 0, Some(&mut env.modifier)) / 2;
                ensure!(*received == range, "invalid priest cast range");
                range
            }
            [CASTING] | [CASTING, _] | [RECOVERY] => r.casting.and_then(|c| c.target_range).context("missing priest range")?,
            _ => anyhow::bail!("invalid priest personal cast"),
        };
        personal_target(r, args, range)?
    } else {
        ensure!(
            args == [CASTING] || matches!(args, [PREPARING, NORMAL, _, _, _, index, CAST, CAST] if *index == motion(id)),
            "invalid priest cast parameters"
        );
        PersonalTarget::SelfCast
    };
    let cast = if channelled(id) {
        Casting::resolve_channel(r, args)?
    } else {
        Casting::resolve_job(r, args)?
    };
    Ok(PreparedCast { cast, target })
}

/// 7671CF 引导期间由正义审判和式神各自的物件通知收尾。
fn channelled(id: i32) -> bool {
    matches!(id, super::crusader::attacks::JUDGEMENT_SKILL | super::exorcist_magic::BIRDS)
}

/// 原 +3910、+3934…+3960 缓存。两种愈合准备均使用 +3934，出手才区分 +3938、+393C。
const LAYERS: [(&str, i32, bool); 14] = [
    ("striking/cast1", 1, true),
    ("striking/cast2", 1, true),
    ("slowheal/slowhealcast1", 1, true),
    ("slowheal/slowhealcast2", 1, true),
    ("fasthealcast", 1, true),
    ("curecast1", 1, false),
    ("curecast2", 1, true),
    ("bless/blesscast1", 1, false),
    ("bless/blesscast2", 1, true),
    ("changehptomp/cast1", 2, false),
    ("changehptomp/cast2", 1, false),
    ("changehptomp/blast1", 1, true),
    ("changehptomp/blast2", -1, true),
    ("changehptomp/blast3", -1, true),
];

/// 动画按角色实例缓存，状态切换只重启本技能的区段。
pub(in crate::jobs) struct PriestCast {
    first: usize,
}

impl PriestCast {
    /// 以原版 CHR 的第 3、4 对投掷动作加载施法主体，附层使用角色统一的时钟与绘制顺序。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        layers: &mut Vec<EffectAnimation>,
    ) -> Result<Self> {
        for index in [2, 3] {
            Casting::load_pair(a, r, index)?;
        }
        blessing::load(a, r)?;
        let first = layers.len();
        for (name, layer, detach) in LAYERS {
            let path = format!("character/priest/effect/animation/{name}.ani");
            let mut effect = EffectAnimation::load(a, path, layer, r.resources.now_ms)?;
            effect.animation.detach_on_finish = detach;
            layers.push(effect);
        }
        Ok(Self { first })
    }

    /// 76B7E0 离开本次施法时只撤下本组图层，已交给受体的附加由受体时钟推进。
    pub(in crate::jobs) fn clear(&self, effects: &mut PlayerEffects) {
        for layer in &mut effects.animations[self.first..self.first + LAYERS.len()] {
            layer.attached = false;
        }
    }

    /// 按原 +104、+108 切换准备和出手层，方向选择不重启动画。
    fn show(
        &self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        id: i32,
        phase: CastingPhase,
    ) -> Result<()> {
        if phase == CastingPhase::Recovery {
            r.resources.play("GET_02");
            return Ok(());
        }
        let release = phase == CastingPhase::Casting;
        let (range, sound) = match (id, release) {
            (skill_id::STRIKING, false) => (0..1, "PR_STRIKING"),
            (skill_id::STRIKING, true) => (1..2, "STRIKING_SEND"),
            (skill_id::SLOW_HEAL, false) => (2..3, "PR_HEAL_SLOW"),
            (skill_id::SLOW_HEAL, true) => (3..4, "SLOWHEAL_SEND"),
            (skill_id::FAST_HEAL, false) => (2..3, "PR_HEAL_FAST"),
            (skill_id::FAST_HEAL, true) => (4..5, "FASTHEAL_SEND"),
            (skill_id::CURE, false) => (5..6, "R_PR_CURE"),
            (skill_id::CURE, true) => (6..7, "CURE_SEND"),
            (skill_id::BLESS, false) => (7..8, "R_PR_BLESS"),
            (skill_id::BLESS, true) => (8..9, "BLESS_SEND"),
            (skill_id::CHANGE_HP_TO_MP, false) => (9..11, "PR_PAIN"),
            (skill_id::CHANGE_HP_TO_MP, true) => (11..14, "POPAIN"),
            _ => anyhow::bail!("invalid priest casting effect"),
        };
        self.clear(effects);
        PlayerEffects::start(
            &mut effects.animations[self.first + range.start..self.first + range.end],
            r,
            1.,
            0,
            [0; 2],
        )?;
        r.resources.play(sound);
        if !release {
            r.resources
                .play(if id == skill_id::CHANGE_HP_TO_MP { "POPAIN_GET" } else { "GET_01" });
        }
        Ok(())
    }

    /// 775568 在公共状态写入后分派，出手阶段只交付一次，非法重发由 Casting 拒绝。
    pub(in crate::jobs) fn enter(
        &self,
        r: &mut CharacterRuntime,
        prepared: PreparedCast,
        env: &mut PlayerSkillEnvironment,
        usage: &mut SkillUseState,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let PreparedCast { cast, target } = prepared;
        let id = cast.skill;
        let release = cast.phase == CastingPhase::Casting;
        if matches!(id, skill_id::HAND | skill_id::AREA) {
            return super::evil::enter(r, id, release, &mut env.modifier, effects, world);
        }
        if release {
            if id == skill_id::CHANGE_HP_TO_MP {
                convert(r, env)?;
            } else {
                let value = blessing::prepare(r, &mut env.modifier, id)?;
                if id == skill_id::CURE {
                    let radius = GetIntData(&r.skills.skills[&id], 0, Some(&mut env.modifier)) / 2;
                    let position = r.position();
                    // 75D182 检查 111h，友方 APC 也属于角色。使用出手帧的活动表，不占个人选人席位。
                    let owner = r.network_identity.unwrap_or_default();
                    let targets = world.collect_area(owner, position, radius, true, |c, ally| {
                        (ally
                            && matches!(
                                c.kind,
                                crate::action::Kind::Character(_) | crate::action::Kind::Apc
                            ))
                        .then_some(c.network)
                        .flatten()
                        .filter(|&key| key != owner)
                    });
                    for key in targets {
                        r.common_skills.party_deliveries.push_back(delivery(
                            key,
                            id,
                            value.clone(),
                        ));
                    }
                }
                if let PersonalTarget::Member(key) = target {
                    r.common_skills
                        .party_deliveries
                        .push_back(delivery(key, id, value));
                } else if target == PersonalTarget::SelfCast {
                    value.apply(r, r.resources.now_ms)?;
                }
                if matches!(id, skill_id::SLOW_HEAL | skill_id::FAST_HEAL) {
                    // 延续两种愈合的本机及队员副本时钟，准备中断不进入这里。
                    start_release_cool_time(r, env, id)?;
                    count_release(r, usage, id)?;
                }
            }
        }
        self.show(r, effects, id, cast.phase)
    }
}

/// 5B5FC0 个人附加交给所选角色，范围附加为每个通过筛选的角色保存独立快照。
fn delivery(target: [u16; 2], skill: i32, value: blessing::Blessing) -> PartyEffect {
    PartyEffect {
        target,
        skill,
        priest: Some(value),
        nen: None,
        bullets: None,
        changes: Vec::new(),
        duration: 0,
        restore: None,
        recovery_visual: None,
        sound: "",
    }
}

/// 7776AD 再读生命，收到攻击后不够时终止；7777AF 的 MP 通过 472880 按 S1 分期恢复。
fn convert(r: &mut CharacterRuntime, env: &mut PlayerSkillEnvironment) -> Result<()> {
    let skill = &r.skills.skills[&CHANGE_HP_TO_MP];
    let cost = hp_cost(skill, &mut env.modifier, r.regeneration_scene.hp_scale);
    if r.hp.value <= cost {
        if IsMyControlObject(r) {
            env.outputs.push(PlayerSkillOutput::SummonNotice(0xe0f));
        }
        // 77772A 提交站立时强制位为零，按 4FC5B0 仅由控制端发送。
        AddSetStatePacketActiveObject(
            &mut r.queue,
            CharacterState::Standing,
            vec![],
            0,
            r.controlling,
        );
        return Ok(());
    }
    let amount = GetLevelData(skill, 1, skill.level, Some(&mut env.modifier));
    let duration = GetIntData(skill, 1, Some(&mut env.modifier));
    if IsMyControlObject(r) {
        if r.network_identity.is_some() {
            r.request_hp(r.hp.value - cost, true)?;
        } else {
            r.assign_hp(r.hp.value - cost, false);
        }
    }
    r.damage.delayed.push(Restore::new(
        false,
        false,
        amount,
        0,
        duration,
        r.resources.now_ms,
    ));
    Ok(())
}

#[cfg(test)]
#[path = "cast_test.rs"]
mod tests;
