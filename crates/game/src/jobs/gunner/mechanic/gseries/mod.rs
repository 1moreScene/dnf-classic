//! CNGunner 的 G 系对象。男女枪手共用 79/80/81 施法、改装、攻击、收发及计时，女枪另调 95。
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::jobs::at_gunner::at_mechanic_gseries::GExtension;
use crate::{
    action::{Identity, Key},
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::{SkillShortcut, SkillUseOptions},
        state::{CastingPhase, CharacterState},
    },
    jobs::{basic, common::CountedGauge, player::PlayerCharacter},
    passive_object::{
        ObjectDefinition, ObjectWorld, PassiveObject,
        mechanic_gseries::{Parameters, packed},
        moving,
    },
    skill::{CNRDSkill, SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
};
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::{collections::VecDeque, sync::Arc};
#[path = "../../../at_gunner/mechanic/g0/assembly/mod.rs"]
mod at_mechanic;
#[cfg(test)]
#[path = "../../../at_gunner/mechanic/g0/assembly_test.rs"]
mod at_mechanic_tests;
mod objects;
mod packet;
#[cfg(test)]
#[path = "gseries_test.rs"]
mod tests;

pub(in crate::jobs::gunner) const CORONA: i32 = 79;
pub(in crate::jobs::gunner) const THUNDER: i32 = 80;
pub(in crate::jobs::gunner) const RAPTOR: i32 = 81;
type Stationary = StationaryObjectPacket<0>;
type Bullet = PassiveObjectPacket<ParticleMovement>;

/// 66DCB0、66F6FE、671030、671C30 所有空间参数由当前客户端 SD 读取。
struct Geometry {
    offsets: [[i32; 3]; 2],
    thunder_move: i32,
    overhead: i32,
    max_height: i32,
    tangent: f64,
    max_radius: i32,
    max_round_time: i32,
    move_time: i32,
    transform_time: i32,
}

/// 主物件是当前形态的唯一时钟。改装扣减已用量，不能突破首次读出的总时长。
struct Form {
    skill: i32,
    manager: u32,
    children: Vec<u32>,
    duration: i32,
    age: i32,
    started: i32,
    joint: bool,
    changing: Option<i32>,
    presses: VecDeque<i32>,
    last_shot: Option<i32>,
    rotation: i32,
    charge: Option<crate::interval_timer::IntervalTimer>,
}

impl Form {
    /// 66DC30、66F3B0、670C90 组合本对象时钟与继承自旧形态的时间。
    fn elapsed(&self, now: i32) -> i32 {
        self.age.wrapping_add(now.wrapping_sub(self.started))
    }

    /// 66F7C0、671440 再按键必须已有管理对象和完成装配的子件。
    fn ready(&self, w: &ObjectWorld) -> bool {
        self.joint
            && self.changing.is_none()
            && (self.skill != RAPTOR
                || !self
                    .children
                    .iter()
                    .any(|&id| object(w, id).is_some_and(|o| o.g_in_transit())))
            && (self.skill != THUNDER
                || self
                    .children
                    .iter()
                    .any(|&id| object(w, id).is_some_and(|o| o.g_charged())))
    }

    /// 66E920 在第一秒用对象已经过的时间换算每秒次数，之后只保留最近一秒。
    fn due(&mut self, now: i32, count: u8, interval: [i32; 2]) -> bool {
        let Some(last) = self.last_shot else {
            return true;
        };
        while self
            .presses
            .front()
            .is_some_and(|&at| now.wrapping_sub(at) > 1000)
        {
            self.presses.pop_front();
        }
        let elapsed = now.wrapping_sub(self.started);
        let rate = if elapsed > 0 && elapsed < 1000 {
            self.presses.len() as i32 * 1_000_000 / elapsed
        } else {
            self.presses.len() as i32 * 1000
        };
        let delay = if count == 0 {
            interval[0]
        } else {
            crate::random::interpolate_range(
                interval[0] as f32,
                interval[1] as f32,
                rate,
                i32::from(count) * 1000,
            ) as i32
        };
        now.wrapping_sub(last) >= delay
    }
}

/// 访问时重新查找本地实例，跨帧或换房不保留 Vec 的位置。
fn object(w: &ObjectWorld, id: u32) -> Option<&PassiveObject> {
    w.instances.iter().find(|o| o.id == id && !o.dead)
}

/// 同一角色的管理对象和子件共享其 ObjectWorld，避免跨队员索引。
fn object_mut(w: &mut ObjectWorld, id: u32) -> Option<&mut PassiveObject> {
    w.instances.iter_mut().find(|o| o.id == id && !o.dead)
}

/// 71898E、718A70、718B50 按来源把目标技能号转换成旧对象的解体状态。
fn transform_state(old: i32, new: i32) -> u8 {
    match (old, new) {
        (CORONA, RAPTOR) => 8,
        (_, CORONA) => 6,
        _ => 7,
    }
}

/// 718877…718BAB 只开放准备和出手两个阶段。
fn args(skill: &CNRDSkill, env: &mut PlayerSkillEnvironment) -> [i32; 8] {
    Casting::arguments(
        skill.index,
        GetCastTime(skill, env),
        GetIntData(skill, 0, Some(env)),
        1,
    )
}

pub(crate) struct GSeries {
    definitions: Vec<Arc<ObjectDefinition>>,
    particle: Arc<ParticleDocument>,
    geometry: Geometry,
    female: bool,
    extension: GExtension,
    next_change: i32,
    active: Option<Form>,
    expected: Option<(i32, i32, Option<i32>)>,
}

impl GSeries {
    /// 六个相邻对象号由 610710 分派，G1.ptl 只提供弹道。
    pub(in crate::jobs) fn load(a: &Archive, female: bool) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        let geometry = Geometry {
            offsets: [
                [
                    sd.int("g1 x offset")?,
                    sd.int("g1 y offset")?,
                    sd.int("g1 z offset")?,
                ],
                [
                    sd.int("g2 x offset")?,
                    sd.int("g2 y offset")?,
                    sd.int("g2 z offset")?,
                ],
            ],
            thunder_move: sd.int("g2 transform time")?,
            overhead: sd.int("g3 over head height")?,
            max_height: sd.int("g3 max height")?,
            tangent: f64::from(
                crate::global::math::ToRadian(f64::from(sd.int("g3 max angle")?.rem_euclid(360)))
                    .tan() as f32,
            ),
            max_radius: sd.int("g3 max radius")?,
            max_round_time: sd.int("g3 max round time")?,
            move_time: sd.int("g3 move time")?,
            transform_time: sd.int("g3 transform time")?,
        };
        ensure!(
            geometry.max_radius > 0 && geometry.max_round_time > 0,
            "invalid G3 orbit"
        );
        use crate::passive_object::mechanic_gseries::{CORONA_MANAGER, DRONE};
        let definitions = (CORONA_MANAGER..=DRONE)
            .map(|id| ObjectDefinition::load(a, id).map(Arc::new))
            .collect::<Result<_>>()?;
        Ok(Self {
            definitions,
            particle: moving::load_motion(a, "passiveobject/character/gunner/particle/g1.ptl")?,
            geometry,
            female,
            extension: GExtension::default(),
            next_change: 0,
            active: None,
            expected: None,
        })
    }

    /// 71ABC5 清理计时槽与下次 MP 修正。创建通知迟到时也不能重新绑定已离场的对象。
    pub(in crate::jobs) fn clear(&mut self, r: &mut CharacterRuntime) {
        self.active = None;
        self.expected = None;
        self.extension.on_removed(&mut r.skills);
    }

    /// 725A26…7262E9 同形态输入和改回科罗纳都不经过第二次首次技能消耗。
    pub(in crate::jobs) fn shortcut(
        &self,
        id: i32,
        now: i32,
        w: &ObjectWorld,
    ) -> Option<SkillShortcut> {
        if !(CORONA..=RAPTOR).contains(&id) {
            return None;
        }
        let Some(form) = &self.active else {
            return (id != CORONA).then_some(SkillShortcut::Disabled);
        };
        if form.skill == id {
            return Some(if form.ready(w) {
                SkillShortcut::InputOnly
            } else {
                SkillShortcut::Disabled
            });
        }
        if !form.joint || form.changing.is_some() || now.wrapping_sub(self.next_change) < 0 {
            return Some(SkillShortcut::Disabled);
        }
        (id == CORONA).then_some(SkillShortcut::InputOnly)
    }

    /// 725AF4…725C21 改回科罗纳绕过 +78C。桌面、触屏和实际扣除都从当前等级再取 L5。
    pub(in crate::jobs) fn return_cost(
        &self,
        id: i32,
        skills: &SkillCollection,
        m: &mut SkillModifierChain,
    ) -> Option<i32> {
        if id != CORONA || self.active.as_ref()?.skill == CORONA {
            return None;
        }
        let skill = GetSkill(skills, id)?;
        let cost = GetLevelData(skill, 5, skill.level, Some(m));
        Some(self.extension.return_mp(skills, m, cost))
    }

    /// 首次与改装走公共技能请求。同形态触发只向已存在的物件发送指令。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
        now: i32,
        pos: [i32; 3],
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        for id in CORONA..=RAPTOR {
            if GetSkillLevel(input.skills, id) <= 0
                || matches!(self.shortcut(id, now, w), Some(SkillShortcut::Disabled))
            {
                continue;
            }
            let repeat = self.active.as_ref().is_some_and(|f| f.skill == id);
            if !repeat
                && (!basic::ground_skill_allowed(c) || c.state == CharacterState::NormalAttack)
            {
                continue;
            }
            if input.match_skill(id)?.is_none() {
                continue;
            }
            if repeat {
                let form = self.active.as_mut().unwrap();
                match id {
                    CORONA => form.presses.push_back(now),
                    THUNDER => {
                        let elapsed = now.wrapping_sub(form.rotation);
                        if let Some(manager) = object_mut(w, form.manager) {
                            manager.g_command(3, vec![elapsed], now)?;
                        }
                    }
                    RAPTOR => form.toggle(w, input.environment.network_identity, pos, now)?,
                    _ => unreachable!(),
                }
                return Ok(true);
            }
            if let Some(amount) =
                self.return_cost(id, input.skills, &mut input.environment.modifier)
            {
                let mp = &mut input.usage.mp;
                if amount > mp.value {
                    use crate::character::skill_use::{SkillUseEnvironment, SkillUseFailure};
                    if !input.environment.is_ai() {
                        input.environment.show_failure_message(SkillUseFailure::Mp);
                    }
                    input.environment.signal_mp_or_item_failure();
                    input.environment.startCantUseSkillWarning();
                    return Ok(false);
                }
                if !mp.sendSetMpPacket(
                    mp.value - amount,
                    input.environment.network_identity.is_some(),
                    input.environment,
                )? {
                    return Ok(false);
                }
            } else if !input.use_skill(id, SkillUseOptions::STANDARD)? {
                return Ok(false);
            }
            let request = args(&input.skills.skills[&id], input.environment);
            return Ok(AddSetStatePacketActiveObject(
                q,
                CharacterState::Casting,
                request.to_vec(),
                1,
                true,
            ));
        }
        Ok(false)
    }

    /// 71890D、718A3E、718B1E 只在出手后递增次数。接收席先保留资格，等待控制席发 15h。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        if entry.state != CharacterState::Casting {
            return Ok(false);
        }
        let id = match entry.arguments.as_slice() {
            [0, 0, id @ CORONA..=RAPTOR, ..] => *id,
            [1] if r
                .casting
                .is_some_and(|c| c.item_style == 0 && (CORONA..=RAPTOR).contains(&c.skill)) =>
            {
                r.casting.unwrap().skill
            }
            _ => return Ok(false),
        };
        let skill = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0 && !r.hp.dead)
            .context("unavailable G skill")?;
        if entry.arguments[0] == 0 {
            ensure!(
                entry.arguments == args(skill, env),
                "invalid G casting arguments"
            );
        }
        let cast = Casting::enter_with_rate(r, entry, 4, 1)?;
        let old = self.active.as_ref().map(|f| f.skill);
        if cast.phase == CastingPhase::Preparing {
            let voices = if self.female {
                ["FG_G1", "FG_G1_1", "FG_G2", "FG_G3"]
            } else {
                ["GN_G1", "GN_G1_1", "GN_G2", "GN_G3"]
            };
            r.resources.play(
                voices[if id == CORONA {
                    usize::from(old.is_some())
                } else {
                    (id - CORONA + 1) as usize
                }],
            );
            return Ok(true);
        }
        ensure!(cast.phase == CastingPhase::Casting, "unexpected G phase");
        if old == Some(id) || old.is_none() && id != CORONA {
            return Ok(true);
        }
        let m = &mut env.modifier;
        let now = r.resources.now_ms;
        self.extension.on_cast(&mut r.skills, m, old.is_none());
        let Some(corona) = GetSkill(&r.skills, CORONA) else {
            return Ok(true);
        };
        let duration = if let Some(form) = &mut self.active {
            let interval = GetIntData(corona, 3, Some(m));
            self.next_change = now.wrapping_add(self.extension.cooldown(&r.skills, m, interval));
            if IsMyControlObject(r)
                && let Some(manager) = object_mut(w, form.manager)
            {
                manager.g_command(transform_state(form.skill, id), vec![], now)?;
            }
            form.duration
        } else {
            self.next_change = now;
            GetLevelData(corona, 1, corona.level, Some(m))
        };
        if !IsMyControlObject(r) {
            self.expected = Some((id, duration, old));
        } else if old.is_none() {
            self.create(r, m, w, id, duration, None, 0, None)?;
        }
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 7051AD…7052E1 在三种形态之间共用一个图标位置与改装冷却。
    pub(in crate::jobs) fn gseries_gauge(&self) -> Option<CountedGauge> {
        let g = self.gunner_actions.gseries.as_ref()?;
        let f = g.active.as_ref()?;
        let now = self.runtime.resources.now_ms;
        IsMyControlObject(&self.runtime).then(|| CountedGauge {
            slot: self.ammunition_gauges().count() as i32,
            icon: 16 + 2 * (f.skill - CORONA),
            elapsed: f.elapsed(now),
            duration: f.duration,
            stock: -1,
            highlight_ms: now.wrapping_sub(g.next_change),
            fade: true,
            red: false,
        })
    }
}
