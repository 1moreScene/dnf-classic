//! 76C701/761C7B 动作安装和推进，远端只执行已获确认的 05 阶段。
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::priest as skill_id;
use crate::global::attack::SetAttackInfoHitDelayRateDamager;
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttacknUpForce};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, GetXPos, IsMyControlObject};
use crate::global::skill::{GetIntData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;

/// 将已证实的相对名称同时编译为静态路径，缓存实例不泄漏动态字符串。
macro_rules! layers {
    ($(($name:literal,$layer:expr)),* $(,)?) => {&[$(($name,$layer,concat!("character/priest/effect/animation/",$name,".ani"))),*]};
}
pub(super) const LAYERS: &[(&str, i32, &str)] = layers![
    ("duckingstraight", 1),
    ("duckingupper", 1),
    ("holycounter", 1),
    ("gorgeouscombination/effect", 1),
    ("choppinghammer", 1),
    ("heavenlycombination/effect1", 1),
    ("heavenlycombination/effect2", 2),
    ("heavenlycombination/effect3", 3),
    ("sidewind/default", 1),
    ("sidewind/attack", 2),
    ("sidewind/second", 3),
    ("machinegunjab/jab", 1),
    ("machinegunjab/finish1", 1),
    ("machinegunjab/finish2", 2),
    ("machinegunjab/upper1", 1),
    ("machinegunjab/upper2", 2),
    ("hurricaneroll/area1", 5),
    ("hurricaneroll/area2", -5),
    ("hurricaneroll/area3", 0),
    ("hurricaneroll/area4", 0),
    ("hurricaneroll/hookstart", 1),
    ("hurricaneroll/hookloop", 1),
    ("hurricaneroll/hookeffect", 2),
    ("hurricaneroll/upper", 1),
];

/// 以 +4B0 的速度、加速度原值写轴；方向和倍率独立走 +4C4 与 +4BC。
fn axis(
    r: &mut CharacterRuntime,
    i: usize,
    speed: i32,
    acceleration: i32,
    steer: bool,
) -> Result<()> {
    r.movement.SetStaticMoveInfo(
        i,
        MovementAxisControl {
            parameters: MovementAxisParameters {
                straight_speed: speed,
                diagonal_speed: speed,
                acceleration,
            },
            accept_direction_input: steer,
            stop_at_zero_velocity: acceleration != 0,
        },
        &mut r.physics,
    )
}

/// 非手动反击、直拳和末段追加共用 SKL 速度列，朝向由实际状态进入时取得。
fn dash(r: &mut CharacterRuntime, m: &mut SkillModifierChain, id: i32, column: i32) -> Result<()> {
    let mut v = Values {
        skills: &r.skills,
        modifier: m,
    };
    axis(r, 0, v.data(id, column), v.data(id, column + 1), false)?;
    basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])
}

impl Monk {
    /// 75F3AC…75F4D6 每次命中重写站立受击参数。408620 严格判前方，408520 只量横距。
    pub(in crate::jobs) fn sidewind_contact(
        &self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        target_x: i32,
    ) {
        if self.skill != skill_id::SIDEWIND || GetState(&r.action).job::<State>() != Some(State::Sidewind) {
            return;
        }
        let x = GetXPos(r);
        let front = match GetDirection(&r.resources) {
            Direction::Right => target_x > x,
            Direction::Left => target_x < x,
            _ => false,
        };
        let distance = crate::global::math::Abs(x.wrapping_sub(target_x));
        let mut values = Values {
            skills: &r.skills,
            modifier,
        };
        r.resources.motions.attack.knuck_back = match self.phase {
            START if front && distance > values.data(skill_id::SIDEWIND, 0) => -1,
            SECOND if front && distance > values.data(skill_id::SIDEWIND, 2) => 1,
            SECOND if front && distance > values.data(skill_id::SIDEWIND, 1) => 2,
            _ => 0,
        };
    }

    /// 05 只带原参数，不传本机动作下标、伤害或连按次数。先验参数再撤旧附层。
    pub(in crate::jobs) fn decode(
        &self,
        r: &CharacterRuntime,
        state: CharacterState,
        args: &[i32],
        mut modifier: &SkillModifierChain,
    ) -> Option<(i32, i32)> {
        let job = state.job::<State>()?;
        let id = match (job, args) {
            (State::DuckingAttack, [id @ skill_id::DUCKING_STRAIGHT..=skill_id::DUCKING_UPPER]) => *id,
            (State::DuckingAttack, _) => return None,
            _ => *ACTIVE
                .iter()
                .find(|&&id| action(id, START).is_some_and(|v| v.0 == job))?,
        };
        if GetSkillLevel(&r.skills, id) <= 0 {
            return None;
        }
        let active = GetState(&r.action) == state && self.skill == id;
        let phase = match (id, args) {
            (skill_id::HOLY_COUNTER, [SECOND, COUNTER_AUTO | COUNTER_MANUAL]) if active && self.phase == START => SECOND,
            (skill_id::HURRICANE_ROLL
                | skill_id::SIDEWIND
                | skill_id::MACHINE_GUN_JAB, [p @ SECOND..=JAB_UPPER]) if active && self.phase + 1 == *p => *p,
            (skill_id::HURRICANE_ROLL, [START]) if active && self.phase == START => START,
            (skill_id::HOLY_COUNTER | skill_id::HURRICANE_ROLL | skill_id::SIDEWIND | skill_id::MACHINE_GUN_JAB, [START]) if !active => START,
            (skill_id::DUCKING_STRAIGHT..=skill_id::DUCKING_UPPER, [_])
                if matches!(
                    GetState(&r.action).job::<State>(),
                    Some(State::Ducking | State::Sway)
                ) =>
            {
                START
            }
            (skill_id::CHOPPING_HAMMER, [])
                if matches!(
                    GetState(&r.action).job::<State>(),
                    Some(State::Ducking | State::Sway)
                ) =>
            {
                START
            }
            (skill_id::DUCKING
                | skill_id::SWAY
                | skill_id::GORGEOUS_COMBINATION
                | skill_id::HEAVENLY_COMBINATION
                | skill_id::DIVINE_CRUSH, []) if !active => START,
            _ => return None,
        };
        // 75C3BE 和 75C839…75CB37。远端收到的攻击也只能访问已学精通，错误序列不能拆除当前阶段。
        if id != skill_id::HOLY_COUNTER && r.resources.motions.isCarryWeapon() {
            return None;
        }
        let requirement = match (id, phase, GetState(&r.action).job::<State>()) {
            (skill_id::HOLY_COUNTER, SECOND, _) if args.get(1) == Some(&COUNTER_MANUAL) => Some((skill_id::TECHNICAL_MASTERY, 1)),
            (skill_id::CHOPPING_HAMMER, _, Some(State::Ducking)) => Some((skill_id::TECHNICAL_MASTERY, 2)),
            (skill_id::DUCKING_STRAIGHT..=skill_id::DUCKING_UPPER, _, Some(State::Sway)) => Some((skill_id::TECHNICAL_MASTERY, id - skill_id::DUCKING_STRAIGHT + 3)),
            (skill_id::SIDEWIND, SECOND, _) => Some((skill_id::COMBINATION, 1)),
            (skill_id::MACHINE_GUN_JAB, JAB_UPPER, _) => Some((skill_id::COMBINATION, 2)),
            _ => None,
        };
        if let Some((passive, column)) = requirement {
            let s = GetSkill(&r.skills, passive)?;
            if s.level <= 0 || s.level < GetIntData(s, column, Some(&mut modifier)) {
                return None;
            }
        }
        action(id, phase)?;
        Some((id, phase))
    }

    /// 756CE0 与 76CD4F：两轴按各自距离和同一时长求匀减速，只有纵向采样方向。
    fn weave(&mut self, r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        let time = v.value(self.skill, 2);
        ensure!(time > 0, "invalid weave duration");
        self.end_ms = time + v.data(self.skill, 0);
        self.footstep.resetInstant(0);
        let distances = [v.value(self.skill, 0), v.value(self.skill, 1)];
        for (i, distance) in distances.into_iter().enumerate() {
            let acceleration = distance.wrapping_mul(-2_000_000) / time / time;
            axis(
                r,
                i,
                acceleration.wrapping_mul(time) / -1000,
                acceleration,
                false,
            )?;
        }
        let facing = GetDirection(&r.resources);
        let vertical = r.resources.input_directions[1];
        basic::directions(
            r,
            [
                if self.skill == skill_id::DUCKING {
                    facing
                } else {
                    GetOppositeDirection(facing)
                },
                vertical,
            ],
        )?;
        r.resources.play("R_PR_DDASH");
        r.resources
            .play(if self.skill == skill_id::DUCKING { "DDASH" } else { "SWAY" });
        Ok(())
    }

    /// 75AA30、76E9D2 等入口只改本次攻击副本，各段 ATK 分别安装。
    fn damage(&self, r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
        let id = self.skill;
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        let atk = &mut r.resources.motions.attack;
        let mut pct = match (id, self.phase) {
            (skill_id::HOLY_COUNTER, START) | (skill_id::DUCKING | skill_id::SWAY, _) => return Ok(()),
            (skill_id::GORGEOUS_COMBINATION | skill_id::HEAVENLY_COMBINATION, _) => v.percent(id, self.hit as i32),
            (skill_id::SIDEWIND, SECOND) => v.percent(skill_id::COMBINATION, 0),
            (skill_id::MACHINE_GUN_JAB, JAB_UPPER) => v.percent(skill_id::COMBINATION, 1),
            (skill_id::HURRICANE_ROLL | skill_id::MACHINE_GUN_JAB, p) => v.percent(id, p),
            _ => v.percent(id, 0),
        };
        if id == skill_id::HOLY_COUNTER && self.manual {
            pct = pct * v.value(skill_id::TECHNICAL_MASTERY, 2) / 100;
        }
        SetCurrentAttackBonusRate(atk, pct - 100);
        match id {
            skill_id::DUCKING_BODY_BLOW => {
                SetAttackInfoHitDelayRateDamager(atk, v.value(id, 1) as f32 * 0.001);
                let status = &mut atk.active_status[0];
                status.status = ActiveStatus::Stun as i32;
                status.probability = v.value(id, 2) as f32 * 0.1;
                status.level = v.value(id, 3);
                status.duration = v.value(id, 4);
            }
            skill_id::DUCKING_UPPER => SetCurrentAttacknUpForce(atk, v.value(id, 1)),
            skill_id::GORGEOUS_COMBINATION if self.hit == 2 => SetAttackInfoHitDelayRateDamager(atk, v.value(id, 4) as f32 * 0.001),
            skill_id::CHOPPING_HAMMER => SetCurrentAttacknUpForce(atk, v.value(id, 2)),
            _ => {}
        }
        Ok(())
    }

    /// 76FB8E、77282F 两处创建同一 5AC4A0 吸附实例，吸附中心与扫描中心分别设置。
    fn attraction(&mut self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        if self.skill == skill_id::HURRICANE_ROLL {
            let mut field = crate::global::motion::AttractToMe(v.value(skill_id::HURRICANE_ROLL, 3) / 2, [v.value(skill_id::HURRICANE_ROLL, 4); 2], v.data(skill_id::HURRICANE_ROLL, 1));
            field.offset = [self.sd.int("hrl attraction pos")?, 0];
            self.pull = Some(field);
        } else if self.skill == skill_id::MACHINE_GUN_JAB && v.learned(skill_id::TECHNICAL_MASTERY, 0) {
            let mut field = crate::global::motion::AttractToMe(
                v.value(skill_id::TECHNICAL_MASTERY, 3) / 2,
                [v.value(skill_id::TECHNICAL_MASTERY, 4), v.value(skill_id::TECHNICAL_MASTERY, 5)],
                v.data(skill_id::TECHNICAL_MASTERY, 6),
            );
            field.offset = [95, 0];
            self.pull = Some(field);
        }
        Ok(())
    }

    /// 只有进入职业状态时读取动作与攻击资料。连段在同个 CHR 动作内换 ATK，不重启身体时钟。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let (id, p) = self
            .decode(r, entry.state, &entry.arguments, m)
            .context("invalid infighter phase")?;
        let (_, motion, attack) = action(id, p).context("invalid infighter action")?;
        let now = r.resources.now_ms;
        if id == skill_id::CHOPPING_HAMMER {
            self.objects.landing = Default::default();
            self.objects.landing.power = Some(());
        }
        if id == skill_id::DIVINE_CRUSH {
            self.objects.crush_sent = false;
        }
        let again = id == skill_id::HURRICANE_ROLL && self.skill == skill_id::HURRICANE_ROLL && p == START;
        self.skill = id;
        self.phase = p;
        self.hit = if again { self.hit + 1 } else { 0 };
        self.emitted = false;
        self.manual = id == skill_id::HOLY_COUNTER && entry.arguments.get(1) == Some(&COUNTER_MANUAL);
        self.buffered = false;
        if !again {
            self.started = now;
        }
        if p == START && !again && matches!(id, skill_id::HURRICANE_ROLL | skill_id::MACHINE_GUN_JAB) {
            self.repeat.reset(now);
            self.attraction(r, m)?;
        }
        if p > START && id != skill_id::HURRICANE_ROLL {
            self.pull = None;
        }
        let wait = id == skill_id::HOLY_COUNTER && p == SECOND;
        basic::begin_extra(
            r,
            if wait { 18 } else { motion },
            attack.map(|i| self.attacks[&i]),
        )?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        let rate = if id == skill_id::GORGEOUS_COMBINATION {
            1. + v.value(id, 3) as f32 * 0.01
        } else {
            1.
        };
        r.movement.SetStaticSpeedInfo(
            [if matches!(id, skill_id::DUCKING | skill_id::SWAY) { 0 } else { 2 }; 2],
            [1000; 2],
            [rate; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [Direction::Stopped; 2])?;
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        match (id, p) {
            (skill_id::DUCKING | skill_id::SWAY, _) => self.weave(r, m)?,
            (skill_id::HOLY_COUNTER, START) => r.resources.play("PR_HC_PRAY"),
            (skill_id::HOLY_COUNTER, SECOND) => self.end_ms = self.sd.int("hc delay")?,
            (skill_id::DUCKING_STRAIGHT..=skill_id::DUCKING_UPPER | skill_id::CHOPPING_HAMMER, _) => {
                dash(r, m, id, 0)?;
                let (voice, sound) = match id {
                    skill_id::DUCKING_STRAIGHT => ("PR_DSTRAIGHT", "DSTRAIGHT"),
                    skill_id::DUCKING_BODY_BLOW => ("PR_DBODY", "DBBLOW"),
                    skill_id::DUCKING_UPPER => ("PR_DUPPER", "DUPPER"),
                    _ => ("PR_HAMMER", "C_HAMMER"),
                };
                r.resources.play(voice);
                r.resources.play(sound);
            }
            (skill_id::GORGEOUS_COMBINATION, START) => {
                r.resources.play("PR_COMB");
                r.resources.play("GC_012");
            }
            (skill_id::DIVINE_CRUSH, START) => {
                // 771108…771166 本体普通与低位两份倍率在发动时一次性写入。
                self.crush_bonus = (100 + v.data(skill_id::DIVINE_CRUSH, 0)).wrapping_mul(v.percent(skill_id::DIVINE_CRUSH, 0)) / 100 - 100;
                r.resources.play("HCOMBI_STRAIGHT");
            }
            (skill_id::HURRICANE_ROLL, START) => {
                let speed = v.data(id, 0);
                self.end_ms = v.value(skill_id::HURRICANE_ROLL, 2);
                if !again {
                    use crate::character::runtime_resources::ActionOutput;
                    r.resources
                        .outputs
                        .push(ActionOutput::StatusLoop("HR_HURRICANE_LOOP".into(), 18));
                    let diameter = v.value(skill_id::HURRICANE_ROLL, 3) as f32;
                    let x = self.sd.int("hrl attraction pos")?;
                    // 76FC80 保存各 ANI 的原始直径、相对图层和高度。4BA080 只覆盖第四个实例。
                    for (i, name) in [
                        "hurricaneroll/area1",
                        "hurricaneroll/area2",
                        "hurricaneroll/area3",
                        "hurricaneroll/area4",
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let e = &mut fx.animations[self.layers[name]];
                        e.ground = i >= 2;
                        let scale = diameter / if i < 2 { 380. } else { 364. };
                        PlayerEffects::start(
                            std::slice::from_mut(e),
                            r,
                            scale,
                            0,
                            [x, if i < 2 { -50 } else { 0 }],
                        )?;
                        if i == 3 {
                            e.animation.set_flip_type(3);
                        }
                    }
                }
                r.resources.play("R_HR_ATK");
                axis(r, 0, speed, 0, true)?;
            }
            (skill_id::MACHINE_GUN_JAB, START) => {
                self.jab = input::Jab::default();
                let max = v.data(skill_id::MACHINE_GUN_JAB, 1);
                let interval = v.data(skill_id::MACHINE_GUN_JAB, 3) * 1000 / r.resources.attributes.attack_speed.max(1);
                self.jab.attacks.setParameter(interval, max, false, false);
                r.resources.play("PR_MJAP");
            }
            _ => {}
        }
        self.damage(r, m)?;
        basic::finish_motion(r, entry)?;
        if matches!(motion, 20 | 48 | 49) {
            basic_attack::battle_aura(r, m, motion)?;
        }
        self.protect(r, m, true)?;
        match (id, p) {
            (skill_id::DUCKING_STRAIGHT, _) => self.attach(r, fx, "duckingstraight", [0; 2])?,
            (skill_id::DUCKING_UPPER, _) => self.attach(r, fx, "duckingupper", [0; 2])?,
            (skill_id::GORGEOUS_COMBINATION, _) => self.attach(r, fx, "gorgeouscombination/effect", [0; 2])?,
            (skill_id::CHOPPING_HAMMER, _) => self.attach(r, fx, "choppinghammer", [0; 2])?,
            (skill_id::HEAVENLY_COMBINATION, _) => {
                self.attach(r, fx, "heavenlycombination/effect1", [0; 2])?;
                self.attach(r, fx, "heavenlycombination/effect2", [0; 2])?;
                // 770F53 只展开 +3654。770FBB 将这一层挂在拳端，前两层仍用角色原点。
                let third = "heavenlycombination/effect3";
                fx.animations[self.layers[third]].animation.set_flip_type(3);
                self.attach(r, fx, third, [124, -59])?;
            }
            (skill_id::SIDEWIND, START) => {
                self.attach(r, fx, "sidewind/default", [0; 2])?;
                self.attach(r, fx, "sidewind/attack", [0; 2])?;
            }
            (skill_id::SIDEWIND, SECOND) => self.attach(r, fx, "sidewind/second", [0; 2])?,
            (skill_id::MACHINE_GUN_JAB, START) => self.attach(r, fx, "machinegunjab/jab", [0; 2])?,
            (skill_id::MACHINE_GUN_JAB, SECOND) => {
                self.attach(r, fx, "machinegunjab/finish1", [0; 2])?;
                self.attach(r, fx, "machinegunjab/finish2", [0; 2])?;
            }
            (skill_id::MACHINE_GUN_JAB, JAB_UPPER) => {
                self.attach(r, fx, "machinegunjab/upper1", [0; 2])?;
                self.attach(r, fx, "machinegunjab/upper2", [0; 2])?;
            }
            (skill_id::HURRICANE_ROLL, START) => {
                self.attach(
                    r,
                    fx,
                    if again {
                        "hurricaneroll/hookloop"
                    } else {
                        "hurricaneroll/hookstart"
                    },
                    [0; 2],
                )?;
                self.attach(r, fx, "hurricaneroll/hookeffect", [0; 2])?;
            }
            (skill_id::HURRICANE_ROLL, SECOND) => self.attach(r, fx, "hurricaneroll/upper", [0; 2])?,
            _ => {}
        }
        Ok(())
    }

    /// 763262 和 764845 的帧表切换命中历史，跨帧直接推进到当前实际段。
    fn combination(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        frame: i32,
    ) -> Result<()> {
        let (base, frames) = if self.skill == skill_id::GORGEOUS_COMBINATION {
            (15, [4, 9])
        } else {
            (30, [6, 12])
        };
        let hit = frames.iter().filter(|&&f| frame >= f).count();
        if hit <= self.hit {
            return Ok(());
        }
        self.hit = hit;
        r.resources
            .install_attack_info(Some(self.attacks[&(base + hit)]))?;
        r.resources.motions.hit_history.reset_for_attack();
        self.damage(r, m)?;
        self.protect(r, m, true)?;
        if self.skill == skill_id::GORGEOUS_COMBINATION {
            r.resources.play(if hit == 1 { "GC_012" } else { "GC_03" });
            if hit == 2 && IsMyControlObject(r) {
                use crate::character::skill_availability::SkillAvailabilityContext;
                let mut a = SkillAvailabilityContext {
                    skills: &mut r.skills,
                    entries: &r.skill_input.entries,
                    checker: &mut r.checker,
                    bindings: &mut r.bindings,
                    modifier: Some(m),
                };
                for (id, passive) in [(skill_id::DUCKING, skill_id::CANCEL_DUCKING), (skill_id::SWAY, skill_id::CANCEL_SWAY)] {
                    let enabled = a.skill_level(passive)? > 0;
                    a.set_optional_skill_enabled(id, enabled)?;
                }
            }
        }
        Ok(())
    }

    /// 761C7B 控制端与回放端用同一主体读帧；只有控制端发出后续请求与物件。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if GetState(&r.action).job::<State>() == Some(State::LuckyStraight) {
            return self.protect(r, m, false);
        }
        if self.skill == crate::skill::NO_SKILL || !handles(GetState(&r.action)) {
            return Ok(());
        }
        // 762830、7630B9、764A6F 均查询 +1E28。动作重入重置，受击停顿延后起点。
        let elapsed = r.resources.GetStateTimer();
        let Some(snap) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let frame = GetCurrentFrameIndex(&snap);
        let mut end = snap.finished;
        match (self.skill, self.phase) {
            (skill_id::DUCKING | skill_id::SWAY, _) => {
                // 756E28、76CE94 的 B2FA40 从零开始。762855、762B14 均经 +4F8(1) 取当前地形的小粒子。
                if self.footstep.isOnEvent(elapsed) {
                    let mut at = r.position();
                    at[1] += 7;
                    let path = r.resources.surface.landing_particle(false);
                    w.outputs.push((
                        0,
                        at,
                        GetDirection(&r.resources) == Direction::Left,
                        crate::action::Command::Particle(path.into(), [0; 3]),
                    ));
                }
                if !self.emitted {
                    self.emitted = true;
                    self.objects.weave(r, w, self.skill, fx)?;
                }
                end = elapsed >= self.end_ms;
            }
            // 76199A…761AB3 腹拳到第 2 帧在当时脚点创建独立图形，无需命中。
            (skill_id::DUCKING_BODY_BLOW, _) if frame >= 2 && !self.emitted => {
                self.emitted = true;
                w.effects.push(self.objects.body_blow.CreateDrawOnlyObject(
                    r.resources.now_ms,
                    r.position(),
                    GetDirection(&r.resources) == Direction::Right,
                )?);
            }
            (skill_id::GORGEOUS_COMBINATION | skill_id::HEAVENLY_COMBINATION, _) => self.combination(r, m, frame)?,
            (skill_id::HOLY_COUNTER, SECOND) if !self.emitted => {
                if elapsed >= self.end_ms {
                    self.emitted = true;
                    basic::select_extra_motion(r, 19)?;
                    dash(r, m, skill_id::HOLY_COUNTER, if self.manual { 4 } else { 0 })?;
                    self.attach(r, fx, "holycounter", [0; 2])?;
                    r.resources.play("PR_HC_ATK");
                    r.resources.play("H_COUNTER");
                }
                end = false;
            }
            (skill_id::DIVINE_CRUSH, _) if frame >= 2 && !self.emitted => {
                self.emitted = true;
                self.objects.crush(r, w, m)?;
            }
            (skill_id::MACHINE_GUN_JAB, START) => {
                if self.jab.attacks.isOnEvent(elapsed)
                    && self.jab.attacks.count() != self.jab.attacks.getEventMaxCount()
                {
                    r.resources.motions.hit_history.reset_for_attack();
                }
                end = false;
            }
            (skill_id::MACHINE_GUN_JAB, SECOND | JAB_UPPER) if frame >= 1 && !self.emitted => {
                self.emitted = true;
                dash(r, m, skill_id::MACHINE_GUN_JAB, if self.phase == SECOND { 6 } else { 8 })?;
            }
            (skill_id::HURRICANE_ROLL, START) => {
                if frame >= 7 && !self.emitted {
                    self.emitted = true;
                    r.resources.motions.hit_history.reset_for_attack();
                    r.resources.play("R_HR_ATK");
                }
                if end && IsMyControlObject(r) {
                    let now = r.resources.now_ms;
                    let finish = self.hit as i32 + 1 >= self.end_ms
                        || (now.wrapping_sub(self.started) >= 1000
                            && self.repeat.rate(now)
                                < f64::from(self.sd.floats["hrl need input frequency"]));
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        GetState(&r.action),
                        vec![if finish { SECOND } else { START }],
                        0,
                        true,
                    );
                }
                end = false;
            }
            (skill_id::HURRICANE_ROLL, SECOND) if frame >= 2 && !self.emitted => {
                self.emitted = true;
                r.resources.play("HR_LAST_ATK");
            }
            _ => {}
        }
        self.protect(r, m, false)?;
        if end {
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Standing,
                vec![],
                0,
                r.controlling,
            );
        }
        Ok(())
    }
}
