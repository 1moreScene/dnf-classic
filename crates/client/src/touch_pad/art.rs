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
    pub(super) creature_charge: super::creature_ring::Cache,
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
            creature_charge: Default::default(),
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
#[path = "art_test.rs"]
mod tests;
