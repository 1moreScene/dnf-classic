//! 44B480 的帧统计、BB7E30 的自动选档和 93B3A0 的发射器倍率。
use crate::{numeric::truncate_i32, random::interpolate_range};
use dnf_pvf::{particle::ParticleDocument, town::Layer};

pub struct EffectMonitor {
    last: Option<u32>,
    frames: u32,
    samples: u32,
    streak: u8,
    score: f32,
    selected: Option<u32>,
    grade: usize,
    last_choice: u32,
}

impl EffectMonitor {
    /// BB83D0 在构造时读取系统时钟，手动和自动切换不重置这个时刻。
    pub fn new(tick: u32) -> Self {
        Self {
            last: None,
            frames: 0,
            samples: 0,
            streak: 0,
            score: 0.,
            selected: None,
            grade: 0,
            last_choice: tick,
        }
    }

    /// 44B878 每个外层帧调用一次，长帧只采一个样本，下降量按完整百毫秒数计算。
    pub fn update(
        &mut self,
        option: u32,
        mut time: impl FnMut() -> u32,
        mut tick: impl FnMut() -> u32,
    ) {
        let last = *self.last.get_or_insert_with(|| {
            let start = time();
            time(); // 44B49E 的另一组帧统计独立计时。
            start
        });
        let now = time();
        if now >= last.wrapping_add(100) {
            let elapsed = now.wrapping_sub(last);
            let fps = f64::from(self.frames) * 1000. / f64::from(elapsed);
            if fps > 20. {
                self.streak = (u16::from(self.streak) + 1).max(2) as u8;
            } else {
                if self.streak <= 1 {
                    self.score = (f64::from(self.score)
                        - f64::from(elapsed / 100) * f64::from(0.1_f32))
                    .max(0.) as f32;
                }
                // 44B568..44B571 的 setns、dec、and 在旧值为零时写入 FF。
                self.streak = if self.streak == 0 { u8::MAX } else { 0 };
            }
            if self.samples % 10 == 0 && fps >= 25. && self.streak >= 2 {
                self.score = (self.score + 0.05).min(1.);
            }
            self.samples = self.samples.wrapping_add(1);
            self.frames = 0;
            self.last = Some(now);
        }
        self.frames = self.frames.wrapping_add(1);
        if self.selected != Some(option) {
            self.selected = Some(option);
            self.grade = option as usize;
        }
        if option == 3 {
            tick();
            if self.last_choice.wrapping_add(5000) < tick() {
                self.last_choice = tick();
                self.grade = usize::from(self.score > 0.35) + usize::from(self.score > 0.70);
            }
        }
    }

    /// 场景只读同一帧结果，离线装载或刚改动选项时立即使用选项原值。
    pub fn frame(&self, option: u32) -> EffectFrame {
        EffectFrame {
            grade: if self.selected == Some(option) {
                self.grade
            } else {
                option as usize
            },
            score: self.score,
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EffectFrame {
    pub grade: usize,
    pub score: f32,
    /// 普通、远景、中景、近景的世界原点投影，以当前可见画幅的首列为零。
    pub origins: Option<[[i32; 2]; 4]>,
    /// 93B491..93B645 的水平距离按当前画幅归一化。独立回放保留原版宽度。
    pub view_width: i32,
    pub local_owner: bool,
    pub room_start: bool,
}
impl Default for EffectFrame {
    /// 独立调用的发射器没有外层帧统计，沿用 93D4E0 的单位倍率。
    fn default() -> Self {
        Self {
            grade: 0,
            score: 1.,
            origins: None,
            view_width: crate::world::VIEW_WIDTH,
            local_owner: false,
            room_start: false,
        }
    }
}

impl EffectFrame {
    /// 51BE10、51BE50 的四套投影同时供创建点反算和离屏距离计算使用。
    pub(crate) fn layer_origin(&self, d: &ParticleDocument) -> Option<[i32; 2]> {
        let origins = self.origins?;
        Some(origins[match d.layer.as_deref().and_then(|v| Layer::parse(v).ok()) {
            Some(Layer::Distantback) => 1,
            Some(Layer::Middleback) => 2,
            Some(Layer::Close) => 3,
            _ => 0,
        }])
    }

    /// 93B491..93B645 对未旋转的创建区域做投影，距离与寿命分别截断为千分数。
    fn distance_rate(&self, d: &ParticleDocument, center: [f32; 3], life: i32) -> f64 {
        let Some([x, y]) = self.layer_origin(d) else {
            return 1.;
        };
        let [cx, cy, cz] = center.map(|v| v as i32);
        let [w, h, z] =
            std::array::from_fn(|i| d.area[i].wrapping_mul(super::particle::SCALE[i]) / 100 / 2);
        let left = x + cx - w;
        let top = y + cy - cz - h - z;
        let right = x + cx + w;
        let bottom = y + cy - cz + h + z;
        let width = self.view_width;
        let dx = if right < 0 {
            -right
        } else {
            (left - (width - 1)).max(0)
        };
        // 93B5CF 的第二次比较仍读横向左端 ECX。
        let dy = if bottom < 0 {
            -bottom
        } else if left >= width {
            top - 479
        } else {
            0
        };
        let dx = dx as f32 * (1. / width as f32);
        let dy = f64::from(dy) * f64::from(1. / 480_f32);
        let distance = if f64::from(dx) > dy { dx } else { dy as f32 };
        let extent = truncate_i32(interpolate_range(0., 2., life, 5000) * 1000.);
        interpolate_range(1., 0., truncate_i32(f64::from(distance) * 1000.), extent)
    }

    /// 93B3A0 先判断类型和寿命，再按负载、屏幕距离、来源与发射量依次调整。
    pub(crate) fn factor(&self, d: &ParticleDocument, center: [f32; 3], freq: f32) -> f32 {
        let low = d.effect_rate.unwrap_or([100; 3])[0];
        if low == 100 || d.kind == "[passive object]" {
            return 1.;
        }
        let mut life = d.life.unwrap_or_default();
        if d.landing == "[vanish]" && (life == 0 || life > 2000) {
            life = 2000;
        }
        if life == 0 {
            return 1.;
        }
        let min = f64::from(0.1_f32);
        let base = if self.room_start {
            1.
        } else {
            (min + (1. - min) * f64::from(self.score)) as f32
        };
        let mut factor = (f64::from(base) * self.distance_rate(d, center, life)) as f32;
        if self.local_owner {
            factor *= 5.;
        }
        let amount = if freq == -1. {
            f64::from(d.max_count)
        } else {
            let end = crate::particle::Emitter::end(d, freq);
            if end == 0 || end > 1000 {
                f64::from(freq)
            } else {
                f64::from(freq) * f64::from(end) * f64::from(0.001_f32)
            }
        };
        let multiplier = if amount < 4. {
            5.
        } else if amount < 8. {
            2.5
        } else {
            1.
        };
        (f64::from(factor) * multiplier * if low >= 70 { 5. } else { 1. }).min(1.) as f32
    }
}
