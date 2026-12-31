//! 触屏控件使用已确认的双圈摇杆和职业按钮。动作键按实际视口绘制，摇杆单独转动指示层。
use crate::{
    assets::Sprite,
    canvas::{Canvas, SpriteStyle, TouchImage},
};
use anyhow::{Context, Result, ensure};
use std::{f32::consts::TAU, io::Cursor, sync::Arc};

pub(super) struct Art {
    pub(super) hints: super::hints::Hints,
    base: Sprite,
    thumb: Sprite,
    pub(super) wheels: [Sprite; 3],
    indicator: [Sprite; 2],
    buttons: [[Sprite; 2]; 9],
}

/// 第二技能以无图案的摇球为底。按下时提亮金边，保留深色中心供实际键名排版。
fn pressed_key(source: &Sprite) -> Sprite {
    let mut pixels = source.pixels.as_ref().clone();
    for [r, g, b, _] in &mut pixels {
        // 金边的红、蓝色差大，石纹底色接近中性，让高光优先落在金边。
        let gold = r.saturating_sub(*b);
        *r = r.saturating_add(gold.saturating_mul(2));
        *g = g.saturating_add(gold);
        *b = b.saturating_add(gold / 3);
    }
    Sprite {
        pixels: Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
        ..source.clone()
    }
}

/// 透明边裁到实际像素，保留原画布及偏移，避免指示层旋转时逐点遍历整个摇杆。
pub(crate) fn decode(bytes: &[u8]) -> Result<Sprite> {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info()?;
    let info = reader.info();
    ensure!(
        info.color_type == png::ColorType::Rgba
            && info.bit_depth == png::BitDepth::Eight
            && info.width == info.height
            && info.width % 2 == 0,
        "触屏控件需要偶数边长的 RGBA8 方形图层"
    );
    let size = info.width as usize;
    let mut rgba = vec![[0u8; 4]; size * size];
    reader.next_frame(bytemuck::cast_slice_mut(&mut rgba))?;
    let (mut left, mut top, mut right, mut bottom) = (size, size, 0, 0);
    for (y, row) in rgba.chunks_exact(size).enumerate() {
        for (x, p) in row.iter().enumerate() {
            if p[3] != 0 {
                left = left.min(x);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = y + 1;
            }
        }
    }
    ensure!(right > left, "触屏控件图层全透明");
    let width = right - left;
    let height = bottom - top;
    let mut pixels = Vec::with_capacity(width * height);
    for row in rgba[top * size..bottom * size].chunks_exact(size) {
        pixels.extend_from_slice(&row[left..right]);
    }
    Ok(Sprite {
        width,
        height,
        canvas: [size as i32; 2],
        trim: [left as i32, top as i32],
        pixels: Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
    })
}

/// 裁剪前的圆心是所有状态的共同锚点。Canvas 在软件及 GPU 两条路径都对旋转角取负。
fn draw(
    canvas: &mut Canvas,
    sprite: &Sprite,
    center: [i32; 2],
    scale: f32,
    clockwise: f32,
    alpha: u8,
) {
    canvas.sprite_anchored(
        sprite,
        center,
        sprite.canvas.map(|side| -side / 2),
        SpriteStyle {
            scale: [scale; 2],
            rotation: -clockwise,
            rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
            ..Default::default()
        },
    );
}

impl Art {
    /// 在第一次显示前解码一次。前六项与 dnf_pvf::equipment::JOBS 的基础职业编号一致。
    pub(super) fn load() -> Result<Self> {
        macro_rules! layer {
            ($name:expr) => {
                decode(include_bytes!(concat!(
                    "../../../../dnf-client/native/touch-pad/",
                    $name,
                    ".png"
                )))
                .context(concat!("读取触屏图层 ", $name))?
            };
        }
        macro_rules! button {
            ($job:literal) => {
                [
                    layer!(concat!($job, "-normal")),
                    layer!(concat!($job, "-pressed")),
                ]
            };
        }
        let thumb = layer!("thumb");
        let second = [thumb.clone(), pressed_key(&thumb)];
        Ok(Self {
            hints: super::hints::Hints::new(),
            base: layer!("base"),
            wheels: [layer!("ring_empty"), layer!("ring_up"), layer!("ring_full")],
            thumb,
            indicator: [layer!("indicator-walk"), layer!("indicator-run")],
            buttons: [
                button!("swordman"),
                button!("fighter"),
                button!("gunner"),
                button!("mage"),
                button!("priest"),
                button!("at_gunner"),
                button!("jump"),
                button!("slash"),
                second,
            ],
        })
    }

    /// 摇球只平移，走跑指示最后叠在摇球上。偏移沿用原图 512 像素的坐标系。
    pub(super) fn stick(
        &self,
        canvas: &mut Canvas,
        center: [i32; 2],
        diameter: i32,
        motion: Option<(u8, bool, f32)>,
        alpha: u8,
    ) {
        let scale = diameter as f32 / self.base.canvas[0] as f32;
        draw(canvas, &self.base, center, scale, 0., alpha);
        let Some((index, running, distance)) = motion else {
            draw(canvas, &self.thumb, center, scale, 0., alpha);
            return;
        };
        let angle = f32::from(index) * TAU / 32.;
        let (sin, cos) = angle.sin_cos();
        let offset = distance * diameter as f32 / 512.;
        let thumb = [
            center[0] + (offset * cos).round() as i32,
            center[1] + (offset * sin).round() as i32,
        ];
        draw(canvas, &self.thumb, thumb, scale, 0., alpha);
        draw(
            canvas,
            &self.indicator[usize::from(running)],
            center,
            scale,
            angle,
            alpha,
        );
    }

    /// 同一个按键的抬起图与按下图使用相同中心和直径，按住时不改变命中区域。
    pub(super) fn button(
        &self,
        canvas: &mut Canvas,
        center: [i32; 2],
        diameter: i32,
        icon: u8,
        pressed: bool,
        alpha: u8,
    ) {
        if let Some(states) = self.buttons.get(usize::from(icon)) {
            let sprite = &states[usize::from(pressed)];
            canvas.touch_sprite(
                sprite,
                center,
                sprite.canvas.map(|side| -side / 2),
                diameter as f32 / sprite.canvas[0] as f32,
                TouchImage::Button,
                crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 固定摇球中心，单独测量指示层产生的增亮像素，验证每一档顺时针角度和两圈半径。
    #[test]
    fn indicator_directions() -> Result<()> {
        let art = Art::load()?;
        let mut idle = Canvas::new(176, 176)?;
        art.stick(&mut idle, [88, 88], 176, None, 255);
        let mut active = Canvas::new(176, 176)?;
        for running in [false, true] {
            for index in 0..32 {
                active.clear(0);
                art.stick(&mut active, [88, 88], 176, Some((index, running, 0.)), 255);
                let (mut x, mut y, mut sum) = (0., 0., 0.);
                for (p, (&new, &old)) in active.pixels.iter().zip(&idle.pixels).enumerate() {
                    let w = (new >> 16).saturating_sub(old >> 16) as f32;
                    x += w * ((p % 176) as f32 + 0.5 - 88.);
                    y += w * ((p / 176) as f32 + 0.5 - 88.);
                    sum += w;
                }
                let angle = dnf_game::global::math::Atan2(y, x) - f32::from(index) * TAU / 32.;
                assert!(
                    angle.cos() > (TAU / 64.).cos(),
                    "index={index} run={running}"
                );
                let radius = x.hypot(y) / sum;
                assert!((radius - if running { 80. } else { 51. }).abs() < 8.);
            }
        }
        Ok(())
    }

    /// 所有按键的抬起、按下状态逐个通过实际绘制检查，防止职业或状态重复引用同一图层。
    #[test]
    fn distinct_button_states() -> Result<()> {
        let art = Art::load()?;
        let mut frames = std::collections::HashSet::new();
        for icon in 0..9 {
            for pressed in [false, true] {
                let mut canvas = Canvas::new(92, 92)?;
                art.button(&mut canvas, [46, 46], 92, icon, pressed, 255);
                assert_eq!(canvas.pixels[0], 0);
                assert_ne!(canvas.pixels[46 * 92 + 46], 0);
                assert!(frames.insert(canvas.pixels));
            }
        }
        Ok(())
    }

    /// 居中界面外的负横坐标只平移一次。切换方向、切换走跑、复位及隐藏时检查局部重绘。
    #[test]
    fn wide_replay() -> Result<()> {
        let art = Art::load()?;
        let mut mobile = Canvas::new(854, 480)?;
        mobile.mobile_surface = true;
        let mut direct = Canvas::new(854, 480)?;
        for (visible, motion) in [
            (true, None),
            (true, Some((29, false, 81.))),
            (true, Some((29, true, 165.))),
            (true, Some((13, true, 165.))),
            (true, None),
            (false, None),
        ] {
            mobile.begin_frame();
            for (canvas, inset) in [(&mut mobile, 0), (&mut direct, 107)] {
                canvas.clear(0x163547);
                if visible {
                    art.stick(canvas, [inset - 10, 320], 176, motion, 255);
                    art.button(canvas, [inset + 688, 350], 92, 0, motion.is_some(), 255);
                }
            }
            mobile.finish_frame();
            assert!(mobile.pixels == direct.pixels, "{motion:?}");
        }
        Ok(())
    }
}
