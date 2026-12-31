//! CNGunner 的限时附加对象和 BulletBuff。按次消耗的弹药独立于枪械和已发射对象。
use crate::character::casting::args as cast_arg;
use crate::character::state::CastingStyle;
use crate::jobs::constants::job;
use crate::jobs::constants::gunner as skill_id;

use crate::global::animation::{ProcAnimation, Rewind};
use crate::global::object::{IsMyControlObject, getJob};
use crate::global::skill::{GetAttackBonusRate, GetCastTime, GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::CommonActionState,
        actions::CommonActionControl,
        casting::{Casting, PersonalTarget, PreparedCast},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState},
        weapon::GunnerWeapon,
    },
    jobs::{
        basic,
        common::{PartyEffect, TimedEffect},
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    particle_scene::{GraphicSource, MotionEmitter},
    passive_object::{AttachedAnimation, EffectClip, ObjectDefinition, PassiveObject},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::sync::Arc;

use skill_id::{SILVER_BULLET as SILVER, STAY_ON_JUMP_SHOOT as AIR};
use super::{launcher::MIRACLE_VISION, mechanic::ROBOTICS, ranger::DEATH_BY_REVOLVER};
pub(super) use crate::jobs::constants::gunner::HIGH_ANGLE_SLIDING as SLIDE;

/// 爆炎弹、冰冻弹和银弹共用的属性弹选择顺序。
const ELEMENTS: [i32; 3] = [skill_id::FLAME_BULLET, skill_id::FREEZE_BULLET, SILVER];
/// 装填时依次检查硬直弹、穿甲弹和三种属性弹。
pub(in crate::jobs::gunner) const AMMUNITION: [i32; 5] = [
    skill_id::IMPROVE_HIT_DELAY,
    skill_id::IMPROVE_PIERCING,
    skill_id::FLAME_BULLET,
    skill_id::FREEZE_BULLET,
    SILVER,
];

/// 67994F → 676170…6761BC。这四种射击在结算末尾固定贯穿力，弹药附层复用同一判定。
pub(super) fn has_fixed_piercing(skill: Option<i32>) -> bool {
    matches!(
        skill,
        Some(skill_id::PUNISHER | skill_id::RANDOM_SHOOT | skill_id::DESPERADO | skill_id::MULTI_HEAD_SHOT)
    )
}

/// 726B11 的第二对投掷动作与两种增益的附层各加载一次，重发技能表不追加重复的绘制槽。
pub(in crate::jobs) fn load(
    a: &Archive,
    r: &mut CharacterRuntime,
    fx: &mut PlayerEffects,
    female: bool,
) -> Result<()> {
    super::launcher::cache_equipment(a, r, female)?;
    if fx.gunner_layers.is_some() {
        return Ok(());
    }
    Casting::load_pair(a, r, 1)?;
    let start = fx.animations.len();
    // 7175C0 选取空射附层。71C889…71C8CF 浮空铲共用 ANI，偏移由绘制器随朝向镜像。
    let jump = if female {
        "character/gunner/effect/animation/stayonjumpshootat.ani"
    } else {
        "character/gunner/effect/animation/stayonjumpshoot.ani"
    };
    for (path, offset) in [
        (jump, [0, 0]),
        (
            "character/gunner/effect/animation/aerialdashattack.ani",
            if female { [-7, -5] } else { [0, 0] },
        ),
    ] {
        let clip = EffectClip::load(a, path)?;
        fx.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 1,
            path: path.to_owned(),
            animation: clip.start(r.resources.now_ms)?,
            attached: false,
            offset,
            scale: 1.,
        });
    }
    fx.gunner_layers = Some([start, start + 1]);
    Ok(())
}

/// 70BC30 和 70C3A8 在状态退出撤掉先前的动作层，独立的尘土和粒子仍走场景时钟。
pub(in crate::jobs) fn detach(fx: &mut PlayerEffects) {
    if let Some(slots) = fx.gunner_layers {
        for slot in slots {
            fx.animations[slot].attached = false;
        }
    }
}

/// 7175FD 和 71C8A1 对本次动作单独重启动画，附层不拥有攻击框。
pub(super) fn attach(r: &CharacterRuntime, fx: &mut PlayerEffects, slide: bool) -> Result<()> {
    let slot = fx.gunner_layers.context("gunner effect slots missing")?[usize::from(slide)];
    let layer = &mut fx.animations[slot];
    Rewind(&mut layer.animation, r.resources.now_ms)?;
    layer.animation.set_speed(r.resources.animation_percent)?;
    ProcAnimation(&mut layer.animation, r.resources.now_ms)?;
    layer.attached = true;
    Ok(())
}

/// 702420 的状态 0 和 11 共用 FE81BC、FE818C 中的入口。选择目标时沿用公共施法的再次按键。
pub(in crate::jobs) fn enable(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    if matches!(s.state, CharacterState::Standing | CharacterState::Running) {
        // 7024D6、7024E7、7025D7、7027B7、7027CB 的五项装填均向当前职业查询。
        for id in [AIR, SLIDE, DEATH_BY_REVOLVER, MIRACLE_VISION, ROBOTICS].into_iter().chain(AMMUNITION) {
            access.set_optional_skill_enabled(id, true)?;
        }
    }
    Ok(())
}

/// 726A19…726BC1，静态第零列是出手时间，第 1 列的一半只在开启弹药支援时传入。
fn arguments(skill: &CNRDSkill, env: &mut PlayerSkillEnvironment, supply: bool) -> Vec<i32> {
    let mut v = vec![
        cast_arg::PREPARING,
        cast_arg::NORMAL,
        skill.index,
        GetCastTime(skill, env),
        GetIntData(skill, 0, Some(env)),
        1,
        cast_arg::CAST,
        cast_arg::CAST,
        1000,
        1000,
    ];
    if supply {
        v.push(GetIntData(skill, 1, Some(env)) / 2);
    }
    v
}

/// 721D4B 和 726A20，使用动作只匹配一次，公共使用入口负责 MP、耐久和使用通知。
pub(in crate::jobs) fn process(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !basic::ground_skill_allowed(control) || control.state == CharacterState::NormalAttack {
        return Ok(false);
    }
    for id in [AIR, SLIDE, DEATH_BY_REVOLVER, MIRACLE_VISION, ROBOTICS] {
        if basic::request_skill(input, queue, id, CharacterState::Buff, &[id])? {
            return Ok(true);
        }
    }
    for id in AMMUNITION {
        if input.match_skill(id)?.is_some() && input.use_skill(id, SkillUseOptions::STANDARD)? {
            let supply = GetSkill(input.skills, crate::jobs::gunner::ordnance::CHARGING_SUPPLY).is_some_and(|s| s.level > 0 && !s.sealed);
            let args = arguments(&input.skills.skills[&id], input.environment, supply);
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::Casting,
                args,
                1,
                true,
            ));
        }
    }
    Ok(false)
}

/// 719FF2、71A014 的状态十四接收限时增益，装弹走状态十。
pub(in crate::jobs) fn accepts(id: i32) -> bool {
    matches!(id, AIR | SLIDE | DEATH_BY_REVOLVER | MIRACLE_VISION | ROBOTICS)
}

/// 719F82 的语音与公共读条属于同一施放阶段。
pub(in crate::jobs) fn start(
    id: i32, res: &mut CharacterResources, female: bool, effects: &mut PlayerEffects,
) -> Result<()> {
    if !female && id == MIRACLE_VISION {
        super::launcher::buff_layers(effects, res.now_ms, Some(res.animation_percent))?;
    }
    match id {
        ROBOTICS => res.play(if female { "FG_ROBOTICS" } else { "GN_ROBOTICS" }),
        MIRACLE_VISION => res.play(if female { "FG_MVISION" } else { "GN_MVISION" }),
        DEATH_BY_REVOLVER => res.play(if female {"R_FG_DB_REVOLVER"} else {"GN_DB_REVOLVER"}),
        AIR => res.play(if female { "FG_SKYSHOT" } else { "GN_AIRSHOT" }),
        SLIDE => res.play(if female {
            "FG_HIGH_SLIDING"
        } else {
            "GN_BINGO"
        }),
        _ => {}
    }
    Ok(())
}

/// 7288E6…728A6E 在退出施放时缓存空中射击的伤害，滑铲浮空力和跳射上限到动作中再取。
pub(in crate::jobs) fn finish(
    s: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    effect: &mut TimedEffect,
    res: &mut CharacterResources,
    robotics: &mut Option<[i32; 4]>,
) -> Result<()> {
    effect.icon = match s.index {
        AIR => {
            effect.parameters[0] = GetLevelData(s, 1, s.level, Some(env));
            17
        }
        SLIDE => 18,
        ROBOTICS => 0x13,
        // 72894D…728BDB 在施放成功时记录命中率和攻击力两列，过期随公共附加撤销。
        MIRACLE_VISION => {
            effect.parameters = [1, 2].map(|col| GetLevelData(s, col, s.level, Some(env)));
            36
        }
        DEATH_BY_REVOLVER => {
            effect.parameters[0] = GetLevelData(s, 1, s.level, Some(env));
            35
        }
        _ => anyhow::bail!("invalid gunner buff"),
    };
    effect.duration = GetLevelData(s, 0, s.level, Some(env));
    effect.clear_on_death = false;
    // 728836…728878 完成后读取四项，接收端不从自己的技能重算同伴增益。
    if s.index == ROBOTICS {
        *robotics = Some([1, 2, 3, 4].map(|column| GetLevelData(s, column, s.level, Some(env))));
        res.play("POWER_UP");
    }
    if s.index == DEATH_BY_REVOLVER {
        res.play("DEATH_BUFF");
    }
    Ok(())
}

/// 70C60D…70C636 只在控制端实际离开施法阶段才重设冷却，包含被打断的路径。
pub(in crate::jobs) fn leave(
    r: &mut CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
) -> Result<()> {
    if IsMyControlObject(r)
        && let Some(c) = r.casting.filter(|c| c.item_style == CastingStyle::Normal && ELEMENTS.contains(&c.skill))
    {
        r.skills.start_cool_time(
            c.skill,
            crate::skill::CoolTimeRequest::standard(-1, r.resources.now_ms),
            Some(&mut env.owner()),
        )?;
    }
    Ok(())
}

impl CharacterRuntime {
    /// 6FDFE0 对当前队员按职业筛选。准备与选择在同一批 05h 时也要在方向分配前完成。
    fn select_bullet_recipients(&mut self) {
        let c = &mut self.common_skills;
        let jobs = c.party_jobs;
        let mut i = 0;
        let mut n = 0;
        c.party_targets.retain(|_| {
            let job = jobs[i];
            i += 1;
            if job.is_none_or(job::is_gunner) {
                c.party_jobs[n] = job;
                n += 1;
                true
            } else {
                false
            }
        });
    }
}

impl PlayerCharacter {
    /// 4E7CC0 记录同队且在场的成员。首次准备和后续房间快照均由同一谓词筛选。
    pub fn set_party_members(&mut self, members: impl IntoIterator<Item=([u16;2], [i32;3], i32)>) {
        let c = &mut self.runtime.common_skills;
        c.party_targets.clear();
        for (slot, (id, point, job)) in c.party_jobs.iter_mut().zip(members) {
            c.party_targets.push((id, point));
            *slot = Some(job);
        }
        if self.casting_bullets() {
            self.runtime.select_bullet_recipients();
        }
    }

    /// 6FD910 从受援者现有的附加取弹种、余量，不再向施放者或初始 SKL 查满仓值。
    pub fn loaded_bullets(&self) -> Option<[i32; 2]> {
        if !job::is_gunner(getJob(&self.skill_environment)) {
            return None;
        }
        let r = &self.runtime;
        let id = loaded(r)?;
        Some([id, r.common_skills.remaining_stock(id, r.resources.now_ms)])
    }

    /// 4E7D64、6FDFE0 对弹药支援排除非神枪手队员，原顺序分配剩余目标。
    pub fn casting_bullets(&self) -> bool {
        job::is_gunner(getJob(&self.skill_environment))
            && self
                .runtime
                .casting
                .is_some_and(|c| AMMUNITION.contains(&c.skill) && c.item_style == CastingStyle::Normal)
    }
}

/// 718FB8、4ED814 先核实装填和选人快照。观察席沿用发出席已确认的距离资格。
pub(super) fn resolve_cast(
    r: &CharacterRuntime, args: &[i32], id: i32, env: &mut PlayerSkillEnvironment,
) -> Result<PreparedCast> {
    let s = GetSkill(&r.skills, id)
        .filter(|s| s.level > 0 && !r.hp.dead)
        .context("ammunition unavailable")?;
    let target = match args {
        [cast_arg::PREPARING, ..] => {
            // 726B69 仅组包时查询本地 +338。4E8BD4 从状态十第十一项读取距离；
            // 观察席没有对方的封印设置，仍须核对已学等级、参数总长和本技能的 S1。
            let supply = GetSkill(&r.skills, crate::jobs::gunner::ordnance::CHARGING_SUPPLY).is_some_and(|support| {
                support.level > 0
                    && if IsMyControlObject(r) {
                        !support.sealed
                    } else {
                        args.len() == 11
                    }
            });
            ensure!(
                args == arguments(s, env, supply),
                "invalid ammunition parameters"
            );
            None
        }
        [cast_arg::CASTING] => None,
        // 4E8E77 以后沿用准备段的目标距离。公共施法入口校验阶段和选人资格。
        [cast_arg::RECOVERY] => None,
        [cast_arg::CASTING, id] => {
            let cast = r.personal_cast().context("missing bullet selection")?;
            let (target, distance) = cast
                .targets
                .into_iter()
                .flatten()
                .find(|(k, _)| i32::from(k[1]) == *id)
                .context("missing bullet recipient")?;
            // 4ED814 在控制席确认方向时检查距离。4E8E93…4E8EBC 由 51CCE0 查身份，
            // 接收席不能用稍后的位置重判这次命令。在场、职业和本次选择席位仍按上述快照检查。
            ensure!(
                !r.controlling || distance < cast.range,
                "bullet recipient out of range"
            );
            Some(target)
        }
        _ => anyhow::bail!("invalid ammunition phase"),
    };
    Ok(PreparedCast {
        cast: Casting::resolve_job(r, args)?,
        target: target.map_or(PersonalTarget::SelfCast, PersonalTarget::Member),
    })
}

/// 719BBA 共用同一个按次附加对象。独立的限时附加不占用弹匣。
#[derive(Clone, Copy)]
pub(in crate::jobs) enum BulletBuff {
    Loaded {
        skill: i32,
        count: i32,
        bonus: [i32; 2],
        data: [i32; 3],
    },
    Timed {
        skill: i32,
        value: i32,
        duration: i32,
    },
}

impl BulletBuff {
    /// 719D5B 只在出手时读取施放者的扩充量、攻击列和异常列，受援者不重新读本人的等级表。
    fn from_skill(r: &CharacterRuntime, env: &mut PlayerSkillEnvironment, skill: i32) -> Self {
        let s = &r.skills.skills[&skill];
        let level = s.level;
        if matches!(skill, skill_id::IMPROVE_PIERCING | skill_id::IMPROVE_HIT_DELAY) {
            return Self::Timed {
                skill,
                duration: GetLevelData(s, 1, level, Some(env)),
                value: GetLevelData(s, 0, level, Some(env)),
            };
        }
        let extra = GetSkill(&r.skills, skill_id::INCREASE_BULLET_BUFF_COUNT)
            .filter(|s| s.level > 0)
            .map_or(0, |s| GetLevelData(s, 0, s.level, Some(env)));
        let count = GetLevelData(s, 0, level, Some(env)).wrapping_add(extra);
        let columns = if skill == skill_id::FREEZE_BULLET { [3, 5] } else { [1, 2] };
        let bonus = [
            GetAttackBonusRate(s, columns[0], Some(env)).wrapping_sub(100),
            GetAttackBonusRate(s, columns[1], Some(env)),
        ];
        let data = match skill {
            skill_id::FREEZE_BULLET => [1, 2, 4].map(|c| GetLevelData(s, c, level, Some(env))),
            _ => [0; 3],
        };
        Self::Loaded {
            skill,
            count,
            bonus,
            data,
        }
    }

    /// 719D1F 互斥替换普通弹药，718E1D 和 718F61 分别安装独立的可驱散附加。
    pub(in crate::jobs) fn apply(self, r: &mut CharacterRuntime, now: i32) -> Result<()> {
        let c = &mut r.common_skills;
        match self {
            Self::Loaded {
                skill,
                count,
                bonus,
                data,
            } => {
                ensure!(count > 0, "invalid bullet count");
                let icon = match skill {
                    skill_id::FLAME_BULLET => 13,
                    skill_id::FREEZE_BULLET => 14,
                    SILVER => 15,
                    _ => anyhow::bail!("invalid ammunition"),
                };
                for id in ELEMENTS {
                    c.remove_effect(id);
                }
                c.counted_effect(skill, count, bonus, icon, false, now, r.height)?;
                c.bullet_data = data;
            }
            Self::Timed {
                skill,
                value,
                duration,
            } => {
                let (category, icon) = match skill {
                    skill_id::IMPROVE_HIT_DELAY => (170, 50),
                    skill_id::IMPROVE_PIERCING => (171, 51),
                    _ => anyhow::bail!("invalid bullet buff"),
                };
                let e = c.timed_projection(skill, now, duration, vec![]);
                e.category = category;
                e.parameters[0] = value;
                e.dispellable = true;
                c.show_timed_icon(skill, icon, now, r.height)?;
            }
        }
        r.resources.play(crate::jobs::common::ICON_SOUND);
        Ok(())
    }
}

/// 718D6A、718EAE 和 719BDF 分别按职业的 +2414 选择语音。
fn preparation_voice(id: i32, female: bool) -> &'static str {
    let pair = match id {
        skill_id::FLAME_BULLET => ["GN_FLAMESHOT", "FG_FSHOT"],
        skill_id::FREEZE_BULLET => ["GN_ICESHOT", "FG_ISHOT"],
        skill_id::IMPROVE_HIT_DELAY => ["GN_METALJACKET", "FG_METALJACKET"],
        skill_id::IMPROVE_PIERCING => ["GN_NSHOT", "FG_NSHOT"],
        SILVER => ["GN_SILVERSHOT", "FG_SSHOT"],
        _ => unreachable!(),
    };
    pair[usize::from(female)]
}

/// 719BBA…719E36 预备只播放语音。确认出手才在施放者或已选择的队友身上装填。
pub(in crate::jobs) fn cast(
    r: &mut CharacterRuntime,
    cast: Casting,
    target: PersonalTarget,
    env: &mut PlayerSkillEnvironment,
) -> Result<()> {
    let id = cast.skill;
    match cast.phase {
        CastingPhase::Preparing => {
            r.select_bullet_recipients();
            r.resources.play(preparation_voice(id, getJob(env) == job::AT_GUNNER));
        }
        CastingPhase::Casting => {
            let sound = match id {
                skill_id::FLAME_BULLET => "BUFF_FLAMESHOT",
                skill_id::FREEZE_BULLET => "BUFF_ICESHOT",
                SILVER => "BUFF_SILVERSHOT",
                _ => "",
            };
            if !sound.is_empty() {
                r.resources.play(sound);
            }
            let ammo = BulletBuff::from_skill(r, env, id);
            if let PersonalTarget::Member(target) = target && Some(target) != r.network_identity {
                r.common_skills.party_effect = Some(PartyEffect {
                    priest: None,
                    nen: None,
                    recovery_visual: None,
                    target,
                    skill: id,
                    bullets: Some(ammo),
                    changes: vec![],
                    duration: 0,
                    restore: None,
                    sound,
                });
            } else {
                ammo.apply(r, r.resources.now_ms)?;
            }
        }
        CastingPhase::Recovery => {}
        _ => anyhow::bail!("invalid ammunition phase"),
    }
    Ok(())
}

/// 6FF160 的附加次数按当前枪械子类型选第 2…6 列，与实际装备的基础次数相加。
pub(super) fn jump_limit(
    r: &CharacterRuntime,
    kind: GunnerWeapon,
    base: i32,
    modifier: &mut SkillModifierChain,
) -> i32 {
    if r.common_skills.active(AIR)
        && let Some(s) = GetSkill(&r.skills, AIR)
    {
        return base.wrapping_add(GetLevelData(
            s,
            2 + i32::from(kind),
            s.level,
            Some(modifier),
        ));
    }
    base
}

/// 71746F、7176B7 在拔枪和每发准备期停住水平移动与重力，71C0DE 出膛再恢复重力。
pub(super) fn hover(r: &mut CharacterRuntime, fx: &mut PlayerEffects, firing: bool) -> Result<()> {
    if !r.common_skills.active(AIR) {
        return Ok(());
    }
    if firing {
        attach(r, fx, false)?;
    }
    CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
    basic::directions(r, [MovementDirection::Stopped; 2])?;
    r.action.ZStop(&mut r.physics, &mut r.resources)?;
    Ok(())
}

/// 728EE0 返回枪口的 variation 下标，最后一发先创建枪口再扣次数。
pub(super) fn variation(r: &CharacterRuntime) -> u32 {
    match loaded(r) {
        Some(skill_id::FLAME_BULLET) => 0,
        Some(skill_id::FREEZE_BULLET) => 1,
        Some(SILVER) => 3,
        _ => 4,
    }
}

/// 6FD910 按唯一有效的弹匣查询，退场中的图标不参与选弹。
fn loaded(r: &CharacterRuntime) -> Option<i32> {
    ELEMENTS
        .into_iter()
        .find(|&id| r.common_skills.parameters(id).is_some())
}

/// 6771E0 与 677380 共用武器子类分表。银弹独有的 PTL 不向其他两类弹药传播。
struct Element {
    id: i32,
    property: i32,
    bullet: Option<EffectClip>,
    arrow: Option<Arc<EffectClip>>,
    child: Arc<ObjectDefinition>,
}

impl Element {
    /// 各种枪弹有自己的 ANI，只有手弩在终点保留独立箭尾。
    fn load(
        a: &Archive,
        kind: GunnerWeapon,
        id: i32,
        property: i32,
        child: u32,
        paths: [&'static str; 4],
    ) -> Result<Self> {
        let path = match kind {
            GunnerWeapon::Revolver | GunnerWeapon::AutomaticPistol => Some(paths[0]),
            GunnerWeapon::Rifle => Some(paths[1]),
            GunnerWeapon::Bowgun => Some(paths[2]),
            GunnerWeapon::HandCannon => None,
        };
        Ok(Self {
            id,
            property,
            bullet: path.map(|p| EffectClip::load(a, p)).transpose()?,
            arrow: (kind == GunnerWeapon::Bowgun)
                .then(|| EffectClip::load(a, paths[3]).map(Arc::new))
                .transpose()?,
            child: Arc::new(ObjectDefinition::load(a, child)?),
        })
    }
}

/// 一种武器的三种方向共用模板，各个物件的时钟、余量与实际运动块互相独立。
pub(super) struct AmmoResources {
    pub kind: GunnerWeapon,
    elements: [Element; 3],
    trails: Option<[Arc<GraphicSource>; 3]>,
    normal_arrow: Option<Arc<EffectClip>>,
    boosts: spitfire::Boosts,
}

impl AmmoResources {
    /// 677291 的原表把左轮和自动手枪映射到同一附层，手炮没有附层与粒子。
    pub fn load(a: &Archive, kind: GunnerWeapon) -> Result<Self> {
        let [flame, freeze] = spitfire::elements(a, kind)?;
        let boosts = spitfire::Boosts::load(a)?;
        let elements = [
            flame,
            freeze,
            Element::load(
                a,
                kind,
                SILVER,
                3,
                42006,
                [
                    "character/gunner/effect/animation/bullet/silverpistol.ani",
                    "character/gunner/effect/animation/bullet/silvermusket.ani",
                    "character/gunner/effect/animation/bullet/silverbowgun.ani",
                    "character/gunner/effect/animation/hiteffect/silverbowgun.ani",
                ],
            )?,
        ];
        let trails = if kind != GunnerWeapon::HandCannon {
            let normal = crate::global::particle::CreateParticleCreater(
                a,
                "character/gunner/effect/particle/silverbulletparticle.ptl",
            )?;
            let mut paths = [normal.clone(), normal.clone(), normal];
            for (i, pitch) in [(1, -30), (2, -45)] {
                Arc::make_mut(&mut paths[i]).parameters().rotation[1] = pitch;
            }
            Some(paths)
        } else {
            None
        };
        Ok(Self {
            kind,
            elements,
            trails,
            normal_arrow: (kind == GunnerWeapon::Bowgun)
                .then(|| {
                    EffectClip::load(
                        a,
                        "character/gunner/effect/animation/hiteffect/normalbowgun.ani",
                    )
                    .map(Arc::new)
                })
                .transpose()?,
            boosts,
        })
    }
}

#[path = "../../spitfire/bullet/mod.rs"]
mod spitfire;

#[cfg(test)]
#[path = "ammo_test.rs"]
mod tests;

#[cfg(test)]
include!("ammo_support_test.rs");
