//! 722CE9、7240C6。男女枪手共用装填和机器人状态，女枪的空中投掷另按 7029B3 检查。
use crate::global::effects::StartDrawCastGauge;
use crate::global::effects::EndDrawCastGauge;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex};
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::GunnerState;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        active_status::ActiveStatus,
        casting::Casting,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime::skill_on::SkillEffects,
        runtime_resources::CharacterResources,
        skill_control::{PlayerSkillControl, PlayerSkillInput, PlayerSkillValues},
        state::{
            CastingPhase, CharacterState, JumpArguments, JumpMode, JumpPhase,
            PauseKind,
        },
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld, moving},
    skill::{CoolTimeRequest, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, passive_network};
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::{cell::Cell, sync::Arc};

const GRENADE: i32 = 56;
const CHARGING_SUPPLY: i32 = 82;
// FE8198、6FDB30 和 610710 的输入顺序、库存槽与工厂范围。实际出手的编号始终取 S6。
pub(crate) const GRENADE_SKILLS: [i32; 3] = [GRENADE, 57, 58];
const GRENADE_OBJECTS: std::ops::RangeInclusive<u16> = 22219..=22221;
/// 6FDB30 与 728FD0 共用同一序号，非法状态请求不能索引其他库存。
pub(crate) fn grenade_slot(skill: i32) -> Result<usize> {
    GRENADE_SKILLS
        .iter()
        .position(|&id| id == skill)
        .context("unknown grenade skill")
}
/// 711960、71381A 都只带技能号，出手时保留同一槽。
fn requested_grenade(entry: &ActionEntryRequest) -> Result<usize> {
    let &[id] = entry.arguments.as_slice() else {
        anyhow::bail!("invalid grenade skill request")
    };
    grenade_slot(id)
}

const RELOAD: &str = "character/gunner/effect/animation/grenade/reloadnone.ani";
const RELOAD_AT: &str = "character/gunner/effect/animation/grenade/reloadnoneat.ani";

#[path = "../../spitfire/grenade/mod.rs"]
mod spitfire;

#[cfg(test)]
#[path = "ordnance_test.rs"]
mod tests;

/// 7CC38C 创建时向技能所有者读取期限、缩放、攻击比例和反算后的固定值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Robot {
    pub model: super::mechanic::robots::Model,
    pub launch: Option<(i16, [u8; 8])>,
    pub level: u8,
    pub lifetime: i32,
    pub fixed: i32,
    pub data: [u8; 4],
    pub origin: [i32; 2],
    pub right: bool,
    pub double: bool,
    pub second: bool,
}

/// 6FED30 投弹时才取 Y 输入。接收席保存对应动作的出手资格和当时位置，不在本地代选弹道。
#[derive(Clone, Copy)]
struct Throw {
    slot: usize,
    origin: [i32; 3],
    right: bool,
    kind: ThrowKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThrowKind {
    Ground,
    Drop,
    Jump,
}

/// 713968 首次进入 42 时清发射位。71A938 离开动作且落地之后才清除投掷记录。
#[derive(Clone, Copy, PartialEq, Eq)]
enum AirThrow {
    Preparing,
    Released,
}

/// 装填尚未结束时分开记录第二帧声音。换房会撤销整个动作，随后站立不再结算装填。
enum Reload {
    Started,
    SoundPlayed,
}

pub(crate) struct Ordnance {
    grenades: [Arc<ObjectDefinition>; 3],
    trajectories: [Arc<ParticleDocument>; 4],
    pub(super) jump: Option<Arc<ParticleDocument>>,
    air_throw: Option<(usize, AirThrow)>,
    reload: [EffectClip; 3],
    loading: Option<(usize, Reload)>,
    expected: Option<Throw>,
    position: [i32; 3],
    pub(crate) robots: usize,
    pub(crate) pending: Cell<Option<Robot>>,
    pub(crate) mechanic: super::mechanic::robots::Control,
}

impl Ordnance {
    /// 703920、722D1B 共用已登记的机器人计数，满额不打断当前蓄力。
    pub(super) fn can_set_robot(&self) -> bool {
        self.robots < 30
    }

    /// 单个角色复用资源定义；实例的动画、运动、命中表和控制端身份均由 ObjectWorld 创建。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        female: bool,
    ) -> Result<Self> {
        for i in [34, 36] {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        if female {
            r.resources.motions.load_extra(a, 61, r.resources.now_ms)?;
        }
        Casting::load_pair(a, r, 2)?;
        // 723FE5 的第六项为 1，700E80 的落点准星由男女枪同一入口建立。
        Casting::load_pair(a, r, 1)?;
        r.load_gunner_target_cursor(a)?;
        let p = |s| moving::load_motion(a, &format!("character/gunner/particle/grenade{s}.ptl"));
        let load = |index: u32| ObjectDefinition::load(a, index).map(Arc::new);
        let reload = spitfire::RELOAD[usize::from(female)];
        r.skill_effects.reset_grenades(GetObjectTime(r), true);
        Ok(Self {
            grenades: [load(22219)?, load(22220)?, load(22221)?],
            trajectories: [p("center")?, p("up")?, p("down")?, p("drop")?],
            jump: female.then(|| p("jump")).transpose()?,
            air_throw: None,
            reload: [
                EffectClip::load(a, reload[0])?,
                EffectClip::load(a, reload[1])?,
                EffectClip::load(a, reload[2])?,
            ],
            loading: None,
            expected: None,
            position: r.position(),
            robots: 0,
            pending: Cell::new(None),
            mechanic: super::mechanic::robots::Control::load(a)?,
        })
    }

    /// 7012EB 仅完整离场清除装弹数，7013D8 两条路径都解除投掷间隔。换房清除未交付的请求。
    pub(in crate::jobs) fn reset(&mut self, r: &mut CharacterRuntime, leaving: bool) {
        self.mechanic.reset(leaving);
        self.loading = None;
        self.pending.set(None);
        self.expected = None;
        self.robots = 0;
        r.skill_effects.grenade_air_remaining = 0;
        self.air_throw = None;
        r.skill_effects.reset_grenades(GetObjectTime(r), leaving);
    }

    /// 702991…7029DD 只有已学 82 的女枪可进入空投分支。本跳额度和各槽库存由 air_grenades 共用。
    fn can_throw_air(
        &self,
        state: CharacterState,
        phase: JumpPhase,
        skills: &crate::skill::SkillCollection,
    ) -> bool {
        self.jump.is_some()
            && matches!(state, CharacterState::Jump | CharacterState::JumpAttack)
            && phase == JumpPhase::Airborne
            && GetSkillLevel(skills, CHARGING_SUPPLY) > 0
    }

    /// 722D41 先检查 703920 同源机器人数量，724133 已装弹时走投掷，不重复执行 +78C。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        res: &CharacterResources,
        effects: &SkillEffects,
        elapsed: i32,
    ) -> Result<bool> {
        let ground = matches!(c.state, CharacterState::Standing | CharacterState::Running);
        let air = self.can_throw_air(c.state, c.jump_phase, input.skills);
        if !c.controlling
            || c.pause_kind == PauseKind::Full
            || !ground && c.state != CharacterState::NormalAttack && !air
        {
            return Ok(false);
        }
        if ground && self.can_set_robot() {
            for skill in super::mechanic::robots::SET_SKILLS {
                if GetSkillLevel(input.skills, skill) <= 0 {
                    continue;
                }
                let matched = if skill == super::mechanic::robots::EZ8 {
                    self.mechanic.keys.matched(input, skill)?
                } else {
                    input.match_skill(skill)?.is_some()
                };
                if !matched {
                    continue;
                }
                let [x, y, _] = self.position;
                let x = x + if GetDirection(res) == Direction::Right {
                    30
                } else {
                    -30
                };
                if basic::request_matched_skill(
                    input,
                    queue,
                    skill,
                    CharacterState::for_job(GunnerState::Robot),
                    &[skill, x, y, -1],
                )? {
                    return Ok(true);
                }
            }
        }
        if ground && self.mechanic.commands.process(input,queue)? {return Ok(true)}
        let available = effects.air_grenades();
        for (slot, skill) in GRENADE_SKILLS.into_iter().enumerate() {
            if (air && !available[slot])
                || !effects.grenade_ready(skill, elapsed)
                || input.match_skill(skill)?.is_none()
            {
                continue;
            }
            if effects.grenades[slot].getRemainLoadNumber() == 0 {
                if !air
                    && basic::request_matched_skill(
                        input,
                        queue,
                        skill,
                        CharacterState::for_job(GunnerState::ReloadGrenade),
                        &[skill],
                    )?
                {
                    return Ok(true);
                }
                continue;
            }
            if air {
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    CharacterState::for_job(GunnerState::GrenadeAir),
                    vec![skill],
                    1,
                    true,
                ));
            }
            let prep = input.static_skill_data(skill, 1)?;
            let release = input.static_skill_data(skill, 2)?;
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::Casting,
                Casting::arguments(skill, prep, release, 2).into(),
                1,
                true,
            ));
        }
        Ok(false)
    }

    /// 7115C6、711A07 以 ANI 原长除施法时间，额外倍率只乘动画，再由角色施放速度统一修正。
    pub(in crate::jobs) fn begin(
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        entry: ActionEntryRequest,
        skill: i32,
        motion: usize,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, skill)
            .filter(|s| s.level > 0)
            .context("unlearned gunner cast")?;
        let ms = GetCastTime(s, env);
        ensure!(ms > 0, "invalid gunner cast time");
        basic::begin_extra(r, motion, None)?;
        let duration = GetCurrentAnimation(&r.resources.motions)
            .context("missing gunner cast body")?
            .1
            .clip
            .duration_ms();
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement.SetStaticSpeedInfo([RateSource::Cast as i32; 2],
            [1000; 2],
            [1., duration as f32 / ms as f32],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, entry)?;
        StartDrawCastGauge(r, duration, true);
        Ok(())
    }

    /// 706606 使用角色自身动画速度挂一层；每次重启原槽，退出时立即撤下。
    fn attach_reload(
        &self,
        slot: usize,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let mut animation = self.reload[slot].start(r.resources.now_ms)?;
        animation.setSpeedRate(r.resources.animation_percent, r.resources.now_ms)?;
        let effect = EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 0x867,
            path: self.reload[slot].path.into(),
            animation,
            attached: true,
            offset: [0; 2],
            scale: 1.,
        };
        if let Some(slot) = fx
            .animations
            .iter_mut()
            .find(|v| v.path == self.reload[slot].path)
        {
            *slot = effect;
        } else {
            fx.animations.push(effect);
        }
        Ok(())
    }

    /// 7181C3、70C692 仅最后一发或装填被打断时启用技能冷却。
    fn cooldown(
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        skill: i32,
    ) -> Result<()> {
        r.skills.start_cool_time(
            skill,
            CoolTimeRequest {
                level: -1,
                multiplier: 1.,
                duration_override_ms: None,
                now_ms: r.resources.now_ms,
            },
            Some(&mut env.owner()),
        )?;
        Ok(())
    }

    /// 71818A、7138B8 都在动作开始时消耗同一份库存。地面读 S5，空中读 S7。
    fn consume(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        slot: usize,
        air: bool,
    ) -> Result<()> {
        let skill = GRENADE_SKILLS[slot];
        if r.skill_effects.grenades[slot].decreaseLoadCount() {
            Self::cooldown(r, env, skill)?;
        }
        let interval = GetIntData(
            &r.skills.skills[&skill],
            if air { 7 } else { 5 },
            Some(&mut env.modifier),
        );
        let now = GetObjectTime(r);
        r.skill_effects.grenades[slot].setStartCool(now, interval);
        r.resources.play(if self.jump.is_some() {
            "FG_GRENADE"
        } else {
            "GN_GRENADE"
        });
        Ok(())
    }

    /// 71381A…71396F 空投停住水平轴、重力及垂直速度，额外动作 61 走施放速度。
    fn begin_air(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let slot = requested_grenade(&entry)?;
        ensure!(
            r.skill_effects.air_grenades()[slot]
                && GetSkillLevel(&r.skills, GRENADE_SKILLS[slot]) > 0
                && self.can_throw_air(r.action.state, r.action.jump_phase, &r.skills),
            "invalid aerial grenade"
        );
        basic::begin_extra(r, 61, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Cast as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        r.action.ZStop(&mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, entry)?;
        self.consume(r, env, slot, true)?;
        r.skill_effects.grenade_air_remaining -= 1;
        self.air_throw = Some((slot, AirThrow::Preparing));
        // 观察端先保存停身位置。15h 可能在下一次本地动画更新前就已到达。
        if !IsMyControlObject(r) {
            self.throw(r, &mut env.modifier, world, slot, ThrowKind::Jump)?;
        }
        Ok(())
    }

    /// 7113B7 记录世界坐标。71818A 在准备段扣一发，718255 在出手段独立发射。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<bool> {
        match entry.state.job::<GunnerState>() {
            _ if entry.state == CharacterState::Jump => {
                // 712D8A…712DDC 在地面起跳时读 S9 或后跳的 S10，空投转回跳跃不能补次数。
                if self.jump.is_some()
                    && matches!(
                        GetState(&r.action),
                        CharacterState::Standing
                            | CharacterState::Running
                            | CharacterState::NormalAttack
                    )
                    && let Some(skill) = GetSkill(&r.skills, GRENADE)
                {
                    let jump = JumpArguments::from_native(&entry.arguments)?;
                    r.skill_effects.grenade_air_remaining = GetIntData(
                        skill,
                        if jump.mode == JumpMode::Alternate {
                            10
                        } else {
                            9
                        },
                        Some(&mut env.modifier),
                    );
                }
                return Ok(false);
            }
            Some(GunnerState::GrenadeAir) => self.begin_air(r, entry, env, world)?,
            Some(GunnerState::Robot) => self.begin_robot(r,env,entry)?,
            Some(GunnerState::ReloadGrenade) => {
                let slot = requested_grenade(&entry)?;
                ensure!(
                    r.skill_effects.grenades[slot].getRemainLoadNumber() == 0
                        && !matches!(
                            r.action.state,
                            CharacterState::Jump | CharacterState::JumpAttack
                        ),
                    "invalid grenade reload"
                );
                Self::begin(r, env, entry, GRENADE_SKILLS[slot], 36)?;
                self.attach_reload(slot, r, fx)?;
                // FE8040、FE804C 的两张语音表与 6FDB30 共用顺序。
                let voices = if self.jump.is_some() {
                    ["FG_BURSTER_READY", "FG_FLASHER_READY", "FG_FREEZER_READY"]
                } else {
                    ["GN_BURST_READY", "GN_FLASH_READY", "GN_FREEZE_READY"]
                };
                r.resources.play(voices[slot]);
                self.loading = Some((slot, Reload::Started));
            }
            _ if entry.state == CharacterState::Casting => {
                let id = match entry.arguments.as_slice() {
                    [0, 0, skill, ..] => *skill,
                    [1] if r.casting.is_some_and(|c| c.item_style == 0) => r.casting.unwrap().skill,
                    _ => return Ok(false),
                };
                if super::mechanic::commands::SKILLS.contains(&id) {
                    self.mechanic.commands.enter(r,entry,env,world)?;
                    return Ok(true);
                }
                let Ok(slot) = grenade_slot(id) else {
                    return Ok(false);
                };
                let skill = GetSkill(&r.skills, id)
                    .filter(|s| s.level > 0)
                    .context("unlearned grenade")?;
                if entry.arguments.first() == Some(&0) {
                    let prep = GetIntData(skill, 1, Some(&mut env.modifier));
                    let release = GetIntData(skill, 2, Some(&mut env.modifier));
                    ensure!(
                        r.skill_effects.grenades[slot].getRemainLoadNumber() > 0
                            && !matches!(
                                r.action.state,
                                CharacterState::Jump | CharacterState::JumpAttack
                            )
                            && entry.arguments == Casting::arguments(id, prep, release, 2),
                        "invalid grenade preparation"
                    );
                }
                let cast = Casting::enter_with_rate(r, entry, 4, 2)?;
                if cast.phase == CastingPhase::Preparing {
                    // 718232 → 7A6B10 取消投掷段公共读条，装填时的读条独立。
                    if let Some(cast) = &mut r.casting {
                        cast.hide_gauge();
                    }
                    self.consume(r, env, slot, false)?;
                } else {
                    self.throw(r, &mut env.modifier, world, slot, ThrowKind::Ground)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 70C659 只在自然回站时装填，其他状态中断时将手中一枚按 Drop.ptl 留在场内。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        state: CharacterState,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        match GetState(&r.action).job::<GunnerState>() {
            Some(GunnerState::ReloadGrenade) => {
                EndDrawCastGauge(r);
                if let Some(layer) = fx
                    .animations
                    .iter_mut()
                    .find(|v| v.attached && self.reload.iter().any(|clip| v.path == clip.path))
                {
                    layer.attached = false;
                }
                if let Some((slot, _)) = self.loading.take() {
                    let skill = GRENADE_SKILLS[slot];
                    if state == CharacterState::Standing {
                        let stock = GetIntData(&r.skills.skills[&skill], 0, Some(&mut env.modifier));
                        r.skill_effects.grenades[slot].reload(stock);
                    } else {
                        self.throw(r, &mut env.modifier, world, slot, ThrowKind::Drop)?;
                        Self::cooldown(r, env, skill)?;
                    }
                }
            }
            Some(GunnerState::Robot) => {
                EndDrawCastGauge(r);
                self.mechanic.leave(fx);
                if state != CharacterState::Standing {
                    self.pending.set(None);
                }
            }
            _ => {}
        }
        if state == CharacterState::Dead {
            self.mechanic.reset(true);
            r.skill_effects.reset_grenades(GetObjectTime(r), true);
            r.skill_effects.grenade_air_remaining = 0;
            self.air_throw = None;
            self.expected = None;
            self.pending.set(None);
        }
        Ok(())
    }

    /// 71ED64 的装填音仅在第一次达到第二帧时播放。723104 与 72445D 以主体完成为准。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        down: bool,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        self.position = r.position();
        let state = GetState(&r.action).job::<GunnerState>();
        // 71A908…71A9A5 离开空投且首次落地时，S11 覆盖本枚手雷在空中的再次投掷时刻。
        if state != Some(GunnerState::GrenadeAir)
            && self.position[2] <= 0
            && let Some((slot, _)) = self.air_throw.take()
        {
            let interval = GetIntData(&r.skills.skills[&GRENADE_SKILLS[slot]], 11, Some(m));
            if interval > 0 {
                let now = GetObjectTime(r);
                r.skill_effects.grenades[slot].setStartCool(now, interval);
            }
        }
        let Some(
            state @ (GunnerState::Robot | GunnerState::ReloadGrenade | GunnerState::GrenadeAir),
        ) = state
        else {
            return Ok(());
        };
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let Some(s) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if state == GunnerState::GrenadeAir {
            // 72448B…72454D 只在控制端到达第 1 帧时发一次 15h，再由状态 6 恢复跳跃。
            let (slot, phase) = self.air_throw.context("missing aerial grenade")?;
            if IsMyControlObject(r) && phase == AirThrow::Preparing && GetCurrentFrameIndex(&s) >= 1
            {
                self.throw(r, m, world, slot, ThrowKind::Jump)?;
                self.air_throw = Some((slot, AirThrow::Released));
            }
            if IsMyControlObject(r) && s.finished {
                let power = GetIntData(&r.skills.skills[&GRENADE_SKILLS[slot]], 8, Some(m));
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Jump,
                    JumpPhase::Airborne.arguments(JumpMode::Normal, power),
                    0,
                    true,
                );
            }
            return Ok(());
        }
        if state == GunnerState::ReloadGrenade
            && let Some((slot, Reload::Started)) = self.loading
            && GetCurrentFrameIndex(&s) >= 2
        {
            r.resources.play("GRENADE_LOAD");
            self.loading = Some((slot, Reload::SoundPlayed));
        }
        if IsMyControlObject(r) && s.finished {
            if state == GunnerState::Robot && !self.complete_robot(r, m, down, fx)? {
                return Ok(());
            }
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }

    /// 6FEDA8…6FEDF9 只有普通地面出手查询方向键，掉落和空投各有独立 PTL。
    fn paths(&self, kind: ThrowKind) -> &[Arc<ParticleDocument>] {
        match kind {
            ThrowKind::Ground => &self.trajectories[..3],
            ThrowKind::Drop => &self.trajectories[3..],
            ThrowKind::Jump => self.jump.as_slice(),
        }
    }

    /// 6FED89…6FEE1C 方向四继承角色方向，只有 X 偏移跟随左右朝向。
    fn throw(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        slot: usize,
        kind: ThrowKind,
    ) -> Result<()> {
        let right = GetDirection(&r.resources) == Direction::Right;
        let [x, y, z] = r.position();
        let (dx, dz) = match kind {
            ThrowKind::Drop => {
                r.resources.play("GRENADE_MISS");
                (0, if self.jump.is_some() { 72 } else { 88 })
            }
            ThrowKind::Jump => (30, 75),
            ThrowKind::Ground if self.jump.is_some() => (44, 70),
            ThrowKind::Ground => (55, 74),
        };
        let gate = Throw {
            slot,
            origin: [if right { x + dx } else { x - dx }, y, z + dz],
            right,
            kind,
        };
        if !IsMyControlObject(r) {
            self.expected = Some(gate);
            return Ok(());
        }
        let index = match (kind, r.resources.input_directions[1]) {
            (ThrowKind::Ground, Direction::Up) => 1,
            (ThrowKind::Ground, Direction::Down) => 2,
            _ => 0,
        };
        let path = &self.paths(kind)[index];
        let packet = Self::packet(r, m, gate, path)?;
        if world.permits_creation(
            r.network_identity.map(crate::action::Key::Character),
            u32::from(packet.index),
        ) {
            world.skill_motion(
                self.definition(packet.index)?,
                path.clone(),
                packet,
                r.resources.now_ms,
                false,
            )?;
        }
        Ok(())
    }

    /// 613E59 对三个模板调用同一构造器，出手与接收均用该次 S6 选择资源。
    fn definition(&self, index: u16) -> Result<Arc<ObjectDefinition>> {
        self.grenades
            .iter()
            .find(|g| g.index == u32::from(index))
            .cloned()
            .context("missing grenade definition")
    }

    /// 6FEE54、6FEEA6 写两个 WORD；感电和冰冻各有自己的附加数据，飞行期间不施加。
    fn packet(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        gate: Throw,
        path: &ParticleDocument,
    ) -> Result<PassiveObjectPacket<ParticleMovement>> {
        let skill = GRENADE_SKILLS[gate.slot];
        let s = &r.skills.skills[&skill];
        let fuse = GetIntData(s, if gate.kind == ThrowKind::Drop { 4 } else { 3 }, Some(m)) as u16;
        let diameter = GetLevelData(s, 1, s.level, Some(m)) as u16;
        let mut data = [fuse.to_le_bytes(), diameter.to_le_bytes()].concat();
        let status = match skill {
            57 => Some(ActiveStatus::Lightning),
            58 => Some(ActiveStatus::Freeze),
            _ => None,
        };
        if let Some(status) = status {
            data.push(status as u8);
            // 6FEF48、6FF0A6 用 D1CAE4 由千分数转百分数，等级以单精度传输。
            let rate = (f64::from(GetLevelData(s, 2, s.level, Some(m))) * f64::from(0.1f32)) as f32;
            data.extend(rate.to_le_bytes());
            data.extend((GetLevelData(s, 3, s.level, Some(m)) as f32).to_le_bytes());
            data.extend(GetLevelData(s, 4, s.level, Some(m)).to_le_bytes());
            if status == ActiveStatus::Lightning {
                data.extend(GetLevelData(s, 5, s.level, Some(m)).to_le_bytes());
            }
        }
        // 6FF116 传角色等级与类别 13，56271C 跳过均衡倍率，按当前场景等级列读取。
        let parameter = GetLevelData(s, 0, s.level, Some(m));
        let index = u16::try_from(GetIntData(s, 6, Some(m)))?;
        ensure!(
            PlayerCharacter::grenade_moving(index),
            "unexpected grenade template"
        );
        let motion = moving::movement(path, gate.origin, gate.right)?;
        Ok(PassiveObjectPacket {
            owner: r.network_identity.unwrap_or([u16::MAX, 0]),
            identity: [u16::MAX, 0],
            secondary: [u16::MAX, 0],
            motion,
            index,
            parameter,
            data,
        })
    }
}

impl PlayerCharacter {
    /// 704FC0..70509C 与 728FD0 按已学技能和实际余弹绘制。71822C 记录下一次投掷时刻。
    pub(in crate::jobs) fn grenade_gauge(
        &self,
    ) -> impl Iterator<Item = crate::jobs::common::CountedGauge> + '_ {
        let r = &self.runtime;
        GRENADE_SKILLS
            .into_iter()
            .enumerate()
            .filter_map(move |(i, skill)| {
                let load = &r.skill_effects.grenades[i];
                let stock = load.getRemainLoadNumber();
                if self.gunner_actions.ordnance.is_none()
                    || !IsMyControlObject(r)
                    || stock <= 0
                    || GetSkill(&r.skills, skill)?.level <= 0
                {
                    return None;
                }
                Some(crate::global::effects::DrawSkillCustomUIOnlyRemainCount(
                    0, [0, 4, 2][i], stock, GetObjectTime(r).wrapping_sub(load.getEndCoolTime()),
                ))
            })
            .enumerate()
            .map(|(slot, mut gauge)| {
                gauge.slot = slot as i32;
                gauge
            })
    }

    /// 944F0D 用出手资格逐项重算原 PTL、两字附加数据和伤害，错误包不消费正确的一发。
    pub fn receive_grenade_moving(
        &mut self,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(o) = self.gunner_actions.ordnance.as_mut() else {
            return Ok(false);
        };
        o.receive_grenade_moving(
            &self.runtime, &mut self.skill_environment.modifier, &mut self.objects, p, seat, now,
        )
    }
    /// 610710 给客户端完整运动块分流，编号与对象构造器和 SKL 第六列共同核验。
    pub fn grenade_moving(index: u16) -> bool {
        GRENADE_OBJECTS.contains(&index)
    }
}

impl Ordnance {
    /// 944F0D 出手归本次投掷；按每一条原 PTL 验证，不据上一帧角色位置改写包内坐标。
    fn receive_grenade_moving(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(expected) = self.expected else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || w.instances
                .iter()
                .any(|obj| obj.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        for path in self.paths(expected.kind) {
            let packet = Ordnance::packet(r, m, expected, path)?;
            // 944F0D → 93CDB0 从 15h 取出手位置，05h 只确定投掷阶段，04h 独立更新角色位置。
            if !p.matches_creation(&packet) {
                continue;
            }
            w.skill_motion(self.definition(p.index)?, path.clone(), p, now, true)?;
            self.expected = None;
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
include!("ordnance_support_test.rs");
