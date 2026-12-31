//! 75C250、761B00、76A3DE、7729F3。干涸之泉和泯灭神击。原状态表与动作见 docs/pvf-script/monk-awakening.md。
use crate::character::movement_control::RateSource;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::{GetDirection, GetState, IsMyControlObject, getJob};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::super::PriestState;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_availability::{
            BasicCommand, SkillAvailabilityAccess, SkillAvailabilityContext, SkillAvailabilityState,
        },
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CharacterState, JobState, PauseKind},
    },
    jobs::{
        basic,
        common::CountedGauge,
        player::{PlayerCharacter, PlayerEffects},
    },
    passive_object::ObjectWorld,
    skill::{CoolTimeRequest, SkillCollection, SkillModifierChain, SkillOwner, SkillType},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

mod visual;
use visual::Visual;

const DRY_OUT: i32 = 87;
pub(in crate::jobs) const PUNCH: i32 = 90;
// 77A9F8 从 DE3C08 复制的技能号和模式。-1 只参与使用通知、MP及冷却，不开放独立输入。
const TARGETS: [(i32, i32); 14] = [
    (8, 2),
    (30, 2),
    (31, 0),
    (33, -1),
    (37, 2),
    (56, -1),
    (57, -1),
    (58, -1),
    (61, 2),
    (63, -1),
    (75, 0),
    (76, 0),
    (77, 0),
    (78, 0),
];
// 77AA4E 从 DE3C78 复制的是状态号，先按职业反序列化。
const SOURCES: [i32; 12] = [25, 31, 32, 33, 34, 28, 29, 30, 42, 43, 44, 45];

/// 77B770 只在神击近战的十二种来源状态取消，俯冲、摆动及觉醒不在表中。
fn source(current: CharacterState) -> bool {
    current.job::<PriestState>().is_some_and(|state| {
        SOURCES
            .into_iter()
            .any(|raw| PriestState::from_native(raw) == Some(state))
    })
}

/// 75C340、75C357 的 +333C 表示武器在手，可用性快照 priest_13 表示武器离手。
fn target(mode: i32, placed: bool) -> bool {
    match mode {
        0 => placed,
        1 => !placed,
        2 => true,
        _ => false,
    }
}

/// 75C370、75CB4B。泯灭神击第四击前允许普攻和原发动键，同帧最终许可由 prepare 核对冷却。
pub(in crate::jobs) fn dryout_available(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    if s.state == state() && matches!(s.first_state_argument, Some(0..=3)) {
        access.set_basic_enabled(BasicCommand::Attack, true)?;
        access.set_optional_skill_enabled(PUNCH, true)?;
    }
    if source(s.state) && access.skill_level(DRY_OUT)? > 0 {
        for (id, mode) in TARGETS {
            if target(mode, s.priest_13) && direct_state(id) != s.state.job::<PriestState>() {
                access.set_optional_skill_enabled(id, true)?;
            }
        }
    }
    Ok(())
}

/// 757010、77B770 用包含装备与临时加级的实际等级和当前冷却时钟。
fn ready(skills: &SkillCollection, now: i32) -> bool {
    GetSkill(skills, DRY_OUT).is_some_and(|s| s.level > 0 && !s.isInCoolTime(now))
}

/// 767D57、768004、7684BB 等在 56B360 前排除同一状态。派生技能不走此直接发动入口。
pub(in crate::jobs) fn can_cancel(
    control: &CommonActionControl,
    input: &PlayerSkillControl<'_, PlayerSkillEnvironment>,
    id: i32,
) -> bool {
    if !control.controlling
        || control.pause_kind == PauseKind::Full
        || !source(control.state)
        || !ready(input.skills, input.environment.now_ms)
        || !GetSkill(input.skills, id).is_some_and(|s| s.IsCommandEnable() && s.level > 0)
    {
        return false;
    }
    direct_state(id).is_some_and(|next| control.state.job::<PriestState>() != Some(next))
}

/// 767D57…769EDB 每个独立目标的职业状态，保留本动作自己的普通接续输入。
fn direct_state(id: i32) -> Option<PriestState> {
    Some(match id {
        8 => PriestState::Smasher,
        30 => PriestState::HolyCounter,
        31 => PriestState::GorgeousCombination,
        37 => PriestState::HurricaneOfJudgement,
        61 => PriestState::LuckyStraight,
        75 => PriestState::HeavenlyCombination,
        76 => PriestState::DivineCrush,
        77 => PriestState::Sidewind,
        78 => PriestState::MachineGunJab,
        _ => return None,
    })
}

/// 76A464、76A63A 的 05 原职业状态。
pub(in crate::jobs) fn state() -> CharacterState {
    CharacterState::for_job(PriestState::BigBangPunch)
}

impl PlayerCharacter {
    /// 757320…757378 第一槽使用当前实际冷却为期限。剩余毫秒取负后独立控制图标和亮框。
    pub(in crate::jobs) fn dryout_gauge(&self) -> Option<CountedGauge> {
        let env = &self.skill_environment;
        if getJob(env) != 4 {
            return None;
        }
        let s = GetSkill(&self.runtime.skills, DRY_OUT)?;
        if s.level <= 0 {
            return None;
        }
        let mut modifier = &env.modifier;
        let mut owner = SkillOwner {
            skill_mp_multiplier: env.skill_mp_multiplier,
            weapon_multipliers: env.weapon_multipliers,
            cool_time_multiplier: env.cool_time_multiplier,
            modifier: &mut modifier,
        };
        let elapsed = s.remaining_cool_time(self.runtime.resources.now_ms);
        Some(CountedGauge {
            slot: 0,
            icon: 0x18,
            elapsed,
            duration: s.cool_time(-1, Some(&mut owner)).ok()?,
            stock: -1,
            highlight_ms: elapsed.wrapping_neg(),
            fade: true,
            red: false,
        })
    }
}

#[derive(Default)]
pub(in crate::jobs) struct Awakening {
    last: Option<i32>,
    punch: Option<BigBangPunch>,
}

impl Awakening {
    /// 仅在已装入觉醒技能时预载动作，详情重发不重复登记附层。
    pub(in crate::jobs) fn load(
        actor: &mut Option<Self>,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if ![DRY_OUT, PUNCH]
            .iter()
            .any(|id| r.skills.skills.contains_key(id))
        {
            return Ok(());
        }
        let this = actor.get_or_insert_with(Self::default);
        if this.punch.is_none() && r.skills.skills.contains_key(&PUNCH) {
            this.punch = Some(BigBangPunch::load(a, r, fx)?);
        }
        Ok(())
    }

    /// 75CC09、75C310 按实时冷却和上次收到的技能开门。一次性 MP 优惠用于快捷栏与 4EE9E0 的两次求值。
    pub(in crate::jobs) fn prepare(
        &self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        env.cancel_mp = None;
        if !IsMyControlObject(r) || !source(GetState(&r.action)) {
            return Ok(());
        }
        let available = ready(&r.skills, r.resources.now_ms) && !r.hp.dead;
        if available {
            let s = &r.skills.skills[&DRY_OUT];
            let reduction = GetLevelData(s, 0, s.level, Some(&mut env.modifier));
            env.cancel_mp = Some((&TARGETS, reduction));
        }
        let mut access = SkillAvailabilityContext {
            skills: &mut r.skills,
            entries: &r.skill_input.entries,
            checker: &mut r.checker,
            bindings: &mut r.bindings,
            modifier: None,
        };
        for (id, mode) in TARGETS {
            if mode < 0 || direct_state(id) == GetState(&r.action).job::<PriestState>() {
                continue;
            }
            let enabled =
                available && self.last != Some(id) && target(mode, !r.resources.motions.isCarryWeapon());
            access.set_optional_skill_enabled(id, enabled)?;
        }
        Ok(())
    }

    /// 75C250 接收 19 后、05 之前保存旧帧。取消的被动只启动一次冷却，不另发使用通知。
    pub(in crate::jobs) fn used(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        id: i32,
        kind: SkillType,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if !ready(&r.skills, now) || !TARGETS.iter().any(|&(target, _)| target == id) {
            return Ok(());
        }
        self.last = Some(id);
        if source(GetState(&r.action)) {
            fx.body.begin_cancel(r, kind);
            r.skills.start_cool_time(
                DRY_OUT,
                CoolTimeRequest {
                    level: r.skills.skills[&DRY_OUT].level,
                    multiplier: 1.,
                    duration_override_ms: None,
                    now_ms: now,
                },
                Some(&mut env.owner()),
            )?;
            env.cancel_mp = None;
        }
        Ok(())
    }

    /// 76A3DE…76A690 只在控制端检查按下沿；阶段切换不扣 MP 和材料，也不重开技能冷却。
    pub(in crate::jobs) fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        attack: bool,
        placed: bool,
    ) -> Result<bool> {
        let Some(p) = &mut self.punch else {
            return Ok(false);
        };
        if !control.controlling || control.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if matches!(
            control.state,
            CharacterState::Standing | CharacterState::Running
        ) && placed
        {
            return basic::request_skill(input, queue, PUNCH, state(), &[0]);
        }
        if control.state != state() {
            return Ok(false);
        }
        if p.phase < 4 && p.judgement.is_none() && (input.match_skill(PUNCH)?.is_some() || attack) {
            p.judgement = timing(p.phase, control.animation_frame);
            if p.judgement == Some(true) {
                p.show_success = true;
            }
        }
        if p.finished && !p.sent {
            p.sent = if p.phase == 4 {
                AddSetStatePacketActiveObject(queue, CharacterState::Standing, Vec::new(), 0, true)
            } else {
                AddSetStatePacketActiveObject(
                    queue,
                    state(),
                    vec![p.phase as i32 + 1, i32::from(p.judgement == Some(true))],
                    0,
                    true,
                )
            };
        }
        Ok(true)
    }

    /// 同帧先判定输入再挂 +3738 的成功提示，05 切换仍保留此独立时钟。
    pub(in crate::jobs) fn success(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if let Some(p) = &mut self.punch
            && std::mem::take(&mut p.show_success)
        {
            p.visual.success(r, fx, p.phase)?;
        }
        Ok(())
    }

    /// 764EEC、7656C5 仅本机玩家触发镜头，动作附层及地面破片也在实际远端创建。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        player: bool,
    ) -> Result<()> {
        if GetState(&r.action) != state() || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let p = self.punch.as_mut().context("missing BigBangPunch")?;
        let Some(motion) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        p.finished = motion.finished;
        p.visual.advance(
            r,
            fx,
            w,
            p.phase,
            p.enhanced,
            GetCurrentFrameIndex(&motion),
            player && IsMyControlObject(r),
        )
    }

    /// 76C399 按原阶段退层。动作结束、死亡和被抓打断均不能把成功记录带到下一次起手。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        next: CharacterState,
    ) {
        if GetState(&r.action) == state()
            && let Some(p) = &mut self.punch
        {
            p.visual.leave(fx, next != state());
            if next != state() {
                p.enhanced = [false; 4];
                p.show_success = false;
            }
        }
        if next == CharacterState::Dead {
            self.last = None;
        }
    }

    /// 75E798 进入地图清空上次的来源技能，保留现有冷却。
    pub(in crate::jobs) fn reset(&mut self, env: &mut PlayerSkillEnvironment) {
        self.last = None;
        env.cancel_mp = None;
    }

    /// 05 到达后先检查角色、来源与阶段，避免非法重播撤掉仍在显示的缓存附层。
    pub(in crate::jobs) fn accepts(&self, r: &CharacterRuntime, args: &[i32]) -> bool {
        let Some(p) = &self.punch else { return false };
        if GetSkillLevel(&r.skills, PUNCH) <= 0 || r.hp.dead {
            return false;
        }
        match args {
            [0] => {
                matches!(
                    GetState(&r.action),
                    CharacterState::Standing | CharacterState::Running
                ) && !r.resources.motions.isCarryWeapon()
            }
            [phase @ 1..=4, 0 | 1] => GetState(&r.action) == state() && (*phase as usize) == p.phase + 1,
            _ => false,
        }
    }

    /// 7729F3 共享本机与远端的阶段验收，重复或越段的 05 不会重启攻击历史。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.punch
            .as_mut()
            .context("missing BigBangPunch")?
            .enter(r, entry, modifier, fx, w)
    }
}

/// 76A504 两个边界均为包含。下界前的按下不锁存，下界至成功帧之前锁定本击失败。
fn timing(phase: usize, frame: i32) -> Option<bool> {
    let (start, success) = [(8, 10), (1, 3), (1, 2), (3, 4)][phase];
    (frame >= start).then_some(frame >= success)
}

/// 7730CC…773164 首三拳各取两列；末拳另有四次全部成功的第九列。
fn column(phase: usize, enhanced: [bool; 4]) -> i32 {
    if phase == 4 && enhanced.iter().all(|&b| b) {
        8
    } else {
        2 * (phase as i32 - 1) + i32::from(enhanced[phase - 1])
    }
}

struct BigBangPunch {
    attacks: [u32; 5],
    phase: usize,
    judgement: Option<bool>,
    enhanced: [bool; 4],
    show_success: bool,
    finished: bool,
    sent: bool,
    visual: Visual,
}

impl BigBangPunch {
    /// 772AF2 和 772B11 从同一阶段分别选择 CHR 的两张表。
    fn load(a: &Archive, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<Self> {
        let mut attacks = [0; 5];
        for (phase, slot) in attacks.iter_mut().enumerate() {
            r.resources
                .motions
                .load_extra(a, 59 + phase, r.resources.now_ms)?;
            *slot = r
                .resources
                .load_attack(a, AttackSelection::Extra(53 + phase))?
                .context("missing BigBangPunch attack")?;
        }
        Ok(Self {
            attacks,
            phase: 0,
            judgement: None,
            enhanced: [false; 4],
            show_success: false,
            finished: false,
            sent: false,
            visual: Visual::load(a, fx, r.resources.now_ms)?,
        })
    }

    /// 772A21…773197。只在第四击读取速度和减速度，动作速度与移动速率均从 +5AC 的来源 3 取得。
    fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let active = GetState(&r.action) == state();
        match entry.arguments.as_slice() {
            [0] if !active => {
                self.phase = 0;
                self.enhanced = [false; 4];
            }
            [phase @ 1..=4, bit @ 0..=1] if active && *phase as usize == self.phase + 1 => {
                self.phase = *phase as usize;
                self.enhanced[self.phase - 1] = *bit == 1;
            }
            _ => anyhow::bail!("invalid BigBangPunch transition"),
        }
        let s = GetSkill(&r.skills, PUNCH).context("missing BigBangPunch skill")?;
        ensure!(s.level > 0, "unlearned BigBangPunch");
        self.judgement = None;
        self.show_success = false;
        self.finished = false;
        self.sent = false;
        let phase = self.phase;
        let damage =
            (phase != 0).then(|| GetPower(s, column(phase, self.enhanced), Some(modifier)));
        let motion = (phase == 4).then(|| MovementAxisControl {
            parameters: MovementAxisParameters {
                acceleration: GetIntData(s, 1, Some(modifier)),
                diagonal_speed: GetIntData(s, 0, Some(modifier)),
                straight_speed: GetIntData(s, 0, Some(modifier)),
            },
            accept_direction_input: false,
            stop_at_zero_velocity: true,
        });
        basic::begin_motion(r, 59 + phase, self.attacks[phase])?;
        let stopped = MovementDirection::Stopped;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        if let Some(axis) = motion {
            r.movement.SetStaticMoveInfo(0, axis, &mut r.physics)?;
        }
        let dir = if phase == 4 {
            GetDirection(&r.resources)
        } else {
            stopped
        };
        basic::directions(r, [dir, stopped])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::JumpAttack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if let Some(value) = damage {
            SetCurrentAttackPower(&mut r.resources.motions.attack, value as f32);
            if phase == 4 {
                r.resources.play(if self.enhanced.iter().all(|&b| b) {
                    "BIGPUNCH_4SWING_GREAT"
                } else {
                    "BIGPUNCH_4SWING"
                });
            } else if self.enhanced[phase - 1] {
                r.resources.play("BIGPUNCH_SEFFECT");
            }
        }
        basic::finish_motion(r, entry)?;
        self.visual.enter(r, fx, w, phase)
    }
}

#[cfg(test)]
#[path = "awakening_test.rs"]
mod tests;
