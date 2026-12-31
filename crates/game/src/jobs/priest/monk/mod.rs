//! 75C370、76C701。神击系共享状态和技能派生。

// 76C701 按同一个参数选择蓝拳各段动作，只有刺拳猛击还能派生第三段。
const START: i32 = 0;
const SECOND: i32 = 1;
const JAB_UPPER: i32 = 2;
const COUNTER_AUTO: i32 = 0;
const COUNTER_MANUAL: i32 = 1;

use crate::jobs::constants::priest as skill_id;
use crate::global::attack::SetCustomDamageType;
use crate::global::object::GetState;
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkillLevel};
pub(in crate::jobs) mod apparition;
pub(in crate::jobs) mod awakening;
pub(in crate::jobs) mod basic_attack;

use super::PriestState as State;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection as Direction},
        movement_control::MovementAxisControl,
        player_skill_environment::PlayerSkillEnvironment,
        pull::PullField,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        skill_availability::{BasicCommand, SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::collections::BTreeMap;
/// MachineGunJab 由 1Ah 发送和接收同一个技能号，附加区为原单精度攻速。
pub(in crate::jobs) use crate::jobs::constants::priest::MACHINE_GUN_JAB;
mod input;
mod mastery;
mod motion;
mod objects;

/// 75C3BE、75C839。由真实手持状态先分流，再按每项精通的独立静态阈值开放派生。
pub(in crate::jobs) fn availability(
    s: &SkillAvailabilityState,
    a: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    use State::*;
    match s.state.job::<State>() {
        Some(Ducking | Sway) => {
            let forward = s.state == CharacterState::for_job(Ducking);
            let level = a.skill_level(skill_id::TECHNICAL_MASTERY)?;
            for (id, idx) in [(skill_id::DUCKING_STRAIGHT, 3), (skill_id::DUCKING_BODY_BLOW, 4), (skill_id::DUCKING_UPPER, 5), (skill_id::CHOPPING_HAMMER, 2)] {
                let enable = (forward == (id != skill_id::CHOPPING_HAMMER))
                    || level > 0 && level >= a.skill_static_data(skill_id::TECHNICAL_MASTERY, idx)?;
                a.set_optional_skill_enabled(id, enable)?;
            }
            let (other, passive) = if forward { (skill_id::SWAY, skill_id::CANCEL_SWAY) } else { (skill_id::DUCKING, skill_id::CANCEL_DUCKING) };
            let enable = a.skill_level(passive)? > 0;
            a.set_optional_skill_enabled(other, enable)?;
            a.set_basic_enabled(BasicCommand::Jump, true)?;
        }
        Some(HolyCounter | HurricaneRoll | Sidewind | MachineGunJab) => {
            let choice = match (s.state.job::<State>(), s.first_state_argument) {
                (Some(HolyCounter), Some(START)) => Some((skill_id::HOLY_COUNTER, skill_id::TECHNICAL_MASTERY, 1)),
                (Some(HurricaneRoll), Some(START)) => Some((skill_id::HURRICANE_ROLL, crate::skill::NO_SKILL, 0)),
                (Some(Sidewind), Some(START)) => Some((skill_id::SIDEWIND, skill_id::COMBINATION, 1)),
                (Some(MachineGunJab), Some(START)) => Some((MACHINE_GUN_JAB, crate::skill::NO_SKILL, 0)),
                (Some(MachineGunJab), Some(SECOND)) => Some((MACHINE_GUN_JAB, skill_id::COMBINATION, 2)),
                _ => None,
            };
            if let Some((id, passive, column)) = choice {
                let enabled = passive == crate::skill::NO_SKILL
                    || (a.skill_level(passive)? > 0
                        && a.skill_level(passive)? >= a.skill_static_data(passive, column)?);
                a.set_optional_skill_enabled(id, enabled)?;
                a.set_basic_enabled(BasicCommand::Attack, enabled)?;
                if id == MACHINE_GUN_JAB && s.first_state_argument == Some(START) {
                    a.set_basic_enabled(BasicCommand::Skill, true)?;
                }
            }
        }
        _ => {}
    }
    let ground = matches!(s.state, CharacterState::Standing | CharacterState::Running);
    if ground {
        for id in [skill_id::HOLY_COUNTER, skill_id::STORM] {
            a.set_optional_skill_enabled(id, true)?;
        }
        for id in [
            skill_id::DUCKING,
            skill_id::SWAY,
            skill_id::HURRICANE_ROLL,
            skill_id::GORGEOUS_COMBINATION,
            skill_id::BOXER,
            skill_id::HEAVENLY_COMBINATION,
            skill_id::DIVINE_CRUSH,
            skill_id::SIDEWIND,
            MACHINE_GUN_JAB,
            skill_id::BIG_BANG_PUNCH,
        ] {
            a.set_optional_skill_enabled(id, s.priest_13)?;
        }
    } else if s.state == CharacterState::NormalAttack && !s.priest_13 {
        for id in [
            skill_id::DUCKING,
            skill_id::SWAY,
            skill_id::HURRICANE_ROLL,
            skill_id::GORGEOUS_COMBINATION,
            skill_id::SIDEWIND,
            MACHINE_GUN_JAB,
        ] {
            a.set_optional_skill_enabled(id, false)?;
        }
    }
    awakening::dryout_available(s, a)
}

/// 76C701，CHR 的两套下标独立，状态 28 由第一个参数判别三项技能。
fn action(id: i32, phase: i32) -> Option<(State, usize, Option<usize>)> {
    use State::*;
    Some(match (id, phase) {
        (skill_id::DUCKING, START) => (Ducking, 2, None),
        (skill_id::SWAY, START) => (Sway, 3, None),
        (skill_id::DUCKING_STRAIGHT, START) => (DuckingAttack, 15, Some(11)),
        (skill_id::DUCKING_BODY_BLOW, START) => (DuckingAttack, 10, Some(12)),
        (skill_id::DUCKING_UPPER, START) => (DuckingAttack, 17, Some(13)),
        (skill_id::HOLY_COUNTER, START) => (HolyCounter, 18, None),
        (skill_id::HOLY_COUNTER, SECOND) => (HolyCounter, 19, Some(14)),
        (skill_id::GORGEOUS_COMBINATION, START) => (GorgeousCombination, 20, Some(15)),
        (skill_id::CHOPPING_HAMMER, START) => (ChoppingHammer, 21, Some(18)),
        (skill_id::HURRICANE_ROLL, START) => (HurricaneRoll, 27, Some(24)),
        (skill_id::HURRICANE_ROLL, SECOND) => (HurricaneRoll, 28, Some(25)),
        (skill_id::HEAVENLY_COMBINATION, START) => (HeavenlyCombination, 39, Some(30)),
        (skill_id::DIVINE_CRUSH, START) => (DivineCrush, 40, Some(33)),
        (skill_id::SIDEWIND, p @ START..=SECOND) => (Sidewind, 48 + p as usize, Some(42 + p as usize)),
        (MACHINE_GUN_JAB, p @ START..=JAB_UPPER) => (MachineGunJab, 50 + p as usize, Some(44 + p as usize)),
        _ => return None,
    })
}
/// 蓝拳圣使装载动作和匹配按键时依次检查的主动技能。
const ACTIVE: [i32; 13] = [
    skill_id::DUCKING,
    skill_id::SWAY,
    skill_id::DUCKING_STRAIGHT,
    skill_id::DUCKING_BODY_BLOW,
    skill_id::DUCKING_UPPER,
    skill_id::HOLY_COUNTER,
    skill_id::GORGEOUS_COMBINATION,
    skill_id::CHOPPING_HAMMER,
    skill_id::HURRICANE_ROLL,
    skill_id::HEAVENLY_COMBINATION,
    skill_id::DIVINE_CRUSH,
    skill_id::SIDEWIND,
    MACHINE_GUN_JAB,
];

/// 只解释本职业已登记的状态，不能把相同的其他职业状态编号当作技能。
pub(in crate::jobs) fn handles(state: CharacterState) -> bool {
    state.job::<State>().is_some_and(|s| {
        ACTIVE
            .iter()
            .any(|&id| action(id, START).is_some_and(|v| v.0 == s))
    })
}

/// 562570/562690/562760 的同一套修正器，按当前有效等级读取，切换决斗场沿用已覆盖的行。
struct Values<'a> {
    skills: &'a crate::skill::SkillCollection,
    modifier: &'a mut SkillModifierChain,
}
impl Values<'_> {
    /// 技能不存在时不能通过等级门。
    fn level(&self, id: i32) -> i32 {
        GetSkillLevel(self.skills, id)
    }
    /// 读取静态资料时也经装备修正链。
    fn data(&mut self, id: i32, i: i32) -> i32 {
        GetIntData(&self.skills.skills[&id], i, Some(self.modifier))
    }
    /// 只查有效等级对应的原列。
    fn value(&mut self, id: i32, i: i32) -> i32 {
        let s = &self.skills.skills[&id];
        GetLevelData(s, i, s.level, Some(self.modifier))
    }
    /// 物理攻击倍率由攻击力列修正，区别于直接读取状态参数。
    fn percent(&mut self, id: i32, i: i32) -> i32 {
        GetAttackBonusRate(&self.skills.skills[&id], i, Some(self.modifier))
    }
    /// 精通等级不足或未学时不开放额外效果。
    fn learned(&mut self, id: i32, i: i32) -> bool {
        self.level(id) > 0 && self.level(id) >= self.data(id, i)
    }
}

pub(in crate::jobs) struct Monk {
    attacks: BTreeMap<usize, u32>,
    layers: BTreeMap<&'static str, usize>,
    sd: dnf_pvf::sd::Document,
    pub(in crate::jobs) pull: Option<PullField>,
    pub(in crate::jobs) contacts: crate::character::pull::ContactPulls,
    skill: i32,
    phase: i32,
    hit: usize,
    emitted: bool,
    manual: bool,
    counter: bool,
    buffered: bool,
    armor: bool,
    end_ms: i32,
    started: i32,
    crush_bonus: i32,
    repeat: RepeatInput,
    footstep: crate::interval_timer::IntervalTimer,
    objects: objects::Objects,
    jab: input::Jab,
    jab_rate: Option<f32>,
}

impl Monk {
    /// 根据实际已载入的技能集合准备主体、攻击、特效和物件。未转职圣职者也可能通过偷学获得技能。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<Self> {
        let mut attacks = BTreeMap::new();
        for id in ACTIVE {
            for phase in START..=JAB_UPPER {
                let Some((_, motion, attack)) = action(id, phase) else {
                    continue;
                };
                r.resources
                    .motions
                    .load_extra(a, motion, r.resources.now_ms)?;
                if let Some(index) = attack {
                    let count = if matches!(id, skill_id::GORGEOUS_COMBINATION | skill_id::HEAVENLY_COMBINATION) { 3 } else { 1 };
                    for n in index..index + count {
                        attacks.insert(
                            n,
                            r.resources
                                .load_attack(a, AttackSelection::Extra(n))?
                                .context("missing infighter ATK")?,
                        );
                    }
                }
            }
        }
        let mut layers = BTreeMap::new();
        for &(name, layer, path) in motion::LAYERS {
            let effect = EffectAnimation::cached(a, path, layer, r.resources.now_ms)?;
            layers.insert(name, fx.animations.len());
            fx.animations.push(effect);
        }
        Ok(Self {
            attacks,
            layers,
            sd: dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?,
            pull: None,
            contacts: Default::default(),
            skill: crate::skill::NO_SKILL,
            phase: START,
            hit: 0,
            emitted: false,
            manual: false,
            counter: false,
            buffered: false,
            armor: false,
            end_ms: 0,
            started: 0,
            crush_bonus: 0,
            repeat: RepeatInput::default(),
            footstep: crate::interval_timer::IntervalTimer::new(160, -1, false, false),
            objects: objects::Objects::load(a)?,
            jab: input::Jab::default(),
            jab_rate: None,
        })
    }
    /// 附层按本次动作启用，换动作只解绑本线的缓存，不清空其他职业、祝福或分身。
    fn attach(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        key: &str,
        offset: [i32; 2],
    ) -> Result<()> {
        let i = self.layers[key];
        PlayerEffects::start(&mut fx.animations[i..=i], r, 1., 0, offset)
    }
    /// 76B6F9 清理上一阶段的临时覆盖；重入连打仍共享连按队列。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        next: CharacterState,
    ) -> Result<()> {
        if !handles(GetState(&r.action))
            && GetState(&r.action).job::<State>() != Some(State::LuckyStraight)
        {
            return Ok(());
        }
        let rolling = self.skill == skill_id::HURRICANE_ROLL && next == GetState(&r.action);
        for (&name, &i) in &self.layers {
            if !rolling || !name.starts_with("hurricaneroll/area") {
                fx.animations[i].attached = false;
            }
        }
        if self.skill == skill_id::HURRICANE_ROLL && !rolling {
            r.resources.stop_sound_group(18);
        }
        r.skill_effects.quick_parry = None;
        self.counter = false;
        if self.armor {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            self.armor = false;
        }
        if GetState(&r.action) != next {
            self.pull = None;
            self.skill = crate::skill::NO_SKILL;
        }
        Ok(())
    }
}

pub(in crate::jobs) use mastery::technical;

/// 允许延迟装入对应职业技能，未学习蓝拳技能的其他圣职者不实例化攻击与特效。
pub(in crate::jobs) fn needed(r: &CharacterRuntime) -> bool {
    ACTIVE
        .iter()
        .chain([
            skill_id::TECHNICAL_MASTERY,
            skill_id::CORKSCREW_MASTERY,
            skill_id::COMBINATION,
            skill_id::HARD_PUNCH_MASTERY,
            skill_id::QUICK_PARRY,
        ].iter())
        .any(|id| GetSkillLevel(&r.skills, *id) > 0)
}
impl Monk {
    /// 清除技能在本房登记的命中对象身份、等待队列与未发送的连按通知。
    pub(in crate::jobs) fn clear_room(&mut self) {
        self.objects.reset();
        self.pull = None;
        self.contacts = Default::default();
        self.jab = Default::default();
        self.jab_rate = None;
    }
    /// 76CCAD 在共用直拳冲击入口写完原 ATK 后追加硬拳精通。
    pub(in crate::jobs) fn physical_entry(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() == Some(State::LuckyStraight) {
            self.protect(r, m, true)?
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "monk_test.rs"]
mod tests;
