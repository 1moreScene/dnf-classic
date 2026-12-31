//! CNPriest 的驱魔输入与角色动作。技能号、职业状态、CHR 动作和 ATK 使用各自的编号表。
use crate::global::effects::StartDrawCastGauge;
use crate::global::effects::EndDrawCastGauge;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentAnimation, GetCurrentFrameIndex};
use crate::global::object::{GetCastSpeed, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{PriestState as State, exorcist_magic::ExorcistMagic};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        casting::Casting,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        player_skill_environment::PlayerSkillEnvironment,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::{PlayerSkillControl, PlayerSkillInput, PlayerSkillValues},
        state::{CastingPhase, CharacterState, PauseKind},
        weapon::PriestWeapon,
    },
    jobs::{
        basic,
        common::CommonSkills,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectWorld},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::collections::{BTreeMap, BTreeSet};

mod charge;
mod fields;
use fields::PriestFields;
mod grab;
mod peer;
mod physical;

const WEAPON_SKILLS: &[i32] = &[5, 41, 49, 50, 85, 88, 93];
const SPELLS: &[i32] = &[38, 39, 40, 47, 48, 69, 70, 100, 101];

/// 只给拥有主动技能或潜龙的圣职者加载额外动作，保留未转职角色的跨系学习。
pub(crate) fn needed(r: &CharacterRuntime) -> bool {
    WEAPON_SKILLS
        .iter()
        .chain(SPELLS)
        .chain([&66])
        .any(|id| learned(r, *id))
}

/// +670 在实际施放时检查当前有效等级，装备和等级变化不使用加载时快照。
fn learned(r: &CharacterRuntime, id: i32) -> bool {
    GetSkillLevel(&r.skills, id) > 0
}

/// +798 的强制配对在 CNPriest 统一处理。这里只增开续按和持武器的普通入口。
pub(crate) fn availability(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    if matches!(s.state, CharacterState::Standing | CharacterState::Running) {
        for &id in SPELLS {
            access.set_optional_skill_enabled(id, true)?;
        }
        for &id in WEAPON_SKILLS {
            access.set_optional_skill_enabled(id, !s.priest_13)?;
        }
    }
    if s.state == CharacterState::Casting && s.casting_skill == 101 {
        use crate::character::skill_availability::BasicCommand;
        access.set_optional_skill_enabled(101, true)?;
        for b in [BasicCommand::Attack, BasicCommand::Jump] {
            access.set_basic_enabled(b, true)?;
        }
    }
    if let Some(job) = s.state.job::<State>() {
        let id = match (job, s.first_state_argument) {
            (State::GiantSwing, Some(0 | 1)) => 5,
            (State::RepeatedSmash, Some(0)) => 49,
            (State::HomeRun, Some(1)) => 41,
            (State::GaleSmash, Some(0)) => 85,
            _ => return Ok(()),
        };
        access.set_optional_skill_enabled(id, true)?;
        use crate::character::skill_availability::BasicCommand;
        access.set_basic_enabled(BasicCommand::Attack, true)?;
        if matches!(id, 5 | 49) {
            access.set_basic_enabled(BasicCommand::Jump, true)?;
        }
    }
    Ok(())
}

/// 76C701、761C7B 的两张表只在圣职者内解释。38/39/40 共用 46。
fn state(job: State) -> CharacterState {
    CharacterState::for_job(job)
}

pub(crate) struct Exorcist {
    pub(crate) fields: PriestFields,
    pub(crate) magic: ExorcistMagic,
    attacks: BTreeMap<usize, u32>,
    layers: BTreeMap<&'static str, usize>,
    skill: i32,
    phase: i32,
    emitted: bool,
    gale_armor: bool,
    home_boxes: Option<[bool; 2]>,
    impact: bool,
    time: i32,
    repeat: RepeatInput,
    hits: i32,
    keys: ChargeInput,
    dragon: charge::Dragon,
    physical: physical::Objects,
    jump_height: i32,
    grab: grab::Hold,
    peer: peer::Delivery,
}

impl Exorcist {
    /// CHR 额外动作与攻击分别预载；所有武器、朝向和客户端沿用同一份声明。
    pub(crate) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<Self> {
        for i in (4..=6)
            .chain(23..=25)
            .chain(29..=34)
            .chain([53, 54, 56, 57, 58])
        {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        Casting::load_pair(a, r, 1)?;
        let mut attacks = BTreeMap::new();
        for i in [3, 4, 20, 21, 22, 26, 27, 28, 47, 48, 49, 50, 51, 52] {
            attacks.insert(
                i,
                r.resources
                    .load_attack(a, AttackSelection::Extra(i))?
                    .context("missing priest ATK")?,
            );
        }
        let mut layers = BTreeMap::new();
        for &(path, layer) in TALISMAN.iter().chain(physical::LAYERS) {
            let clip = EffectClip::load(a, path)?;
            layers.insert(path, fx.animations.len());
            fx.animations.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer,
                path: path.into(),
                animation: clip.start(r.resources.now_ms)?,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        Ok(Self {
            fields: PriestFields::load(a)?,
            magic: ExorcistMagic::load(a, r, fx)?,
            attacks,
            layers,
            skill: 0,
            phase: 0,
            emitted: false,
            gale_armor: false,
            home_boxes: None,
            impact: false,
            time: 0,
            repeat: RepeatInput::default(),
            hits: 0,
            keys: ChargeInput::default(),
            jump_height: dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?
                .int("hr jump height")?,
            dragon: charge::Dragon::load(a)?,
            physical: physical::Objects::load(a)?,
            grab: grab::Hold::default(),
            peer: peer::Delivery::default(),
        })
    }

    /// 附层复用主体时钟和原锚点，阶段切换只停用本职业挂接的缓存层。
    fn layer(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        path: &str,
        scale: f32,
    ) -> Result<()> {
        let i = self.layers[path];
        PlayerEffects::start(&mut fx.animations[i..=i], r, scale, 0, [0; 2])
    }

    /// 764xxx 的续按和 56B360 的首次发动分开，重复输入不扣费、不再次开冷却。
    pub(crate) fn continuation(&self, r: &CharacterRuntime, id: i32) -> bool {
        id == 101 && r.casting.is_some_and(|c| c.skill == 101)
            || self.active(r)
                && self.skill == id
                && matches!((id, self.phase), (5, 0 | 1) | (49 | 85, 0) | (41, 1))
    }

    /// 已进入跨段动作或相关施法时先结束，再丢弃上一房间的物件引用。
    pub(crate) fn active(&self, r: &CharacterRuntime) -> bool {
        // 潜龙的普攻末击与空斩打分别走通用和圣职者公共状态，也要经 exit_dragon 解暂停。
        self.dragon.source != 0
            || matches!(
                GetState(&r.action).job::<State>(),
                Some(
                    State::GiantSwing
                        | State::HomeRun
                        | State::RepeatedSmash
                        | State::ThrowWeapon
                        | State::ThrowTalisman
                        | State::GaleSmash
                        | State::AtomicSmash
                        | State::BlueDragon
                        | State::CuttingDarkness
                )
            )
            || GetState(&r.action) == CharacterState::Casting
                && r.casting.is_some_and(|c| matches!(c.skill, 69 | 70 | 101))
    }

    /// 仅丢弃房间物件，脉轮和其他角色附加由公共生命周期管理。
    pub(crate) fn reset(&mut self) {
        self.fields.reset();
        self.peer = peer::Delivery::default();
        self.skill = 0;
        self.phase = 0;
        self.magic.reset();
        self.grab = grab::Hold::default();
    }

    /// 移动端和桌面读取同一次发动的按键组和已经修正的状态时限。
    pub(crate) fn hold(&self, r: &CharacterRuntime, id: i32) -> Option<SkillHold> {
        if id == 38 && learned(r, id) {
            if self.skill == 38 {
                return self.magic.nirvana_hold(r);
            }
            return Some(SkillHold::default());
        }
        if id == 100 && learned(r, id) {
            // 7678DB 匹配按键之前先向技能环声明可以长按。释放后的收招和受击中断不能重启蓄力。
            if GetState(&r.action).job::<State>() == Some(State::CuttingDarkness) {
                return self.magic.hold(r);
            }
            return Some(SkillHold::default());
        }
        self.dragon.hold(r, id)
    }

    /// 76B05F。先处理按键复查，随后才尝试新动作。
    pub(crate) fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        common: &CommonSkills,
        cmd: CommonCommandMatches,
        now: i32,
    ) -> Result<bool> {
        if !control.controlling || control.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if self
            .magic
            .process(control, input, queue, common, cmd, now)?
        {
            return Ok(true);
        }
        if !basic::ground_skill_allowed(control) {
            return self.repeat_input(control, input, queue, cmd, now);
        }
        if GetSkillLevel(input.skills, 66) > 0 && self.keys.matched(input, 1)? {
            return basic::request_matched_skill(input, queue, 1, state(State::AntiairUpper), &[]);
        }
        for (id, job) in [
            (41, State::HomeRun),
            (5, State::GiantSwing),
            (49, State::RepeatedSmash),
            (50, State::ThrowWeapon),
            (85, State::GaleSmash),
            (88, State::AtomicSmash),
        ] {
            let matched = if id == 50 {
                self.keys.matched(input, id)?
            } else {
                input.match_skill(id)?.is_some()
            };
            if matched {
                return basic::request_matched_skill(
                    input,
                    queue,
                    id,
                    state(job),
                    if id == 88 { &[] } else { &[0] },
                );
            }
        }
        if self.magic.match_nirvana(input)? {
            return basic::request_matched_skill(
                input,
                queue,
                38,
                state(State::ThrowTalisman),
                &[38, 0],
            );
        }
        for id in [39, 40] {
            if basic::request_skill(input, queue, id, state(State::ThrowTalisman), &[id, 0])? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 771CDF 和 778749。只接受本次动作的后续阶段，接收端不重新匹配快捷键。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        weapon: PriestWeapon,
    ) -> Result<bool> {
        if entry.state == CharacterState::Casting {
            let id = match entry.arguments.as_slice() {
                [0, 0, id, ..] => Some(*id),
                [1] => r.casting.map(|c| c.skill),
                _ => None,
            };
            if let Some(id @ (69 | 70)) = id {
                ensure!(learned(r, id), "missing summon skill");
                let cast = Casting::enter_with_rate(r, entry, 4, 1)?;
                if cast.phase == CastingPhase::Preparing {
                    r.resources
                        .play(if id == 69 { "PR_HYUNMU" } else { "PR_BEKHO" });
                } else {
                    self.fields.cast(r, env, w, id)?;
                }
                return Ok(true);
            }
        }
        if entry.state == state(State::ThrowTalisman) {
            self.talisman(r, entry, env, fx)?;
            return Ok(true);
        }
        if self.enter_physical(r, entry.clone(), env, fx, w, weapon)? {
            return Ok(true);
        }
        self.magic.enter(r, entry, env, fx, w)
    }

    /// 771E50、772032、7722D9 以主体声明总时长除以 SKL 施法时间，再乘有效施放速度。
    fn talisman(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let &[id @ 38..=40, phase @ 0..=1] = entry.arguments.as_slice() else {
            anyhow::bail!("invalid talisman")
        };
        ensure!(
            learned(r, id)
                && (phase == 0
                    || (r.action.state == entry.state && self.phase == 0 && self.skill == id)),
            "invalid talisman transition"
        );
        self.skill = id;
        self.phase = phase;
        self.emitted = false;
        if phase == 1 {
            self.fields.expect_talisman(r, id);
        } else {
            self.fields.reset();
        }
        basic::begin_motion(r, 53 + phase as usize, self.attacks[&(47 + phase as usize)])?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if phase == 0 {
            let skill = &r.skills.skills[&id];
            let ms = GetCastTime(skill, &mut env.modifier);
            let duration = GetCurrentAnimation(&r.resources.motions)
                .context("missing talisman")?
                .1
                .clip
                .duration_ms();
            ensure!(ms > 0 && duration > 0, "invalid talisman clock");
            r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Cast as i32],
                [1000; 2],
                [1., duration as f32 / ms as f32],
                &mut r.physics,
                &mut r.resources,
            )?;
            self.time = GetIntData(skill, 0, Some(&mut env.modifier)) * 1000
                / GetCastSpeed(&r.resources.attributes).max(1);
            StartDrawCastGauge(r, duration, true);
            r.resources
                .play(["PR_BUDD", "PR_CONTROL", "PR_LIGHTNING"][(id - 38) as usize]);
            r.resources.play("LIGH_GET_01");
        } else if id != 38 {
            r.resources.play("LIGH_GET_02");
        } else {
            self.magic.expect_nirvana(r, env)?;
        }
        r.action.current_attack_skill = id;
        basic::finish_motion(r, entry)?;
        match id {
            38 => self.layer(r, fx, TALISMAN[phase as usize].0, 1.)?,
            40 => {
                for i in [2, 4] {
                    self.layer(r, fx, TALISMAN[i + phase as usize].0, 1.)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 765FD8 的一次性标志在检查控制权之前置位；76B2B8 的状态请求只由控制席发出。
    pub(crate) fn update(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        held: &BTreeSet<i32>,
        weapon: PriestWeapon,
    ) -> Result<()> {
        self.magic.update(r, env, fx, w, held)?;
        // 24014 的飞行、停留与销毁由物件自身推进。
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        self.advance_dragon(r, env, w, held, weapon)?;
        let Some(m) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if GetState(&r.action) == state(State::ThrowTalisman) {
            let id = self.skill;
            if self.phase == 1
                && !self.emitted
                && GetCurrentFrameIndex(&m) >= if id == 38 { 1 } else { 2 }
            {
                self.emitted = true;
                if id == 38 {
                    self.magic.nirvana(r, env, w)?;
                    r.resources.play("BUDD_CHARM");
                } else {
                    self.fields.cast(r, env, w, id)?;
                }
            }
            if IsMyControlObject(r) && m.finished {
                if self.phase == 0 {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        GetState(&r.action),
                        vec![id, 1],
                        1,
                        true,
                    );
                } else if id != 38 || ChargeTime::elapsed(&r.resources) >= self.time {
                    stand(r);
                }
            }
        }
        self.advance_physical(r, env, fx, w, held, weapon)
    }

    /// 受击、死亡或状态切换先解除上一阶段，不能让未到帧的符咒在下一动作补发。
    pub(crate) fn exit(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if next != GetState(&r.action) {
            self.fields.reset();
        }
        if GetState(&r.action) != next {
            self.finish_throw(next);
            self.peer.expected.clear();
            self.grab.end_strike();
            self.clear_gale_armor(r)?;
        }
        // 76BE54…76BE77 在状态 35[1] 的任意退出路径恢复原来的两种框，包括继续到 35[2]。
        if let Some([attack, hit]) = self.home_boxes.take() {
            r.attack_enabled = attack;
            r.hit_enabled = hit;
        }
        self.magic.exit(r, next, fx, w)?;
        self.exit_dragon(r, next)?;
        if self.active(r) {
            for &slot in self.layers.values() {
                fx.animations[slot].attached = false;
            }
            if GetState(&r.action) == state(State::ThrowTalisman) {
                EndDrawCastGauge(r);
            }
            if next != GetState(&r.action) {
                self.grab.exit();
                self.skill = 0;
                self.phase = 0;
            }
        }
        Ok(())
    }
}

/// 原 +2A0 的自然收招，接收端等待动作通知。
fn stand(r: &mut CharacterRuntime) {
    AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
}

// 771DA8、7721A4、7721EE、772238、772282 的角色附层。
const TALISMAN: &[(&str, i32)] = &[
    ("character/priest/effect/animation/enteringnirvana1.ani", 1),
    ("character/priest/effect/animation/enteringnirvana2.ani", 1),
    (
        "character/priest/effect/animation/thunderbolttalisman/huda_throw_none1.ani",
        1,
    ),
    (
        "character/priest/effect/animation/thunderbolttalisman/huda_throw_none2.ani",
        1,
    ),
    (
        "character/priest/effect/animation/thunderbolttalisman/huda_throw_glow1.ani",
        2,
    ),
    (
        "character/priest/effect/animation/thunderbolttalisman/huda_throw_glow2.ani",
        2,
    ),
];

#[cfg(test)]
#[path = "exorcist_test.rs"]
mod tests;
