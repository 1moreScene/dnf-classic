//! CNMage 74 陨星幻灭。准备时只建立准星和法阵，释放后由控制席按两只计时器产生晶石。
use crate::jobs::constants::mage::{self as skill_id, ELEMENTAL_WEAK};

use crate::global::animation::{
    CurrentAnimationProc, GetCurrentAnimation, IsPause, ProcAnimation, Rewind,
};
use crate::global::attack::SetCustomDamageType;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::spells::{Spells, Template};
use crate::{
    character::{
        StateRequestQueue,
        action_effects::MonoLayer,
        action_entry::{ActionEntryEnvironment, ActionMotion},
        actions::CommonActionControl,
        casting::Casting,
        runtime::CharacterRuntime,
        runtime_resources::{ActionOutput, CharacterResources},
        state::{CastingPhase, CharacterState, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::player::{EffectAnimation, PlayerEffects},
    numeric::truncate_i32,
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld, moving},
    random::interpolate_range,
    skill::{SkillModifierChain, SkillSource},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, passive_network};
use dnf_pvf::{Archive, town::Layer};
use std::collections::{BTreeSet, VecDeque};

pub(super) const ELEMENTAL_SHOWER: std::ops::RangeInclusive<u16> = 23033..=23036;

#[derive(Default)]
pub(in crate::jobs) struct Awakening {
    pub(in crate::jobs) quality: usize,
    templates: Vec<Template>,
    area: Option<usize>,
    times: [i32; 2],
    active: Option<Shower>,
    tolerance: Vec<std::sync::Arc<crate::particle_scene::GraphicSource>>,
}

struct Shower {
    weights: [i32; 4],
    apc: bool,
    sample: IntervalTimer,
    drop: IntervalTimer,
    diameter: i32,
    history: VecDeque<[i32; 2]>,
    final_at: Option<i32>,
    exit_at: Option<i32>,
}

/// 7501BE 先用未裁剪的总和计算比例，再按技能声明门槛裁剪，权重相同取第一项。
fn threshold(mut weights: [i32; 4], minimum: i32) -> ([i32; 4], usize) {
    let total = weights.iter().sum::<i32>();
    if total == 0 {
        return ([1; 4], 0);
    }
    let mut strongest = 0;
    for i in 0..4 {
        if weights[i] * 100 / total < minimum {
            weights[i] = 0;
        }
        if weights[i] > weights[strongest] {
            strongest = i;
        }
    }
    (weights, strongest)
}

/// 750140..7501B8 读取静态列 14 开始的技能和权重，使用与元素点燃相同的 DDBDB8。
fn groups(r: &CharacterRuntime, m: &mut SkillModifierChain) -> ([i32; 4], usize) {
    let s = &r.skills.skills[&skill_id::ELEMENTAL_SHOWER];
    let mut weights = [0; 4];
    for column in (14..crate::global::skill::GetCustomIntDataSize(s) as i32 - 1).step_by(2) {
        let id = GetIntData(s, column, Some(m));
        if let Some(group) = super::element_group(id)
            && let Some(skill) = GetSkill(&r.skills, id)
        {
            weights[group] += skill.level * GetIntData(s, column + 1, Some(m));
        }
    }
    threshold(weights, GetIntData(s, 8, Some(m)))
}

/// 72C1F0 按火、冰、暗、光的顺序逐项扣除本次余数。
fn choose(weights: [i32; 4], draw: u32) -> usize {
    let total = weights.iter().sum::<i32>();
    if total == 0 {
        return 0;
    }
    let mut n = (draw % total as u32) as i32;
    weights
        .iter()
        .position(|&weight| {
            n -= weight;
            n < 0
        })
        .unwrap_or(0)
}

/// 73B561 调用 4A6090，纵向差先除以 S5/S4 并截断，再开方。移动加快时散布变小。
fn diameter(
    pos: [i32; 2],
    points: &VecDeque<[i32; 2]>,
    [speed, initial, minimum, maximum]: [i32; 4],
) -> i32 {
    let ratio = initial as f32 / speed as f32;
    let distance = points
        .iter()
        .map(|&[x, y]| {
            let dx = pos[0] - x;
            let dy = truncate_i32(f64::from(pos[1] - y) / f64::from(ratio));
            truncate_i32(f64::from(dx * dx + dy * dy).sqrt())
        })
        .max()
        .unwrap_or(0);
    let velocity = distance * 1000 / (50 * 20);
    GetUniformVelocity(
        maximum as f32,
        minimum as f32,
        velocity,
        truncate_i32(f64::from(speed) * f64::from(0.8f32)))
}

/// 73B780、73B8DC 的纵向投影沿用 102A120，末轮以减负值展开。
fn scatter([x, y]: [i32; 2], radius: i32, angle: i32) -> [i32; 2] {
    let (sin, cos) = crate::global::math::ToRadian(angle as f64).sin_cos();
    [
        x + truncate_i32(f64::from(cos as f32) * f64::from(radius)),
        y + truncate_i32(f64::from(sin as f32) * 29. * f64::from(radius) * f64::from(0.01_f32)),
    ]
}

/// 72DC00 对同一元素的两个独立固定攻击力各做一次 72D990。主参数是落下攻击力。
fn payload(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    group: usize,
    finisher: bool,
) -> (i32, [u8; 7]) {
    let s = &r.skills.skills[&skill_id::ELEMENTAL_SHOWER];
    let column = if finisher { 3 } else { 0 };
    let mut attack = |i| {
        let value = GetPower(s, i, Some(m));
        SkillSource {
            skills: &r.skills,
            modifier: m,
        }
        .element_mastery_fixed(group, skill_id::ELEMENTAL_SHOWER, value)
    };
    let explosion = attack(column + 1);
    let drop = attack(column);
    let mut data = [0; 7];
    data[..4].copy_from_slice(&explosion.to_le_bytes());
    data[4..6]
        .copy_from_slice(&(GetIntData(s, 12 + i32::from(finisher), Some(m)) as u16).to_le_bytes());
    data[6] = finisher.into();
    (drop, data)
}

impl Awakening {
    /// 732B7C..732C90 平常跟随准星，末轮保留最后的落点，退出前 500 毫秒再回到角色。
    pub(in crate::jobs) fn camera_position(&self, r: &CharacterRuntime) -> Option<[i32; 3]> {
        let active = self.active.as_ref()?;
        let [x, y, z] = r.position();
        let [cx, cy] = if let Some(exit) = active.exit_at {
            let [tx, ty] = *active.history.back()?;
            let elapsed = r.resources.now_ms.wrapping_sub(exit).wrapping_add(500);
            let pan = |a: i32, b: i32| GetUniformVelocity(a as f32, b as f32, elapsed, 500);
            [pan(tx, x), pan(ty, y)]
        } else {
            r.cursor_position()?
        };
        Some([cx, cy, z])
    }

    /// 7305B7..7306B7 法阵随状态计时淡入、往复，末轮剩余时间小于 300 毫秒时再淡出。
    fn area_alpha(r: &CharacterRuntime, phase: CastingPhase, exit: Option<i32>) -> Result<u8> {
        let age = crate::character::charge::ChargeTime::elapsed(&r.resources);
        let value = if phase == CastingPhase::Preparing && age <= 300 {
            interpolate_range(0., 255., age, 300)
        } else if let Some(end) = exit
            && r.resources.now_ms >= end.wrapping_sub(300)
        {
            interpolate_range(
                255.,
                0.,
                r.resources.now_ms.wrapping_sub(end).wrapping_add(300),
                300,
            )
        } else {
            let phase =
                crate::animation::triangle_phase(age.saturating_sub(300).max(0) as u64, 300)?;
            interpolate_range(255., 150., phase as i32, 300)
        };
        Ok(truncate_i32(value) as u8)
    }

    /// 对象按角色资源装载一次，改等级时保留已经挂接的实例和独立时钟。
    pub(in crate::jobs) fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if self.tolerance.is_empty() && GetSkillLevel(&r.skills, ELEMENTAL_WEAK) > 0 {
            self.tolerance = ["fire", "water", "dark", "light"]
                .into_iter()
                .map(|element| {
                    crate::global::particle::CreateParticleCreater(
                        a,
                        &format!(
                            "common/commoneffect/particle/elemental_tolerance_{element}_down.ptl"
                        ),
                    )
                })
                .collect::<Result<_>>()?;
        }
        if self.area.is_some() || GetSkillLevel(&r.skills, skill_id::ELEMENTAL_SHOWER) <= 0 {
            return Ok(());
        }
        let doc = moving::load_motion(a, "character/mage/particle/elementalshower.ptl")?;
        self.templates = ELEMENTAL_SHOWER
            .map(|index| {
                Ok(Template {
                    definition: ObjectDefinition::load(a, u32::from(index))?.into(),
                    particle: Some(doc.clone()),
                })
            })
            .collect::<Result<_>>()?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?;
        self.times = [sd.int("es cast ani time")?, sd.int("es blast ani time")?];
        let path = "character/mage/effect/animation/elementalshowerarea.ani";
        let mut animation = EffectClip::load(a, path)?.start(r.resources.now_ms)?;
        animation.set_flip_type(3);
        // 7502DE..7502F5 的第七参为零，单帧法阵在 62 毫秒后仍由施法者持有。
        animation.detach_on_finish = false;
        self.area = Some(effects.animations.len());
        effects.animations.push(EffectAnimation {
            variation: None,
            ground: true,
            alpha: None,
            layer: 0,
            path: path.into(),
            animation,
            attached: false,
            offset: [0, 0],
            scale: 1.,
        });
        Ok(())
    }

    /// 74FFEA 分开准备与释放，释放段不重建移动光标，不用静态列 0 作为蓄力上限。
    pub(in crate::jobs) fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        cast: Casting,
        _fraction: i32,
        _args: &[i32],
        m: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let s = &r.skills.skills[&skill_id::ELEMENTAL_SHOWER];
        if cast.phase == CastingPhase::Preparing {
            let [radius, sx, sy, diameter] = [2, 3, 4, 5].map(|i| GetIntData(s, i, Some(m)));
            let (weights, strongest) = groups(r, m);
            let [x, y, _] = r.position();
            let apc = world
                .action_scene()
                .iter()
                .any(|c| c.kind == crate::action::Kind::Apc && c.network == r.network_identity);
            if !apc {
                r.AddAimPointMark(x, y, sx, sy, radius)?;
            }
            r.set_target_cursor_size(diameter)?;
            let area =
                &mut effects.animations[self.area.context("ElementalShower area not loaded")?];
            Rewind(&mut area.animation, now)?;
            ProcAnimation(&mut area.animation, now)?;
            area.animation.rgb_override =
                Some([[255, 30, 30], [35, 35, 255], [150, 0, 255], [100, 100, 255]][strongest]);
            area.scale = radius as f32 * (1. / 302.);
            area.alpha = Some(0);
            area.attached = true;
            let mut fade = MonoLayer::new(r.position(), Layer::Bottom, 0, 128);
            fade.fade_in(now, 300, [radius, radius * 29 / 2 / 100]);
            effects.mono_layer = Some(fade);
            world.reset_shower_shake();
            r.resources.play("ARCTICF_MCIRCLE");
            r.resources
                .outputs
                .push(ActionOutput::StatusLoop("ASTORM_LOOP".into(), 24));
            r.resources.play("WZ_ASTORM");
            self.active = Some(Shower {
                weights,
                apc,
                diameter,
                history: VecDeque::with_capacity(20),
                sample: IntervalTimer::new(50, -1, false, true),
                drop: IntervalTimer::new(0, 0, false, true),
                final_at: None,
                exit_at: None,
            });
        } else {
            let active = self
                .active
                .as_mut()
                .context("ElementalShower without preparation")?;
            active.drop = IntervalTimer::new(
                GetIntData(s, 0, Some(m)),
                GetLevelData(s, 2, s.level, Some(m)),
                false,
                true,
            );
            // +30C → 72DB30，技能类 0、74 且阶段 1 时直接拒绝抓取，准备段仍走 4BC280。
            r.skill_effects.ungrabbable = true;
            SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
        }
        Ok(())
    }

    /// 741025..741052 仅本机在最后的收招时间到达后发站立，接收端等待状态通知。
    pub(in crate::jobs) fn process(
        &self,
        c: &CommonActionControl,
        res: &CharacterResources,
        q: &mut StateRequestQueue,
        _held: &BTreeSet<i32>,
    ) -> bool {
        if c.controlling
            && c.state == CharacterState::Casting
            && c.pause_kind != PauseKind::Full
            && self
                .active
                .as_ref()
                .and_then(|a| a.exit_at)
                .is_some_and(|t| res.now_ms >= t)
        {
            AddSetStatePacketActiveObject(q, CharacterState::Standing, vec![], 0, true);
            return true;
        }
        false
    }

    /// 74352B..743567 只回收施法持有物，已落下的每颗晶石继续由 OBJ 按爆炸末帧撤销。
    pub(in crate::jobs) fn clear(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if self.active.take().is_some() {
            if let Some(i) = self.area {
                effects.animations[i].attached = false;
            }
            effects.mono_layer = None;
            r.RemoveAimPointMark();
            r.skill_effects.ungrabbable = false;
            r.resources.stop_sound_group(24);
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 73B3B0 使用 mage.sd 的动作时长交替重启动作 2；最后一轮后停在抛出动作。
    fn pose(active: &mut Shower, r: &mut CharacterRuntime, thresholds: [i32; 2]) -> Result<()> {
        let now = r.resources.now_ms;
        let motions = &mut r.resources.motions;
        let Some((body, clock)) = GetCurrentAnimation(motions) else {
            return Ok(());
        };
        if IsPause(clock) {
            return Ok(());
        }
        let prepare = body.action == ActionMotion::ThrowPrepare;
        if (!prepare && active.exit_at.is_some())
            || clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms())
                < thresholds[usize::from(!prepare)]
        {
            return Ok(());
        }
        let action = if prepare {
            ActionMotion::ThrowRelease
        } else {
            ActionMotion::ThrowPrepare
        };
        let next = motions
            .body_motion(action, 2)
            .context("missing ElementalShower throw motion")?;
        motions.setCurrentAnimation(Some(next))?;
        motions.restart(now)?;
        CurrentAnimationProc(motions, now)?;
        Ok(())
    }

    /// 72DD62 和 944F0D 共用完整运动块。附加字节经验证后才登记独立对象。
    fn spawn(
        t: &Template,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        peer: bool,
        weights: [i32; 4],
        quality: usize,
    ) -> Result<()> {
        let doc = t
            .particle
            .as_ref()
            .context("missing ElementalShower motion")?;
        let before = world.instances.len();
        Spells::moving(t, r, world, doc.clone(), p, m, peer)?;
        if let Some(o) = world.instances.get_mut(before) {
            let mut global = crate::particle_scene::ParticleRandom {
                state: r.damage.random.clone(),
                clock: r.damage.clock,
            };
            o.shower_trails(
                quality,
                || global.next_value(),
                |draw| choose(weights, draw),
            );
        }
        Ok(())
    }

    /// 73B949 普通轮随机取半径和角度，末轮按 360/S10 等分。两种生成共用元素与朝向抽样。
    fn spawn_at(
        templates: &[Template],
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        weights: [i32; 4],
        point: [i32; 2],
        finisher: bool,
        quality: usize,
    ) -> Result<()> {
        let group = choose(weights, r.damage.random_value());
        let t = templates
            .get(group)
            .context("missing ElementalShower definition")?;
        let doc = t.particle.as_ref().context("missing ElementalShower PTL")?;
        let (parameter, data) = payload(r, m, group, finisher);
        let right = r.damage.random_value() % 2 == 0;
        let p = PassiveObjectPacket {
            owner: r.network_identity.unwrap_or([u16::MAX, 0]),
            identity: [u16::MAX, 0],
            secondary: [u16::MAX, 0],
            index: t.definition.index as u16,
            parameter,
            motion: moving::movement(doc, [point[0], point[1], doc.creation_pos[2]], right)?,
            data: data.to_vec(),
        };
        Self::spawn(t, r, world, m, p, false, weights, quality)
    }

    /// 73B47E..73B979 两个 CNTimer 各按原计划时间最多前进一步。普通轮最后一个计划时刻建立 S9 期限。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(active) = &mut self.active else {
            return Ok(());
        };
        let Some(cast) = r.casting.filter(|c| c.skill == skill_id::ELEMENTAL_SHOWER) else {
            return Ok(());
        };
        if let Some(i) = self.area {
            effects.animations[i].alpha = Some(Self::area_alpha(r, cast.phase, active.exit_at)?);
        }
        if cast.phase != CastingPhase::Casting {
            return Ok(());
        }
        Self::pose(active, r, self.times)?;
        if !IsMyControlObject(r) || active.exit_at.is_some() {
            return Ok(());
        }
        let now = r.resources.now_ms;
        // 4E48A0 先取 APC 的活动目标。找不到目标时仍用传入的角色坐标生成晶石。
        let point = if active.apc {
            world
                .action_scene()
                .iter()
                .find(|c| c.kind == crate::action::Kind::Apc && c.network == r.network_identity)
                .and_then(|c| c.ai_target)
                .and_then(|key| {
                    world
                        .action_scene()
                        .iter()
                        .find(|c| c.key == key && c.alive)
                })
                .map(|c| [c.position[0], c.position[1]])
        } else {
            r.cursor_position()
        };
        let s = &r.skills.skills[&skill_id::ELEMENTAL_SHOWER];
        if active.sample.isOnEvent(now)
            && let Some(point) = point
        {
            active.diameter = diameter(
                point,
                &active.history,
                [4, 5, 6, 7].map(|i| GetIntData(s, i, Some(m))),
            );
            r.set_target_cursor_size(active.diameter)?;
            if active.history.len() == 20 {
                active.history.pop_front();
            }
            active.history.push_back(point);
        }
        let point = point.unwrap_or_else(|| {
            let [x, y, _] = r.position();
            [x, y]
        });
        let s = &r.skills.skills[&skill_id::ELEMENTAL_SHOWER];
        if let Some(at) = active.final_at {
            if now < at {
                return Ok(());
            }
            let [delay, count, radius] = [1, 10, 11].map(|i| GetIntData(s, i, Some(m)));
            ensure!(count > 0, "invalid final ElementalShower count");
            for i in 0..count {
                let at = scatter(point, radius, 90 + i * (360 / count));
                Self::spawn_at(
                    &self.templates,
                    r,
                    world,
                    m,
                    active.weights,
                    at,
                    true,
                    self.quality,
                )?;
            }
            let exit = now.wrapping_add(delay);
            active.exit_at = Some(exit);
            active.history.push_back(point);
            r.RemoveAimPointMark();
            if let Some(fade) = effects.mono_layer.as_mut() {
                fade.fade(exit.wrapping_sub(300), 300, Layer::Bottom, 0, 128, true);
            }
        } else if active.drop.isOnEvent(now) {
            let radius_limit = active.diameter / 2 - 30;
            ensure!(radius_limit > 0, "invalid ElementalShower radius");
            let radius = (r.damage.random_value() % radius_limit as u32) as i32 + 1;
            let angle = (r.damage.random_value() % 360) as i32;
            if active.drop.count() == active.drop.getEventMaxCount() {
                active.final_at = active
                    .drop
                    .getLastEventTime()
                    .map(|at| at.wrapping_add(GetIntData(s, 9, Some(m))));
            }
            Self::spawn_at(
                &self.templates,
                r,
                world,
                m,
                active.weights,
                scatter(point, radius, angle),
                false,
                self.quality,
            )?;
        }
        Ok(())
    }

    /// 接收端不按本地准星再抽样。核对席位、等级和精通后的伤害、末轮标记、比例及完整 PTL。
    pub(in crate::jobs) fn receive_moving(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
        quality: usize,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || Some(p.owner) != r.network_identity
            || p.secondary != [u16::MAX, 0]
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.identity == p.owner
            || world
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
            || GetSkillLevel(&r.skills, skill_id::ELEMENTAL_SHOWER) <= 0
            || !ELEMENTAL_SHOWER.contains(&p.index)
            || p.data.len() != 7
            || p.data[6] > 1
            // APC 生成限制按直接创建者校验。公共创建入口被拦截时不应把这份 15h 当成已接收。
            || !world.permits_creation(Some(crate::action::Key::Character(p.owner)), u32::from(p.index))
        {
            return Ok(false);
        }
        let group = usize::from(p.index - *ELEMENTAL_SHOWER.start());
        let Some(t) = self.templates.get(group) else {
            return Ok(false);
        };
        let doc = t.particle.as_ref().context("missing ElementalShower PTL")?;
        let (parameter, data) = payload(r, m, group, p.data[6] == 1);
        let weights = self
            .active
            .as_ref()
            .map_or_else(|| groups(r, m).0, |a| a.weights);
        if weights[group] <= 0
            || parameter != p.parameter
            || data.as_slice() != p.data
            || p.motion.position[2] != doc.creation_pos[2]
            || moving::movement(doc, p.motion.position, p.motion.right)? != p.motion
        {
            return Ok(false);
        }
        Self::spawn(t, r, world, m, p, true, weights, quality)?;
        Ok(true)
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 5D6980 先排除 STUCK、空元素与无伤害碰撞，13 个允许对象按 D48B7C 原表取值。
    pub(crate) fn weak_target(
        &mut self,
        index: usize,
        now: i32,
    ) -> Option<crate::action::appendage::elemental_weak::Target> {
        self.profession.mage()?.awakening.weak_target(
            &self.runtime,
            &mut self.skill_environment.modifier,
            self.objects.instances.get(index)?,
            now,
        )
    }
}

impl Awakening {
    /// 753BD7 的附加对象由技能等级维持，目标上限是 S0，抗性变化和期限为 L0 至 L2。
    pub(in crate::jobs) fn weak_target(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        o: &crate::passive_object::PassiveObject,
        now: i32,
    ) -> Option<crate::action::appendage::elemental_weak::Target> {
        use crate::action::appendage::elemental_weak::{Reduction, Target};
        if self.tolerance.is_empty()
            || !matches!(
                o.definition.index,
                23023 | 23021 | 23012 | 23015 | 23013 | 23014 | 23027 | 23025 | 23020 | 23033
                    ..=23036
            )
        {
            return None;
        }
        let attack = o.attack.as_ref().filter(|a| a.has_damage())?;
        let group = *attack.elemental_properties.first()? as usize;
        let source = self.tolerance.get(group)?.clone();
        let s = GetSkill(&r.skills, ELEMENTAL_WEAK).filter(|s| s.level > 0)?;
        let [points, floor, duration] = [0, 1, 2].map(|i| GetLevelData(s, i, s.level, Some(m)));
        Some(Target {
            limit: GetIntData(s, 0, Some(m)),
            start: now,
            duration,
            source,
            emitter: None,
            change: Reduction {
                group,
                points,
                floor,
            },
        })
    }
}

#[cfg(test)]
#[path = "awakening_test.rs"]
mod tests;
