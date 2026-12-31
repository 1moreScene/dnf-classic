//! 737A50、7510E4、75156C、751636。角色持有开关、施法层和来源信息，战斗场景决定目标。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::mage::{self as skill_id, SACRIFICE_SPIRIT_ATTACK_FIRE};

use crate::global::animation::{CreateAnimation, GetCurrentFrameIndex, ProcAnimation, Rewind};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use super::spells::{Spells, Template};
use crate::{
    action::{Identity, Key, Number},
    character::{
        casting::Casting,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState},
    },
    interval_timer::IntervalTimer,
    jobs::player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    passive_object::{EffectClip, MonsterWarning, ObjectDefinition, ObjectWorld, moving},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
use dnf_pvf::{Archive, equipment::ChangeStatus};
use std::collections::BTreeMap;

pub(in crate::jobs::mage) const TARGET_IT_BALL: u16 = 23018;
pub(in crate::jobs::mage) const FIRE_SACRIFICE: u16 = 30550;
pub(in crate::jobs::mage) const DARK_SACRIFICE: u16 = 30551;
pub(in crate::jobs::mage) const NAIAS_WAVE: u16 = 30552;
pub(in crate::jobs::mage) const WISP_THUNDER: u16 = 23019;
pub(in crate::jobs::mage) const MARK_CONTACT: u16 = 48011;

mod objects;
pub use objects::MarkContact;
pub(crate) use objects::Sacrifice;

#[derive(Default)]
pub(in crate::jobs) struct Support {
    layers: BTreeMap<i32, Vec<usize>>,
    templates: BTreeMap<i32, Template>,
    warning: Option<MonsterWarning>,
    whistle: Option<EffectClip>,
    flags: Option<[EffectClip; 3]>,
    frenzy_layers: Option<[EffectClip; 2]>,
    marker: Option<EffectClip>,
    marker_id: Option<u64>,
    paint: Option<std::sync::Arc<crate::particle_scene::GraphicSource>>,
    flag_played: bool,
    mark: Option<Mark>,
    frenzy: Option<Frenzy>,
}

#[derive(Clone)]
pub(crate) struct Frenzy {
    pub start: i32,
    pub end: i32,
    pub radius: i32,
    pub changes: [ChangeStatus; 4],
    pub hp_cost: i32,
    pub penalty: i32,
    pub penalty_ms: i32,
}

pub(crate) struct Mark {
    pub target: Key,
    pub radius: i32,
    expiry: Vec<i32>,
    timer: IntervalTimer,
}

/// 75199D…751AFE 的四项属性共享一次起止时刻。
pub(crate) fn flat(kind: i32, value: i32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, false, value as f32)
}

impl Support {
    /// 仅为角色实际学会的技能预读。多个独立 ANI 走已有角色图层和速度同步。
    pub(in crate::jobs) fn load(
        &mut self,
        pvf: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let learned = |id| GetSkillLevel(&r.skills, id) > 0;
        if learned(skill_id::FOLLOW) && self.whistle.is_none() {
            self.whistle = Some(EffectClip::load(
                pvf,
                "character/mage/effect/animation/followmecast.ani",
            )?);
            self.flags = Some([
                EffectClip::load(pvf, "character/mage/effect/animation/followmeflag1.ani")?,
                EffectClip::load(pvf, "character/mage/effect/animation/followmeflag2.ani")?,
                EffectClip::load(pvf, "character/mage/effect/animation/followmeflag3.ani")?,
            ]);
        }
        if learned(skill_id::SUMMON_MONSTER_RECKLESS) && self.frenzy_layers.is_none() {
            self.frenzy_layers = Some([
                EffectClip::load(
                    pvf,
                    "character/mage/effect/animation/summonmonsterreckless/h_m_up_d.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/mage/effect/animation/summonmonsterreckless/h_m_up_n.ani",
                )?,
            ]);
        }
        if learned(skill_id::TARGET_IT) && self.paint.is_none() {
            self.marker = Some(EffectClip::load(
                pvf,
                "character/mage/effect/animation/targetit.ani",
            )?);
            self.paint = Some(crate::global::particle::CreateParticleCreater(
                pvf,
                "passiveobject/character/mage/particle/targetitballpaint.ptl",
            )?);
        }
        for (id, names) in [
            (skill_id::SACRIFICE_SPIRIT, &["sacrificespirit1", "sacrificespirit2"][..]),
            (
                skill_id::SUMMON_MONSTER_RECKLESS,
                &[
                    "summonmonsterreckless/h_down_d1",
                    "summonmonsterreckless/h_down_n1",
                    "summonmonsterreckless/h_up_d1",
                    "summonmonsterreckless/h_up_n1",
                    "summonmonsterreckless/h_down_d2",
                    "summonmonsterreckless/h_down_n2",
                    "summonmonsterreckless/h_up_d2",
                    "summonmonsterreckless/h_up_n2",
                ][..],
            ),
        ] {
            if !learned(id) || self.layers.contains_key(&id) {
                continue;
            }
            let start = fx.animations.len();
            for (n, name) in names.iter().enumerate() {
                let path = format!("character/mage/effect/animation/{name}.ani");
                let clip = crate::animation::AnimationClip::from_animation(
                    &dnf_pvf::ani::Animation::parse_for_playback(&pvf.read(&path)?)?,
                )?;
                fx.animations.push(EffectAnimation {
                    variation: None,
                    ground: id == skill_id::SACRIFICE_SPIRIT,
                    alpha: None,
                    layer: if id == skill_id::SACRIFICE_SPIRIT { 1 } else { n as i32 + 1 },
                    path,
                    animation: CreateAnimation(clip.into(), r.resources.now_ms)?,
                    attached: false,
                    offset: [0; 2],
                    scale: 1.,
                });
            }
            self.layers
                .insert(id, (start..fx.animations.len()).collect());
        }
        for (id, index, ptl) in [
            (skill_id::TARGET_IT, TARGET_IT_BALL, Some("character/mage/particle/targetitball.ptl")),
            (skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE, FIRE_SACRIFICE, None),
            (
                skill_id::SACRIFICE_SPIRIT_ATTACK_WATER,
                NAIAS_WAVE,
                Some("monster/spirit/particle/naiassacrificeattack.ptl"),
            ),
            (skill_id::SACRIFICE_SPIRIT_ATTACK_DARK, DARK_SACRIFICE, None),
            (skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT, WISP_THUNDER, None),
            (i32::from(MARK_CONTACT), MARK_CONTACT, None),
        ] {
            if !learned(if id == i32::from(MARK_CONTACT) { skill_id::TARGET_IT } else { id }) || self.templates.contains_key(&id) {
                continue;
            }
            self.templates.insert(
                id,
                Template {
                    definition: ObjectDefinition::load(pvf, u32::from(index))?.into(),
                    particle: ptl.map(|p| moving::load_motion(pvf, p)).transpose()?,
                },
            );
        }
        if learned(skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT) && self.warning.is_none() {
            self.warning = Some(MonsterWarning::load(
                pvf,
                &[
                    Number::Fixed(0),
                    Number::Fixed(0),
                    Number::Fixed(250),
                    Number::Fixed(1),
                ],
            )?);
        }
        Ok(())
    }

    /// 7510E4…751BAA：只在出手阶段生成命中物或施加增益，准备时的图层可被打断。
    pub(in crate::jobs) fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        cast: Casting,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let preparing = cast.phase == CastingPhase::Preparing;
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let s = GetSkill(&r.skills, cast.skill)
            .filter(|s| s.level > 0)
            .context("unlearned summoner skill")?;
        let [x, y, z] = r.position();
        if preparing {
            r.resources.play(match cast.skill {
                skill_id::SACRIFICE_SPIRIT => "R_WZ_SACRIFICE_SPIRIT",
                skill_id::TARGET_IT => "WZ_CATCH_HIM",
                skill_id::SUMMON_MONSTER_RECKLESS => "R_WZ_HWANSU",
                _ => anyhow::bail!("unsupported summoner cast"),
            });
        }
        if let Some(slots) = self.layers.get(&cast.skill) {
            for (n, &slot) in slots.iter().enumerate() {
                if cast.skill == skill_id::SUMMON_MONSTER_RECKLESS && preparing != (n < 4) || cast.skill == skill_id::SACRIFICE_SPIRIT && !preparing {
                    continue;
                }
                let a = &mut fx.animations[slot];
                Rewind(&mut a.animation, now)?;
                ProcAnimation(&mut a.animation, now)?;
                a.attached = true;
                if cast.skill == skill_id::SACRIFICE_SPIRIT {
                    a.offset = [GetIntData(s, 0, Some(m)), 0];
                    a.scale = GetLevelData(s, 0, s.level, Some(m)) as f32 * (1. / 140.);
                }
            }
        }
        if preparing {
            return Ok(());
        }
        match cast.skill {
            skill_id::SACRIFICE_SPIRIT => {
                r.resources.play("SPIRIT_SACRIFICE");
                let dx = GetIntData(s, 0, Some(m));
                r.common_skills.sacrifice = Some(Sacrifice {
                    level: s.level,
                    derivatives: std::array::from_fn(|i| {
                        GetSkillLevel(&r.skills, SACRIFICE_SPIRIT_ATTACK_FIRE + i as i32)
                    }),
                    center: [x + if right { dx } else { -dx }, y, 0],
                    radius: GetLevelData(s, 0, s.level, Some(m)) / 2,
                    duration: GetLevelData(s, 1, s.level, Some(m)),
                    limit: GetIntData(s, 1, Some(m)).max(0) as usize,
                    resist: std::array::from_fn(|i| GetLevelData(s, i as i32 + 2, s.level, Some(m))),
                    start: now,
                });
            }
            skill_id::TARGET_IT if IsMyControlObject(r) => {
                let t = self.templates.get(&skill_id::TARGET_IT).context("missing TargetItBall")?;
                let mut doc = t
                    .particle
                    .as_deref()
                    .context("missing TargetItBall PTL")?
                    .clone();
                doc.life = Some(GetLevelData(s, 5, s.level, Some(m)));
                let position = [x + if right { 44 } else { -44 }, y, z + 60];
                let p = PassiveObjectPacket {
                    owner: r.network_identity.unwrap_or([u16::MAX, 0]),
                    identity: [u16::MAX, 0],
                    secondary: [u16::MAX, 0],
                    index: TARGET_IT_BALL,
                    parameter: 0,
                    data: vec![],
                    motion: moving::movement(&doc, position, right)?,
                };
                Spells::moving(t, r, world, doc.into(), p, m, false)?;
            }
            skill_id::SUMMON_MONSTER_RECKLESS => {
                // 751927…751939 读取出手第一层的总时长。
                if let Some(slots) = self.layers.get(&skill_id::SUMMON_MONSTER_RECKLESS) {
                    let duration = fx.animations[slots[4]].animation.clip.duration_ms();
                    world.outputs.push((
                        0,
                        [x, y, z],
                        right,
                        crate::action::Command::Shake([2, duration]),
                    ));
                }
                self.frenzy = Some(Frenzy {
                    start: now,
                    end: now.wrapping_add(GetLevelData(s, 0, s.level, Some(m))),
                    radius: GetIntData(s, 0, Some(m)),
                    hp_cost: GetIntData(s, 3, Some(m)),
                    penalty: GetIntData(s, 1, Some(m)),
                    penalty_ms: GetIntData(s, 2, Some(m)),
                    changes: std::array::from_fn(|i| {
                        flat(
                            [stat::STRENGTH, stat::INTELLIGENCE, stat::ATTACK_SPEED, stat::MOVE_SPEED][i],
                            GetLevelData(s, i as i32 + 1, s.level, Some(m)),
                        )
                    }),
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// 73BA07 达到第二帧后在施法者身前独立创建动画，不让后续身体动作回拨它。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if GetState(&r.action) != CharacterState::Buff
            || r.common_skills.preparing_skill() != Some(skill_id::FOLLOW)
        {
            self.flag_played = false;
        } else if !self.flag_played
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|v| GetCurrentFrameIndex(&v) >= 2)
            && let Some(ani) = &self.whistle
        {
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            let [x, y, z] = r.position();
            world.effects.push(ani.CreateDrawOnlyObject(
                now,
                [x + if right { 17 } else { -17 }, y, z + 81],
                right,
            )?);
            self.flag_played = true;
        }
        for (skill, slots) in &self.layers {
            if GetState(&r.action) != CharacterState::Casting
                || r.casting.is_none_or(|c| c.skill != *skill)
            {
                for &i in slots {
                    fx.animations[i].attached = false;
                }
            }
        }
        if r.hp.dead
            || self
                .frenzy
                .as_ref()
                .is_some_and(|f| now.wrapping_sub(f.end) >= 0)
        {
            self.frenzy = None;
        }
        if r.hp.dead {
            self.mark = None;
        }
        if let Some(mark) = &mut self.mark {
            mark.expiry.retain(|&end| now.wrapping_sub(end) < 0);
            if mark.expiry.is_empty() {
                self.mark = None;
            }
        }
        if let Some(id) = self.marker_id {
            if let Some(mark) = &self.mark {
                if let Some(fx) = world.effects.iter_mut().find(|fx| fx.registration == id) {
                    fx.scale = 0.8 + 0.2 * mark.expiry.len() as f32;
                }
            } else {
                world.effects.retain(|fx| fx.registration != id);
                self.marker_id = None;
            }
        }
        Ok(())
    }

    /// 目标身份只能在本房间内使用。主人身上的限时效果另由自身计时器控制。
    pub(in crate::jobs) fn leave_room(&mut self) {
        self.mark = None;
        self.marker_id = None;
        self.flag_played = false;
    }
}

impl CharacterRuntime {
    /// 5DB6D0 先检查 ATK 的 +1C、+00、+08、+EC，再读取 +2B8 的活动来源。
    pub(crate) fn follow_defense(&mut self, attack: &crate::attack::AttackInfo, source: Key) {
        if self.common_skills.active(skill_id::FOLLOW) && attack.can_counter_attack() {
            self.common_skills.follow_contact = Some((self.resources.now_ms, source));
        }
    }
}

impl PlayerCharacter {
    /// 754510 每位法师同一时刻至多指定一个受体，客户端据此查找实际控制者。
    pub fn mark_target(&self) -> Option<Key> {
        self.summoner_orders().0.map(|m| m.target)
    }

    /// 5DBB10 和 5E55B0 使用的原 ANI，只共享片段，各召唤物独立推进。
    pub(crate) fn summon_layers(&self) -> (Option<&[EffectClip; 3]>, Option<&[EffectClip; 2]>) {
        let Some(mage) = self.profession.mage() else {
            return (None, None);
        };
        (
            mage.support.flags.as_ref(),
            mage.support.frenzy_layers.as_ref(),
        )
    }

    /// +37C 依据直接来源查询一次本人的指令，控制者和召唤者可分属不同席位。
    pub(crate) fn summoner_orders(&self) -> (Option<&Mark>, Option<&Frenzy>) {
        let Some(mage) = self.profession.mage().filter(|_| !self.runtime.hp.dead) else {
            return (None, None);
        };
        (mage.support.mark.as_ref(), mage.support.frenzy.as_ref())
    }

    /// 7545D4、5DA020：同目标按上限淘汰最早一层，更换目标先清空旧层，各层独立过期。
    pub(crate) fn target_it_contact(
        &mut self,
        i: usize,
        target: Key,
        stuck: bool,
        height: i32,
    ) -> Result<()> {
        if stuck || !self.objects.instances[i].target_it_contact() {
            return Ok(());
        }
        self.install_target_it(target, self.objects.instances[i].position(), height)
    }

    /// 69F472 成功命中才喷出颜料，怪物和角色共用同一份印记层数及期限。
    pub(crate) fn install_target_it(
        &mut self,
        target: Key,
        position: [i32; 3],
        height: i32,
    ) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        let r = &self.runtime;
        let now = r.resources.now_ms;
        let Some(s) = GetSkill(&r.skills, skill_id::TARGET_IT).filter(|s| s.level > 0) else {
            return Ok(());
        };
        if let Some(source) = &mage.support.paint {
            self.particles.emit_burst(source, position, now)?;
        }
        let state = &mut mage.support.mark;
        if state.as_ref().is_some_and(|v| v.target != target) {
            *state = None;
            if let Some(id) = mage.support.marker_id.take() {
                self.objects.effects.retain(|fx| fx.registration != id);
            }
        }
        // 5D9620、5D9730 按受体高度加五，层数变化只缩放同一动画。
        if mage.support.marker_id.is_none()
            && let Some(clip) = &mage.support.marker
            && let Key::Character(id) | Key::Monster(id) = target
        {
            let base = self
                .objects
                .action_scene()
                .iter()
                .find(|c| c.key == target)
                .map_or(position, |c| c.position);
            let mut fx = clip.AddDrawOnlyAniFromParent(now, base, [0, 0, height + 5], true)?;
            fx.follow_target = Some(id);
            mage.support.marker_id = Some(fx.registration);
            self.objects.effects.push(fx);
        }
        let interval = GetLevelData(s, 1, s.level, None);
        let mark = state.get_or_insert_with(|| Mark {
            target,
            radius: 0,
            expiry: Vec::new(),
            timer: IntervalTimer::new(interval, -1, false, true),
        });
        mark.radius = GetLevelData(s, 4, s.level, None);
        // 5D9A20 即使重挂在同一个目标上，也重设周期并清空已启动标志。
        mark.timer.setParameter(interval, -1, false, true);
        mark.timer.reset();
        mark.expiry.retain(|&end| now.wrapping_sub(end) < 0);
        mark.expiry.push(now.wrapping_add(GetLevelData(
            s,
            0,
            s.level,
            Some(&mut self.skill_environment.modifier),
        )));
        let limit = GetIntData(s, 1, None).max(0) as usize;
        mark.expiry.drain(..mark.expiry.len().saturating_sub(limit));
        Ok(())
    }
}
