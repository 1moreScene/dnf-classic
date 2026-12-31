//! 6A0680 是两遍绘制。黑色光线按末端纵坐标分到球体前后，只有长光柱受 549050 裁剪。
use crate::global::animation::{
    AnimationProc, GetAnifRotateAngle, GetAnimationFrameIndex, GetFrameStartTime, IsEnd,
    Rewind, SetAnimationCurrentTimeByFrame, SetfRotateAngle,
};
use super::*;
use crate::character::action_effects::CNDrawTail;
use std::cell::RefCell;

/// 92B830 的显示抽样不会参与战斗参数或改变命中次数。
fn random(r: &mut SeededRandom, now: i32, n: i32) -> i32 {
    crate::random::next_time_random(None, r, &mut || now as u32) as i32 % n
}

/// 69FFE0 覆盖发光束的实例大小和第一帧等待，后四帧从初角向末角转动。
fn ray(layer: &mut AttachedAnimation, randoms: &mut SeededRandom, now: i32) -> Result<[f32; 2]> {
    let size = interpolate_range(0.6, 1.8, random(randoms, now, 100), 99) as f32;
    let start = crate::global::math::getRandomFloat(0, 360, 1., || crate::random::next_time_random(None, randoms, &mut || now as u32));
    let delta = interpolate_range(-30., 30., random(randoms, now, 100), 99) as i32;
    layer.clock.setFrameDelay(0, random(randoms, now, 500))?;
    Rewind(&mut layer.clock, now)?;
    layer.clock.setImageRate([size; 2]);
    AnimationProc(&mut layer.clock, now)?;
    SetfRotateAngle(&mut layer.clock, crate::global::math::ToRadian(start));
    Ok([
        GetAnifRotateAngle(&layer.clock),
        crate::global::math::ToRadian(delta as f32),
    ])
}

impl Field {
    /// 6A1686 只覆盖指定动画的交换类型。复用已有地面光圈时保留其时钟及最后一帧的淡出。
    pub(super) fn layers(
        &mut self,
        state: u8,
        now: i32,
        res: &Resources,
        layers: &mut Vec<AttachedAnimation>,
        rng: &mut SeededRandom,
    ) -> Result<()> {
        let mut previous = std::mem::take(layers)
            .into_iter()
            .map(Some)
            .collect::<Vec<_>>();
        let old = std::mem::take(&mut self.slots);
        let mut add = |slot: usize, layer: i32, dy: i32| -> Result<()> {
            let clip = &res.clips[slot];
            let mut a = if let Some(index) = old.iter().position(|&i| i == slot) {
                let mut a = previous[index]
                    .take()
                    .context("duplicate Apocalypse slot")?;
                if matches!((state, slot), (APOCAL_CHARGE, 4) | (APOCAL_END, 43)) {
                    SetAnimationCurrentTimeByFrame(&mut a.clock, 3, now)?;
                    AnimationProc(&mut a.clock, now)?;
                }
                a
            } else {
                let mut a = clip.start(now, 0.)?;
                a.clock.detach_on_finish = false;
                match slot {
                    2 => a.ground = true,
                    4 | 43 => {
                        a.ground = true;
                        a.scale = self.diameters[usize::from(slot == 43)] as f32 * (1. / 600.);
                        a.clock.set_flip_type(3);
                    }
                    6..=8 => a.clock.set_flip_type(1),
                    9..=10 => a.clock.set_flip_type(4),
                    11..=22 => {
                        SetfRotateAngle(
                            &mut a.clock,
                            ((slot as i32 - 11) * 30 + random(rng, now, 5)) as f32,
                        );
                        a.clock.rotation = crate::global::math::ToRadian(GetAnifRotateAngle(&a.clock));
                        a.clock
                            .sample_elapsed(random(rng, now, clip.clip.duration_ms()), now)?;
                    }
                    23..=34 => self.beam_angles[slot - 23] = ray(&mut a, rng, now)?,
                    35..=39 | 48..=53 => {
                        let (start, count) = if slot < 40 { (35, 5) } else { (48, 6) };
                        SetfRotateAngle(&mut a.clock, crate::global::math::ToRadian(random(rng, now, 360) as f32));
                        a.clock.sample_elapsed(
                            clip.clip.duration_ms() * (slot - start) as i32 / count,
                            now,
                        )?;
                    }
                    41 => a.clock.set_flip_type(3),
                    46 => {
                        Arc::make_mut(&mut a.clock.clip).frames[0].delay_ms +=
                            self.laser_ms - clip.clip.duration_ms();
                        Rewind(&mut a.clock, now)?;
                        AnimationProc(&mut a.clock, now)?;
                    }
                    _ => {}
                }
                a
            };
            a.offset[1] = dy;
            a.layer = layer;
            if state == APOCAL_BUFF && (6..=39).contains(&slot) {
                a.clock.alpha_rate = Some(1);
            }
            if state == APOCAL_CHARGE && slot >= 44 {
                a.clock.alpha_rate = Some(0);
            }
            if state == APOCAL_LASER {
                a.clock.alpha_rate = None;
            }
            self.slots.push(slot);
            layers.push(a);
            Ok(())
        };
        match state {
            APOCAL_APPEAR => {
                for slot in 2..=4 {
                    add(slot, 1, 0)?;
                }
            }
            APOCAL_BUFF | APOCAL_CHARGE => {
                add(4, 1, 0)?;
                for slot in 5..=39 {
                    add(slot, 0, -300)?;
                }
                if state == APOCAL_CHARGE {
                    for slot in 40..=42 {
                        add(slot, slot as i32 - 39, -300)?;
                    }
                    add(43, 1, 0)?;
                    for slot in 44..=45 {
                        add(slot, 0, -300)?;
                    }
                }
            }
            APOCAL_LASER => {
                add(43, 1, 0)?;
                for slot in (48..=53).chain(44..=47) {
                    add(slot, 0, -300)?;
                }
                self.beams = Some(Beams::new(res, now, self.grade, self.laser_ms)?);
            }
            APOCAL_END => {
                self.beams = None;
                add(43, 1, 0)?;
                add(60, 3, -300)?;
                add(58, 2, res.finish_y)?;
                add(59, 1, res.finish_y)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 6A06FC、6A0853、6A0AD1 球体高度由出现动画槽 7 决定。6A1C22 的独立爆光寿命由自身 ANI 管理。
    pub(super) fn advance(
        &mut self,
        state: u8,
        age: i32,
        now: i32,
        res: &Resources,
        layers: &mut [AttachedAnimation],
        rng: &mut SeededRandom,
        origin: [i32; 3],
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let fade = match state {
            APOCAL_BUFF => interpolate_range(1., 255., age, 150) as u8,
            APOCAL_CHARGE => interpolate_range(255., 0., age, 150) as u8,
            _ => 255,
        };
        for (&slot, a) in self.slots.iter().zip(layers.iter_mut()) {
            if slot == 3 {
                let elapsed = age - GetFrameStartTime(&a.clock, 7);
                a.offset[1] =
                    -(interpolate_range(0., 275., elapsed, a.clock.clip.frames[7].delay_ms) as i32);
            }
            if (5..=39).contains(&slot) {
                a.clock.alpha_rate = Some(if slot == 5 && fade > 0 { 255 } else { fade });
            }
            if state == APOCAL_CHARGE && (44..=45).contains(&slot) {
                a.clock.alpha_rate = Some(interpolate_range(0., 255., age, 200) as u8);
            }
            if (23..=34).contains(&slot) {
                let angles = &mut self.beam_angles[slot - 23];
                if IsEnd(&a.clock) {
                    *angles = ray(a, rng, now)?;
                }
                let frame = GetAnimationFrameIndex(&a.clock)
                    .unwrap_or_default()
                    .saturating_sub(1);
                SetfRotateAngle(&mut a.clock, angles[0] + angles[1] * frame as f32 / 3.);
            } else if IsEnd(&a.clock) && matches!(slot,35..=39|48..=53) {
                let angle = crate::global::math::ToRadian(random(rng, now, 360) as f32);
                let delay = a.clock.clip.duration_ms();
                let elapsed = if slot < 40 {
                    a.clock.visual_elapsed_ms(delay as u64) as i32 % delay
                } else {
                    0
                };
                Rewind(&mut a.clock, now)?;
                SetfRotateAngle(&mut a.clock, angle);
                a.clock.sample_elapsed(elapsed, now)?;
            }
            if IsEnd(&a.clock) && matches!(slot, 2 | 4 | 43 | 60) {
                a.clock.alpha_rate = Some(0);
            }
        }
        let Some(beams) = self.beams.as_mut() else {
            return Ok(());
        };
        beams.advance(age, now, self.laser_ms)?;
        if self.sparks.isOnEvent(age) && age <= paths::delay(self.laser_ms, 5000) {
            let [dx, dy] = beams.points[self.sparks.count() as usize % 8];
            let scale = interpolate_range(0.8, 1.2, random(rng, now, 100), 99) as f32;
            let mut spark = res.spark.CreateDrawOnlyObject(
                now,
                [origin[0] + dx, origin[1] + dy, 0],
                random(rng, now, 2) != 0,
            )?;
            spark.scale = scale;
            for part in &res.spark_parts {
                let mut layer = part.start(now, 0.)?;
                layer.scale = scale;
                spark.attached.push(layer);
            }
            effects.push(spark);
        }
        Ok(())
    }
}

struct Trail {
    shape: CNDrawTail,
    frames: Vec<WorldAnimation>,
}
pub(super) struct Beams {
    points: [[i32; 2]; 8],
    clips: Vec<AttachedAnimation>,
    trails: RefCell<Vec<Trail>>,
    age: i32,
}

impl Beams {
    /// 6A1783…6A195B 八组独立的 CNDrawTail 按档位取 5、15、25 段，图形和透明度随距离变化。
    fn new(res: &Resources, now: i32, grade: usize, duration: i32) -> Result<Self> {
        let mut clips = res.clips[54..=57]
            .iter()
            .map(|clip| clip.start(now, 0.))
            .collect::<Result<Vec<_>>>()?;
        clips[3].clock.set_flip_type(3);
        let count = [5, 15, 25][grade];
        let mut trails = Vec::with_capacity(8);
        for _ in 0..8 {
            let mut frames = Vec::with_capacity(count as usize);
            for i in 0..count {
                let slot = (interpolate_range(1., 5., i, count) as usize).min(4);
                let mut frame = res.trails[slot - 1].CreatePooledObject(now, [0; 3], true)?;
                frame.animation.alpha_rate = Some(interpolate_range(255., 50., i, count) as u8);
                frames.push(frame);
            }
            let shape =
                CNDrawTail::distance_records((0..frames.len()).map(|i| (i, 10)).collect(), false);
            trails.push(Trail { shape, frames });
        }
        Ok(Self {
            clips,
            points: std::array::from_fn(|i| paths::sample(i, 0, duration)),
            trails: RefCell::new(trails),
            age: 0,
        })
    }

    /// 6A0160 每个点用相同的激光经过时间求两轴，不依据客户端绘制帧率积分。
    fn advance(&mut self, age: i32, now: i32, duration: i32) -> Result<()> {
        self.age = age;
        self.points = std::array::from_fn(|i| paths::sample(i, age, duration));
        for clip in &mut self.clips {
            AnimationProc(&mut clip.clock, now)?;
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 6A03C0 计算锚点、转角和屏幕底裁剪位置。AD9230 的方向参数固定为零，朝向仅改变物件的发布坐标。
    pub fn draw_apocalypse_beams(
        &self,
        ground: bool,
        front: bool,
        mut draw: impl FnMut(usize, &str, &CNRDAnimation, [i32; 2], Option<i32>) -> Result<()>,
    ) -> Result<()> {
        let Some(f) = self.apocalypse.as_ref() else {
            return Ok(());
        };
        let Some(b) = f.beams.as_ref() else {
            return Ok(());
        };
        for (i, &[x, y]) in b.points.iter().enumerate() {
            // 4A771B → 6A0B80 → 6A0580。落点只在地面附层之后画一次，独立于空中两遍。
            if ground {
                if front && b.age >= 70 {
                    draw(i * 3 + 2, &b.clips[3].path, &b.clips[3].clock, [x, y], None)?;
                }
                continue;
            }
            if (y >= 0) != front {
                continue;
            }
            let theta = crate::global::math::Atan2(f64::from(x), f64::from(300 + y)) as f32;
            let distance =
                interpolate_range(40., 25., y.abs(), (f.diameters[1] as f32 * 0.15) as i32) as f32;
            let (sin, cos) = f64::from(theta).sin_cos();
            let pivot = [
                (sin * f64::from(distance)) as i32,
                (cos * f64::from(distance)) as i32 - 300,
            ];
            let bottom = interpolate_range(pivot[1] as f32, y as f32, b.age, 70) as i32;
            let mut beam = b.clips[2].clock.clone();
            SetfRotateAngle(&mut beam, theta);
            draw(i * 3, &b.clips[2].path, &beam, pivot, Some(bottom))?;
            let glow = &b.clips[usize::from(IsEnd(&b.clips[0].clock))];
            draw(i * 3 + 1, &glow.path, &glow.clock, pivot, None)?;
        }
        Ok(())
    }

    /// 6A05E8 只在 +A78 起点之后维护拖尾。重复绘制不会重复增加同一个世界坐标样本。
    pub fn draw_apocalypse_tails(
        &self,
        now: i32,
        mut draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        let Some(f) = self.apocalypse.as_ref() else {
            return Ok(());
        };
        let Some(b) = f.beams.as_ref() else {
            return Ok(());
        };
        if b.age < paths::delay(f.laser_ms, 5500) {
            return Ok(());
        }
        let [x, y, _] = self.position();
        for (i, (tail, [dx, dy])) in b.trails.borrow_mut().iter_mut().zip(b.points).enumerate() {
            tail.shape.advance([x + dx, y + dy, 0]);
            for (n, _, pos, angle) in tail.shape.rotated_samples() {
                let length = tail.frames.len();
                let frame = &mut tail.frames[n];
                frame.position = pos;
                AnimationProc(&mut frame.animation, now)?;
                SetfRotateAngle(&mut frame.animation, angle);
                draw(i * length + n, frame)?;
            }
        }
        Ok(())
    }
}

impl Field {
    /// 6A1A52、6A21F6、6A23A6 仅根角色的本机视角登记。6A2384、6A2677 只收回当前珠子拥有的底层。
    pub(super) fn flash(&mut self, state: u8, now: i32, origin: [i32; 3]) {
        use crate::character::action_effects::FlashScreen;
        use dnf_pvf::town::Layer;
        if !self.local {
            return;
        }
        let make = |spans, rgba, effect, layer| FlashScreen {
            origin,
            start: now,
            spans,
            rgba,
            effect,
            layer,
        };
        match state {
            APOCAL_APPEAR => self
                .flashes
                .push(make([300, 60000, 0], [0, 100, 200, 40], 2, Layer::Bottom)),
            APOCAL_BUFF => self
                .flashes
                .push(make([0, 0, 500], [255, 255, 255, 30], 2, Layer::Cover)),
            APOCAL_CHARGE => {
                self.flashes.clear();
                self.flashes
                    .push(make([0, 0, 300], [0, 0, 0, 90], 0, Layer::Cover));
                self.flashes
                    .push(make([300, 60000, 300], [0, 0, 0, 80], 0, Layer::Bottom));
            }
            APOCAL_END => {
                for f in &mut self.flashes {
                    if f.layer == Layer::Bottom {
                        f.start = now;
                        f.spans = [0, 0, f.spans[2]];
                    }
                }
            }
            _ => {}
        }
    }
}
impl PassiveObject {
    /// 600F60 的全屏视觉不受世界坐标裁剪，退房或物件被销毁时不会遗留长时底层。
    pub fn apocalypse_flashes(
        &self,
    ) -> impl Iterator<Item = &crate::character::action_effects::FlashScreen> {
        self.apocalypse
            .iter()
            .filter(|_| !self.dead)
            .flat_map(|f| f.flashes.iter())
    }
}
