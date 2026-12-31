//! 7407DD、74E29E、73ABBA。法师保留公共施法向量，额外蓄力复用原发动键及状态时钟。
use crate::character::casting::args::{CASTING, FIXED, PREPARING};
use crate::character::state::CastingStyle;
use crate::jobs::constants::mage as skill_id;
mod casting;
use crate::global::animation::{GetFrameStartTime, ProcAnimation, Rewind};
use crate::global::motion::SetZVelocity;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest},
        actions::CommonActionControl,
        casting::Casting,
        charge::{ChargeInput, ChargeTime, SkillHold},
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{
            CastingSkillValues, PlayerSkillControl, PlayerSkillInput, PlayerSkillValues,
        },
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState, JumpMode, JumpPhase, PauseKind},
    },
    jobs::player::{EffectAnimation, PlayerEffects},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

/// FE8428 的已接入施法顺序，随后才是 DDBD48 召唤表。
pub(super) const SPELLS: [i32; 25] = [
    skill_id::MAGIC_MISSILE,
    skill_id::LAUNCH_JOL,
    skill_id::LAUNCH_FROST_HEAD_SKILL,
    skill_id::LAUNCH_FLUORESCENT,
    skill_id::LAUNCH_BLACK_CAT_SKILL,
    skill_id::VOID_SKILL,
    skill_id::HALLOWEEN_BUSTER,
    skill_id::DISPEL,
    skill_id::SUN_BURST,
    skill_id::PROVOCATION_DOLL,
    skill_id::SACRIFICE_SPIRIT,
    skill_id::TARGET_IT,
    skill_id::THUNDER_STRIKE,
    skill_id::WALL_OF_ICE,
    skill_id::FLAME_STRIKE,
    skill_id::BLACK_HOLE,
    skill_id::ICE_FIELD,
    skill_id::ELEMENTAL_SHOWER,
    skill_id::SUMMON_MONSTER_RECKLESS,
    skill_id::MP_REGEN_RATE_UP,
    skill_id::CANDY_SKILL,
    skill_id::ENHANCED_MAGIC_MISSILE,
    skill_id::ACID_CLOUD_SKILL,
    skill_id::LAVA_POTION,
    skill_id::MEGA_DRILL,
];

/// 73ABBA 所用的额外蓄力列。空中发动的 15 号技能不进入蓄力段。
fn charge_column(skill: i32, air: bool) -> Option<i32> {
    match skill {
        skill_id::MAGIC_MISSILE => Some(3),
        skill_id::LAUNCH_JOL | skill_id::LAUNCH_BLACK_CAT_SKILL if !air => Some(1),
        skill_id::LAUNCH_FROST_HEAD_SKILL => Some(5),
        skill_id::LAUNCH_FLUORESCENT | skill_id::VOID_SKILL | skill_id::HALLOWEEN_BUSTER => Some(2),
        skill_id::SUN_BURST => Some(0),
        skill_id::THUNDER_STRIKE | skill_id::BLACK_HOLE => Some(1),
        skill_id::ICE_FIELD => Some(3),
        _ => None,
    }
}

/// 740820..740F21 的职业施法动作。741758 召唤动作由 SKL 静态列 3 单独读取。
pub(super) fn spell_motion(skill: i32) -> Result<usize> {
    Ok(match skill {
        skill_id::MAGIC_MISSILE
        | skill_id::LAUNCH_BLACK_CAT_SKILL
        | skill_id::PROVOCATION_DOLL
        | skill_id::TARGET_IT
        | skill_id::ENHANCED_MAGIC_MISSILE
        | skill_id::LAVA_POTION => 0,
        skill_id::LAUNCH_JOL
        | skill_id::VOID_SKILL
        | skill_id::HALLOWEEN_BUSTER
        | skill_id::FLAME_STRIKE
        | skill_id::BLACK_HOLE
        | skill_id::ICE_FIELD
        | skill_id::MEGA_DRILL => 1,
        skill_id::LAUNCH_FLUORESCENT
        | skill_id::DISPEL
        | skill_id::WALL_OF_ICE
        | skill_id::ELEMENTAL_SHOWER
        | skill_id::SUMMON_MONSTER_RECKLESS
        | skill_id::ACID_CLOUD_SKILL => 2,
        skill_id::LAUNCH_FROST_HEAD_SKILL
        | skill_id::SUN_BURST
        | skill_id::MP_REGEN_RATE_UP
        | skill_id::SACRIFICE_SPIRIT
        | skill_id::THUNDER_STRIKE
        | skill_id::CANDY_SKILL => 3,
        _ => anyhow::bail!("unsupported mage casting skill"),
    })
}

/// 740B43 先组装普通施法参数，再按技能追加蓄力和空中发动标记。
pub(super) fn spell_arguments(
    skill: i32,
    prepare: i32,
    release: i32,
    charge: i32,
    air: bool,
) -> Result<Vec<i32>> {
    let motion = spell_motion(skill)? as i32;
    ensure!(
        prepare >= 0 && (release >= 0 || (matches!(skill, skill_id::ELEMENTAL_SHOWER
            | skill_id::MEGA_DRILL) && release == -1)) && charge >= 0,
        "invalid mage casting time"
    );
    let mut args = Casting::arguments(skill, prepare, release, motion).to_vec();
    if matches!(skill, skill_id::BLACK_HOLE | skill_id::ICE_FIELD | skill_id::ELEMENTAL_SHOWER | skill_id::MEGA_DRILL) {
        args[7] = FIXED;
    }
    if charge > 0 || air {
        args.extend([1000, 1000, -1, charge]);
        if air {
            args.push(1);
        }
    }
    Ok(args)
}

/// 73ABBA 的蓄力时钟，和附层索引分开。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum ChargePhase {
    Preparing = 0,
    Charging = 1,
    Full = 2,
}

/// 73ACA0 每个蓄力阶段使用相邻的两张附层。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum ChargeVisual {
    Charging = 0,
    Full = 1,
}

/// 73ABBA 的阶段门与请求值分开，两个席位运行相同的附层状态，只有控制端请求出手。
pub(super) fn charge_frame(
    phase: ChargePhase,
    prepare: i32,
    limit: i32,
    elapsed: i32,
    controls: bool,
    held: bool,
    paused: bool,
) -> (ChargePhase, Option<i32>, Option<ChargeVisual>, Option<[u8; 4]>) {
    let release =
        (controls && elapsed >= prepare && !held).then_some(elapsed.wrapping_sub(prepare));
    let (next, visual) = if phase == ChargePhase::Preparing && elapsed >= prepare && !paused {
        (ChargePhase::Charging, Some(ChargeVisual::Charging))
    } else if phase == ChargePhase::Charging && elapsed >= prepare.wrapping_add(limit) && !paused {
        (ChargePhase::Full, Some(ChargeVisual::Full))
    } else {
        (phase, None)
    };
    let color = if phase == ChargePhase::Full {
        ChargeTime::full_color(elapsed.wrapping_sub(prepare).wrapping_sub(limit))
            .ok()
            .flatten()
            .map(|mut color| {
                color[0] = 0;
                color
            })
    } else {
        None
    };
    (next, release, visual, color)
}

pub(super) struct Charge {
    pub skill: i32,
    prepare: i32,
    pub limit: i32,
    phase: ChargePhase,
    group: i32,
    pub(super) carried_ms: i32,
}

#[derive(Default)]
pub(in crate::jobs) struct Caster {
    keys: ChargeInput,
    groups: BTreeMap<i32, Range<usize>>,
    cast_layers: BTreeMap<i32, Range<usize>>,
    pub(super) charge: Option<Charge>,
    pub air: bool,
    ready_voice: Option<i32>,
    delayed_voice: Option<(i32, &'static str)>,
}

impl Caster {
    /// 施法开始后只读取本次扣除准备时间和增益修正后的上限，不重算临时增益。
    pub(crate) fn skill_hold(
        &self,
        r: &CharacterRuntime,
        id: i32,
        modifier: &mut SkillModifierChain,
    ) -> Option<SkillHold> {
        if let Some(c) = self.charge.as_ref().filter(|c| c.skill == id) {
            let age = c
                .carried_ms
                .wrapping_add(ChargeTime::elapsed(&r.resources))
                .wrapping_sub(c.prepare);
            return Some(SkillHold::active(age, c.limit));
        }
        let column = charge_column(id, GetState(&r.action) == CharacterState::Jump)?;
        let limit = crate::global::skill::GetIntData(GetSkill(&r.skills, id)?, column, Some(modifier));
        (limit > 0).then_some(SkillHold::default())
    }

    /// 4DFB40 使用同版 EXE 的组号表，两个普通层和两个满蓄层各有独立实例。
    pub fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        for &skill in &SPELLS {
            let Some(s) = GetSkill(&r.skills, skill).filter(|s| s.level > 0) else {
                continue;
            };
            let names: &[&str] = match skill {
                skill_id::LAUNCH_FROST_HEAD_SKILL => &["launchfrosthead"],
                skill_id::LAUNCH_BLACK_CAT_SKILL => &["launchblackcatcast1", "launchblackcatcast2"],
                _ => &[],
            };
            if !names.is_empty() && !self.cast_layers.contains_key(&skill) {
                let first = effects.animations.len();
                for name in names {
                    Self::load_layer(a, r, effects, name)?;
                }
                self.cast_layers
                    .insert(skill, first..effects.animations.len());
            }
            let Some(column) = charge_column(skill, false) else {
                continue;
            };
            if GetIntData(s, column, None) <= 0 {
                continue;
            }
            self.load_group(a, r, effects, Self::group(skill))?;
        }
        Ok(())
    }

    /// 职业附层由原 ANI 建立独立播放时钟，在进入动作时才挂到角色。
    pub(super) fn load_layer(
        a: &Archive,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
        name: &str,
    ) -> Result<()> {
        let path = format!("character/mage/effect/animation/{name}.ani");
        effects.animations.push(EffectAnimation::load(a, path, 1, r.resources.now_ms)?);
        Ok(())
    }

    /// 近战与普通施法共用同一组四张蓄力动画，技能刷新不重复分配实例。
    pub(super) fn load_group(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
        group: i32,
    ) -> Result<()> {
        if self.groups.contains_key(&group) {
            return Ok(());
        }
        let start = effects.animations.len();
        for phase in ["magiconcharge", "magicfullcharge"] {
            for layer in 1..=2 {
                Self::load_layer(a, r, effects, &format!("{phase}{group}{layer}"))?;
            }
        }
        self.groups.insert(group, start..effects.animations.len());
        Ok(())
    }
    /// DDBDB8 原表按技能号查询元素组。
    fn group(skill: i32) -> i32 {
        super::element_group(skill).unwrap_or(4) as i32
    }

    /// 原 56B360 将快捷栏或指令的最后发动键写入 +2EA0，成功使用后才组装状态。
    pub fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        r: &crate::character::runtime_resources::CharacterResources,
    ) -> Result<bool> {
        if self.charge.is_some() || control.state == CharacterState::Casting {
            if let Some(charge) = &self.charge {
                let elapsed = charge.carried_ms.wrapping_add(ChargeTime::elapsed(r));
                let (_, release, _, _) = charge_frame(
                    charge.phase,
                    charge.prepare,
                    charge.limit,
                    elapsed,
                    control.controlling,
                    self.keys.held(input, held, r),
                    control.pause_kind == PauseKind::Full,
                );

                if let Some(elapsed) = release {
                    AddSetStatePacketActiveObject(
                        queue,
                        CharacterState::Casting,
                        vec![CASTING, elapsed],
                        1,
                        true,
                    );
                } else if control.controlling
                    && control.pause_kind != PauseKind::Full
                    && control.state == CharacterState::Casting
                    && elapsed >= charge.prepare
                    && GetSkillLevel(input.skills, skill_id::MOVE_ON_CAST) > 0
                    && r.input_directions
                        != [crate::character::movement::MovementDirection::Stopped; 2]
                {
                    AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, true);
                }
            }
            return Ok(false);
        }
        if !control.controlling
            || control.pause_kind == PauseKind::Full
            || !matches!(
                control.state,
                CharacterState::Standing
                    | CharacterState::Running
                    | CharacterState::NormalAttack
                    | CharacterState::Jump
            )
        {
            return Ok(false);
        }
        for skill in SPELLS.into_iter().chain(super::summoner::SKILLS) {
            if !self.keys.matched(input, skill)? {
                continue;
            }
            if super::summoner::SKILLS.contains(&skill) {
                if super::summoner::process(input, queue, control.state,skill)? {return Ok(true);}
                continue;
            }
            if !input.use_skill(
                skill,
                SkillUseOptions {
                    show_alerts: true,
                    consume_mp: true,
                    consume_items: true,
                },
            )? {
                continue;
            }
            let mut prepare = input.casting_time(skill)?;
            let release = match skill {
                skill_id::SACRIFICE_SPIRIT => input.static_skill_data(skill, 2)?,
                skill_id::SUN_BURST => 10000,
                skill_id::ELEMENTAL_SHOWER | skill_id::MEGA_DRILL => -1,
                skill_id::ICE_FIELD => input
                    .static_skill_data(skill, 0)?
                    .wrapping_add(input.static_skill_data(skill, 2)?),
                _ => input.static_skill_data(skill, if matches!(skill, skill_id::ACID_CLOUD_SKILL..=skill_id::LAVA_POTION) { 6 } else { 0 })?,
            };
            let air = control.state == CharacterState::Jump;
            let charge = charge_column(skill, air)
                .map(|column| input.static_skill_data(skill, column))
                .transpose()?
                .unwrap_or(0);
            if skill == skill_id::LAUNCH_JOL && air {
                prepare = prepare.wrapping_mul(input.static_skill_data(skill_id::LAUNCH_JOL_ON_JUMP, 2)?) / 100;
            }
            let mut args = spell_arguments(skill, prepare, release, charge, air)?;
            // 740E61..740EAE 只有达到亲和等级才允许选择队友，半径为静态列 2 的一半。
            if skill == skill_id::MP_REGEN_RATE_UP && GetSkillLevel(input.skills, skill_id::FRIENDLY_FLUORESCENT) >= input.static_skill_data(skill_id::MP_REGEN_RATE_UP, 1)? {
                args.extend([1000, 1000, input.static_skill_data(skill_id::MP_REGEN_RATE_UP, 2)? / 2, 0]);
            }
            AddSetStatePacketActiveObject(queue, CharacterState::Casting, args, 1, true);
            return Ok(true);
        }
        Ok(false)
    }

    /// 7407DD 只允许法术表或召唤表的编号。无效请求不得清空原动作、写入读条或发声。
    pub(super) fn validate_cast(
        r: &CharacterRuntime,
        args: &[i32],
        modifier: &SkillModifierChain,
    ) -> Result<Casting> {
        let cast = casting::resolve(r, args)?;
        ensure!(cast.item_style == CastingStyle::Normal, "invalid mage cast identity");
        if super::summoner::SKILLS.contains(&cast.skill) {
            super::summoner::validate_cast(r, cast, modifier)?;
        } else {
            // 观察席和 APC 的初始实例可能为零级，不能以本地首发的学习等级拒绝状态通知。
            ensure!(
                SPELLS.contains(&cast.skill) && GetSkill(&r.skills, cast.skill).is_some(),
                "invalid mage cast identity"
            );
            ensure!(cast.motion == spell_motion(cast.skill)?, "invalid mage casting motion");
        }
        Ok(cast)
    }

    /// 74E29E 先运行公共 Cast，再把额外蓄力时长装入法师私有字段，不提前缩放准备时间。
    pub fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        resolved: Casting,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<(Casting, i32)> {
        let preparing = request.arguments.len() >= 8 && request.arguments.first() == Some(&PREPARING);
        let repeat = preparing && request.arguments.get(6) == Some(&FIXED);
        if preparing {
            self.air = request.arguments.get(12) == Some(&1);
        }
        let extra = preparing.then(|| request.arguments.get(11).copied().unwrap_or(0));
        let elapsed = if !preparing {
            request.arguments.get(1).copied().unwrap_or(0)
        } else {
            0
        };
        let cast = resolved.apply(r, request)?;
        if !repeat && let Some((ready, release, delay)) = voice(cast.skill) {
            if preparing {
                r.resources.stop_sound_group(18);
                r.resources.outputs.push(
                    crate::character::runtime_resources::ActionOutput::StatusLoop(ready.into(), 18),
                );
                self.ready_voice = Some(r.resources.now_ms);
                self.delayed_voice = None;
            } else if let Some(start) = self.ready_voice.take() {
                let at = start.wrapping_add(delay);
                if r.resources.now_ms.wrapping_sub(at) >= 0 {
                    r.resources.stop_sound_group(18);
                    r.resources.play(release);
                } else {
                    self.delayed_voice = Some((at, release));
                }
            }
        }
        if preparing && self.air {
            SetZVelocity(&mut r.physics, 0.)?;
            r.action.SetZAccel(
                crate::character::state::GravityMode::Explicit,
                0,
                &mut r.physics,
                &mut r.resources,
            )?;
        }
        let fraction = if preparing {
            0
        } else {
            self.charge
                .as_ref()
                .filter(|c| c.skill == cast.skill && c.limit > 0)
                .map_or(0, |c| {
                    elapsed
                        .wrapping_mul(1000)
                        .checked_div(c.limit)
                        .unwrap_or(0)
                        .min(1000)
                })
        };
        if let Some(mut limit) = extra {
            self.clear(r, effects);
            if let Some(range) = self.cast_layers.get(&cast.skill) {
                for effect in &mut effects.animations[range.clone()] {
                    Rewind(&mut effect.animation, r.resources.now_ms)?;
                    ProcAnimation(&mut effect.animation, r.resources.now_ms)?;
                    effect.attached = true;
                }
            }
            if limit > 0 {
                let prepare = cast.getThrowChargeTime();
                for skill in [skill_id::MAGICAL_TEMPO_UP, skill_id::CAST_SPEED_UP] {
                    if skill == skill_id::MAGICAL_TEMPO_UP && !r.common_skills.active(skill) {
                        continue;
                    }
                    if let Some(s) = GetSkill(&r.skills, skill).filter(|s| s.level > 0) {
                        let value = GetLevelData(
                            s,
                            if skill == skill_id::MAGICAL_TEMPO_UP { 3 } else { 1 },
                            s.level,
                            Some(modifier),
                        );
                        limit = limit.wrapping_mul(1000 - value) / 1000;
                        if limit < 2 {
                            limit = 1;
                        }
                    }
                }
                r.casting
                    .as_mut()
                    .context("missing mage casting")?
                    .hold_preparation();
                self.charge = Some(Charge {
                    skill: cast.skill,
                    prepare,
                    limit,
                    carried_ms: 0,
                    phase: ChargePhase::Preparing,
                    group: Self::group(cast.skill),
                });
            }
        } else {
            // 74EDA8 跳到第 2 帧时间，保留出手阶段的附层直到角色离开此次施法。
            if cast.skill == skill_id::LAUNCH_FROST_HEAD_SKILL
                && let Some(range) = self.cast_layers.get(&skill_id::LAUNCH_FROST_HEAD_SKILL)
            {
                // 4A724A 在正层绘制前推进定位后的 ANI，出手当帧已有图形。
                let clock = &mut effects.animations[range.start].animation;
                clock.sample_elapsed(GetFrameStartTime(clock, 2), r.resources.now_ms)?;
            }
            self.detach(effects);
            r.resources.stop_sound_group(17);
            effects.motion_color = None;
            self.charge = None;
        }
        Ok((cast, fraction))
    }
    /// 73ACA0 每帧按原相对计时换充能层，满蓄后继续等待发动键松开。
    pub fn advance(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects) -> Result<()> {
        if self
            .delayed_voice
            .is_some_and(|(at, _)| r.resources.now_ms.wrapping_sub(at) >= 0)
        {
            let (_, sound) = self.delayed_voice.take().unwrap();
            r.resources.stop_sound_group(18);
            r.resources.play(sound);
        }
        if self.air
            && IsMyControlObject(r)
            && GetState(&r.action) == CharacterState::Casting
            && r.casting.is_some_and(|c| c.phase == CastingPhase::Casting)
            && r.queue
                .pending
                .as_ref()
                .is_some_and(|p| p.state == CharacterState::Standing && p.priority == 0)
        {
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Jump,
                JumpPhase::Landing.arguments(JumpMode::Normal, 0),
                0,
                true,
            );
        }
        let Some(c) = &mut self.charge else {
            return Ok(());
        };
        if !matches!(
            GetState(&r.action),
            CharacterState::Casting | CharacterState::Standing | CharacterState::Running
        ) || r.casting.is_none_or(|v| v.phase != CastingPhase::Preparing)
        {
            return Ok(());
        }
        let (phase, _, visual, color) = charge_frame(
            c.phase,
            c.prepare,
            c.limit,
            c.carried_ms.wrapping_add(ChargeTime::elapsed(&r.resources)),
            false,
            true,
            crate::global::state::GetPauseType(&r.movement) == PauseKind::Full,
        );
        c.phase = phase;
        let group = c.group;
        if let Some(phase) = visual {
            self.show_group(r, effects, group, phase, [0, -r.height])?;
        }
        if let Some(color) = color {
            effects.motion_color = Some(color);
        }
        Ok(())
    }

    /// 73ACA0 换组前同时撤掉上一阶段的两层和循环音，保留独立的施法附层。
    pub(super) fn show_group(
        &self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        group: i32,
        phase: ChargeVisual,
        offset: [i32; 2],
    ) -> Result<()> {
        self.detach(effects);
        r.resources.stop_sound_group(17);
        let range = self
            .groups
            .get(&group)
            .context("missing mage charge effects")?;
        let start = range.start + phase as usize * 2;
        for effect in &mut effects.animations[start..start + 2] {
            Rewind(&mut effect.animation, r.resources.now_ms)?;
            ProcAnimation(&mut effect.animation, r.resources.now_ms)?;
            effect.attached = true;
            effect.offset = offset;
            effect.scale = 1.;
        }
        if phase == ChargeVisual::Charging {
            r.resources.outputs.push(
                crate::character::runtime_resources::ActionOutput::StatusLoop(
                    "ENERGY_CHARGE".into(),
                    17,
                ),
            );
        } else {
            r.resources.play("ENERGY_CHARGE_END");
        }
        Ok(())
    }
    /// +108 撤掉该组四个实例，普通技能附层和独立对象保持自己的生命周期。
    pub(super) fn detach(&self, effects: &mut PlayerEffects) {
        for range in self.groups.values() {
            for effect in &mut effects.animations[range.clone()] {
                effect.attached = false;
            }
        }
    }
    /// 74D290 离开 Casting 就清除 +3920、两种充能层和公共声音组。
    pub fn clear(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects) {
        if self.charge.take().is_some() {
            self.detach(effects);
            r.resources.stop_sound_group(17);
            effects.motion_color = None;
        }
        for range in self.cast_layers.values() {
            for effect in &mut effects.animations[range.clone()] {
                effect.attached = false;
            }
        }
    }
}

/// 72BF40、733460 的原十八组准备语音与最小间隔；72D920 在所有状态中继续交付延迟的出手语音。
fn voice(skill: i32) -> Option<(&'static str, &'static str, i32)> {
    match skill {
        skill_id::MAGIC_MISSILE => Some(("R_WZ_MAGIC_MISSILE_READY", "R_WZ_MAGIC_MISSILE", 500)),
        skill_id::LAUNCH_JOL => Some(("R_WZ_LANTERN_FIRE_READY", "R_WZ_LANTERN_FIRE", 500)),
        skill_id::LAUNCH_FROST_HEAD_SKILL => Some(("R_WZ_FROSTHEAD_READY", "R_WZ_FROSTHEAD", 450)),
        skill_id::LAUNCH_FLUORESCENT => Some(("R_WZ_FLUORE_READY", "R_WZ_FLUORE", 400)),
        skill_id::LAUNCH_BLACK_CAT_SKILL => Some(("R_WZ_LAUNCH_PLUTO_READY", "R_WZ_LAUNCH_PLUTO", 0)),
        skill_id::VOID_SKILL => Some(("R_WZ_VOID_READY", "R_WZ_VOID", 500)),
        skill_id::SUN_BURST => Some(("R_WZ_SUNBURST_READY", "R_WZ_SUNBURST", 400)),
        skill_id::BLACK_HOLE => Some(("WZ_NIGHTH_01", "WZ_NIGHTH_02", 1200)),
        skill_id::ICE_FIELD => Some(("WZ_ARCTICF_011", "WZ_ARCTICF_012", 1000)),
        skill_id::HALLOWEEN_BUSTER => Some(("R_WZ_SHOOTING_STAR_READY", "R_WZ_SHOOTING_STAR", 700)),
        _ => None,
    }
}
