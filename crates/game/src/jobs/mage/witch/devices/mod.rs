//! 742520…7430BF 的职业状态与 740F21 的普通施法共用原装置创建和退场入口。
// 初段由技能携带档位，后续操作和生成机械的阶段由各自的 MageState 决定。
const DEVICE_PREPARE: i32 = 0;
const DEVICE_OPERATE: i32 = 1;
const DEVICE_CREATE: i32 = 2;
const DEVICE_RELEASE: i32 = 3;

use crate::character::casting::args::{CAST, FIXED, NORMAL, PREPARING};
use crate::jobs::constants::mage as skill_id;
use crate::global::effects::StartDrawCastGauge;
use crate::global::effects::EndDrawCastGauge;
use crate::global::attack::{SetCurrentAttackPower, SetCustomDamageType};
use crate::global::motion::SetZVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetPower, GetSkillLevel};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState,
        },
        actions::{CommonActionControl, CommonCommandMatches},
        casting::Casting,
        charge::ChargeTime,
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        runtime_resources::{ActionOutput, CharacterResources},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CastingPhase, CharacterState, GravityMode, PauseKind},
    },
    jobs::{
        basic,
        mage::{MageState, spells::Template},
        player::PlayerEffects,
    },
    passive_object::{ObjectDefinition, ObjectWorld, moving},
    skill::SkillModifierChain,
};
use MageState::*;
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::collections::BTreeMap;

/// 94500B 的装置模板按 WORD 接收。冰霜钻孔车与觉醒冰系装置、觉醒冰系子件各有独立附加区。
pub(crate) const ANTI_GRAVITY_STARTER: u16 = 23047;
pub(crate) const MEGA_DRILL: u16 = 23052;
pub(crate) const FLUORE_COLLIDER: u16 = 23054;
pub(crate) const HEATING_FURNACE: u16 = 23056;
pub(crate) const FLUORE_RASA: u16 = 23062;
pub(crate) const LANTERN_FACTORY: u16 = 23063;
pub(crate) const FROST_SPIN_MACHINE: u16 = 23065;
pub(crate) const FUSION_END: u16 = 23067;
pub(in crate::jobs::mage) const TEMPLATES: std::ops::RangeInclusive<u16> =
    ANTI_GRAVITY_STARTER..=FUSION_END;
pub(in crate::jobs::mage) const FROST_SPIN: u16 = 23066;

/// 装置附加区按 94500B 各发送分支的真实宽度识别，加热炉子物件和碰撞机有两种长度。
pub(in crate::jobs::mage) fn stationary(index: u16, width: usize) -> bool {
    matches!((index, width),
        (23053 | FUSION_END, 0)
        | (ANTI_GRAVITY_STARTER | 23050 | 23051 | 23055 | 23057 | 23059 | 23060 | 23061 | LANTERN_FACTORY | FROST_SPIN_MACHINE, 2)
        | (23059 | 23060, 3)
        | (23058, 21 | 23)
        | (MEGA_DRILL | HEATING_FURNACE, 8)
        | (FLUORE_RASA, 14)
        | (FLUORE_COLLIDER, 33 | 46))
}

mod control;
mod furnace;
mod fusion;
mod gravity;
mod layers;
mod operation;
mod payload;
#[cfg(test)]
#[path = "devices_test.rs"]
mod tests;

/// 740F42、742582、742A5B、742DDC。只补尚无实验参数的首次请求，状态重发不再消耗糖果。
pub(crate) fn prepare(r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
    let Some(q) = r.queue.unsent().filter(|_| IsMyControlObject(r)) else {
        return Ok(());
    };
    let id = match (q.state.job::<MageState>(), q.arguments.as_slice()) {
        (Some(AntiGravityStarter), [DEVICE_PREPARE]) => skill_id::ANTI_GRAVITY_STARTER,
        (Some(FluoreColliderCast), [DEVICE_PREPARE]) => skill_id::FLUORE_COLLIDER,
        (Some(HeatingFurnaceCast), [DEVICE_PREPARE]) => skill_id::HEATING_FURNACE,
        (None, [PREPARING, NORMAL, skill_id::MEGA_DRILL, _, -1, 1, CAST, FIXED]) if q.state == CharacterState::Casting => skill_id::MEGA_DRILL,
        _ => return Ok(()),
    };
    let grade = super::experiment(r, id, m)?;
    let args = &mut r
        .queue
        .pending
        .as_mut()
        .context("missing device request")?
        .arguments;
    if id == skill_id::MEGA_DRILL {
        args.extend([1000, 1000, -1, 0, 0]);
    }
    args.push(grade);
    Ok(())
}

/// 73EA4A、72E955 的累计时间与制作动作，按阶段索引，不按渲染帧数计时。
const FUSION_ENDS: [i32; 13] = [
    1500, 3000, 3600, 4500, 5100, 5700, 6300, 6900, 7500, 8100, 8700, 9300, 15000,
];
const FUSION_POSES: [usize; 13] = [3, 1, 2, 3, 1, 2, 0, 1, 2, 0, 1, 2, 0];
const FUSION_MACHINES: [(usize, u16, i32, i32); 4] = [
    (0, FLUORE_RASA, 150, 0),
    (1, LANTERN_FACTORY, 0, -50),
    (2, FROST_SPIN_MACHINE, 150, 0),
    (4, FUSION_END, -100, 0),
];

/// 将成对的安装、操纵状态映回同一技能，供打断和消耗检查共用。
fn device_skill(state: CharacterState) -> Option<i32> {
    Some(match state.job::<MageState>()? {
        AntiGravityStarter => skill_id::ANTI_GRAVITY_STARTER,
        MegaDrill => skill_id::MEGA_DRILL,
        FluoreColliderCast | FluoreCollider => skill_id::FLUORE_COLLIDER,
        HeatingFurnaceCast | HeatingFurnace => skill_id::HEATING_FURNACE,
        FusionCraft => skill_id::FUSION_CRAFT,
        _ => return None,
    })
}

#[derive(Default)]
pub(in crate::jobs) struct Devices {
    templates: BTreeMap<u16, Template>,
    sd: BTreeMap<String, i32>,
    layers: layers::Layers,
    drill_attack: Option<u32>,
    active: Option<i32>,
    stage: i32,
    grade: i32,
    duration: i32,
    origin: [i32; 3],
    right: bool,
    repeat: RepeatInput,
    drill_hits: Option<crate::interval_timer::IntervalTimer>,
    pull: Option<crate::character::pull::PullField>,
    jump: bool,
    looping: bool,
    fusion: usize,
    spin_time: i32,
    spin_start: Option<i32>,
    runners: Vec<([i32; 3], bool, Option<dnf_protocol::nudp::PeerMessage>)>,
    falls: BTreeMap<[u16; 2], (bool, Vec<[u16; 2]>)>,
    restoring: bool,
    ended: bool,
    pending_exit: bool,
    furnace: furnace::Control,
    refresh: Option<crate::interval_timer::IntervalTimer>,
    notifications: Vec<dnf_protocol::nudp::PeerMessage>,
    drive_direction: Option<MovementDirection>,
}

impl Devices {
    /// 只加载已学装置的 CHR 槽、OBJ 和 SD，刷新技能时保留已经运行的对象。
    pub(in crate::jobs) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        e: &mut PlayerEffects,
    ) -> Result<()> {
        for (id, body, objects) in [
            (skill_id::ANTI_GRAVITY_STARTER, 40..=40, ANTI_GRAVITY_STARTER..=23050),
            (skill_id::MEGA_DRILL, 41..=42, 23051..=23053),
            (skill_id::FLUORE_COLLIDER, 43..=46, FLUORE_COLLIDER..=23055),
            (skill_id::HEATING_FURNACE, 47..=48, HEATING_FURNACE..=23061),
            (skill_id::FUSION_CRAFT, 49..=53, FLUORE_RASA..=FUSION_END),
        ] {
            if GetSkillLevel(&r.skills, id) <= 0 {
                continue;
            }
            if self.sd.is_empty() {
                self.sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?
                    .integers
                    .into_iter()
                    .collect();
            }
            for motion in body {
                r.resources
                    .motions
                    .load_extra(a, motion, r.resources.now_ms)?;
            }
            if id == skill_id::MEGA_DRILL {
                self.drill_attack = r.resources.load_attack(a, AttackSelection::Extra(28))?;
            }
            // 5E2E8B 共用圣职者的 hr spin time，并非技艺融合 SKL 的制作时长。
            if id == skill_id::FUSION_CRAFT {
                self.spin_time = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?
                    .integers
                    .into_iter()
                    .find_map(|(key, ms)| (key == "hr spin time").then_some(ms))
                    .filter(|&ms| ms > 0)
                    .context("missing hr spin time")?;
            }
            self.layers.load(a, e, id, r.resources.now_ms)?;
            for index in objects {
                if self.templates.contains_key(&index) {
                    continue;
                }
                let definition = ObjectDefinition::load(a, u32::from(index))?.into();
                let particle = if index == FROST_SPIN {
                    Some(moving::load_motion(
                        a,
                        "character/mage/particle/frostspin.ptl",
                    )?)
                } else {
                    None
                };
                self.templates.insert(
                    index,
                    Template {
                        definition,
                        particle,
                    },
                );
            }
        }
        Ok(())
    }

    /// 72D699…72D744 允许当前活动装置的连按命令使用本次发动入口。
    pub(in crate::jobs) fn accepts(&self, id: i32) -> bool {
        self.active == Some(id) && self.stage == DEVICE_OPERATE && matches!(id, skill_id::MEGA_DRILL
            | skill_id::FLUORE_COLLIDER
            | skill_id::HEATING_FURNACE
            | skill_id::FUSION_CRAFT)
    }

    /// 742520、74283D、7429F9、742D7A 独立状态的常规扣费；104 由 FE8428 处理。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        commands: CommonCommandMatches,
        res: &CharacterResources,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if let Some(id) = device_skill(c.state) {
            if self.accepts(id) {
                if commands.attack
                    || if id == skill_id::HEATING_FURNACE {
                        commands.skill
                    } else {
                        input.match_skill(id)?.is_some()
                    }
                {
                    self.repeat.press(res.now_ms);
                }
                self.jump |= id == skill_id::HEATING_FURNACE && commands.jump;
            }
            return Ok(true);
        }
        if matches!(c.state, CharacterState::Standing | CharacterState::Running) {
            for (id, state) in [
                (skill_id::ANTI_GRAVITY_STARTER, AntiGravityStarter),
                (skill_id::FUSION_CRAFT, FusionCraft),
                (skill_id::FLUORE_COLLIDER, FluoreColliderCast),
                (skill_id::HEATING_FURNACE, HeatingFurnaceCast),
            ] {
                if basic::request_skill(input, queue, id, CharacterState::for_job(state), &[DEVICE_PREPARE])? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// 每次首次发动只保存一次面向、原点和档位，装置阶段不重复请求技能。
    fn start(&mut self, r: &CharacterRuntime, id: i32, grade: i32) {
        self.active = Some(id);
        self.grade = grade;
        self.stage = DEVICE_PREPARE;
        self.origin = r.position();
        self.right = GetDirection(&r.resources) == MovementDirection::Right;
        self.duration = 0;
        self.jump = false;
        self.ended = false;
        self.fusion = 0;
        self.spin_start = None;
        self.pending_exit = false;
        self.drill_hits = None;
        self.pull = None;
        self.drive_direction = None;
        self.looping = false;
    }

    /// 753312…75345F，准备语音和创建分属两次施法通知。740F42 确定的档位保留到状态 40。
    pub(in crate::jobs) fn drill_cast(
        &mut self,
        r: &mut CharacterRuntime,
        cast: Casting,
        args: &[i32],
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if cast.phase == CastingPhase::Preparing {
            self.start(r, skill_id::MEGA_DRILL, *args.get(13).context("missing MegaDrill grade")?);
            r.resources.play("WZ_MEGA_DRILL");
        } else if cast.phase == CastingPhase::Casting {
            ensure!(self.active == Some(skill_id::MEGA_DRILL), "missing MegaDrill preparation");
            let mut at = r.position();
            at[2] += self.sd["md object z offset"];
            self.create(r, m, w, MEGA_DRILL, at, self.right)?;
        }
        Ok(())
    }

    /// 74B76A、74BD22、74C59A 和 74CE57 依次进入各段。103 和 106 的结果动画不重启主体。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        q: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        let Some(id) = device_skill(q.state) else {
            return Ok(false);
        };
        let state = q
            .state
            .job::<MageState>()
            .context("invalid machine state")?;
        let args = q.arguments.as_slice();
        let now = r.resources.now_ms;
        let first = matches!(
            (state, args),
            (
                AntiGravityStarter | FluoreColliderCast | HeatingFurnaceCast,
                [DEVICE_PREPARE, 0..=2]
            ) | (FusionCraft, [DEVICE_PREPARE])
        );
        if first {
            ensure!(
                GetSkillLevel(&r.skills, id) > 0,
                "unlearned device"
            );
            self.start(r, id, args.get(1).copied().unwrap_or(0));
        } else {
            ensure!(self.active == Some(id), "device without preparation");
        }
        let stage = match (state, args) {
            (MegaDrill, [_, _]) if self.grade > 0 => DEVICE_OPERATE,
            (FluoreCollider | HeatingFurnace, []) => DEVICE_OPERATE,
            (_, _) if first => DEVICE_PREPARE,
            (AntiGravityStarter | HeatingFurnaceCast, [n @ DEVICE_OPERATE..=DEVICE_CREATE]) => *n,
            (AntiGravityStarter, [DEVICE_RELEASE, ms]) if *ms >= 0 => DEVICE_RELEASE,
            (FusionCraft | FluoreColliderCast, [DEVICE_OPERATE]) => DEVICE_OPERATE,
            _ => anyhow::bail!("invalid device stage"),
        };
        self.stage = stage;
        EndDrawCastGauge(r);
        if stage > DEVICE_PREPARE && matches!(state, AntiGravityStarter | HeatingFurnaceCast) {
            if stage == DEVICE_OPERATE {
                self.layers.switch(e, id, self.grade, now)?;
                // 74B84C 写入的是 +3BF4，反重力阶段一仍读取 +3B50 的首次时长。
                if id == skill_id::HEATING_FURNACE {
                    self.duration = 240;
                    SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
                }
            } else if stage == DEVICE_CREATE {
                let (index, x, y) = if id == skill_id::ANTI_GRAVITY_STARTER {
                    (ANTI_GRAVITY_STARTER, 70, 0)
                } else {
                    (HEATING_FURNACE, 100, -1)
                };
                let mut pos = r.position();
                pos[0] += if self.right { x } else { -x };
                pos[1] += y;
                self.create(r, m, w, index, pos, self.right)?;
                if id == skill_id::HEATING_FURNACE {
                    r.resources.play("HFURNACE_CRATE");
                }
            } else {
                self.duration = args[1];
            }
            let mut same = q;
            same.reset_body_motion = false;
            basic::finish_motion(r, same)?;
            return Ok(true);
        }
        let (motion, rate) = match state {
            AntiGravityStarter => (40, 4),
            MegaDrill => (if self.grade == 2 { 42 } else { 41 }, 0),
            FluoreColliderCast => {
                if first {
                    (43, 4)
                } else {
                    (44, 0)
                }
            }
            FluoreCollider => (if self.grade == 0 { 46 } else { 45 }, 0),
            HeatingFurnaceCast => (47, 4),
            HeatingFurnace => (48, 3),
            FusionCraft => {
                if first {
                    (49, 4)
                } else {
                    (50 + FUSION_POSES[0], 0)
                }
            }
            _ => unreachable!(),
        };
        basic::begin_extra(
            r,
            motion,
            if state == MegaDrill {
                self.drill_attack
            } else {
                None
            },
        )?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let mut factor = 1.;
        if first {
            let raw = GetCastTime(&r.skills.skills[&id], m);
            ensure!(raw >= 0, "negative device casting time");
            self.duration = raw;
            StartDrawCastGauge(r, raw, true);
            if id == skill_id::FUSION_CRAFT && raw > 0 {
                factor = r
                    .resources
                    .motions
                    .body_duration(ActionMotion::Extra, motion)? as f32
                    / raw as f32;
            }
        }
        r.movement.SetStaticSpeedInfo(
            [rate; 2],
            [1000; 2],
            [factor; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if first {
            self.duration = self
                .duration
                .wrapping_mul(1000)
                .checked_div(r.movement.animation_rate)
                .context("invalid device cast rate")?;
            if id == skill_id::ANTI_GRAVITY_STARTER {
                r.resources.play("WZ_ANTIGRAVITY_STARTER");
            }
            if id == skill_id::HEATING_FURNACE {
                r.resources.play("WZ_FH_FURNACE");
            }
        } else {
            // 72DB30 的 +30C 抓取门只在 42、44 和阶段一的 45 关闭。
            if matches!(state, FluoreCollider | HeatingFurnace | FusionCraft) {
                r.skill_effects.ungrabbable = true;
            }
            if state == HeatingFurnace {
                SetCustomDamageType(&mut r.resources.motions, None, now)?;
            }
            self.repeat.reset(now);
            self.refresh = Some(crate::interval_timer::IntervalTimer::new(
                500, -1, true, false,
            ));
            match state {
                MegaDrill => {
                    r.physics.axes[0].position = args[0] as f32;
                    r.physics.axes[1].position = args[1] as f32;
                    r.physics.axes[2].position = 0.;
                    let s = &r.skills.skills[&skill_id::MEGA_DRILL];
                    self.drill_hits = Some(crate::interval_timer::IntervalTimer::new(
                        GetIntData(s, 6, Some(m)),
                        -1,
                        false,
                        false,
                    ));
                    self.duration = GetLevelData(s, 1, s.level, Some(m))
                        .wrapping_add(payload::affinity(r, m, 87, 9, 0));
                    let atk = &mut r.resources.motions.attack;
                    SetCurrentAttackPower(
                        atk,
                        GetPower(s, if self.grade == 2 { 4 } else { 3 }, Some(m)) as f32,
                    );
                    if self.grade == 2 {
                        atk.elemental_properties.clear();
                        atk.elemental_properties.insert(1);
                    }
                    self.layers.switch(e, id, self.grade, now)?;
                    r.resources
                        .outputs
                        .push(ActionOutput::StatusLoop("MEGA_DRILL_STARTING".into(), 28));
                }
                FluoreColliderCast => {
                    let mut at = r.position();
                    at[0] += self.sd["fc x offset"] * if self.right { 1 } else { -1 };
                    self.create(r, m, w, FLUORE_COLLIDER, at, self.right)?;
                }
                FluoreCollider => {
                    if let Some(o) = w
                        .instances
                        .iter()
                        .rev()
                        .find(|o| o.definition.index == u32::from(FLUORE_COLLIDER) && !o.dead)
                    {
                        let [x, y, z] = o.position();
                        r.physics.axes[0].position = (x + if self.right { -67 } else { 67 }) as f32;
                        r.physics.axes[1].position = y as f32;
                        r.physics.axes[2].position = (z + 31) as f32;
                    }
                    r.action.SetZAccel(
                        GravityMode::Explicit,
                        0,
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    SetZVelocity(&mut r.physics, 0.)?;
                    self.restoring = true;
                    if self.grade == 0 {
                        r.resources.play("WZ_BROOM_SPIN_DIZZY");
                    }
                }
                HeatingFurnace => {
                    self.layers.clear(e);
                    self.furnace.reset(now);
                }
                FusionCraft => self.fusion_stage(r, m, e, w, 0)?,
                _ => {}
            }
        }
        basic::finish_motion(r, q)?;
        Ok(true)
    }

    /// 72E900 复用同一主动画和装置原点，星弹、电鳗、雪人、暗影猫各自只创建一次。
    fn fusion_stage(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        n: usize,
    ) -> Result<()> {
        let pose = FUSION_POSES[n];
        self.fusion = n;
        if n == 2 {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        }
        if n > 0 {
            basic::select_extra_motion(r, 50 + pose)?;
        }
        self.layers
            .switch(e, skill_id::FUSION_CRAFT, pose as i32, r.resources.now_ms)?;
        if let Some(&(_, index, x, y)) = FUSION_MACHINES.iter().find(|row| row.0 == n) {
            let [a, b, _] = self.origin;
            self.create(
                r,
                m,
                w,
                index,
                [a + if self.right { x } else { -x }, b + y, 0],
                self.right,
            )?;
        }
        Ok(())
    }

    /// 74444B…744695 保留相邻职业状态的数据，受击、死亡或换房统一释放操作权和附层。
    pub(in crate::jobs) fn clear_if_left(
        &mut self,
        r: &mut CharacterRuntime,
        e: &mut PlayerEffects,
    ) -> Result<()> {
        if self.active.is_some()
            && device_skill(GetState(&r.action)) != self.active
            && !(self.active == Some(skill_id::MEGA_DRILL)
                && GetState(&r.action) == CharacterState::Casting
                && r.casting.is_some_and(|c| c.skill == skill_id::MEGA_DRILL))
        {
            self.end_control(r, e)?;
        }
        Ok(())
    }

    /// 离开原场景后不得继续使用原装置的回调和落点。
    pub(in crate::jobs) fn leave_room(
        &mut self,
        r: &mut CharacterRuntime,
        e: &mut PlayerEffects,
    ) -> Result<()> {
        self.falls.clear();
        self.spin_start = None;
        self.end_control(r, e)
    }

    /// 退出操作姿势不会解除已附在其他活动对象上的 A8。
    fn end_control(&mut self, r: &mut CharacterRuntime, e: &mut PlayerEffects) -> Result<()> {
        self.runners.clear();
        self.notifications.clear();
        if self.active.is_none() {
            return Ok(());
        }
        if self.active == Some(skill_id::HEATING_FURNACE) {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        }
        if matches!(self.active, Some(skill_id::FLUORE_COLLIDER | skill_id::HEATING_FURNACE | skill_id::FUSION_CRAFT)) {
            r.skill_effects.ungrabbable = false;
        }
        if self.active == Some(skill_id::MEGA_DRILL) {
            r.resources.stop_sound_group(28);
        }
        if self.restoring {
            for (axis, value) in r.physics.axes.iter_mut().zip(self.origin) {
                axis.position = value as f32;
            }
        }
        if GetState(&r.action) != CharacterState::Buff {
            EndDrawCastGauge(r);
        }
        self.pending_exit = self.active != Some(skill_id::ANTI_GRAVITY_STARTER);
        self.active = None;
        self.pull = None;
        self.refresh = None;
        self.drill_hits = None;
        self.restoring = false;
        self.looping = false;
        self.layers.clear(e);
        Ok(())
    }
}
