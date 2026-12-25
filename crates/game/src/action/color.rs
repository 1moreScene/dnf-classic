//! AF20B8 的颜色附加对象和 AE331C 的动作着色都通过 AD7F30 设置主体 ANI。
use super::*;
use crate::{numeric::truncate_i32, random::interpolate_range};

#[derive(Clone, Copy, Debug, Default)]
pub struct ColorChange {
    channels: [[Option<u8>; 4]; 2],
    size: [Option<f32>; 2],
    change: Option<i32>,
    life: Option<i32>,
}
impl ColorChange {
    /// AF9B56 的字段顺序可变，重复项覆盖先前值。AF23D3 起逐项检查负值。
    pub(super) fn parse(fields: &[Declaration], i: &mut usize) -> Result<Self> {
        let mut effect = Self::default();
        loop {
            let d = next(fields, i)?;
            if d.tag == "[/COLOR CHANGE EFFECT]" {
                return Ok(effect);
            }
            let n = d.integer(0)?;
            let channel = match d.tag.as_str() {
                "[EFFECT RED START]" => (0, 0),
                "[EFFECT RED END]" => (1, 0),
                "[EFFECT GREEN START]" => (0, 1),
                "[EFFECT GREEN END]" => (1, 1),
                "[EFFECT BLUE START]" => (0, 2),
                "[EFFECT BLUE END]" => (1, 2),
                "[EFFECT ALPHA START]" => (0, 3),
                "[EFFECT ALPHA END]" => (1, 3),
                "[CHANGE TIME]" => {
                    effect.change = (n > 0).then_some(n);
                    continue;
                }
                "[LIFE TIME]" => {
                    effect.life = (n > 0).then_some(n);
                    continue;
                }
                "[CHANGE SIZE START]" | "[CHANGE SIZE END]" => {
                    effect.size[usize::from(d.tag == "[CHANGE SIZE END]")] =
                        (n > 0).then_some(n as f32 * 0.01);
                    continue;
                }
                _ => bail!("unsupported ACT color field {}", d.tag),
            };
            effect.channels[channel.0][channel.1] = (n >= 0).then_some(n as u8);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ColorEffect {
    start: i32,
    channels: [[u8; 4]; 2],
    color_declared: bool,
    size: [f32; 2],
    size_declared: bool,
    change: i32,
    life: i32,
}
impl ColorEffect {
    /// 5AB570 初值为零色、单位缩放。5AB790 再次施加时从当前插值继续，未指定的终点保留。
    pub fn apply(slot: &mut Option<Self>, params: ColorChange, now: i32) {
        let mut v = slot.filter(|s| s.sample(now).is_some()).unwrap_or(Self {
            start: now,
            channels: [[0; 4]; 2],
            color_declared: false,
            size: [1.; 2],
            size_declared: false,
            change: 0,
            life: 0,
        });
        if let Some((rgba, scale)) = v.sample(now) {
            v.channels[0] = rgba;
            v.size[0] = scale;
        }
        v.start = now;
        for end in 0..2 {
            for k in 0..4 {
                if let Some(value) = params.channels[end][k] {
                    v.color_declared = true;
                    v.channels[end][k] = value;
                }
            }
            if let Some(size) = params.size[end] {
                v.size_declared = true;
                v.size[end] = size;
            }
        }
        v.change = params.change.unwrap_or(v.change);
        v.life = params.life.unwrap_or(v.life);
        *slot = Some(v);
    }
    /// AF20C1 未声明的通道保留缺省标记，仅设置大小的行为不覆盖 ANI 的颜色和透明度。
    pub fn has_color(&self) -> bool { self.color_declared }

    /// 未写尺寸的颜色效果不覆盖 ANI 参数 7。明确设置 100% 时仍须覆盖原比例。
    pub(crate) fn image_rate(&self, now: i32) -> Option<f32> {
        let age = now.wrapping_sub(self.start);
        (self.size_declared && (self.life <= 0 || age <= self.life))
            .then(|| interpolate_range(self.size[0], self.size[1], age, self.change) as f32)
    }

    /// 5AB919 的正寿命在超过结束时刻后撤销。5AB98F..5ABA7B 分通道插值并使用图形效果 2。
    pub fn sample(&self, now: i32) -> Option<([u8; 4], f32)> {
        let age = now.wrapping_sub(self.start);
        if self.life > 0 && age > self.life {
            return None;
        }
        let rgba = std::array::from_fn(|k| {
            truncate_i32(interpolate_range(
                self.channels[0][k] as f32,
                self.channels[1][k] as f32,
                age,
                self.change,
            )) as u8
        });
        Some((
            rgba,
            interpolate_range(self.size[0], self.size[1], age, self.change) as f32,
        ))
    }
}
