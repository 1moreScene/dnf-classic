//! 76704A、76756B → 775568。通用施法状态使用 CHR 投掷动作及本次选定的个人受体。
use crate::global::animation::CreateAnimation;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::blessing;
use crate::{
    animation::AnimationClip,
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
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
use dnf_pvf::{Archive, ani::Animation};
use std::sync::Arc;

// 76704A…767305 按这张表匹配。70 的落点、10 的生命检查有单独的输入入口。
const CASTS: [i32; 18] = [
    7, 20, 21, 19, 22, 81, 35, 99, 101, 28, 51, 52, 53, 55, 64, 23, 45, 69,
];

// 775568 中共用动作区段由本模块持有，转职专属附层留在其对应状态入口。
pub(in crate::jobs) const SPELLS: [i32; 8] = [7, 99, 51, 52, 53, 55, 64, 10];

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
    matches!(id, 7 | 19..=23 | 51 | 53 | 55)
}

/// 7671BC 的攻击出手为 S0，7671A9、7671DF 及个人技能为 S1。
fn release_column(id: i32) -> i32 {
    i32::from(personal(id) || matches!(id, 35 | 45 | 52))
}

/// 76B624 的动作下标对应 CHR 各自的一对准备与出手。
fn motion(id: i32) -> i32 {
    match id {
        69 | 70 => 1,
        10 | 24 | 35 | 45 => 3,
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
    for mut id in CASTS.into_iter().chain([70, 10]) {
        // 56B360 会消费待发输入，不能先按转职模块顺序抢读同一组按键。
        if (control.state == CharacterState::NormalAttack && id != 99)
            || (id == 70 && queue.pending.is_some())
            || !GetSkill(input.skills, id).is_some_and(|s| s.level > 0 && s.IsCommandEnable())
            || input.match_skill(id)?.is_none()
        {
            continue;
        }
        // 76732C、7673FE 和 767427。只有白虎须无待发动作，按下时落点被占用走原提示。
        if id == 70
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
        if id == 10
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
        if id == 19
            && GetSkill(input.skills, 24).is_some_and(|s| s.level > 0 && !s.sealed)
            && input.use_skill(24, SkillUseOptions::STANDARD)?
        {
            id = 24;
            prepare = input.casting_time(id)?;
        }
        let release = if matches!(id, 81 | 101) {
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
            CoolTimeRequest {
                level: s.level,
                multiplier: 1.,
                duration_override_ms: None,
                now_ms: r.resources.now_ms,
            },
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

/// 4E8EBC 和 4E8EC7 区分查找结果为空与省略编号的本人释放。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PersonalTarget {
    SelfCast,
    Member([u16; 2]),
    Departed,
}

/// 4E8F24 固定方向对应的身份。4ED814 在选择帧按当前坐标复查距离。
pub(super) fn personal_target(
    r: &CharacterRuntime,
    args: &[i32],
    range: i32,
) -> Result<PersonalTarget> {
    let [1, seat] = args else {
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

/// 05 的下一阶段不传技能编号，只能从此前已验证的施法记录恢复。
pub(in crate::jobs) fn handles(r: &CharacterRuntime, entry: &ActionEntryRequest) -> bool {
    entry.state == CharacterState::Casting
        && match entry.arguments.as_slice() {
            [0, 0, id, ..] => SPELLS.contains(id),
            [1] | [1, _] | [2] => r
                .casting
                .is_some_and(|c| c.item_style == 0 && SPELLS.contains(&c.skill)),
            _ => false,
        }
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
            let clip = AnimationClip::from_animation(&Animation::parse(&a.read(&path)?)?)?;
            let mut animation = CreateAnimation(Arc::new(clip), r.resources.now_ms)?;
            animation.detach_on_finish = detach;
            layers.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer,
                path,
                animation,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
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
            (7, false) => (0..1, "PR_STRIKING"),
            (7, true) => (1..2, "STRIKING_SEND"),
            (51, false) => (2..3, "PR_HEAL_SLOW"),
            (51, true) => (3..4, "SLOWHEAL_SEND"),
            (55, false) => (2..3, "PR_HEAL_FAST"),
            (55, true) => (4..5, "FASTHEAL_SEND"),
            (52, false) => (5..6, "R_PR_CURE"),
            (52, true) => (6..7, "CURE_SEND"),
            (53, false) => (7..8, "R_PR_BLESS"),
            (53, true) => (8..9, "BLESS_SEND"),
            (10, false) => (9..11, "PR_PAIN"),
            (10, true) => (11..14, "POPAIN"),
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
                .play(if id == 10 { "POPAIN_GET" } else { "GET_01" });
        }
        Ok(())
    }

    /// 775568 在公共状态写入后分派，出手阶段只交付一次，非法重发由 Casting 拒绝。
    pub(in crate::jobs) fn enter(
        &self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        usage: &mut SkillUseState,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let args = entry.arguments.as_slice();
        let id = match args {
            [0, 0, id, ..] => *id,
            _ => r.casting.context("missing priest preparation")?.skill,
        };
        let skill = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned priest skill")?;
        let target = if personal(id) {
            let range = if let [0, 0, _, _, _, 2, 4, 4, 1000, 1000, received] = args {
                let range = GetIntData(skill, 0, Some(&mut env.modifier)) / 2;
                ensure!(*received == range, "invalid priest cast range");
                range
            } else {
                ensure!(
                    matches!(args, [1] | [1, _] | [2]),
                    "invalid priest personal cast"
                );
                r.casting
                    .and_then(|c| c.target_range)
                    .context("missing priest range")?
            };
            personal_target(r, args, range)?
        } else {
            ensure!(
                matches!(args, [0, 0, _, _, _, _, 4, 4] | [1]),
                "unexpected priest target"
            );
            PersonalTarget::SelfCast
        };
        let cast = Casting::enter_with_rate(r, entry, 4, motion(id))?;
        let release = cast.phase == CastingPhase::Casting;
        if matches!(id, 64 | 99) {
            return super::evil::enter(r, id, release, &mut env.modifier, effects, world);
        }
        if release {
            if id == 10 {
                convert(r, env)?;
            } else {
                let value = blessing::prepare(r, &mut env.modifier, id)?;
                if id == 52 {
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
                if matches!(id, 51 | 55) {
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
    let skill = &r.skills.skills[&10];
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
