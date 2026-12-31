//! CNPriest 的剑、盾、矛、锤和两种投掷动作。技能使用、续招与独立物件分别消费。

const SPEAR_READY: i32 = 0;
const SPEAR_CHARGING: i32 = 1;
const SPEAR_THROW: i32 = 2;

use crate::jobs::constants::priest as skill_id;
use crate::global::effects::StartDrawCastGauge;
use crate::global::effects::EndDrawCastGauge;
use crate::character::movement_control::RateSource;
use crate::global::attack::SetAttackInfoHitDelayRateDamager;
use crate::global::animation::{
    CreateAnimation, GetAniFrameNumber, GetCurrentAnimation, GetCurrentFrameIndex, IsEnd,
};
use crate::global::attack::{SetCurrentAttackPower, SetCustomDamageType};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetCastTime, GetIntData, GetLevelData, GetPower, GetSkill,
    GetSkillLevel,
};
use crate::global::state::AddSetStatePacketActiveObject;
use super::super::PriestState as State;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        casting::Casting,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::PlayerSkillControl,
        state::{CastingPhase, CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{EffectClip, ObjectWorld, crusader_attacks::Template},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
mod contact;
mod creation;
#[cfg(test)]
#[path = "attacks_test.rs"]
mod tests;

pub(in crate::jobs::priest) use crate::jobs::constants::priest::JUDGEMENT_SKILL;
/// 使用公共施法状态进入的圣骑士攻击技能，包括正义审判和圣光球。
pub(in crate::jobs::priest) const CASTS: [i32; 2] = [JUDGEMENT_SKILL, skill_id::FLASH_GLOBE];
/// 按有效学习等级装载圣骑士攻击动作和附层的技能列表。
const ACTIVE: [i32; 6] = [
    JUDGEMENT_SKILL,
    skill_id::FLASH_GLOBE,
    skill_id::DEFLECT_WALL,
    skill_id::BLADE_OF_PURE_WHITE,
    skill_id::SPEAR_OF_VICTORY,
    skill_id::HAMMER_OF_CONTRITION,
];
/// 直接进入职业动作的四项圣骑士攻击技能及其对应状态。
const BODY: [(i32, State); 4] = [
    (skill_id::DEFLECT_WALL, State::DeflectWall),
    (skill_id::BLADE_OF_PURE_WHITE, State::BladeOfPureWhite),
    (skill_id::SPEAR_OF_VICTORY, State::SpearOfVictory),
    (skill_id::HAMMER_OF_CONTRITION, State::HammerOfContrition),
];

/// 75C68C 起只登记站立、奔跑的允许位，纯白之刃由职业公共强制表另行处理。
pub(crate) fn availability(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    // 75CBA1…75CC03 只在技能 81 的施放阶段打开 +2308 指令的 +28 允许位。
    if s.state == CharacterState::Casting
        && s.casting_skill == JUDGEMENT_SKILL
        && s.casting_phase == CastingPhase::Casting
    {
        access.set_basic_enabled(
            crate::character::skill_availability::BasicCommand::Jump,
            true,
        )?;
    }
    for id in [
        skill_id::DEFLECT_WALL,
        skill_id::FLASH_GLOBE,
        skill_id::SPEAR_OF_VICTORY,
        skill_id::HAMMER_OF_CONTRITION,
        JUDGEMENT_SKILL,
    ] {
        access.set_optional_skill_enabled(
            id,
            matches!(s.state, CharacterState::Standing | CharacterState::Running),
        )?;
    }
    Ok(())
}

/// 技能表刷新可增加动作，保留原有缓存和在场物件。
pub(crate) fn available(r: &CharacterRuntime) -> bool {
    ACTIVE.iter().any(|id| GetSkillLevel(&r.skills, *id) > 0)
}

#[derive(Default)]
pub(crate) struct Attacks {
    layers: BTreeMap<i32, usize>,
    attacks: BTreeMap<i32, u32>,
    templates: BTreeMap<i32, Arc<Template>>,
    hammer: Option<(Arc<GraphicSource>, Arc<GraphicSource>, EffectClip)>,
    hit: Option<[EffectClip; 2]>,
    contrition: Option<[EffectClip; 2]>,
    contacts: BTreeMap<[u16; 2], contact::Contact>,
    judgement_offset: i32,
    keys: ChargeInput,
    phase: i32,
    fraction: i32,
    charge: ChargeTime,
    limit: i32,
    full: bool,
    emitted: bool,
    hammer_started: bool,
    ended: bool,
    judgement: Option<u32>,
    channelling: bool,
}

/// 76F7C0、770528、770A81、778104 的附层槽位和绘制次序。只为学过的技能装载。
fn layers(id: i32) -> &'static [(&'static str, i32)] {
    match id {
        skill_id::BLADE_OF_PURE_WHITE => &[("bladeofpurewhite/blade", 1)],
        skill_id::SPEAR_OF_VICTORY => &[
            ("spearofvictory/spearstart", 1),
            ("spearofvictory/spearloop", 1),
            ("spearofvictory/spearfullcharge", 1),
            ("spearofvictory/charge1", 2),
            ("spearofvictory/charge2", 3),
            ("spearofvictory/charge3", 3),
            ("spearofvictory/throweffect", 1),
            ("spearofvictory/throwspear", -1),
            ("spearofvictory/throwspearfullcharge", -1),
        ],
        skill_id::HAMMER_OF_CONTRITION => &[
            ("hammerofcontrition/hammer1", 1),
            ("hammerofcontrition/hammer2", 2),
            ("hammerofcontrition/effect", 4),
            ("hammerofcontrition/spark", 3),
            ("hammerofcontrition/shock1", 5),
            ("hammerofcontrition/shock2", 6),
        ],
        JUDGEMENT_SKILL => &[
            ("judgement/cast1", 1),
            ("judgement/cast2", 2),
            ("judgement/cast3", 2),
            ("judgement/cast4", 3),
        ],
        _ => &[],
    }
}

const DEFLECT_WALL: u16 = 24004;
const FLASH_GLOBE: u16 = 24005;
pub const SPEAR_OF_VICTORY: u16 = 24022;
const HAMMER_OF_CONTRITION: u16 = 24023;
const JUDGEMENT: u16 = 24026;

impl Attacks {
    /// 由技能集合加载原 CHR 槽，普通攻击和技能攻击各保留独立副本。
    pub(crate) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        for id in ACTIVE {
            if self.layers.contains_key(&id) || GetSkillLevel(&r.skills, id) <= 0 {
                continue;
            }
            let now = r.resources.now_ms;
            let (motions, attack, object): (&[usize], Option<usize>, Option<u32>) = match id {
                skill_id::DEFLECT_WALL => {
                    Casting::load_gauge(a, r)?;
                    (&[35], None, Some(u32::from(DEFLECT_WALL)))
                }
                skill_id::FLASH_GLOBE => {
                    Casting::load_pair(a, r, 2)?;
                    (&[], None, Some(u32::from(FLASH_GLOBE)))
                }
                skill_id::BLADE_OF_PURE_WHITE => {
                    self.hit = Some([
                        EffectClip::load(
                            a,
                            "character/priest/effect/animation/bladeofpurewhite/hit1.ani",
                        )?,
                        EffectClip::load(
                            a,
                            "character/priest/effect/animation/bladeofpurewhite/hit2.ani",
                        )?,
                    ]);
                    (&[26], Some(23), None)
                }
                skill_id::SPEAR_OF_VICTORY => (&[36, 37], None, Some(u32::from(SPEAR_OF_VICTORY))),
                skill_id::HAMMER_OF_CONTRITION => {
                    self.contrition = Some([
                        EffectClip::load(
                            a,
                            "character/priest/effect/animation/hammerofcontrition/buff1.ani",
                        )?,
                        EffectClip::load(
                            a,
                            "character/priest/effect/animation/hammerofcontrition/buff2.ani",
                        )?,
                    ]);
                    self.hammer = Some((
                        crate::global::particle::CreateParticleCreater(
                            a,
                            "character/priest/effect/particle/hammerofcontrition.ptl",
                        )?,
                        crate::global::particle::CreateParticleCreater(
                            a,
                            "character/priest/effect/particle/hammerofcontritiondisappear.ptl",
                        )?,
                        EffectClip::load(
                            a,
                            "character/priest/effect/animation/hammerofcontrition/disappear.ani",
                        )?,
                    ));
                    (&[38], Some(29), Some(u32::from(HAMMER_OF_CONTRITION)))
                }
                JUDGEMENT_SKILL => {
                    Casting::load_pair(a, r, 2)?;
                    self.judgement_offset =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?
                            .int("jdg x offset")?;
                    (&[], None, Some(u32::from(JUDGEMENT)))
                }
                _ => unreachable!(),
            };
            for &i in motions {
                r.resources.motions.load_extra(a, i, now)?;
            }
            if let Some(i) = attack {
                self.attacks.insert(
                    id,
                    r.resources
                        .load_attack(a, AttackSelection::Extra(i))?
                        .context("missing priest attack")?,
                );
            }
            if let Some(i) = object {
                self.templates.insert(id, Arc::new(Template::load(a, i)?));
            }
            let start = fx.animations.len();
            for &(name, layer) in layers(id) {
                let path = format!("character/priest/effect/animation/{name}.ani");
                let animation = CreateAnimation(
                    Arc::new(crate::animation::AnimationClip::from_animation(
                        &dnf_pvf::ani::Animation::parse_for_playback(&a.read(&path)?)?,
                    )?),
                    now)?;
                fx.animations.push(EffectAnimation::detached(path, layer, animation));
            }
            self.layers.insert(id, start);
        }
        Ok(())
    }

    /// 76AD23 仅引导中响应跳跃，其他技能通过公共 56B360、+78C、+2A0。
    pub(crate) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        jump: bool,
    ) -> Result<bool> {
        if self.channelling
            && c.state == CharacterState::Casting
            && c.controlling
            && c.pause_kind != PauseKind::Full
            && jump
        {
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::Standing,
                vec![],
                0,
                true,
            ));
        }
        if !basic::ground_skill_allowed(c) {
            return Ok(false);
        }
        for (id, state) in BODY {
            if !self.layers.contains_key(&id) || c.state == CharacterState::NormalAttack && id != skill_id::BLADE_OF_PURE_WHITE
            {
                continue;
            }
            let state = CharacterState::for_job(state);
            let ok = if id == skill_id::SPEAR_OF_VICTORY {
                self.keys.matched(input, id)?
                    && basic::request_matched_skill(input, queue, id, state, &[SPEAR_READY])?
            } else {
                basic::request_skill(input, queue, id, state, &[])?
            };
            if ok {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 只允许已实际装配技能附层的施法者进入圣骑士攻击。
    pub(in crate::jobs::priest) fn casts(&self, id: i32) -> bool {
        CASTS.contains(&id) && self.layers.contains_key(&id)
    }

    /// 施法在状态十单独认领，其余状态查实际安装的动作层。
    pub(crate) fn handles(&self, entry: &ActionEntryRequest) -> bool {
        BODY.iter()
            .any(|&(id, s)| entry.state.job::<State>() == Some(s) && self.layers.contains_key(&id))
    }

    /// 76C114 和 76BB78 清除上一动作的附层，已出手的物件由自己的时钟继续推进。
    pub(crate) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        releasing: bool,
    ) -> Result<()> {
        if self.channelling {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            if let Some(o) = w
                .instances
                .iter_mut()
                .find(|o| Some(o.id) == self.judgement)
            {
                o.end_judgement();
            }
            self.judgement = None;
            self.channelling = false;
        }
        if GetState(&r.action).job::<State>() == Some(State::DeflectWall) {
            EndDrawCastGauge(r);
        }
        for (&id, &start) in &self.layers {
            for (i, layer) in fx.animations[start..start + layers(id).len()]
                .iter_mut()
                .enumerate()
            {
                if !(id == JUDGEMENT_SKILL && i == 0 && releasing) {
                    layer.attached = false;
                }
            }
        }
        Ok(())
    }

    /// +104 以当前角色时钟重启本技能缓存，不独立复制攻击框。
    fn attach(
        &self,
        id: i32,
        range: std::ops::Range<usize>,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let start = self.layers[&id];
        PlayerEffects::start(
            &mut fx.animations[start + range.start..start + range.end],
            r,
            1.,
            0,
            [0; 2],
        )
    }

    /// 774D12 的施法走公共投掷入口，其他四个状态写入独立动作参数。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        cast: Option<Casting>,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.emitted = false;
        self.hammer_started = false;
        self.ended = false;
        if let Some(cast) = cast {
            let preparing = cast.phase == CastingPhase::Preparing;
            match (cast.skill, preparing) {
                (skill_id::FLASH_GLOBE, true) => {
                    r.resources.play("PR_FGLOVE");
                    r.resources.play("HW_GET");
                }
                (JUDGEMENT_SKILL, true) => {
                    self.attach(JUDGEMENT_SKILL, 0..2, r, fx)?;
                    r.resources.play("JUDGMENT_GET");
                    r.resources.play("PR_JUDGMENT");
                }
                (skill_id::FLASH_GLOBE, false) => {
                    self.emit(skill_id::FLASH_GLOBE, r, w, m)?;
                    r.resources.play("FG_OUT");
                }
                (JUDGEMENT_SKILL, false) => {
                    self.attach(JUDGEMENT_SKILL, 2..3, r, fx)?;
                    self.channelling = true;
                    self.judgement = None;
                    self.emit(JUDGEMENT_SKILL, r, w, m)?;
                }
                _ => anyhow::bail!("unexpected Crusader casting skill"),
            }
            return Ok(());
        }
        let (id, state) = BODY
            .into_iter()
            .find(|&(_, s)| entry.state.job::<State>() == Some(s))
            .context("missing priest state")?;
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned priest attack")?;
        let mut speed = 1.;
        let mut gauge = None;
        let mut blade = None;
        let mut hammer = None;
        let index = match state {
            State::DeflectWall => {
                gauge = Some(GetCastTime(s, m));
                35
            }
            State::SpearOfVictory => {
                let active = GetState(&r.action).job::<State>() == Some(State::SpearOfVictory);
                match entry.arguments.as_slice() {
                    [SPEAR_READY] if !active => {
                        self.phase = SPEAR_READY;
                        self.fraction = 0;
                        self.full = false;
                        36
                    }
                    [SPEAR_CHARGING] if active && self.phase == SPEAR_READY => {
                        self.phase = SPEAR_CHARGING;
                        let base = GetIntData(s, 0, Some(m));
                        self.charge = ChargeTime::fixed(base)?;
                        self.limit = base
                            .checked_add(GetIntData(s, 1, Some(m)))
                            .context("invalid spear duration")?;
                        36
                    }
                    [SPEAR_THROW, v @ 0..=100]
                        if active && (self.phase == SPEAR_CHARGING || self.phase == SPEAR_READY && *v == 0) =>
                    {
                        self.phase = SPEAR_THROW;
                        self.fraction = *v;
                        37
                    }
                    _ => anyhow::bail!("invalid spear phase"),
                }
            }
            State::BladeOfPureWhite => {
                speed = 1. + GetLevelData(s, 1, s.level, Some(m)) as f32 * 0.01;
                blade = Some((
                    GetAttackBonusRate(s, 3, Some(m)),
                    GetPower(s, 0, Some(m)),
                    GetLevelData(s, 2, s.level, Some(m)),
                ));
                26
            }
            State::HammerOfContrition => {
                hammer = Some(GetPower(s, 0, Some(m)));
                38
            }
            _ => unreachable!(),
        };
        ensure!(
            id == skill_id::SPEAR_OF_VICTORY || entry.arguments.is_empty(),
            "invalid priest action arguments"
        );
        basic::begin_extra(r, index, self.attacks.get(&id).copied())?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if let Some(ms) = gauge {
            ensure!(ms > 0, "invalid wall casting time");
            let (_, clock) =
                GetCurrentAnimation(&r.resources.motions).context("missing wall animation")?;
            speed = clock
                .clip
                .frames
                .iter()
                .take(3)
                .map(|f| f.delay_ms)
                .sum::<i32>() as f32
                / ms as f32;
        }
        r.movement.SetStaticSpeedInfo([RateSource::Cast as i32; 2],
            [1000; 2],
            [speed; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        if let Some((percent, damage, hit)) = blade {
            let attack = &mut r.resources.motions.attack;
            basic::set_skill_damage(attack, percent, damage)?;
            SetAttackInfoHitDelayRateDamager(attack, (100 + hit) as f32 * 0.01);
            r.resources.play("R_PR_ATK_01");
            r.resources.play("R_WHITESWORD");
        }
        if let Some(damage) = hammer {
            SetCurrentAttackPower(&mut r.resources.motions.attack, damage as f32);
        }
        basic::finish_motion(r, entry)?;
        match id {
            skill_id::DEFLECT_WALL => {
                let gauge_duration = GetCurrentAnimation(&r.resources.motions)
                        .unwrap()
                        .1
                        .clip
                        .frames
                        .iter()
                        .take(3)
                        .map(|f| f.delay_ms)
                        .sum();
                StartDrawCastGauge(r, gauge_duration, true);
            }
            skill_id::BLADE_OF_PURE_WHITE => self.attach(id, 0..1, r, fx)?,
            skill_id::SPEAR_OF_VICTORY => match self.phase {
                SPEAR_READY => self.attach(id, 0..1, r, fx)?,
                SPEAR_CHARGING => {
                    let end = GetAniFrameNumber(
                        GetCurrentAnimation(&r.resources.motions)
                            .context("missing spear body")?
                            .1,
                    );
                    r.resources
                        .motions
                        .seek_frame(end as i32 - 1, r.resources.now_ms)?;
                    self.attach(id, 1..2, r, fx)?;
                    self.attach(id, 3..5, r, fx)?;
                    r.resources.play("WSPEAR_GET");
                }
                _ => {
                    let n = 7 + usize::from(self.fraction == 100);
                    self.attach(id, 6..7, r, fx)?;
                    self.attach(id, n..n + 1, r, fx)?;
                    r.resources.play(if self.fraction == 100 {
                        "WSPEAR_THROW_BIG"
                    } else {
                        "WSPEAR_THROW"
                    });
                }
            },
            skill_id::HAMMER_OF_CONTRITION => self.attach(id, 0..6, r, fx)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    /// 7699DA 的满蓄判定使用状态时钟，额外可持有的 S1 不计入蓄力条。
    pub(crate) fn hold(&self, r: &CharacterRuntime) -> SkillHold {
        if GetState(&r.action).job::<State>() != Some(State::SpearOfVictory) {
            return SkillHold::default();
        }
        if self.phase == SPEAR_CHARGING {
            self.charge.progress(&r.resources)
        } else {
            SkillHold {
                active: self.phase == SPEAR_READY,
                progress: 0.,
            }
        }
    }

    /// 7641B6 起的角色更新。由控制者提交阶段和 15，副本只推进可见附层。
    pub(crate) fn update(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        env: &mut PlayerSkillEnvironment,
        held: &BTreeSet<i32>,
        fx: &mut PlayerEffects,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        self.update_contacts(w, r.resources.now_ms)?;
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let Some(motion) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if self.channelling && GetState(&r.action) == CharacterState::Casting {
            let now = r.resources.now_ms;
            SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
            if !self.ended && GetCurrentFrameIndex(&motion) >= 1 {
                self.attach(JUDGEMENT_SKILL, 3..4, r, fx)?;
                self.ended = true;
            }
            let stopped = match w.instances.iter().find(|o| Some(o.id) == self.judgement) {
                Some(o) => o.judgement_finished(),
                None => ChargeTime::elapsed(&r.resources) >= 1000,
            };
            if IsMyControlObject(r) && stopped {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            return Ok(());
        }
        let Some((id, _)) = BODY
            .into_iter()
            .find(|&(_, s)| GetState(&r.action).job::<State>() == Some(s))
        else {
            return Ok(());
        };
        match id {
            skill_id::DEFLECT_WALL if GetCurrentFrameIndex(&motion) >= 3 => self.emit(id, r, w, &mut env.modifier)?,
            skill_id::SPEAR_OF_VICTORY if self.phase != SPEAR_THROW => {
                let down = self.keys.isDownSkillLastKey(&env.bindings, held, &r.resources);
                let next = if self.phase == SPEAR_READY {
                    motion
                        .finished
                        .then(|| if down { vec![SPEAR_CHARGING] } else { vec![SPEAR_THROW, 0] })
                } else {
                    let elapsed = ChargeTime::elapsed(&r.resources);
                    if !self.full && self.charge.progress(&r.resources).progress >= 1. {
                        self.full = true;
                        let start = self.layers[&id];
                        fx.animations[start + 1].attached = false;
                        fx.animations[start + 4].attached = false;
                        self.attach(id, 2..3, r, fx)?;
                        self.attach(id, 5..6, r, fx)?;
                    }
                    if !down || elapsed >= self.limit {
                        let ms = GetIntData(&r.skills.skills[&id], 0, Some(&mut env.modifier));
                        ensure!(ms > 0, "invalid spear charge time");
                        Some(vec![SPEAR_THROW, (elapsed * 100 / ms).min(100)])
                    } else {
                        None
                    }
                };
                if IsMyControlObject(r)
                    && let Some(args) = next
                {
                    AddSetStatePacketActiveObject(&mut r.queue, GetState(&r.action), args, 0, true);
                }
                return Ok(());
            }
            skill_id::SPEAR_OF_VICTORY if GetCurrentFrameIndex(&motion) >= 1 => self.emit(id, r, w, &mut env.modifier)?,
            skill_id::HAMMER_OF_CONTRITION => {
                let now = r.resources.now_ms;
                let right = GetDirection(&r.resources) == MovementDirection::Right;
                let pos = r.position();
                if !self.hammer_started && GetCurrentFrameIndex(&motion) >= 11 {
                    self.emit(skill_id::HAMMER_OF_CONTRITION, r, w, &mut env.modifier)?;
                    let origin = [pos[0] + if right { 290 } else { -290 }, pos[1], pos[2] + 25];
                    particles.emit_at_position(
                        &self.hammer.as_ref().unwrap().0,
                        origin,
                        right,
                        now,
                    );
                    if IsMyControlObject(r)
                        && let Some(shake) = r.skills.skills[&crate::jobs::priest::HAMMER_OF_CONTRITION].shake_screen(-1)
                    {
                        w.outputs
                            .push((0, pos, right, crate::action::Command::Shake(shake)));
                    }
                    self.hammer_started = true;
                }
                if !self.ended && IsEnd(&fx.animations[self.layers[&skill_id::HAMMER_OF_CONTRITION] + 1].animation) {
                    let (_, source, clip) = self.hammer.as_ref().unwrap();
                    w.effects.push(clip.CreateDrawOnlyObject(now, pos, right)?);
                    particles.emit_at_position(
                        source,
                        [pos[0] + if right { 180 } else { -180 }, pos[1], pos[2] + 30],
                        right,
                        now,
                    );
                    self.ended = true;
                }
            }
            _ => {}
        }
        if IsMyControlObject(r) && motion.finished {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }
}
