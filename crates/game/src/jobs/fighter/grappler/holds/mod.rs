//! CNFighter 的连续抓取状态。命中只提交身份，由 05 进入下一段，15 独立创建冲击波。
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use crate::global::motion::{
    GetOppositeDirection, GetUniformVelocity, GetVelocity, SetVelocity, SetZVelocity,
    SetZVelocityByHeight,
};
use crate::global::object::{GetDirection, GetState, GetZPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::action_entry::ActionEntryEnvironment;
use crate::character::{
    actions::CommonCommandMatches,
    charge::{ChargeInput, ChargeTime},
    player_skill_environment::PlayerSkillEnvironment,
    runtime_resources::{ActionOutput, CharacterResources},
    skill_control::PlayerSkillControl,
    state::{JumpMode, JumpPhase},
};
use crate::passive_object::{EffectClip, SpikeClips, SpikeTrail};
use FighterState::*;
use std::collections::{BTreeMap, BTreeSet};

mod cannon;
mod group;
mod waves;

pub const BODY_OBJECT: u16 = 48028;
/// 试探命中前统一置 TRY。05 的首项须按职业状态解释，不能跨技能比较同号阶段。
const TRY: i32 = -1;
const ELBOW_START: i32 = 0;
pub(super) const ELBOW_HOLD: i32 = 1;
const ELBOW_STRIKE: i32 = 2;

pub(super) const LEG_HOLD: i32 = 0;
pub(super) const LEG_FREE: i32 = 1;

pub(super) const THROW_HOLD: i32 = 0;
const THROW_RELEASE: i32 = 1;

pub(super) const CYCLONE_HOLD: i32 = 0;
const CYCLONE_SPIN: i32 = 1;
pub(super) const CYCLONE_FINISH: i32 = 2;

pub(super) const TYPHOON_MOVE: i32 = 0;
pub(super) const TYPHOON_FIXED: i32 = 1;
const TYPHOON_FINISH: i32 = 2;

const SPIRE_JUMP: i32 = 0;
const SPIRE_LARIAT: i32 = 1;

const SPIKE_START: i32 = 0;
const SPIKE_DIVE: i32 = 1;
const SPIKE_SLIDE: i32 = 2;
const SPIKE_FINISH: i32 = 3;
use crate::jobs::constants::fighter::THROW;
use crate::jobs::constants::fighter::ELBOW;
use crate::jobs::constants::fighter::LEG;
pub(in crate::jobs) use crate::jobs::constants::fighter::SPIRE;
use crate::jobs::constants::fighter::TYPHOON;
use crate::jobs::constants::fighter::CYCLONE;
pub(in crate::jobs) use crate::jobs::constants::fighter::SPIKE;

/// 6DFC14…6DFC46 发送到 1A 的受体类别。
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(in crate::jobs) enum GrabKind {
    Grabbable = 0,
    Hittable = 1,
    Fixture = 2,
}

#[derive(Default)]
struct Run {
    skill: i32,
    phase: i32,
    armor: bool,
    duration: i32,
    released: Option<i32>,
    selected: Option<u32>,
    target: Option<u32>,
    impact: bool,
    struck: bool,
    spawned: bool,
    body_spawned: bool,
    back: bool,
    count: i32,
    category: u8,
    lift: bool,
    spire_scale: f32,
    spinning: bool,
    trail: SpikeTrail,
    victim: Option<([i32; 3], i32)>,
    direction: i32,
    victims: BTreeMap<u32, ([i32; 3], u8)>,
    /// 6DC200 查询的 +3830 只属于本次状态 58。离开后仍在场的爆炸不再命中直击列。
    spike_targets: Option<Arc<crate::passive_object::SpikeTargets>>,
    displacement: BTreeMap<u32, [i32; 2]>,
    contacts: BTreeSet<u32>,
}

pub(in crate::jobs) struct Holds {
    layers: usize,
    roll: std::ops::Range<usize>,
    spire_hit: EffectClip,
    spike: Box<SpikeClips>,
    attacks: BTreeMap<usize, u32>,
    objects: BTreeMap<u16, Arc<ObjectDefinition>>,
    impacts: Arc<crate::passive_object::ThrowClips>,
    run: Run,
    keys: ChargeInput,
    pub(in crate::jobs) release: Option<[i32; 3]>,
    thrown: Option<u32>,
    storm: Option<u32>,
    cannon: Option<cannon::Cannon>,
}

use crate::global::network::GetObjectId;

impl Holds {
    /// 6EE2C0、6EF394、6F0F35、6F4043 等入口使用 CHR 序号，武器动作层由公共装配器处理。
    pub(super) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        e: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for i in [12, 13, 14, 20, 21, 22, 23, 24, 25, 44, 45, 46]
            .into_iter()
            .chain(67..=77)
        {
            r.resources.motions.load_extra(a, i, now)?;
        }
        let mut attacks = BTreeMap::new();
        for i in [3, 4, 7, 8, 9, 15, 18, 34, 35, 36, 37, 45, 46] {
            attacks.insert(
                i,
                r.resources
                    .load_attack(a, AttackSelection::Extra(i))?
                    .context("missing fighter attack")?,
            );
        }
        let mut objects = BTreeMap::new();
        for index in [
            21003u16, 21008, 21012, 21016, 21017, 21033, 21034, 21038, 21039, 21040, BODY_OBJECT,
        ] {
            objects.insert(index, Arc::new(ObjectDefinition::load(a, index.into())?));
        }
        let layers = super::super::strikes::layers(
            a,
            e,
            &[
                "character/fighter/effect/animation/throwenemy/trygrab.ani",
                "character/fighter/effect/animation/holdup/hit1.ani",
                "character/fighter/effect/animation/holdup/hit2.ani",
                "character/fighter/effect/animation/holdup/hit3.ani",
                "character/fighter/effect/animation/legsuplexleg.ani",
                "character/fighter/effect/animation/legsuplexgrab.ani",
                "character/fighter/effect/animation/legsuplexroll.ani",
                "character/fighter/effect/animation/jumpsuplex/grab1.ani",
                "character/fighter/effect/animation/jumpsuplex/grab2.ani",
                "character/fighter/effect/animation/jumpsuplex/lariat1.ani",
                "character/fighter/effect/animation/jumpsuplex/lariat2.ani",
                "character/fighter/effect/animation/typhoon/trygrab.ani",
                "character/fighter/effect/animation/typhoon/finish1.ani",
                "character/fighter/effect/animation/typhoon/finish2.ani",
                "character/fighter/effect/animation/wildcannonspike/body_fire.ani",
            ],
            now,
            first,
        )?;
        for i in [8, 10] {
            e[first + layers + i].layer = 2;
        }
        // 6EEC77、6EECBD 创建两份循环 ANI，6E6478、6E6499 分别挂到主体前后。
        let under = super::super::strikes::layers(
            a,
            e,
            &[
                "character/fighter/effect/animation/jumpsuplex/rollunder.ani",
                "character/fighter/effect/animation/jumpsuplex/rollover.ani",
            ],
            now,
            first,
        )?;
        e[first + under].layer = -1;
        let body = &objects[&BODY_OBJECT];
        let impacts = Arc::new(crate::passive_object::ThrowClips::load(a, body)?);
        Ok(Self {
            layers,
            roll: under..under + 2,
            spire_hit: EffectClip::load(
                a,
                "character/fighter/effect/animation/jumpsuplex/hit.ani",
            )?,
            spike: SpikeClips::load(a)?,
            attacks,
            objects,
            impacts,
            run: Run::default(),
            keys: Default::default(),
            release: None,
            thrown: None,
            storm: None,
            cannon: None,
        })
    }

    /// 6E99D0 首次松开螺旋彗星落时锁存状态时间。6E9BAF 抛投再次输入不重复扣费。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
        commands: CommonCommandMatches,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if self.active() {
            let elapsed = ChargeTime::elapsed(res);
            if self.run.skill == SPIRE
                && self.run.phase == TRY
                && self.run.released.is_none()
                && !self.keys.held(input, held, res)
            {
                self.run.released = Some(elapsed);
            }
            if self.run.skill == THROW
                && self.run.phase == THROW_HOLD
                && (elapsed >= self.run.duration
                    || commands.skill
                    || commands.attack
                    || input.match_skill(THROW)?.is_some())
            {
                let [x, y] = res.input_directions;
                return Ok(AddSetStatePacketActiveObject(
                    queue,
                    c.state,
                    vec![THROW_RELEASE, x as i32, y as i32],
                    0,
                    true,
                ));
            }
            return Ok(false);
        }
        if c.state == CharacterState::Jump && c.jump_phase == JumpPhase::Airborne {
            if c.jump_attack_count == 0
                && res.motions.motion_snapshot().is_some()
                && basic::request_skill(
                    input,
                    queue,
                    SPIKE,
                    CharacterState::for_job(WildCannonSpike),
                    &[SPIKE_START],
                )?
            {
                return Ok(true);
            }
            return basic::request_skill(
                input,
                queue,
                LEG,
                CharacterState::for_job(TryLegSuplex),
                &[],
            );
        }
        let ground = matches!(c.state, CharacterState::Standing | CharacterState::Running)
            || c.state.job::<FighterState>() == Some(ShoulderTackle);
        if !ground
            && !matches!(
                c.state,
                CharacterState::NormalAttack | CharacterState::DashAttack
            )
            && c.state.job::<FighterState>() != Some(DashAfterDash)
        {
            return Ok(false);
        }
        for skill in [SPIRE, THROW, TYPHOON, CYCLONE] {
            if self.keys.matched(input, skill)?
                && basic::request_matched_skill(
                    input,
                    queue,
                    skill,
                    CharacterState::for_job(TryGrab),
                    &[skill],
                )?
            {
                return Ok(true);
            }
        }
        Ok(ground
            && basic::request_skill(input, queue, ELBOW, CharacterState::for_job(HoldUp), &[ELBOW_START])?)
    }

    /// 区分技能共用的试探状态和本职业独占的确认状态。
    pub(super) fn handles(s: CharacterState) -> bool {
        matches!(
            s.job::<FighterState>(),
            Some(
                ThrowEnemy
                    | HoldUp
                    | TryLegSuplex
                    | LegSuplex
                    | JumpSuplex
                    | JumpSuplexLariat
                    | Typhoon
                    | TyphoonFinish
                    | WildCannonSpike
                    | SuplexCyclone
            )
        )
    }

    /// 6EE2C0 使用技能索引区分状态 22。
    pub(super) fn handles_entry(s: CharacterState, args: &[i32]) -> bool {
        Self::handles(s)
            || s.job::<FighterState>() == Some(TryGrab)
                && matches!(args, [THROW | SPIRE | TYPHOON | CYCLONE])
    }

    /// 未进入状态时不得截获背摔或街霸的抓取。
    pub(in crate::jobs) fn active(&self) -> bool {
        self.run.skill != crate::skill::NO_SKILL
    }

    /// 6DFB9D 的末日风暴与 6E1732 的裂石破天直接查询 +310。
    pub(super) fn checks_hit_box(&self) -> bool {
        matches!(self.run.skill, TYPHOON | SPIKE)
    }

    /// 6E99D0 松键后锁存的时刻与发给对端的 05 参数相同。
    pub(in crate::jobs) fn spire_hold(
        &self,
        r: &CharacterRuntime,
    ) -> crate::character::charge::SkillHold {
        if self.run.skill == SPIRE && self.run.phase == TRY {
            crate::character::charge::SkillHold::active(
                self.run
                    .released
                    .unwrap_or_else(|| ChargeTime::elapsed(&r.resources)),
                self.run.duration,
            )
        } else {
            Default::default()
        }
    }

    /// 6DFB41 的单目标确认门。螺旋彗星落在时限内接受多个不同的目标。
    pub(in crate::jobs) fn trying(&self) -> bool {
        self.run.phase == TRY && self.run.selected.is_none()
            || self.run.skill == SPIKE && matches!(self.run.phase, SPIKE_DIVE | SPIKE_SLIDE)
    }

    /// 接收者只在本技能试探期间允许登记同一目标。
    pub(in crate::jobs) fn bind(&mut self, s: CharacterState, k: u32) -> bool {
        if self.run.phase != TRY
            || !matches!(
                (self.run.skill, s.job::<FighterState>()),
                (THROW, Some(ThrowEnemy))
                    | (LEG, Some(LegSuplex))
                    | (ELBOW, Some(HoldUp))
                    | (CYCLONE, Some(SuplexCyclone))
                    | (TYPHOON, Some(Typhoon))
            )
        {
            return false;
        }
        *self.run.selected.get_or_insert(k) == k
    }

    /// 6DFF4B、6E0142、6E1635 等从受击回调发起，状态四是霹雳肘击额外的条件。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &mut CharacterRuntime,
        id: [u16; 2],
        damage: bool,
        facing: MovementDirection,
        grabbable: bool,
        fixture: bool,
    ) {
        if !self.trying() {
            return;
        }
        let k = GetObjectId(id);
        let back = facing == GetDirection(&r.resources) && GetSkillLevel(&r.skills, crate::jobs::fighter::BACK_SUPLEX) > 0;
        let (state, args, priority) = match self.run.skill {
            THROW if grabbable => (ThrowEnemy, vec![THROW_HOLD, k as i32], 4),
            LEG => (
                LegSuplex,
                vec![if grabbable { LEG_HOLD } else { LEG_FREE }, id[0].into(), id[1].into()],
                4,
            ),
            ELBOW if damage && grabbable => (HoldUp, vec![ELBOW_HOLD, k as i32], 1),
            CYCLONE => (
                SuplexCyclone,
                vec![if grabbable { CYCLONE_HOLD } else { CYCLONE_FINISH }, k as i32, i32::from(back)],
                4,
            ),
            TYPHOON => (Typhoon, vec![if fixture { TYPHOON_FIXED } else { TYPHOON_MOVE }, k as i32], 4),
            _ => return,
        };
        if !IsMyControlObject(r)
            || (r.queue.pending.is_none()
                && AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::for_job(state),
                    args,
                    priority,
                    true,
                ))
        {
            self.run.selected = Some(k);
            self.run.category = if fixture { 2 } else { u8::from(!grabbable) };
        }
    }

    /// 仅接受来自同一次试探的组合身份。无目标的后续小段必须按原状态次序衔接。
    pub(super) fn accepts(&self, r: &CharacterRuntime, q: &StateRequest) -> bool {
        let t = &self.run;
        let k = |v: i32| t.phase == TRY && t.selected == Some(v as u32);
        let id = match (q.state.job::<FighterState>(), q.arguments.as_slice()) {
            (Some(TryGrab), &[id @ (THROW | SPIRE | TYPHOON | CYCLONE)]) => id,
            (Some(TryLegSuplex), []) => LEG,
            (Some(HoldUp), [ELBOW_START]) => ELBOW,
            (Some(WildCannonSpike), [SPIKE_START]) if !self.active() => SPIKE,
            (Some(ThrowEnemy), &[THROW_HOLD, v]) if t.skill == THROW && k(v) => THROW,
            (Some(ThrowEnemy), [THROW_RELEASE, 0 | 1 | 4, 2..=4]) if t.skill == THROW && t.phase == THROW_HOLD => THROW,
            (Some(HoldUp), &[ELBOW_HOLD, v]) if t.skill == ELBOW && k(v) => ELBOW,
            (Some(HoldUp), [ELBOW_STRIKE]) if t.skill == ELBOW && t.phase == ELBOW_HOLD => ELBOW,
            (Some(LegSuplex), &[LEG_HOLD | LEG_FREE, n, u])
                if t.skill == LEG
                    && matches!(
                        (u16::try_from(n), u16::try_from(u)),
                        (Ok(net), Ok(id)) if k(GetObjectId([net, id]) as i32)
                    ) =>
            {
                LEG
            }
            (Some(SuplexCyclone), &[CYCLONE_HOLD | CYCLONE_FINISH, v, 0 | 1]) if t.skill == CYCLONE && k(v) => CYCLONE,
            (Some(SuplexCyclone), [CYCLONE_SPIN])
                if t.skill == CYCLONE && (t.phase == CYCLONE_HOLD || t.phase == CYCLONE_SPIN && t.impact) =>
            {
                CYCLONE
            }
            (Some(SuplexCyclone), [CYCLONE_FINISH]) if t.skill == CYCLONE && t.phase == CYCLONE_SPIN => CYCLONE,
            (Some(Typhoon), &[TYPHOON_MOVE | TYPHOON_FIXED, v]) if t.skill == TYPHOON && k(v) => TYPHOON,
            (Some(TyphoonFinish), []) if t.skill == TYPHOON && matches!(t.phase, TYPHOON_MOVE | TYPHOON_FIXED) => {
                TYPHOON
            }
            (Some(JumpSuplex), &[v])
                if t.skill == SPIRE && t.phase == TRY && (-1..=t.duration).contains(&v) =>
            {
                SPIRE
            }
            (Some(JumpSuplexLariat), []) if t.skill == SPIRE && t.phase == TRY => SPIRE,
            (Some(WildCannonSpike), &[v])
                if t.skill == SPIKE && matches!((t.phase, v), (TRY, SPIKE_DIVE) | (SPIKE_DIVE, SPIKE_SLIDE | SPIKE_FINISH) | (SPIKE_SLIDE, SPIKE_FINISH)) =>
            {
                SPIKE
            }
            _ => return false,
        };
        GetSkillLevel(&r.skills, id) > 0
    }
}

impl Holds {
    /// 6EE2C0、6F0F35、6F4043 选择身体和攻击槽；试探期只在开始时采样霸体。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let state = e.state.job::<FighterState>().context("fighter grab")?;
        let a = e.arguments.as_slice();
        let running = GetState(&r.action) == CharacterState::Running;
        let (id, phase, motion, atk, layer, rates) = match state {
            TryGrab => match a[0] {
                THROW => (THROW, TRY, 44, Some(3), 0..1, [1, 3]),
                SPIRE => (SPIRE, TRY, 12, Some(3), 7..9, [1, 3]),
                TYPHOON => (TYPHOON, TRY, 23, Some(3), 11..12, [1, 3]),
                CYCLONE => (CYCLONE, TRY, 74, Some(3), 0..0, [1, 3]),
                _ => anyhow::bail!("invalid TryGrab"),
            },
            TryLegSuplex => (LEG, TRY, 20, Some(3), 4..5, [3, 3]),
            LegSuplex => (
                LEG,
                a[0],
                21 + a[0] as usize,
                Some(if a[0] == LEG_HOLD { 4 } else { 18 }),
                if a[0] == LEG_HOLD { 5..7 } else { 5..6 },
                [3, 3],
            ),
            ThrowEnemy => (THROW, a[0], 45 + a[0] as usize, None, 0..0, [3, 3]),
            HoldUp => {
                let n = a[0] as usize;
                (
                    ELBOW,
                    if a[0] == ELBOW_START { TRY } else { a[0] },
                    67 + n,
                    [Some(34), None, Some(35)][n],
                    n + 1..n + 2,
                    [2; 2],
                )
            }
            JumpSuplex => (SPIRE, SPIRE_JUMP, 13, Some(8), 0..0, [1, 3]),
            JumpSuplexLariat => (SPIRE, SPIRE_LARIAT, 14, Some(9), 9..11, [3, 3]),
            Typhoon => (TYPHOON, a[0], 24, None, 0..0, [3; 2]),
            TyphoonFinish => (TYPHOON, TYPHOON_FINISH, 25, None, 12..13, [3; 2]),
            SuplexCyclone => (
                CYCLONE,
                a[0],
                75 + a[0] as usize,
                [None, Some(45), Some(46)][a[0] as usize],
                0..0,
                [3; 2],
            ),
            WildCannonSpike => (
                SPIKE,
                if a[0] == SPIKE_START { TRY } else { a[0] },
                70 + a[0] as usize,
                match a[0] {
                    SPIKE_START => Some(36),
                    SPIKE_SLIDE => Some(37),
                    _ => None,
                },
                if a[0] == SPIKE_START { 14..15 } else { 0..0 },
                if a[0] == SPIKE_FINISH { [0; 2] } else { [3; 2] },
            ),
            _ => anyhow::bail!("invalid fighter hold"),
        };
        if phase == TRY {
            self.run = Run {
                skill: id,
                phase,
                spike_targets: (id == SPIKE).then(Default::default),
                ..Default::default()
            };
            self.release = None;
        }
        if state == JumpSuplex {
            self.run.spire_scale = self.spire_scale(w);
        }
        if state == TyphoonFinish
            && let Some(id) = self.storm
            && let Some(object) = w
                .instances
                .iter_mut()
                .find(|o| o.id == id && !o.dead && o.definition.index == 21017)
        {
            object.typhoon_rise(&mut w.outputs);
        }
        let t = &mut self.run;
        t.phase = phase;
        t.impact = false;
        t.struck = false;
        t.spawned = false;
        basic::begin_extra(r, motion, atk.map(|i| self.attacks[&i]))?;
        r.action.current_attack_skill = id;
        if state != TryLegSuplex {
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::directions(
                r,
                [
                    if state == TryGrab {
                        GetDirection(&r.resources)
                    } else {
                        MovementDirection::Stopped
                    },
                    MovementDirection::Stopped,
                ],
            )?;
        }
        r.movement
            .SetStaticSpeedInfo(rates, [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        if phase == TRY {
            t.duration = GetIntData(&r.skills.skills[&id], 0, Some(m));
            if running && state == TryGrab {
                grappler::slide(r, m, id, &mut t.duration)?;
            }
            t.armor = grappler::begin_try(r, m)?;
            match id {
                LEG => (),
                ELBOW => r.resources.play("FT_BREAKING_ELBOW"),
                TYPHOON => r.resources.play("FT_GO_TYPHOON"),
                SPIKE => {
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        0,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    SetZVelocity(&mut r.physics, 0.)?;
                }
                _ => r.resources.play("FT_HOLD"),
            }
        } else {
            let s = &r.skills.skills[&id];
            let mut fixed = None;
            match (id, phase) {
                (THROW, THROW_HOLD) => {
                    t.target = t.selected;
                    self.thrown = None;
                    t.duration = grappler::level(r, m, id, 3).context("ThrowEnemy duration")?;
                    r.resources.play("FT_ROPLING");
                }
                (THROW, THROW_RELEASE) => {
                    match a[1] {
                        0 => crate::global::motion::SetCurrentDirection(MovementDirection::Left, &r.movement, &mut r.resources.facing),
                        1 => crate::global::motion::SetCurrentDirection(MovementDirection::Right, &r.movement, &mut r.resources.facing),
                        _ => (),
                    }
                    t.direction = a[2];
                    let col = match a[2] {
                        2 => 3,
                        3 => 5,
                        _ => 1,
                    };
                    self.release = Some([
                        0,
                        GetIntData(s, col, Some(m)),
                        GetIntData(s, col + 1, Some(m)),
                    ]);
                }
                (ELBOW, ELBOW_HOLD) => {
                    t.target = t.selected;
                    // 6DDC87..6DDCB3 释放的两个参数来自技能 87 的静态列，命中和中断都要使用。
                    self.release = Some([0, GetIntData(s, 0, Some(m)), GetIntData(s, 1, Some(m))]);
                }
                (ELBOW, ELBOW_STRIKE) => {
                    let percent = GetAttackBonusRate(s, 0, Some(m));
                    let power = grappler::power(r, m, percent, false, true, false) - 100;
                    SetCurrentAttackBonusRate(&mut r.resources.motions.attack, power);
                    t.duration = GetIntData(s, 2, Some(m));
                    r.resources.play("FT_BREAKING_ELBOW_FIN");
                }
                (LEG, _) => {
                    if phase == LEG_HOLD {
                        t.target = t.selected;
                        // 6DE85E..6DE894 状态四使用阶段一、受击类型一、水平零和浮空一百。
                        self.release = Some([1, 0, 100]);
                    }
                    fixed = Some(0);
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        0,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    SetZVelocity(&mut r.physics, 0.)?;
                    for tag in ["FT_GO_AIRSTEINER", "R_AIRSTEINER_ATK", "NECK_BREAK"] {
                        r.resources.play(tag);
                    }
                }
                (CYCLONE, _) => {
                    if a.len() == 3 {
                        t.back = a[2] == 1;
                        t.category = u8::from(phase == CYCLONE_FINISH);
                        if phase == CYCLONE_HOLD {
                            t.target = t.selected;
                        }
                    }
                    match phase {
                        CYCLONE_HOLD => r.resources.play("HOLD"),
                        CYCLONE_SPIN => {
                            t.count += 1;
                            fixed = Some(0);
                            for axis in 0..2 {
                                let speed = GetIntData(s, axis as i32 + 5, Some(m));
                                r.movement.SetStaticMoveInfo(
                                    axis,
                                    crate::character::movement_control::MovementAxisControl {
                                        parameters:
                                            crate::character::movement::MovementAxisParameters {
                                                straight_speed: speed,
                                                diagonal_speed: speed,
                                                acceleration: 0,
                                            },
                                        accept_direction_input: true,
                                        stop_at_zero_velocity: false,
                                    },
                                    &mut r.physics,
                                )?;
                            }
                            r.resources.play("R_ASTORM_DROP");
                            if t.count == 1 {
                                r.resources.play("FT_SCYCLONE");
                            }
                        }
                        _ => {
                            fixed = Some(if t.target.is_some() { 2 } else { 4 });
                            t.lift = true;
                            r.action.SetZAccel(
                                GravityMode::Explicit,
                                0,
                                &mut r.physics,
                                &mut r.resources,
                            )?;
                            SetZVelocity(&mut r.physics, 0.)?;
                            r.resources.play("FT_SCYCLONE_FIN");
                        }
                    }
                }
                (TYPHOON, TYPHOON_MOVE | TYPHOON_FIXED) => {
                    t.duration = grappler::level(r, m, id, 7).context("Typhoon duration")?;
                    for axis in 0..2 {
                        let speed = if phase == TYPHOON_MOVE {
                            grappler::level(r, m, id, 5 + axis as i32).unwrap_or_default()
                        } else {
                            0
                        };
                        r.movement.SetStaticMoveInfo(
                            axis,
                            crate::character::movement_control::MovementAxisControl {
                                parameters: crate::character::movement::MovementAxisParameters {
                                    straight_speed: speed,
                                    diagonal_speed: speed,
                                    acceleration: 0,
                                },
                                accept_direction_input: phase == TYPHOON_MOVE,
                                stop_at_zero_velocity: false,
                            },
                            &mut r.physics,
                        )?;
                    }
                }
                (TYPHOON, TYPHOON_FINISH) => r.action.SetZAccel(
                    GravityMode::Explicit,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?,
                (SPIRE, SPIRE_JUMP) => {
                    t.released = Some(a[0]);
                    fixed = Some(2);
                    r.resources.play("FT_SPIRE");
                    r.resources.play("HOLD");
                }
                (SPIRE, SPIRE_LARIAT) => fixed = Some(0),
                (SPIKE, SPIKE_DIVE) => r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?,
                (SPIKE, SPIKE_SLIDE) => {
                    fixed = Some(2);
                    basic::decelerate(r, 0, GetIntData(s, 1, Some(m)), GetIntData(s, 2, Some(m)))?;
                    basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
                }
                _ => (),
            }
            if let Some(col) = fixed {
                let base = GetPower(&r.skills.skills[&id], col, Some(m));
                let power = grappler::power(r, m, base, id == SPIRE && phase == SPIRE_JUMP, true, t.back) as f32;
                SetCurrentAttackPower(&mut r.resources.motions.attack, power);
            }
        }
        basic::finish_motion(r, e)?;
        match (id, phase) {
            (SPIKE, SPIKE_DIVE) => t.trail.begin(&self.spike, r, w)?,
            (SPIKE, SPIKE_SLIDE) => t.trail.slide(r),
            _ => (),
        }
        if !layer.is_empty() {
            fx.attach_melee_range(
                r,
                1.,
                [0; 2],
                self.layers + layer.start..self.layers + layer.end,
            )?;
        }
        if id == ELBOW && phase == ELBOW_STRIKE {
            t.duration += GetFrameStartTime(
                GetCurrentAnimation(&r.resources.motions)
                    .context("HoldUpHit motion")?
                    .1,
                i32::MAX,
            );
        }
        Ok(())
    }

    /// 同一抓取的连续段不释放受体。跨技能、死亡和普通受击没有这种继承。
    pub(super) fn continues(&self, next: CharacterState) -> bool {
        matches!(
            (self.run.skill, next.job::<FighterState>()),
            (THROW, Some(ThrowEnemy))
                | (LEG, Some(LegSuplex))
                | (ELBOW, Some(HoldUp))
                | (TYPHOON, Some(Typhoon | TyphoonFinish))
                | (CYCLONE, Some(SuplexCyclone))
                | (SPIRE, Some(JumpSuplex | JumpSuplexLariat))
                | (SPIKE, Some(WildCannonSpike))
        )
    }

    /// 6ED0AB、6ED2B8 在试探失败或退出抓住小段时调用 +750。成功绑定不提前开始冷却。
    pub(in crate::jobs) fn throw_cooldown(
        &self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        next: CharacterState,
    ) -> Result<()> {
        if self.run.skill == THROW
            && (self.run.phase == THROW_HOLD
                || self.run.phase == TRY && next.job::<FighterState>() != Some(ThrowEnemy))
            && let Some(skill) = GetSkill(&r.skills, THROW).filter(|s| s.level > 0)
        {
            r.skills.start_cool_time(
                THROW,
                crate::skill::CoolTimeRequest::standard(skill.level, r.resources.now_ms),
                Some(&mut env.owner()),
            )?;
        }
        Ok(())
    }

    /// 试探的回避、蓝色霸体和空中重力必须随阶段撤销。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.run.phase == TRY {
            grappler::end_try(r, self.run.armor)?;
            self.run.armor = false;
        }
        if !self.continues(next) {
            // 6EDA34 只有退出状态 58 才清空列表，已转交给 21038 的图形由物件收尾。
            self.run.trail.release(r.resources.now_ms, 0);
            if self.run.spinning {
                // 6ED1D3 仅在滚动仍在场时撤销两个声组，正常落地后不再重复停止。
                self.stop_roll(r, fx, true)?;
            }
            if matches!(self.run.skill, LEG | TYPHOON | SPIKE | CYCLONE) {
                r.action.SetZAccel(
                    GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
            }
            if self.run.target.is_some() {
                self.release.get_or_insert([2, 0, 0]);
            }
            if self.run.skill == THROW {
                self.thrown = None;
            }
            self.run = Run::default();
        }
        Ok(())
    }

    /// 换房时连未落地的投掷目标一并注销。
    pub(super) fn reset(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        if self.active() {
            self.leave(r, CharacterState::Standing, fx)?;
        }
        self.release = None;
        self.thrown = None;
        self.storm = None;
        self.cannon = None;
        Ok(())
    }

    /// 6F55A6 终结时读取目标高度。无场景表的角色对战沿用接触时的身体资料。
    pub(in crate::jobs) fn observe_body(&mut self, id: [u16; 2], p: [i32; 3], height: i32) {
        if matches!(self.run.skill, CYCLONE | THROW) && self.run.selected == Some(GetObjectId(id)) {
            self.run.victim = Some((p, height));
        }
    }

    /// 6F5621..6F5676 只由控制者经 4A6770 选择可通行落点，移动参数交给角色同步。
    pub(in crate::jobs) fn lift(
        &mut self,
        r: &mut CharacterRuntime,
        w: &ObjectWorld,
        map: Option<&crate::world::CNRDMap>,
    ) {
        let t = &mut self.run;
        if !std::mem::take(&mut t.lift) || !IsMyControlObject(r) {
            return;
        }
        let Some(k) = t.selected else {
            return;
        };
        let scene = w.snapshot();
        let body = scene
            .iter()
            .find(|c| c.network == Some(Grab::target_identity(k as i32)) && c.alive && c.hp != Some(0))
            .and_then(|c| w.target_body_height(c.key).map(|h| (c.position, h)))
            .or(t.victim);
        let Some(([x, y, z], height)) = body else {
            return;
        };
        let pos = [
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                -20
            } else {
                20
            },
            y + 1,
            (z + height - 20).max(10),
        ];
        let dest = map.map_or(pos, |map| {
            let mut foot = r.collision_footprint();
            foot.position = pos;
            crate::global::motion::MoveToNearMovablePos(map, foot, r.floating_height, r.position(), 200)
        });
        for (axis, v) in r.physics.axes.iter_mut().zip(dest) {
            axis.position = v as f32;
        }
    }

    /// 6DE133 按纵向输入生成状态四的第三项，下抛使用三。
    pub(in crate::jobs) fn release_mode(&self) -> i32 {
        if self.run.skill == THROW && self.run.direction == 3 {
            3
        } else {
            1
        }
    }

    /// 绑定期与试探命中、投出后等待落地的身份分开。
    pub(super) fn target(&self) -> Option<u32> {
        self.run.target
    }

    /// 目标离场时放弃后续直击与保护。
    pub(super) fn lost(&mut self, k: u32) -> bool {
        if self.thrown == Some(k) {
            self.thrown = None;
        }
        if self.run.target != Some(k) {
            return false;
        }
        self.run.target = None;
        self.run.selected = None;
        true
    }

    /// 5CE3D6、5CBCF8、5CE6F7 在身体动作的帧边界更新附着点。
    pub(super) fn offset(&self, frame: i32, height: i32) -> [i32; 3] {
        match (self.run.skill, self.run.phase, frame) {
            (THROW, THROW_HOLD, _) => [60, -1, (65 - height).max(0)],
            (THROW, THROW_RELEASE, _) => {
                let z = (93 - height / 2).max(40);
                if self.run.direction == 3 {
                    [90, 1, z - 40]
                } else {
                    [40, 1, z - 10]
                }
            }
            (ELBOW, ELBOW_HOLD, 0) => [0; 3],
            (ELBOW, ELBOW_HOLD, _) => [60, 0, 25],
            (ELBOW, ELBOW_STRIKE, _) => [61, 0, 25],
            (LEG, _, 1) => [height + 10, -1, 0],
            (LEG, _, 2) => [0, -1, height + 50],
            (LEG, _, 3..) => [-20 - height, -1, 30],
            _ => [0; 3],
        }
    }

    /// 玩家和怪物共用帧位置；角色死亡后立即解除。
    pub(super) fn follow(&self, r: &CharacterRuntime, k: u32, height: i32) -> Option<[i32; 3]> {
        if r.hp.dead || self.target() != Some(k) {
            return None;
        }
        Some(point(
            r,
            self.offset(r.resources.motions.motion_snapshot()?.frame, height),
        ))
    }

    /// 5CE716、5CE743、5CE76D 的单精度角度由受体动作消费。
    pub(super) fn pose(&self, r: &CharacterRuntime, h: i32) -> Option<GrabPose> {
        let frame = r.resources.motions.motion_snapshot()?.frame;
        let rotation = match (self.run.skill, frame) {
            (LEG, 1) => f32::from_bits(0xbfc8f5c3),
            (LEG, 2) => f32::from_bits(0x4048f5c3),
            (LEG, 3..) => f32::from_bits(0x3fc8f5c3),
            _ => 0.,
        };
        Some(GrabPose {
            rotation,
            down: false,
            landing: point(r, self.offset(frame, h)),
            release_facing: Some(GetOppositeDirection(GetDirection(&r.resources))),
            clear_status: None,
        })
    }

    /// 4FAF50 允许早于本地时钟的确认，但只核销当前直击一次。
    pub(super) fn strike(&mut self, k: u32, remote: bool) -> bool {
        let t = &mut self.run;
        if t.skill == SPIRE
            && t.phase == SPIRE_JUMP
            && (remote || t.impact)
            && t.victims.get(&k).is_some_and(|v| v.1 == 0)
        {
            return t.contacts.insert(k);
        }
        let direct = if matches!(t.skill, CYCLONE | ELBOW) {
            t.selected
        } else {
            t.target
        };
        if direct != Some(k)
            || t.struck
            || !t.impact && !remote
            || !matches!((t.skill, t.phase), (ELBOW, ELBOW_STRIKE) | (LEG, LEG_HOLD) | (CYCLONE, CYCLONE_SPIN | CYCLONE_FINISH))
        {
            return false;
        }
        t.struck = true;
        true
    }
}

impl Holds {
    /// 6E61EA 帧二用松键时刻在 2、3 列之间插值。满蓄时间不是额外的身体延迟。
    fn launch(r: &mut CharacterRuntime, m: &mut SkillModifierChain, elapsed: i32) -> Result<()> {
        let s = &r.skills.skills[&SPIRE];
        let mut stat = |col| GetIntData(s, col, Some(m));
        let min = stat(2);
        let max = stat(3);
        let mut speed = |col| {
            GetUniformVelocity(
                stat(col) as f32,
                stat(col + 1) as f32,
                elapsed - min,
                max - min)
        };
        SetZVelocity(&mut r.physics, speed(4) as f32)?;
        for axis in 0..2 {
            let v = speed(6 + axis as i32 * 2);
            r.movement.SetStaticMoveInfo(
                axis,
                crate::character::movement_control::MovementAxisControl {
                    parameters: crate::character::movement::MovementAxisParameters {
                        straight_speed: v,
                        diagonal_speed: v,
                        acceleration: 0,
                    },
                    accept_direction_input: true,
                    stop_at_zero_velocity: false,
                },
                &mut r.physics,
            )?;
        }
        r.resources
            .outputs
            .push(ActionOutput::StatusLoop("SPIRE_UP".into(), 18));
        Ok(())
    }

    /// 6E663D、6ED1DD 在触地或提前离开时只摘除这一对缓存，不撤销其他技能的附层。
    fn stop_roll(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        interrupted: bool,
    ) -> Result<()> {
        for index in self.roll.clone() {
            fx.melee_layer_mut(index)
                .context("JumpSuplex roll layer")?
                .attached = false;
        }
        if interrupted {
            r.resources.stop_sound_group(18);
        }
        r.resources.stop_sound_group(19);
        self.run.spinning = false;
        Ok(())
    }

    /// 6E6B96 等待实际落地。目标死亡和离场均不补发波。
    pub(in crate::jobs) fn landing(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        id: [u16; 2],
        pos: [i32; 3],
    ) -> Result<()> {
        if self.thrown == Some(GetObjectId(id))
            && self.run.skill == THROW
            && self.run.phase == THROW_RELEASE
            && !r.hp.dead
        {
            self.wave(r, m, w, 21003, Some(pos))?;
        }
        Ok(())
    }

    /// 6E4ACA、6E6B64、6E6D69、6E50E9 按动作帧分段；只有施放者能够请求新的 05 和 15。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let elapsed = ChargeTime::elapsed(&r.resources);
        let (id, phase) = (self.run.skill, self.run.phase);
        let mut done = body.finished;
        let mut next = None;
        let mut jump = None;
        let mut shock = None;
        let frame = GetCurrentFrameIndex(&body);
        let grounded = GetZPos(r) <= 0;
        if id == SPIKE && matches!(phase, SPIKE_DIVE | SPIKE_SLIDE) {
            self.run.trail.advance(&self.spike, r, w)?;
        }
        // 6E4CC9、6E56BA 在直击后解绑。判交在当前更新之后消费，下一次更新前不能再拉动受体。
        if matches!((id, phase), (ELBOW, ELBOW_STRIKE) | (CYCLONE, CYCLONE_FINISH)) && self.run.impact {
            self.run.target = None;
        }
        match (id, phase) {
            (SPIKE, TRY) => {
                done = false;
                if frame >= 1 && !self.run.impact {
                    self.run.impact = true;
                    let s = &r.skills.skills[&SPIKE];
                    let [speed, deceleration, vertical, gravity] =
                        [3, 6, 5, 6].map(|i| GetIntData(s, i, Some(m)));
                    basic::decelerate(r, 0, speed, deceleration)?;
                    basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
                    SetZVelocity(&mut r.physics, vertical as f32)?;
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        gravity,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                }
                if grounded {
                    next = Some((WildCannonSpike, vec![SPIKE_DIVE], 1));
                }
            }
            (SPIKE, SPIKE_DIVE) => {
                shock = Some(21034);
                if done {
                    next = Some((WildCannonSpike, vec![SPIKE_FINISH], 1));
                } else if !self.run.victims.is_empty() {
                    next = Some((WildCannonSpike, vec![SPIKE_SLIDE], 1));
                }
            }
            (SPIKE, SPIKE_SLIDE) if done => next = Some((WildCannonSpike, vec![SPIKE_FINISH], 1)),
            (SPIKE, SPIKE_FINISH) => shock = Some(21038),
            (ELBOW, TRY) => (),
            (ELBOW, ELBOW_HOLD) if done => next = Some((HoldUp, vec![ELBOW_STRIKE], 1)),
            (ELBOW, ELBOW_STRIKE) => {
                done = elapsed >= self.run.duration;
                if frame >= 2 && !self.run.impact {
                    shock = Some(21033);
                }
            }
            (THROW, THROW_HOLD) => {
                done = false;
                if elapsed >= self.run.duration {
                    let [x, y] = r.resources.input_directions;
                    next = Some((ThrowEnemy, vec![THROW_RELEASE, x as i32, y as i32], 0));
                }
            }
            (THROW, THROW_RELEASE) if frame >= 1 && !self.run.impact => {
                self.run.impact = true;
                if self.run.target.is_some() && IsMyControlObject(r) {
                    let launch = self
                        .follow(
                            r,
                            self.run.target.unwrap(),
                            self.run.victim.map_or(0, |v| v.1),
                        )
                        .context("missing throw victim")?;
                    self.wave(r, m, w, BODY_OBJECT, Some(launch))?;
                }
                let target = self.run.target.take();
                if self.release_mode() == 3 && !self.run.spawned {
                    self.thrown = target;
                }
            }
            (LEG, TRY) => {
                done = false;
                if grounded {
                    jump = Some(JumpPhase::Landing.arguments(JumpMode::Normal, 0));
                } else if elapsed >= self.run.duration {
                    jump = Some(JumpPhase::Airborne.arguments(JumpMode::Normal, 0));
                }
            }
            (LEG, LEG_HOLD | LEG_FREE) => {
                if phase == LEG_HOLD && frame >= 1 && self.run.count == 0 {
                    self.run.count = 1;
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        -2500,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    r.resources.play("SWING_LONG");
                }
                if !self.run.impact && (phase == LEG_HOLD && grounded || phase == LEG_FREE && frame >= 1) {
                    shock = Some(21016);
                    self.run.duration = elapsed + 50;
                    r.resources.play("SUPLEX_CRASH");
                    r.resources.play("FT_FIN_AIRSTEINER");
                }
                if phase == LEG_HOLD && self.run.impact && elapsed >= self.run.duration {
                    jump = Some(JumpPhase::Airborne.arguments(JumpMode::Normal, 250));
                }
                if phase == LEG_FREE && done {
                    jump = Some(JumpPhase::Airborne.arguments(JumpMode::Normal, 0));
                }
                done = false;
            }
            (CYCLONE, CYCLONE_HOLD) => {
                // 6E5109..6E5156 仅在第一次转到帧一时反转双方朝向。
                if frame >= 1 && !self.run.impact {
                    self.run.impact = true;
                    crate::global::motion::SetCurrentDirection(GetOppositeDirection(GetDirection(&r.resources)), &r.movement, &mut r.resources.facing);
                }
                if done {
                    next = Some((SuplexCyclone, vec![CYCLONE_SPIN], 4));
                }
            }
            (CYCLONE, CYCLONE_SPIN | CYCLONE_FINISH) => {
                // 6E5432 在起跳前读取高度。末帧的长延时不阻塞落地退出。
                if phase == CYCLONE_FINISH {
                    done |= grounded;
                }
                if frame >= 2 && !self.run.impact {
                    if phase == CYCLONE_FINISH {
                        let s = &r.skills.skills[&id];
                        let z = GetIntData(s, 3, Some(m));
                        let x = GetIntData(s, 4, Some(m));
                        r.action.SetZAccel(
                            GravityMode::Explicit,
                            -2500,
                            &mut r.physics,
                            &mut r.resources,
                        )?;
                        if let Some(v) = crate::physics::control::vertical_time_velocity(
                            r.physics.axes[2].acceleration,
                            z,
                        ) {
                            SetZVelocity(&mut r.physics, v)?;
                        }
                        crate::jobs::basic::skill_shake(r, w, id);
                        SetVelocity(
                            &mut r.physics,
                            0,
                            if GetDirection(&r.resources) == MovementDirection::Right {
                                -(x as f32)
                            } else {
                                x as f32
                            },
                        )?;
                    }
                    shock = Some(if phase == CYCLONE_SPIN { 21039 } else { 21040 });
                }
                if done && phase == CYCLONE_SPIN {
                    let end = self.run.count >= GetIntData(&r.skills.skills[&id], 2, Some(m));
                    next = Some((SuplexCyclone, vec![if end { CYCLONE_FINISH } else { CYCLONE_SPIN }], 4));
                }
            }
            (TYPHOON, TYPHOON_MOVE | TYPHOON_FIXED) => {
                self.wave(r, m, w, 21017, None)?;
                done = false;
                if elapsed >= self.run.duration {
                    next = Some((TyphoonFinish, vec![], 0));
                }
            }
            (TYPHOON, TYPHOON_FINISH) => {
                if frame >= 7 && !self.run.impact {
                    self.run.impact = true;
                    if IsMyControlObject(r) {
                        self.finish_storm(r, m, w)?;
                    }
                }
                if frame >= 2 && self.run.count == 0 {
                    self.run.count = 1;
                    fx.attach_melee_range(r, 1., [0; 2], self.layers + 13..self.layers + 14)?;
                }
            }
            (SPIRE, TRY) => {
                done = elapsed >= self.run.duration;
                if done && self.run.victims.values().any(|v| v.1 == 0) {
                    next = Some((
                        JumpSuplex,
                        vec![self.run.released.unwrap_or(-1).min(self.run.duration)],
                        0,
                    ));
                } else if done && !self.run.victims.is_empty() {
                    next = Some((JumpSuplexLariat, vec![], 0));
                }
            }
            (_, TRY) => done = elapsed >= self.run.duration,
            (SPIRE, SPIRE_JUMP) => {
                if frame >= 2 && self.run.count == 0 {
                    Self::launch(
                        r,
                        m,
                        self.run
                            .released
                            .filter(|n| *n >= 0)
                            .unwrap_or(self.run.duration),
                    )?;
                    self.run.count = 1;
                } else if self.run.count == 1 && !self.run.impact {
                    // 6E63C1 在接近顶点时反转余速，下降期间按高度循环 4、5 帧。
                    if frame == 2 {
                        let vz = GetVelocity(&r.physics, 2);
                        if vz > 0. && vz <= 300. {
                            SetZVelocity(&mut r.physics, -vz)?;
                        }
                        if GetVelocity(&r.physics, 2) <= 0. {
                            r.resources.motions.seek_frame(3, r.resources.now_ms)?;
                            fx.attach_melee_range(
                                r,
                                self.run.spire_scale,
                                [0; 2],
                                self.roll.clone(),
                            )?;
                            r.resources.stop_sound_group(18);
                            r.resources
                                .outputs
                                .push(ActionOutput::StatusLoop("SPIRE_SPIN_LOOP".into(), 19));
                            self.run.spinning = true;
                        }
                    } else if frame == 6 && GetZPos(r) >= 100 {
                        // 6E64E6…6E650E 保留跨入第六帧的余时，不重启独立的旋转附层。
                        let (_, clock) = GetCurrentAnimation(&r.resources.motions)
                            .context("JumpSuplex motion")?;
                        let time = GetFrameStartTime(clock, 4) + clock.frame_elapsed_ms();
                        r.resources.motions.seek_elapsed(time, r.resources.now_ms)?;
                    }
                    if grounded && GetVelocity(&r.physics, 2) <= 0. {
                        self.run.duration = elapsed + 100;
                        shock = Some(21008);
                        w.outputs.push((
                            0,
                            r.position(),
                            GetDirection(&r.resources) == MovementDirection::Right,
                            crate::action::Command::Shake([10, 200]),
                        ));
                        self.stop_roll(r, fx, false)?;
                        r.resources.play("SPIRE_CRASH");
                    }
                } else if self.run.impact && self.run.count == 1 && elapsed >= self.run.duration {
                    // 6E68F9 使用距离而非速度，6E9B32 第二次触地才回站立。
                    SetZVelocityByHeight(&mut r.physics, 40)?;
                    r.resources.motions.seek_frame(7, r.resources.now_ms)?;
                    self.run.count = 2;
                }
                done = self.run.count == 2 && grounded && GetVelocity(&r.physics, 2) <= 0.;
            }
            _ => (),
        }
        if let Some(index) = shock {
            self.run.impact = true;
            self.wave(r, m, w, index, None)?;
        }
        if IsMyControlObject(r) {
            if let Some((state, args, priority)) = next {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::for_job(state),
                    args,
                    priority,
                    true,
                );
            } else if let Some(args) = jump {
                AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Jump, args, 0, true);
            } else if done {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        }
        Ok(())
    }
}
