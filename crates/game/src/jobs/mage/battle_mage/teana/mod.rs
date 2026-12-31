//! CNMage 的贝亚娜变身、派生动作和斗神意志。31、32 的阶段由控制端提交，两端共用动作入口。
// 变身使用施法、升空、完成三段，解除使用独立的两段动作。
use dnf_pvf::equipment::change_status as stat;
const CHANGE_CAST: i32 = 0;
const CHANGE_RISE: i32 = 1;
const CHANGE_FINISH: i32 = 2;
const RETURN_START: i32 = 0;
const RETURN_FINISH: i32 = 1;

use crate::jobs::constants::mage as skill_id;
use crate::global::effects::StartDrawCastGauge;
use crate::global::effects::EndDrawCastGauge;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAniFrameNumber, GetAnimationFrameIndex, GetFrameStartTime, IsEnd};
use crate::global::attack::{SetCurrentAttackPower, SetCurrentAttacknUpForce};
use crate::global::input::{GetKeyxEnable, IsEnterCommand, SetKeyxEnable};
use crate::global::motion::{GetUniformVelocity, SetZVelocity};
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetPower};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{MageState, chaser::Chasers, learned, load_attack, phase, show};
use crate::{
    character::{
        StateRequestQueue,
        action_effects::{FlashScreen, FrameAfterimageParameters},
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState,
        },
        actions::{CommonActionControl, CommonCommandMatches},
        motion_player::BodyMotion,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::{SkillUseEnvironment, SkillUseFailure, SkillUseOptions},
        state::{CharacterState, GravityMode, PauseKind},
    },
    command::{KeyCommand, STKeyCommandUnit},
    interval_timer::IntervalTimer,
    jobs::{
        JumpFrames, basic,
        player::{ContextCommand, PlayerCharacter, PlayerEffects},
    },
    numeric::truncate_i32,
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;
use std::sync::Arc;

pub(in crate::jobs::mage) const EXPLOSION: u16 = 23024;

mod combat;
#[cfg(test)]
#[path = "teana_test.rs"]
mod tests;
use combat::Swing;

pub(in crate::jobs) use crate::jobs::constants::mage::{TEANA, GROOVE};
/// 72E067 的连击阶级按已达成的阈值计数，零阶不加成。
const GROOVE_INACTIVE: u8 = 0;
const GROOVE_THRESHOLDS: u8 = 6;

/// 74006E 按当前静态列零计算缺少的待机炫纹，只有真正输入技能时才发出提示。
pub(in crate::jobs) fn missing_chasers(
    skill: &crate::skill::CNRDSkill,
    modifier: &mut SkillModifierChain,
    chaser: &Chasers,
) -> Result<usize> {
    let required = usize::try_from(GetIntData(skill, 0, Some(modifier)))?;
    Ok(required.saturating_sub(chaser.count()))
}

struct Resources {
    bodies: Vec<BodyMotion>,
    attacks: [u32; 7],
    commands: [usize; 3],
    first: usize,
    heights: [i32; 2],
    return_ms: i32,
    flashes: Vec<EffectClip>,
    particles: Vec<Arc<GraphicSource>>,
    hit: EffectClip,
    spark: EffectClip,
    explosion: Arc<ObjectDefinition>,
}

#[derive(Default)]
pub(in crate::jobs) struct Teana {
    pub(in crate::jobs) quality: usize,
    loaded: Option<Resources>,
    change: Option<i32>,
    returning: Option<i32>,
    required: usize,
    start: Option<i32>,
    minimum: i32,
    duration: i32,
    ready: [i32; 2],
    cooldown: [i32; 2],
    flash: usize,
    floor: Option<usize>,
    emitters: Vec<(usize, [i32; 3])>,
    particle_clocks: [Option<crate::particle::Emitter>; 4],
    dash: Option<IntervalTimer>,
    second_hit: bool,
    groove: u8,
    groove_start: Option<i32>,
    messages: Vec<dnf_protocol::nudp::PeerMessage>,
    swing: Swing,
}

/// 72C270 在变身附加对象有效时才覆盖普通技能和动作。
pub(in crate::jobs) fn active(r: &CharacterRuntime) -> bool {
    r.common_skills.substitute_hp.is_some()
}

/// 72D03B 跳到 72D39C。换装或升级触发的全表刷新同样受变身许可限制。
pub(in crate::jobs) fn refresh_skills(r: &mut CharacterRuntime) -> Result<()> {
    if active(r) && IsMyControlObject(r) {
        for (&id, s) in r.skills.skills.range_mut(skill_id::ENABLE_FINISH_ATTACK..=skill_id::SUCCESS_PREMONITION) {
            if !matches!(id, skill_id::MAGICAL_TEMPO_UP
                | skill_id::ELEMENTAL_BURN
                | skill_id::SHIELD
                | skill_id::CHASER_AUTO_CREATE
                | skill_id::MP_REGEN_RATE_UP
                | skill_id::CHILLING_POWDER
                | skill_id::DEATH_POWDER
                | skill_id::CANDY_SKILL
                | skill_id::ANTI_GRAVITY_STARTER
                | skill_id::FLUORE_COLLIDER
                | skill_id::HEATING_FURNACE) {
                s.setCommandEnable(false, &mut r.checker)?;
            }
        }
    }
    Ok(())
}

/// 743AC8、743C03 都在退出时发送消息零，延迟 S6 恢复受击框。
fn protect(r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
    let delay = GetIntData(&r.skills.skills[&TEANA], 6, Some(m));
    r.start_defense_event(
        crate::character::runtime::DefenseEvent::DisableDamageBox,
        delay,
    )
}

impl PlayerCharacter {
    /// 沿用 72DF52…72DFC2 的两组图标，项目额外按派生指令的实际冷却禁用图标。
    pub fn bellatrix_commands(&self) -> Option<[ContextCommand; 2]> {
        let r = &self.runtime;
        if !active(r) {
            return None;
        }
        let t = &self.profession.mage()?.teana;
        let commands = t.loaded.as_ref()?.commands;
        Some(std::array::from_fn(|i| {
            let remaining = t.ready[i].wrapping_sub(r.resources.now_ms);
            let enabled = GetKeyxEnable(&r.checker.commands[commands[i]]) && remaining <= 0;
            ContextCommand {
                handle: commands[i],
                path: "character/mage/effect/skillicon.img",
                frame: 222 + i as i32 * 2 + i32::from(!enabled),
                enabled,
                duration_ms: t.cooldown[i],
                remaining_ms: remaining,
            }
        }))
    }

    /// 730A2F…730ADE 始终只脉动发光层。以人物时钟作一秒周期的线性往返。
    pub fn bellatrix_alpha(&self) -> Option<u8> {
        if !active(&self.runtime) {
            return None;
        }
        let time =
            crate::animation::triangle_phase(GetObjectTime(&self.runtime) as u64, 500).ok()? as i32;
        Some(GetUniformVelocity(130., 255., time, 500) as u8)
    }

    /// 755F60 在剩余五秒起调用 4A2510。按挂接自身的时钟往返，AD7F30 末参零只覆盖主体。
    pub fn bellatrix_warning(&self) -> Option<(i16, [u8; 4])> {
        let t = &self.profession.mage()?.teana;
        let elapsed = self.runtime.resources.now_ms.wrapping_sub(t.start?);
        let phase = u64::try_from(elapsed - (t.duration - 5000)).ok()?;
        let time = crate::animation::triangle_phase(phase, 500).ok()?;
        Some((0, [255, 255, 255, (time * 100 / 500) as u8]))
    }

    /// 73091A 在升阶后的 150 毫秒内以当前阶级控制白色叠绘透明度。
    pub fn combo_mastery_overlay(&self) -> Option<(i16, [u8; 4])> {
        let t = &self.profession.mage()?.teana;
        let elapsed = self.runtime.resources.now_ms.wrapping_sub(t.groove_start?);
        (t.groove > GROOVE_INACTIVE && (0..=150).contains(&elapsed))
            .then_some((2, [255, 255, 255, 35 * t.groove]))
    }
}

/// 755CA0 构造三条独立指令。它们没有 SKL，也没有快捷栏技能编号。
fn commands(r: &mut CharacterRuntime) -> [usize; 3] {
    [&[4][..], &[2, 3, 4], &[3, 2, 4]].map(|keys| {
        let mut cmd = KeyCommand::new();
        SetKeyxEnable(&mut cmd, false);
        cmd.units = keys
            .iter()
            .map(|&key| STKeyCommandUnit {
                keys: vec![key],
                hold_ms: 0,
                interval_ms: 300,
            })
            .collect();
        r.checker.register(cmd)
    })
}

/// 746B7A 创建两个独立冷却，7AA210…7AA421 依次替换各基本动作及跳跃关键帧。
fn install_form(r: &mut CharacterRuntime, bodies: &[BodyMotion]) {
    use ActionMotion::*;
    let aliases = [
        (Waiting, 0, 3),
        (Rest, 0, 3),
        (Moving, 0, 4),
        (Dash, 0, 4),
        (Sitting, 0, 5),
        (Jump, 0, 6),
        (JumpAttack, 0, 7),
        (NormalAttack, 0, 8),
        (NormalAttack, 1, 9),
        (NormalAttack, 2, 10),
        (DashAttack, 0, 11),
        (GetItem, 0, 12),
        (Buff, 0, 13),
    ];
    // 7AA2D0、7AA310 在变身时不再读取投掷分组，准备和释放都取 +367C。
    let casts = [ThrowPrepare, ThrowRelease]
        .into_iter()
        .flat_map(|action| (0..4).map(move |index| (BodyMotion { action, index }, bodies[13])));
    r.replace_bodies(
        aliases
            .into_iter()
            .map(|(action, index, i)| (BodyMotion { action, index }, bodies[i]))
            .chain(casts),
    );
    r.resources.jump_frames = JumpFrames {
        start: 1,
        fall: 3,
        landing: 6,
    };
    r.resources.dash_attack_deceleration_frame = 6;
    r.resources.sounds.jump_attack = "R_WZ_TEANA_JUMPATK";
    r.resources.sounds.dash_attack = "R_WZ_TEANA_DASHATK";
}

/// 743BD1 解除变身与依附的能力变化，保留变身前的角色生命。
fn restore(r: &mut CharacterRuntime, chaser: &mut Chasers) {
    r.common_skills.substitute_hp = None;
    r.common_skills.linked_changes.remove(&TEANA);
    r.replace_bodies([]);
    let table = super::super::TABLE;
    r.resources.jump_frames = table.jump;
    r.resources.dash_attack_deceleration_frame = table.dash;
    r.resources.sounds.jump_attack = table.sounds.jump_attack;
    r.resources.sounds.dash_attack = table.sounds.dash_attack;
    chaser.bellatrix(false, 0);
}

/// 74697C、7547C0 变身持续时间、独立 HP 和五条 CNChangeStatus 由同一份技能建立。
fn activate(
    r: &mut CharacterRuntime,
    m: &mut SkillModifierChain,
    chaser: &mut Chasers,
    t: &mut Teana,
) -> Result<()> {
    let resources = t.loaded.as_ref().context("missing Bellatrix resources")?;
    let skill = &r.skills.skills[&TEANA];
    let mut level = |col| GetLevelData(skill, col, skill.level, Some(m));
    t.duration = level(0);
    let scale = skill.registered_rate(2).unwrap_or_else(|| {
        r.attributes
            .pvp
            .map_or(r.regeneration_scene.hp_scale as f32, |v| v[2])
    });
    let hp = truncate_i32(f64::from(level(1)) * f64::from(scale));
    let defense = skill.scaled_level_data(2, i32::from(r.level), 1, Some(m));
    let mut level = |col| GetLevelData(skill, col, skill.level, Some(m));
    let changes = [
        (stat::PHYSICAL_DEFENSE, defense),
        (stat::MAGICAL_DEFENSE, defense),
        (stat::ATTACK_SPEED, level(3)),
        (stat::MOVE_SPEED, level(4)),
        (stat::JUMP_POWER, level(5)),
    ]
    .map(|(kind, value)| crate::global::status::CreateChangeStatus(kind, false, value as f32));
    t.minimum = GetIntData(skill, 5, Some(m));
    t.cooldown = [2, 3].map(|col| GetIntData(skill, col, Some(m)));
    t.start = Some(r.resources.now_ms);
    t.ready = [r.resources.now_ms; 2];
    r.common_skills.substitute_hp = Some(hp);
    r.common_skills.linked_changes.insert(TEANA, changes.into());
    install_form(r, &resources.bodies);
    chaser.bellatrix(true, t.required);
    r.resources.play("WZ_TEANA_FIN");
    r.resources.play("TEANA_CHANGE_02");
    Ok(())
}

impl Teana {
    /// 74592F…7473BE 只装入转职动作实际使用的 CHR 槽、独立主体、附层与粒子。
    pub(in crate::jobs) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !learned(r, TEANA) || self.loaded.is_some() {
            return Ok(());
        }
        let now = r.resources.now_ms;
        for i in 18..=20 {
            r.resources.motions.load_extra(a, i, now)?;
        }
        let mut attacks = [0; 7];
        for (i, handle) in attacks.iter_mut().enumerate() {
            *handle = load_attack(a, r, 16 + i)?;
        }
        let mut bodies = Vec::new();
        for name in [
            "change",
            "upper",
            "swing",
            "stay",
            "move",
            "sit",
            "jump",
            "jumpattack",
            "attack1",
            "attack2",
            "attack3",
            "dashattack",
            "getitem",
            "buff",
        ] {
            let paths = ["none", "dodge"]
                .map(|layer| format!("character/mage/animation/bellatrix/{name}{layer}.ani"));
            bodies.push(
                r.resources
                    .motions
                    .load_independent_body(a, paths.into(), now)?,
            );
        }
        r.resources
            .motions
            .measure_waiting_body(a, bodies[3], &["battle-mage-resources.json"])?;
        let first = fx.animations.len();
        for (i, (name, order)) in [
            ("changecast", 1),
            ("changeup1", 1),
            ("changeup2", 2),
            ("upper", 1),
            ("swing1", 1),
            ("swing2", 2),
            ("attack1", 1),
            ("attack2", 1),
            ("attack3", 1),
            ("dashattack", 1),
            ("jumpattack", 1),
            ("floor1", 0),
            ("floor2", 0),
            ("floor3", 0),
        ]
        .into_iter()
        .enumerate()
        {
            // 745D5A、745D7D 两层升起动画由下一阶段清理，地面层则随形态更换。
            let detach = order != 0 && !matches!(i, 1 | 2);
            let slot = super::layer(a, fx, now, &format!("bellatrix/{name}"), order, detach)?;
            fx.animations[slot].ground = order == 0;
        }
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?;
        let clip = |path| EffectClip::load(a, path);
        self.loaded = Some(Resources {
            bodies,
            attacks,
            first,
            commands: commands(r),
            heights: [sd.int("btx up height")?, sd.int("btx down height")?],
            return_ms: sd.int("btx return time")?,
            flashes: [
                "character/mage/effect/animation/bellatrix/changeupflash1.ani",
                "character/mage/effect/animation/bellatrix/changeupflash2.ani",
                "character/mage/effect/animation/bellatrix/floorring.ani",
                "character/mage/effect/animation/bellatrix/returnflash.ani",
            ]
            .into_iter()
            .map(clip)
            .collect::<Result<_>>()?,
            particles: ["", "spiral", "exp", "glass"]
                .into_iter()
                .map(|suffix| {
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!("character/mage/effect/particle/bellatrix{suffix}.ptl"),
                    )
                })
                .collect::<Result<_>>()?,
            hit: clip("character/mage/effect/animation/bellatrix/hit.ani")?,
            spark: clip("character/mage/effect/animation/bellatrix/swingspark.ani")?,
            explosion: Arc::new(ObjectDefinition::load(a, u32::from(EXPLOSION))?),
        });
        Ok(())
    }

    /// 74006E 先核对待机炫纹数才调用 +78C。74036D 两项派生独立于原技能消耗。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        _commands: CommonCommandMatches,
        res: &CharacterResources,
        chaser: &Chasers,
    ) -> Result<bool> {
        let Some(resources) = &self.loaded else {
            return Ok(false);
        };
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if self.start.is_none() {
            if !matches!(c.state, CharacterState::Standing | CharacterState::Running)
                || input.match_skill(TEANA)?.is_none()
            {
                return Ok(false);
            }
            let missing = missing_chasers(&input.skills.skills[&TEANA], &mut input.environment.modifier, chaser)?;
            if missing > 0 {
                if !input.environment.is_ai() {
                    input
                        .environment
                        .show_failure_message(SkillUseFailure::MissingChasers(missing as i32));
                }
                return Ok(true);
            }
            if !input.use_skill(TEANA, SkillUseOptions::STANDARD)? {
                return Ok(true);
            }
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::for_job(MageState::ChangeBellatrix),
                vec![CHANGE_CAST],
                0,
                true,
            ));
        }
        if !basic::ground_skill_allowed(c) {
            return Ok(false);
        }
        // 实际键序列优先。两种横扫指令共用第二个按钮，点按不改变人物朝向。
        let handles = resources.commands;
        let tap = input.environment.bindings.take_context_command();
        let Some(index) = handles.iter().position(|&h| IsEnterCommand(&input.checker.commands[h]))
            .or_else(|| handles.iter().position(|&h| Some(h) == tap && GetKeyxEnable(&input.checker.commands[h])))
        else {
            return Ok(false);
        };
        let selected = usize::from(index != 0);
        if res.now_ms.wrapping_sub(self.ready[selected]) < 0 {
            if !input.environment.is_ai() {
                input
                    .environment
                    .show_failure_message(SkillUseFailure::CoolTime);
            }
            input.environment.play_alert();
            input.environment.signal_cool_time_failure();
            input.environment.startCantUseSkillWarning();
            return Ok(true);
        }
        let state = [MageState::BellatrixUpper, MageState::BellatrixSwing][selected];
        Ok(AddSetStatePacketActiveObject(
            queue,
            CharacterState::for_job(state),
            vec![],
            1,
            true,
        ))
    }

    /// 743170 职业状态入口。进入变身阶段二后才替换主体，返还阶段一撤销挂接。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        chaser: &mut Chasers,
    ) -> Result<bool> {
        let Some(
            state @ (MageState::ChangeBellatrix
            | MageState::ReturnBellatrix
            | MageState::BellatrixUpper
            | MageState::BellatrixSwing),
        ) = e.state.job::<MageState>()
        else {
            return Ok(false);
        };
        let resources = self.loaded.as_ref().context("Bellatrix not loaded")?;
        let first = resources.first;
        ensure!(learned(r, TEANA) && !r.hp.dead, "invalid Bellatrix actor");
        let now = r.resources.now_ms;
        match state {
            MageState::ChangeBellatrix => {
                let [stage @ CHANGE_CAST..=CHANGE_FINISH] = e.arguments.as_slice() else {
                    anyhow::bail!("invalid ChangeBellatrix parameters")
                };
                let stage = *stage;
                ensure!(
                    !active(r) && self.change == stage.checked_sub(1).filter(|&n| n >= 0),
                    "invalid ChangeBellatrix stage"
                );
                let motion = if stage == CHANGE_FINISH {
                    resources.bodies[0].index
                } else {
                    18 + stage as usize
                };
                basic::begin_extra(r, motion, None)?;
                CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                basic::directions(r, [MovementDirection::Stopped; 2])?;
                let (source, rate) = if stage == CHANGE_CAST {
                    let skill = &r.skills.skills[&TEANA];
                    self.required = GetIntData(skill, 0, Some(m)).try_into()?;
                    let duration = r
                        .resources
                        .motions
                        .body_duration(ActionMotion::Extra, motion)?;
                    let cast = GetCastTime(skill, m);
                    ensure!(cast > 0, "invalid Bellatrix casting time");
                    StartDrawCastGauge(r, duration, true);
                    self.flash = 0;
                    (4, duration as f32 / cast as f32)
                } else {
                    EndDrawCastGauge(r);
                    SetZVelocity(&mut r.physics, 0.)?;
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        0,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    (0, 1.)
                };
                r.movement.SetStaticSpeedInfo(
                    [source; 2],
                    [1000; 2],
                    [rate; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                self.change = Some(stage);
                basic::finish_motion(r, e)?;
                match stage {
                    CHANGE_CAST => {
                        let clock = r
                            .resources
                            .current_motion()
                            .context("missing ChangeBellatrix cast")?
                            .1;
                        chaser.begin_bellatrix(GetFrameStartTime(
                            clock,
                            GetAniFrameNumber(clock) as i32,
                        ));
                        show(r, fx, first)?;
                        fx.animations[first].inherit_speed(r)?;
                        r.resources.play("WZ_TEANA");
                        r.resources.play("TEANA_CHANGE_01");
                    }
                    CHANGE_RISE => {
                        self.particle_clocks = Default::default();
                        let clock = r
                            .resources
                            .current_motion()
                            .context("missing ChangeBellatrix up")?
                            .1;
                        chaser.gather_bellatrix([
                            GetFrameStartTime(clock, 9),
                            GetFrameStartTime(clock, 11),
                        ]);
                        for i in [1, 2] {
                            show(r, fx, first + i)?;
                        }
                    }
                    _ => {
                        activate(r, m, chaser, self)?;
                        self.afterimages(fx);
                    }
                }
            }
            MageState::ReturnBellatrix => {
                let [stage @ RETURN_START..=RETURN_FINISH] = e.arguments.as_slice() else {
                    anyhow::bail!("invalid ReturnBellatrix parameters")
                };
                let stage = *stage;
                ensure!(
                    active(r) && self.returning == stage.checked_sub(1).filter(|&n| n >= 0),
                    "invalid ReturnBellatrix stage"
                );
                self.returning = Some(stage);
                if stage == RETURN_START {
                    e.reset_body_motion = r
                        .resources
                        .current_motion()
                        .is_none_or(|(body, _)| body != resources.bodies[3]);
                    basic::begin_extra(r, resources.bodies[3].index, None)?;
                } else {
                    self.start = None;
                    restore(r, chaser);
                    r.damage_box_enabled = true;
                    if let Some(trail) = &mut fx.frame_afterimages {
                        trail.endCreateSpectrum();
                    }
                    basic::begin_extra(r, 20, None)?;
                    let mut pos = r.position();
                    pos[2] += 70;
                    self.emitters.extend([(2, pos), (3, pos)]);
                    self.flash = 4;
                    r.resources.play("TEANA_CHANGE_MAGE");
                }
                CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                basic::directions(r, [MovementDirection::Stopped; 2])?;
                r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32; 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::finish_motion(r, e)?;
            }
            _ => {
                ensure!(
                    active(r) && e.arguments.is_empty(),
                    "invalid Bellatrix command"
                );
                let i = usize::from(state == MageState::BellatrixSwing);
                basic::begin_extra(
                    r,
                    resources.bodies[1 + i].index,
                    Some(resources.attacks[5 + i]),
                )?;
                CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                let skill = &r.skills.skills[&TEANA];
                let attack = &mut r.resources.motions.attack;
                SetCurrentAttackPower(attack, GetPower(skill, 12 + i as i32 * 2, Some(m)) as f32);
                if i == 0 {
                    SetCurrentAttacknUpForce(attack, GetLevelData(skill, 13, skill.level, Some(m)));
                    let col = if IsMyControlObject(r)
                        && r.resources.input_directions[0] == GetDirection(&r.resources)
                    {
                        9
                    } else {
                        7
                    };
                    basic::decelerate(
                        r,
                        0,
                        GetIntData(skill, col, Some(m)),
                        GetIntData(skill, col + 1, Some(m)),
                    )?;
                    basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
                    r.resources.play("WZ_TEANA_FLY_ATK");
                    r.resources.play("TEANA_FLYATK");
                } else {
                    basic::directions(r, [MovementDirection::Stopped; 2])?;
                    self.swing.begin();
                    r.resources.play("WZ_TEANA_WIDE_ATK");
                    r.resources.play("DRAWING_SWORD");
                }
                r.movement.SetStaticSpeedInfo([RateSource::JumpAttack as i32; 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                self.ready[i] = now.wrapping_add(self.cooldown[i]);
                basic::finish_motion(r, e)?;
                for slot in if i == 0 { 3..4 } else { 4..6 } {
                    show(r, fx, first + slot)?;
                    fx.animations[first + slot].inherit_speed(r)?;
                }
            }
        }
        Ok(true)
    }
}

impl Teana {
    /// 72CFC0、72D047、72D39C 保留通用后跳和原增益集合。三条独立指令走同一按键历史。
    fn availability(&self, r: &mut CharacterRuntime) -> Result<()> {
        let Some(resources) = &self.loaded else {
            return Ok(());
        };
        let enabled = active(r) && IsMyControlObject(r) && !r.hp.dead;
        for handle in resources.commands {
            let cmd = &mut r.checker.commands[handle];
            SetKeyxEnable(
                cmd,
                enabled
                    && matches!(
                        GetState(&r.action),
                        CharacterState::Standing
                            | CharacterState::Running
                            | CharacterState::NormalAttack
                    ),
            );
            if !GetKeyxEnable(cmd) {
                cmd.reset_match();
            }
        }
        Ok(())
    }

    /// 743BD1 在公共动作查找新主体前解除被打断的还原阶段，防止等待或移动取到上一次的独立层。
    pub(in crate::jobs) fn before_entry(
        &mut self,
        next: CharacterState,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        chaser: &mut Chasers,
    ) {
        if self.returning == Some(RETURN_START) && next.job::<MageState>() != Some(MageState::ReturnBellatrix)
        {
            self.returning = None;
            self.start = None;
            restore(r, chaser);
            r.damage_box_enabled = true;
            if let Some(trail) = &mut fx.frame_afterimages {
                trail.endCreateSpectrum();
            }
        }
    }

    /// 743A89…743C77 离开阶段时拆除对应附层，控制席处理被打断的炫纹，接收席不补发状态。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        chaser: &mut Chasers,
    ) -> Result<()> {
        if GetState(&r.action) == CharacterState::Dead || r.hp.dead {
            self.clear(r, fx, chaser)?;
            return Ok(());
        }
        let Some(resources) = &self.loaded else {
            return Ok(());
        };
        let first = resources.first;
        let state = GetState(&r.action);
        let branch = state.job::<MageState>();
        if branch != Some(MageState::ChangeBellatrix)
            && let Some(stage) = self.change.take()
        {
            if stage < CHANGE_FINISH {
                chaser.cancel_bellatrix(self.required);
                r.resources.stop_sound_group(25);
            } else {
                protect(r, m)?;
            }
            EndDrawCastGauge(r);
            if stage > CHANGE_CAST {
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
            }
        }
        if branch != Some(MageState::ReturnBellatrix) && self.returning.take() == Some(RETURN_FINISH) {
            protect(r, m)?;
        }
        if branch != Some(MageState::BellatrixSwing) {
            self.swing.end();
        }
        for i in 0..11 {
            let keep = match i {
                0 => self.change.is_some(),
                1 | 2 => self.change == Some(CHANGE_RISE),
                3 => branch == Some(MageState::BellatrixUpper),
                4 | 5 => branch == Some(MageState::BellatrixSwing),
                _ => false,
            };
            if !keep {
                fx.animations[first + i].attached = false;
            }
        }
        self.dash = None;
        self.second_hit = false;
        if active(r) {
            let slot = match state {
                CharacterState::NormalAttack => Some(usize::try_from(r.action.getAttackIndex())?),
                CharacterState::DashAttack => Some(3),
                CharacterState::JumpAttack => Some(4),
                _ => None,
            };
            if let Some(slot) = slot {
                ensure!(
                    slot < 5 && (state != CharacterState::NormalAttack || slot < 3),
                    "invalid Bellatrix attack"
                );
                // 7302C6、7AA453、7AA4A3。CHR 中跳攻在冲刺前，SKL 数据的顺序相反。
                let attack = resources.attacks[[0, 1, 2, 4, 3][slot]];
                r.resources.install_attack_info(Some(attack))?;
                let skill = &r.skills.skills[&TEANA];
                SetCurrentAttackPower(
                    &mut r.resources.motions.attack,
                    GetPower(skill, 6 + slot as i32, Some(m)) as f32,
                );
                r.movement.SetStaticSpeedInfo(
                    [if slot < 3 { 3 } else { 1 }, 3],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                if slot < 3 {
                    r.resources.play(if slot == 2 {
                        "R_WZ_TEANA_ATK_FIN"
                    } else {
                        "R_WZ_TEANA_ATK"
                    });
                    r.resources
                        .play(["TEANA_ATK_01", "MOON_ATK_01", "MOON_ATK_02"][slot]);
                } else if slot == 3 {
                    let clock = r
                        .resources
                        .current_motion()
                        .context("missing Bellatrix dash")?
                        .1;
                    let start = GetFrameStartTime(clock, 2);
                    let count = GetIntData(skill, 1, Some(m));
                    ensure!(count > 0, "invalid Bellatrix dash count");
                    let mut timer = IntervalTimer::new(
                        (GetFrameStartTime(clock, 6) - start) / count,
                        count - 1,
                        false,
                        false,
                    );
                    timer.resetInstant(start);
                    self.dash = Some(timer);
                    r.resources.sound_at_frame(2, "CHASERP_SWING");
                } else {
                    r.resources.play("UPPER_SLASH_01");
                }
                show(r, fx, first + 6 + slot)?;
                fx.animations[first + 6 + slot].inherit_speed(r)?;
            }
        }
        self.availability(r)
    }

    /// 7468E0…74697C 三档的间隔分别为关闭、100、50 毫秒，5BA570 按动作快照取样。
    fn afterimages(&self, fx: &mut PlayerEffects) {
        if self.quality > 0 {
            fx.frame_afterimages = Some(crate::global::animation::SetParameterOcularSpectrum(FrameAfterimageParameters {
                duration: 500,
                interval: if self.quality == 1 { 100 } else { 50 },
                rgb_ms: 500,
                colors: [[50, 170, 230, 140], [180, 0, 100, 0]],
            }));
        }
    }

    /// 73D108…73D690 按主体的实际时钟插值升降，附层随人物，闪光和冲击留在创建位置。
    fn change_frame(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        stage: i32,
        frame: i32,
        elapsed: i32,
    ) -> Result<()> {
        let resources = self
            .loaded
            .as_ref()
            .context("missing Bellatrix change resources")?;
        let now = r.resources.now_ms;
        let clock = r
            .resources
            .current_motion()
            .context("missing Bellatrix change")?
            .1;
        let (from, to, last) = if stage == CHANGE_RISE {
            (0, resources.heights[0], 4)
        } else {
            (resources.heights[1], 0, 3)
        };
        r.physics.axes[2].position = GetUniformVelocity(
            from as f32,
            to as f32,
            elapsed,
            GetFrameStartTime(clock, last),
        ) as f32;
        let point = r.position();
        if self.flash == 2 && (stage == CHANGE_FINISH || frame >= 12) {
            // 73D53E → 600F60 的前两个参数 80、100 是视口尺寸。其后才是三个时段。
            crate::global::effects::addFlashScreen(&mut fx.flashes, FlashScreen {
                origin: point,
                start: now,
                spans: [150, 0, 150],
                rgba: [255, 255, 255, 130],
                effect: 2,
                layer: dnf_pvf::town::Layer::Cover,
            });
            self.flash = 3;
        } else if stage == CHANGE_RISE {
            // 原第一阶段按帧更新发射点；粒子时钟由场景统一推进。
            if self.flash < 2 && frame >= [2, 4][self.flash] {
                world
                    .effects
                    .push(resources.flashes[self.flash].CreateDrawOnlyObject(
                        now,
                        point,
                        GetDirection(&r.resources) == MovementDirection::Right,
                    )?);
                self.flash += 1;
            }
        } else if frame >= 3 && self.flash < 4 {
            let mut ring = resources.flashes[2].CreateDrawOnlyObject(
                now,
                point,
                GetDirection(&r.resources) == MovementDirection::Right,
            )?;
            ring.ground = true;
            world.effects.push(ring);
            self.flash = 4;
        }
        Ok(())
    }

    /// 72CB24 按 31[2] 第三帧、通常变身、32[0] 收尾三个时段选择唯一的地面动画。
    fn floor(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        frame: i32,
        elapsed: i32,
    ) -> Result<()> {
        let Some(t) = &self.loaded else { return Ok(()) };
        let selected = if !active(r) {
            None
        } else if self.change == Some(CHANGE_FINISH) {
            (frame >= 3).then_some(t.first + 11)
        } else if self.returning == Some(RETURN_START)
            && elapsed >= t.return_ms - fx.animations[t.first + 13].animation.clip.duration_ms()
        {
            Some(t.first + 13)
        } else {
            Some(t.first + 12)
        };
        if self.floor != selected {
            if let Some(i) = self.floor.take() {
                fx.animations[i].attached = false;
            }
            if let Some(i) = selected {
                show(r, fx, i)?;
            }
            self.floor = selected;
        }
        Ok(())
    }

    /// 73AE53、73AF26、73B018、74018A。时长和独立 HP 的还原请求只在停止或奔跑时发出。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
        chaser: &mut Chasers,
    ) -> Result<()> {
        if r.hp.dead || GetState(&r.action) == CharacterState::Dead {
            self.clear(r, fx, chaser)?;
            return Ok(());
        }
        if IsMyControlObject(r) && (self.groove != GROOVE_INACTIVE || learned(r, GROOVE)) {
            self.update_combo(r, m, chaser.combo_count())?;
        }
        let Some(t) = &self.loaded else { return Ok(()) };
        let now = r.resources.now_ms;
        let Some((_, clock)) = r.resources.current_motion() else {
            return Ok(());
        };
        let elapsed = clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms());
        let frame = GetAnimationFrameIndex(clock).unwrap_or_default() as i32;
        let finished = IsEnd(clock);
        let state = GetState(&r.action);
        if state.job::<MageState>() != Some(MageState::BellatrixSwing) {
            self.swing.flush(t, r, m, world)?;
        }
        if self.returning == Some(RETURN_FINISH) && self.flash == 4 {
            self.flash = 5;
            world.effects.push(t.flashes[3].CreateDrawOnlyObject(
                now,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
            )?);
        }
        if self.start.is_none()
            && self.change.is_none()
            && self.returning.is_none()
            && self.floor.is_none()
        {
            return Ok(());
        }
        let return_ms = t.return_ms;
        self.floor(r, fx, frame, r.resources.GetStateTimer())?;
        if let Some(stage) = self.change {
            if stage > CHANGE_CAST {
                self.change_frame(r, world, fx, stage, frame, elapsed)?;
            }
            if finished {
                if stage < CHANGE_FINISH {
                    phase(r, state, vec![stage + 1]);
                } else {
                    phase(r, CharacterState::Standing, vec![]);
                }
            }
        } else if let Some(stage) = self.returning {
            if stage == RETURN_START {
                // 73D69F 每次推进 32[0] 调用 +2F4(0)，743BEF 在退出这个阶段时恢复。
                r.damage_box_enabled = false;
                if r.resources.GetStateTimer() >= return_ms {
                    phase(r, state, vec![RETURN_FINISH]);
                }
            } else if stage == RETURN_FINISH && finished {
                phase(r, CharacterState::Standing, vec![]);
            }
        } else if let Some(start) = self.start {
            let reset = match state {
                CharacterState::Standing | CharacterState::Running => {
                    let time = now.wrapping_sub(start);
                    if IsMyControlObject(r)
                        && time >= self.minimum
                        && (time >= self.duration || r.common_skills.substitute_hp == Some(0))
                    {
                        AddSetStatePacketActiveObject(
                            &mut r.queue,
                            CharacterState::for_job(MageState::ReturnBellatrix),
                            vec![RETURN_START],
                            4,
                            true,
                        );
                    }
                    false
                }
                CharacterState::DashAttack => {
                    self.dash.as_mut().is_some_and(|timer| timer.isOnEvent(elapsed))
                }
                CharacterState::NormalAttack
                    if r.action.getAttackIndex() == 0 && !self.second_hit && frame >= 2 =>
                {
                    self.second_hit = true;
                    true
                }
                _ => {
                    if matches!(
                        state.job::<MageState>(),
                        Some(MageState::BellatrixUpper | MageState::BellatrixSwing)
                    ) && finished
                    {
                        phase(r, CharacterState::Standing, vec![]);
                    }
                    false
                }
            };
            if reset {
                r.resources.motions.hit_history.reset_for_attack();
            }
        }
        Ok(())
    }

    /// 73D190、73D213、746DD4 四个 PTL 由公共场景发射，每条独立流保留自身的频率。
    pub(in crate::jobs) fn emit(
        &mut self,
        r: &CharacterRuntime,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let Some(t) = &self.loaded else { return Ok(()) };
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        for (i, position) in self.emitters.drain(..) {
            scene.emit_at_position(&t.particles[i], position, right, now);
        }
        if self.change == Some(CHANGE_RISE)
            && let Some((_, a)) = r.resources.current_motion()
        {
            let frame = GetAnimationFrameIndex(a).unwrap_or(0);
            let mut position = r.position();
            position[2] += if frame <= 3 { 80 } else { 50 };
            for (i, show) in [
                frame <= 3,
                (4..=11).contains(&frame),
                frame > 11,
                frame > 11,
            ]
            .into_iter()
            .enumerate()
            {
                if show {
                    let clock = self.particle_clocks[i].get_or_insert_with(|| scene.emitter(now));
                    scene.emit_directed(&t.particles[i], clock, position, right, now, None)?;
                }
            }
        }
        Ok(())
    }

    /// 房间目标和未提交的动作分别清除，已生效的限时形态保留原起点。
    pub(in crate::jobs) fn leave_room(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        chaser: &mut Chasers,
    ) -> Result<()> {
        if let Some(stage) = self.change.take() {
            EndDrawCastGauge(r);
            if stage < CHANGE_FINISH {
                chaser.cancel_bellatrix(self.required);
                r.resources.stop_sound_group(25);
            }
            if stage > CHANGE_CAST {
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
            }
        }
        self.before_entry(CharacterState::Standing, r, fx, chaser);
        self.returning = None;
        self.floor = None;
        self.dash = None;
        self.swing = Swing::default();
        self.messages.clear();
        self.emitters.clear();
        self.particle_clocks = Default::default();
        self.groove = GROOVE_INACTIVE;
        self.groove_start = None;
        r.common_skills.linked_changes.remove(&GROOVE);
        if let Some(t) = &self.loaded {
            for layer in &mut fx.animations[t.first..t.first + 14] {
                layer.attached = false;
            }
        }
        Ok(())
    }

    /// 整个副本退出和死亡还要注销派生指令及变身属性，不能把形态带到下一次复活。
    pub(in crate::jobs) fn clear(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        chaser: &mut Chasers,
    ) -> Result<()> {
        let transformed = self.start.is_some() || active(r) || self.returning.is_some();
        self.leave_room(r, fx, chaser)?;
        if self.start.take().is_some() || active(r) {
            restore(r, chaser);
        }
        if transformed {
            fx.frame_afterimages = None;
        }
        if let Some(t) = &self.loaded {
            for handle in t.commands {
                r.checker.commands[handle].enabled = false;
                r.checker.commands[handle].reset_match();
            }
        }
        Ok(())
    }
}
