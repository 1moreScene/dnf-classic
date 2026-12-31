//! 775568、77150E 的角色附层，以及 757A40、76083A 创建的独立场景动画。
use crate::jobs::constants::priest as skill_id;
use crate::global::animation::{CreateAnimation, GetFrameStartTime};
use crate::global::effects::flashScreen;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetDirection;
use crate::global::skill::GetSkillLevel;
use super::*;
use crate::{
    animation::AnimationClip,
    character::movement::MovementDirection,
    jobs::player::EffectAnimation,
    particle_scene::{GraphicSource, ParticleScene, Visual},
    passive_object::EffectClip,
};
use dnf_pvf::ani::Animation;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(super) struct Visuals {
    slots: BTreeMap<i32, std::ops::Range<usize>>,
    soul: Vec<(String, Arc<AnimationClip>)>,
    soul_burst: Option<Arc<GraphicSource>>,
    pub(super) soul_buff: Option<Arc<EffectClip>>,
    pending: Option<([i32; 3], i32, bool)>,
    rainbow: Option<(i32, i32, i32)>,
    disappear: Vec<(String, Arc<AnimationClip>)>,
    party_blast: Option<EffectClip>,
}

/// 各角色缓存自己已学的 ANI，重学与换装不重复分配时钟。
fn read(a: &Archive, name: &str) -> Result<(String, Arc<AnimationClip>)> {
    let path = format!("character/priest/effect/animation/{name}.ani");
    let clip = AnimationClip::from_animation(&Animation::parse_for_playback(&a.read(&path)?)?)?;
    Ok((path, Arc::new(clip)))
}

impl Visuals {
    /// 4BA080 在正式播放前改动画实例的翻转类型。按原层槽建立缓存，不改变图像锚点。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let learned = |id| GetSkillLevel(&r.skills, id) > 0;
        for (id, folder, names) in [
            (skill_id::HEAVENLY_MELODY, "hpmaxup", "personalcast1 personalcast2"),
            (
                skill_id::EMBLEM,
                "emblemofsafeguard",
                "emblemofsafeguardcast1 emblemofsafeguardcast2",
            ),
            (skill_id::FOUNTAIN, "fountainoflife", "h_send1 h_send2"),
            (skill_id::REVENGE, "revengeoflight", "cast1 cast2 cast3"),
            (skill_id::HEAVENLY_HARMONY, "hpmaxup", "light_bg"),
            (
                skill_id::GLORY_BLESSING,
                "gloriousbless",
                "cast1 cast2 appear_stick appear_sword appear_floor",
            ),
            (
                skill_id::HEAL_WIND,
                "healwind",
                "healcast1 healcast2 healcast3 healblast1 healblast2 healblast3 healfloor1 healfloor2 guardcast guardloop1 guardloop2 guardloop3 guardloop4 guardloop5 guardlight guardfloor1 guardfloor2 guardfloor3 guardfloor4 guardfloor5 guardfloor6 guardfloor7",
            ),
        ] {
            if !learned(id) || self.slots.contains_key(&id) {
                continue;
            }
            let first = fx.animations.len();
            for (i, name) in names.split_ascii_whitespace().enumerate() {
                let (path, clip) = read(a, &format!("{folder}/{name}"))?;
                let mut animation = CreateAnimation(clip, r.resources.now_ms)?;
                // 7719C8…771A0E 三张准备层保留至换段，771AAF…771B64 出手层各自结束。
                animation.detach_on_finish = !matches!((id, i), (skill_id::HEAL_WIND, 0..=2));
                match (id, i) {
                    (skill_id::HEAVENLY_HARMONY, 0) | (skill_id::HEAL_WIND, 15) => animation.set_flip_type(1),
                    // 771611…771732 的 HealCast 仅前两层展开，HealBlast、HealFloor 全部展开。
                    (skill_id::REVENGE, 2) | (skill_id::HEAL_WIND, 0 | 1 | 3..=7 | 11 | 16..=21) => animation.set_flip_type(3),
                    _ => {}
                }
                let ground = matches!((id, i), (skill_id::GLORY_BLESSING, 4) | (skill_id::HEAL_WIND, 6 | 7 | 15..=21));
                let layer = match (id, i) {
                    (skill_id::HEAVENLY_MELODY, _) | (skill_id::REVENGE, 2) => 2,
                    (skill_id::HEAL_WIND, 0..=8) => 1 + (i % 3) as i32,
                    (skill_id::HEAL_WIND, 10..=13) => i as i32 - 4,
                    _ => 1,
                };
                fx.animations.push(EffectAnimation {
                    variation: None,
                    ground,
                    alpha: None,
                    layer: layer as _,
                    path,
                    animation,
                    attached: false,
                    offset: [0; 2],
                    scale: 1.,
                });
            }
            self.slots.insert(id, first..fx.animations.len());
        }
        if learned(skill_id::HEAVENLY_HARMONY) && self.party_blast.is_none() {
            self.party_blast = Some(EffectClip::load(
                a,
                "character/priest/effect/animation/hpmaxup/partyblast.ani",
            )?);
        }
        if learned(skill_id::HEAL_WIND) && self.disappear.is_empty() {
            self.disappear = (1..=6)
                .map(|i| read(a, &format!("healwind/guardfloordisappear{i}")))
                .collect::<Result<_>>()?;
        }
        if learned(skill_id::SOUL_SACRIFICE) && self.soul.is_empty() {
            self.soul_buff = Some(Arc::new(EffectClip::load(
                a,
                "character/priest/effect/animation/sacrificeofsoulbuff.ani",
            )?));
            self.soul_burst = Some(crate::global::particle::CreateParticleCreater(
                a,
                "character/priest/effect/particle/sacrificeofsoulparticle.ptl",
            )?);
            let mut names="body light_circle angel_normal angel_dodge light_bg angel_rainbow1 angel_rainbow2 ring".to_owned();
            for i in 1..=10 {
                names.push_str(&format!(" light_line{i}"));
            }
            self.soul = names
                .split_ascii_whitespace()
                .map(|name| read(a, &format!("sacrificeofsoul/{name}")))
                .collect::<Result<_>>()?;
        }
        Ok(())
    }

    /// 仅停止此次施法的角色层，独立于正在持续的受体附加。
    pub(super) fn clear(&self, fx: &mut PlayerEffects) {
        for range in self.slots.values() {
            for e in &mut fx.animations[range.clone()] {
                e.attached = false;
            }
        }
    }

    /// 按准备、出手的原图层范围与声音对播放。
    pub(super) fn cast(
        &self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        scene: &mut ParticleScene,
        id: i32,
        release: bool,
    ) -> Result<()> {
        self.clear(fx);
        let (range, voice, sound) = match (id, release) {
            (skill_id::HEAVENLY_MELODY, false) => (0..1, "PR_MELODY", "HW_GET"),
            (skill_id::HEAVENLY_MELODY, true) => (1..2, "", "MOH_OUT"),
            (skill_id::EMBLEM, false) => (0..1, "R_PR_GUARD", "ROL_GET"),
            (skill_id::EMBLEM, true) => (1..2, "", "EOS_OUT"),
            (skill_id::FOUNTAIN, false) => (0..1, "R_PR_HEART", "FOL_GET"),
            (skill_id::FOUNTAIN, true) => (1..2, "", "FOL_OUT_01"),
            (skill_id::LIGHT, false) => (0..0, "PR_LIGHT", "ROL_GET"),
            (skill_id::LIGHT, true) => (0..0, "", "DL_OUT"),
            (skill_id::REVENGE, false) => (0..1, "PR_REVENGE", "GET_01"),
            (skill_id::REVENGE, true) => (1..3, "", ""),
            (skill_id::HEAVENLY_HARMONY, false) => (0..0, "PR_HARMONY", "ROL_GET"),
            (skill_id::HEAVENLY_HARMONY, true) => {
                self.party_blast
                    .as_ref()
                    .context("missing party blast")?
                    .emit(
                        scene,
                        r.position(),
                        GetDirection(&r.resources) == MovementDirection::Right,
                        None,
                        r.resources.now_ms,
                    )?;
                (0..1, "", "HOH_OUT")
            }
            (skill_id::GLORY_BLESSING, false) => (0..1, "", "POPAIN_GET"),
            (skill_id::GLORY_BLESSING, true) => (1..5, "PR_MOONLIGHT", "BOG_OUT"),
            _ => anyhow::bail!("invalid priest cast layers"),
        };
        if !range.is_empty() {
            let group = &mut fx.animations[self.slots[&id].clone()];
            PlayerEffects::start(&mut group[range], r, 1., 0, [0; 2])?;
        }
        for tag in [voice, sound] {
            if !tag.is_empty() {
                r.resources.play(tag);
            }
        }
        Ok(())
    }

    /// 771B6A 用末帧的原图像倍率把恢复法阵对齐到技能直径。
    pub(super) fn wind(
        &self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        release: bool,
        diameter: i32,
    ) -> Result<()> {
        self.clear(fx);
        let slots = &mut fx.animations[self.slots[&skill_id::HEAL_WIND].clone()];
        if release {
            let base = slots[6]
                .animation
                .clip
                .frames
                .last()
                .and_then(|f| f.image_rate_x)
                .unwrap_or(1.);
            PlayerEffects::start(&mut slots[3..6], r, 1., 0, [0, -40])?;
            PlayerEffects::start(
                &mut slots[6..8],
                r,
                diameter as f32 / base / 600.,
                0,
                [0; 2],
            )?;
            PlayerEffects::start(&mut slots[8..9], r, 1., 0, [0; 2])?;
            r.resources.play("HW_OUT");
        } else {
            PlayerEffects::start(&mut slots[..2], r, 1., 0, [0, -40])?;
            PlayerEffects::start(&mut slots[2..3], r, 1., 0, [0; 2])?;
            r.resources.play("PR_HWIND");
            r.resources.play("HW_GET");
        }
        Ok(())
    }

    /// 764BB8 之后改用守护层和第二段直径。各地面动画使用自己的首帧图像倍率。
    pub(super) fn guard(
        &self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        diameter: i32,
    ) -> Result<()> {
        let slots = &mut fx.animations[self.slots[&skill_id::HEAL_WIND].clone()];
        slots[8].attached = false;
        PlayerEffects::start(&mut slots[9..14], r, 1., 0, [-20, -134])?;
        PlayerEffects::start(&mut slots[14..15], r, 1., 0, [0; 2])?;
        for slot in &mut slots[15..] {
            let rate = slot.animation.clip.frames[0].image_rate_x.unwrap_or(1.);
            PlayerEffects::start(
                std::slice::from_mut(slot),
                r,
                diameter as f32 / rate / 400.,
                0,
                [0; 2],
            )?;
        }
        Ok(())
    }

    /// 76083A 销毁时生成独立的六段地面消散图像，原锚点和朝向在场景中保持。
    pub(super) fn end_wind(
        &self,
        r: &CharacterRuntime,
        scene: &mut ParticleScene,
        diameter: i32,
    ) -> Result<()> {
        for (i, (path, clip)) in self.disappear.iter().enumerate() {
            let p = scene.animation(path, clip, r.position(), r.resources.now_ms)?;
            p.scale = diameter as f32 * 0.0025;
            p.motion.right = GetDirection(&r.resources) == MovementDirection::Right;
            if let Visual::Animation(_, anim) = &mut p.visual {
                anim.set_flip_type(if i == 0 { 1 } else { 3 });
            }
        }
        Ok(())
    }

    /// 757A40 的死亡主体和世界附层不依赖死亡动作后续帧，77A408 读取主体第 4 帧。
    pub(super) fn soul(
        &mut self,
        r: &mut CharacterRuntime,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let at = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        for (i, (path, clip)) in self.soul[..7].iter().enumerate() {
            let mut point = r.position();
            if matches!(i, 1..=3 | 5 | 6) {
                point[2] += 120;
            }
            let p = scene.animation(path, clip, point, at)?;
            p.motion.right = GetDirection(&r.resources) == MovementDirection::Right;
            if let Visual::Animation(_, anim) = &mut p.visual {
                match i {
                    0 => {
                        self.pending =
                            Some((point, at.wrapping_add(GetFrameStartTime(anim, 4)), right))
                    }
                    5 => {
                        self.rainbow = Some((
                            at.wrapping_add(GetFrameStartTime(anim, 16)),
                            GetFrameStartTime(anim, 20) - GetFrameStartTime(anim, 16),
                            point[2],
                        ))
                    }
                    4 => anim.set_flip_type(1),
                    _ => {}
                }
            }
        }
        r.resources.play("PR_SACR");
        Ok(())
    }

    /// 仅在死亡主体跨入第 4 帧时发射一次，数量和轨迹均由 PTL 决定。
    pub(super) fn advance_soul(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if let Some((start, span, z)) = self.rainbow {
            let elapsed = now.wrapping_sub(start);
            if elapsed >= 0 {
                // 757CA1…757D36 用第一条虹光的第 16、20 帧作两层的升高时钟。
                let rise = GetUniformVelocity(0., 70., elapsed, span);
                for p in &mut scene.particles {
                    if let Visual::Animation(_, anim) = &p.visual
                        && (Arc::ptr_eq(&anim.clip, &self.soul[5].1)
                            || Arc::ptr_eq(&anim.clip, &self.soul[6].1))
                    {
                        p.motion.spawn.position[2] = (z + rise) as f32;
                    }
                }
                if elapsed >= span {
                    self.rainbow = None;
                }
            }
        }
        if let Some((point, at, right)) =
            self.pending.filter(|(_, at, _)| now.wrapping_sub(*at) >= 0)
        {
            // 77A455…77A60B 在该帧才挂环和十条光线，后五条独立改变 ANI 原始旋转角。
            let mut clock = r.damage.clock;
            for (i, (path, clip)) in self.soul[7..].iter().enumerate() {
                let mut origin = point;
                if i == 0 {
                    origin[2] += 120;
                }
                let p = scene.animation(path, clip, origin, at)?;
                p.motion.right = right;
                if let Visual::Animation(_, anim) = &mut p.visual {
                    if i == 0 {
                        anim.set_flip_type(3);
                    }
                    if i > 5 {
                        let roll = crate::random::next_time_random(
                            None,
                            &mut r.damage.random.borrow_mut(),
                            &mut clock,
                        );
                        anim.rotation_multiplier = ((roll % 230) + 100) as f32 * 0.01;
                    }
                }
            }
            flashScreen(
                fx,
                true,
                crate::character::action_effects::FlashScreen {
                    origin: point,
                    start: at,
                    spans: [0, 0, 450],
                    rgba: [255, 200, 0, 50],
                    effect: 0,
                    layer: dnf_pvf::town::Layer::Bottom,
                },
            );
            scene.emit_burst(
                self.soul_burst
                    .as_ref()
                    .context("missing sacrifice particle")?,
                point,
                at,
            )?;
            self.pending = None;
        }
        Ok(())
    }

    /// 旧房间的主体不再有第 4 帧回调。
    pub(super) fn leave_room(&mut self, fx: &mut PlayerEffects) {
        self.pending = None;
        self.rainbow = None;
        self.clear(fx);
    }
}
