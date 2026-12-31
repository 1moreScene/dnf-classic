//! 6AD383…6AD4F5 生成的光剑各自独立计时和绘制，只有法阵主体能登记攻击。
use crate::global::animation::{AnimationProc, GetAnimationFrameIndex, IsEnd, Rewind, SetfRotateAngle};
use super::*;
use crate::character::action_effects::FlashScreen;
use dnf_pvf::town::Layer;

/// 6AD3BC、6AD3F6、6AD432 分别索引 DC85E0、DC8640、DC8680。
const TRAJECTORIES: [([i32; 3], [i32; 2], bool); 8] = [
    ([105, -45, 272], [0, -45], false),
    ([-87, 10, 215], [140, 10], false),
    ([253, 30, 248], [10, 30], true),
    ([-102, -30, 295], [110, -30], false),
    ([137, 20, 214], [-40, 20], false),
    ([-192, 40, 212], [20, 40], false),
    ([37, -10, 222], [-140, -10], false),
    ([-274, -20, 195], [-40, -20], true),
];

pub(super) struct Swords {
    stars: [EffectClip; 3],
    blades: [EffectClip; 3],
    offsets: [i32; 4],
}

impl Swords {
    /// 6ACC40 取未写在 OBJ 附层表中的独立动画。6AC096 的位移从第一帧原始锚点起算。
    pub(super) fn load(a: &Archive) -> Result<Box<Self>> {
        let path = "passiveobject/character/priest/animation/judgement/sword1.ani";
        let ani = Animation::parse_for_playback(&a.read(path)?)?;
        ensure!(ani.frames.len() >= 4, "missing Judgement sword frames");
        Ok(Box::new(Self {
            stars: [
                EffectClip::load(
                    a,
                    "passiveobject/character/priest/animation/judgement/star1.ani",
                )?,
                EffectClip::load(
                    a,
                    "passiveobject/character/priest/animation/judgement/star2.ani",
                )?,
                EffectClip::load(
                    a,
                    "passiveobject/character/priest/animation/judgement/star3.ani",
                )?,
            ],
            blades: [
                EffectClip::load(a, path)?,
                EffectClip::load(
                    a,
                    "passiveobject/character/priest/animation/judgement/sword2.ani",
                )?,
                EffectClip::load(
                    a,
                    "passiveobject/character/priest/animation/judgement/sword3.ani",
                )?,
            ],
            offsets: std::array::from_fn(|i| {
                ani.frames[0].image_position[1] - ani.frames[i].image_position[1]
            }),
        }))
    }
}

pub(super) struct Circle {
    timers: [IntervalTimer; 8],
    beams: [Option<(u64, i32)>; 8],
    stars: [Option<u64>; 8],
    pub(super) flashes: Vec<FlashScreen>,
}

impl Circle {
    /// 6AD34C 仅本机角色拥有长时黑底。物件退出时，底层随实例注销。
    pub(super) fn new(o: &PassiveObject, now: i32) -> Box<Self> {
        let mut flashes = Vec::new();
        if o.native_controls() {
            crate::global::effects::addFlashScreen(&mut flashes, FlashScreen {
                origin: o.position(),
                start: now,
                spans: [160, 60000, 100],
                rgba: [0, 0, 0, 100],
                effect: 0,
                layer: Layer::Bottom,
            });
        }
        Box::new(Self {
            timers: std::array::from_fn(|i| {
                let mut timer = IntervalTimer::new(1000, -1, false, true);
                timer.resetInstant(i as i32 * 150);
                timer
            }),
            stars: [None; 8],
            beams: [None; 8],
            flashes,
        })
    }
    /// 6ABF90 只修改单个剑实例的运行时延迟。视觉随机取原 92B830，不能消费角色的命中随机序列。
    pub(super) fn advance(
        &mut self,
        o: &mut PassiveObject,
        t: &Template,
        now: i32,
        age: i32,
        active: bool,
    ) -> Result<()> {
        let src = t.swords.as_ref().context("missing Judgement visuals")?;
        for effect in &mut o.scene_effects {
            effect.advance(now)?;
            if let Some((_, distance)) = self
                .beams
                .iter()
                .flatten()
                .find(|(id, _)| *id == effect.registration)
                && let Some(frame @ 1..=3) = GetAnimationFrameIndex(&effect.animation)
            {
                effect.animation.image_position_offset[1] =
                    src.offsets[frame] + distance + if frame == 3 { 140 } else { 60 };
            }
        }
        o.scene_effects.retain(|v| !IsEnd(&v.animation));
        if !active {
            return Ok(());
        }
        let [x, y, z] = o.position();
        let dir = if o.motion.right { 1 } else { -1 };
        for (i, ([ox, oy, oz], [tx, ty], small)) in TRAJECTORIES.into_iter().enumerate() {
            let origin = [x + dir * ox, y + oy, z + oz];
            if !self.timers[i].isOnEvent(age) {
                if let Some(reg) = self.stars[i]
                    && !o.scene_effects.iter().any(|v| v.registration == reg)
                {
                    let mut star = src.stars[1].CreateDrawOnlyObject(now, origin, true)?;
                    if small {
                        star.scale = 0.5;
                    }
                    self.stars[i] = Some(star.registration);
                    o.scene_effects.push(star);
                }
                continue;
            }
            if let Some(old) = self.stars[i].take() {
                o.scene_effects.retain(|v| v.registration != old);
            }
            let mut star = src.stars[0].CreateDrawOnlyObject(now, origin, true)?;
            if let Some(sound) = star.animation.take_frame_sound() {
                o.class_sound(sound);
            }
            if small {
                star.scale = 0.5;
            }
            self.stars[i] = Some(star.registration);
            o.scene_effects.push(star);
            let mut next = |n: i32| {
                crate::random::next_time_random(None, &mut o.random, &mut || now as u32) as i32 % n
            };
            let target = [x + tx * dir + next(60) - 30, y + ty + next(10) - 5, 0];
            let dx = (target[0] - origin[0]) as f32;
            let dy = (target[1] - origin[1] + origin[2]) as f32;
            let distance = dx.hypot(dy) as i32;
            let flight = (distance * 1000) as f32 * (1. / 2200.);
            for (slot, clip) in src.blades.iter().enumerate() {
                let mut sword =
                    clip.CreateDrawOnlyObject(now, if slot == 0 { origin } else { target }, true)?;
                let frames = &mut Arc::make_mut(&mut sword.animation.clip).frames;
                let delay = if slot == 0 {
                    flight as i32
                } else {
                    flight as i32 - frames[1].delay_ms
                };
                crate::global::animation::SetFrameDelayTime(&mut frames[0], delay);
                Rewind(&mut sword.animation, now)?;
                AnimationProc(&mut sword.animation, now)?;
                if slot == 0 {
                    self.beams[i] = Some((sword.registration, distance));
                    SetfRotateAngle(&mut sword.animation, crate::global::math::Atan2(dx, dy));
                    // 6AC2D4…6AC322 两个缩小的星体按起点横坐标截断，其余从星体高度开始。
                    sword.world_clip = Some(Box::new(crate::passive_object::WorldClip {
                        left: (small && origin[0] <= target[0]).then_some(origin[0]),
                        right: (small && origin[0] > target[0]).then_some(origin[0]),
                        top: (!small).then_some([origin[1], origin[2]]),
                        bottom: Some([target[1], target[2]]),
                    }));
                } else if slot == 2 {
                    sword.animation.set_flip_type(3);
                    sword.ground = true;
                }
                o.scene_effects.push(sword);
            }
        }
        Ok(())
    }
    /// 6ABF40 在所有已登记的星体上播放第三个动作，不再生成光剑。
    pub(super) fn finish(&mut self, o: &mut PassiveObject, t: &Template, now: i32) -> Result<()> {
        let src = t.swords.as_ref().context("missing Judgement stars")?;
        for star in &mut o.scene_effects {
            if self.stars.contains(&Some(star.registration)) {
                *star = src.stars[2].CreateDrawOnlyObject(now, star.position, true)?;
            }
        }
        crate::global::effects::addFlashScreen(&mut self.flashes, FlashScreen {
            origin: o.position(),
            start: now,
            spans: [0, 0, 80],
            rgba: [255, 255, 255, 100],
            effect: 2,
            layer: Layer::Cover,
        });
        Ok(())
    }
    /// 6ADE3A 短时白光和原黑底的最后阶段同帧开始。
    pub(super) fn explosion(&mut self, now: i32, pos: [i32; 3]) {
        for f in &mut self.flashes {
            if f.layer == Layer::Bottom {
                f.start = now;
                f.spans = [0, 0, 100];
            }
        }
        crate::global::effects::addFlashScreen(&mut self.flashes, FlashScreen {
            origin: pos,
            start: now,
            spans: [0, 0, 240],
            rgba: [255, 255, 255, 150],
            effect: 2,
            layer: Layer::Cover,
        });
    }
}

impl PassiveObject {
    /// 与其他全屏效果共用渲染端的层序、有效时长和宽屏裁剪。
    pub fn judgement_flashes(&self) -> impl Iterator<Item = &FlashScreen> {
        self.crusader_attack
            .iter()
            .filter(|_| !self.dead)
            .filter_map(|v| {
                if let Phase::Judgement { circle, .. } = &v.phase {
                    Some(circle)
                } else {
                    None
                }
            })
            .flat_map(|circle| circle.flashes.iter())
    }
}

impl Template {
    /// 6AD53C 挂载天使与长矛。6AD7B7 为风的六个实例分别写帧延迟和高度。
    pub(super) fn angel(&self, o: &mut PassiveObject, now: i32) -> Result<()> {
        for (i, layer) in (15..=25).zip([0, 1, -1, 2, 3, 4, 4, 2, 3, 2, 3]) {
            self.layer(o, i, now, layer, false, i == 18, 1., [0; 2])?;
        }
        self.layer(o, 33, now, -2, false, false, 1., [0, -250])?;
        for i in 34..=38 {
            self.layer(o, i, now, 5, false, false, 1., [0, -230])?;
            let jitter = crate::random::next_time_random(None, &mut o.random, &mut || now as u32)
                as i32
                % 20
                - 10;
            o.attached.last_mut().unwrap().clock.rotation =
                crate::global::math::ToRadian(((i - 34) * 360 / 5) as f32 + jitter as f32);
        }
        for (i, dy) in [0, 50, 115, 160, 175, 175].into_iter().enumerate() {
            self.layer(o, 26 + i, now, 5, false, false, 1., [0, -dy])?;
            let a = &mut o.attached.last_mut().unwrap().clock;
            a.setFrameDelay(0, 50 + 80 * i as i32)?;
            Rewind(a, now)?;
            AnimationProc(a, now)?;
        }
        Ok(())
    }
}
