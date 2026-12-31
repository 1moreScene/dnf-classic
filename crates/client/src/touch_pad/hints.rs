//! 仅作触屏提示的金色轮廓，沿用技能环的浅金高光、古铜边和深色包边。
use crate::{
    assets::Sprite,
    canvas::{Canvas, TouchImage},
};
use std::sync::Arc;

// 与 NPC 界面亮度提示同周期。以下均为移动端提示图的设计尺寸，不参与技能和触点计时。
const PERIOD: u64 = 720;
const RADIUS: f32 = 116.;

pub(super) struct Hints {
    ring: Sprite,
    chevron: Sprite,
}

/// 按像素中心生成一次透明图层，后续每帧共享像素和软件绘制缓存。
fn image(width: usize, height: usize, pixel: impl Fn(f32, f32) -> [u8; 4]) -> Sprite {
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            pixels.push(pixel(x as f32 + 0.5 - width as f32 / 2., y as f32 + 0.5));
        }
    }
    Sprite {
        width,
        height,
        canvas: [width as i32, height as i32],
        trim: [0; 2],
        pixels: Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
    }
}

/// 两种形状共用剖面，正面偏浅，暗边使浅色地面的轮廓仍可辨认，外侧光晕渐隐。
fn gold(offset: f32, half: f32, shine: f32) -> [u8; 4] {
    let distance = offset.abs() - half;
    let glow = (1. - distance / 9.).clamp(0., 1.);
    let light = (0.65 + shine * 0.35 - offset / half * 0.5).clamp(0., 1.);
    let face = [255., 165. + light * 77., 49. + light * 144., 255.];
    let edge = [55., 28., 9., 245.];
    let outer = [255., 170., 39., 135. * glow * glow];
    let rim = (distance - 1.).clamp(0., 1.);
    let body = (0.5 - distance).clamp(0., 1.);
    std::array::from_fn(|i| {
        let border = edge[i] + (outer[i] - edge[i]) * rim;
        (border + (face[i] - border) * body).round() as u8
    })
}

impl Hints {
    /// 圆环中央完全留空，箭头的两翼从中脊朝外收尖。
    pub(super) fn new() -> Self {
        Self {
            ring: image(256, 256, |x, y| {
                let y = y - 128.;
                gold((x * x + y * y).sqrt() - RADIUS, 2.5, (x - y).abs() / RADIUS)
            }),
            chevron: image(192, 72, |x, y| {
                let t = (x.abs() / 86.).min(1.);
                let mut color = gold(y - (48. - 36. * t), 14. - 11. * t, 1. - t);
                color[3] = (f32::from(color[3]) * ((90. - x.abs()) / 6.).clamp(0., 1.)) as u8;
                color
            }),
        }
    }

    /// 从按钮边沿向外扩散，按整逻辑像素更新直径以复用相邻刷新帧的物理栅格。
    pub(super) fn pulse(
        &self,
        c: &mut Canvas,
        center: [i32; 2],
        diameter: i32,
        elapsed_ms: u64,
        alpha: u8,
    ) {
        if diameter <= 0 || alpha == 0 {
            return;
        }
        let t = (elapsed_ms % PERIOD) as f32 / PERIOD as f32;
        let size = (diameter as f32 * (1.05 + 0.35 * t)).round();
        let opacity = (f32::from(alpha) * (1. - t * t)).round() as u8;
        c.touch_sprite(
            &self.ring,
            center,
            [-128; 2],
            size / (2. * RADIUS),
            TouchImage::Icon,
            crate::global::draw::ALPHA(i32::from(opacity)).to_le_bytes(),
        );
    }

    /// 从普攻下沿指向后跳上沿。在紧凑布局中保留宽度，两翼利用圆弧两侧的空隙。
    pub(super) fn arrow(
        &self,
        c: &mut Canvas,
        from: [i32; 2],
        to: [i32; 2],
        width: i32,
        elapsed_ms: u64,
        alpha: u8,
    ) {
        if width <= 0 || alpha == 0 {
            return;
        }
        let t = (elapsed_ms % PERIOD) as f32 / PERIOD as f32;
        let down = 0.5 - 0.5 * dnf_game::global::math::Cos(t * std::f32::consts::TAU);
        let gap = (to[1] - from[1]).max(0) as f32;
        let width = width as f32;
        let scale = (gap / 72.).clamp(width * 0.75 / 192., width / 192.);
        let shift = (gap - 72. * scale).clamp(width * 0.04, width * 0.12);
        let center = [
            from[0] + (to[0] - from[0]) / 2,
            from[1] + (gap * 0.5 + shift * (down - 0.5)).round() as i32,
        ];
        let opacity = (f32::from(alpha) * (0.76 + 0.24 * down)).round() as u8;
        c.touch_sprite(
            &self.chevron,
            center,
            [-96, -36],
            scale,
            TouchImage::Icon,
            crate::global::draw::ALPHA(i32::from(opacity)).to_le_bytes(),
        );
    }
}
