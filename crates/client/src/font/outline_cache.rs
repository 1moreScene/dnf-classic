//! 完全不透明样式的十六位描边文字批量缓存；重叠黑边仍按原次数逐次舍入。
use super::*;
use crate::assets::Sprite;

pub(super) type Cache = BTreeMap<(bool, [u8; 3]), BTreeMap<String, Cached>>;
pub(super) struct Cached {
    pub sprites: Vec<Sprite>,
    pub frame: u64,
}

#[derive(Clone, Default)]
struct Pixel {
    rgb: [u8; 3],
    opaque: bool,
    shades: u32,
}

/// 已有不透明正文的结果与底色无关；其后的黑边直接按原公式作用于该正文。
fn attenuate(value: u8, alpha: u8) -> u8 {
    ((u32::from(value) * u32::from(255 - alpha) + 127) / 255) as u8
}

/// 只合成原缓存的全透明、不透明正文及统一 Alpha 的黑边；其它形式继续使用逐字形路径。
fn compose(
    glyphs: &[(Sprite, [i32; 2])],
    color: [u8; 3],
    limit: [usize; 2],
) -> Option<Vec<Sprite>> {
    if glyphs.is_empty() {
        return Some(Vec::new());
    }
    let mut left = i64::MAX;
    let mut top = i64::MAX;
    let mut right = i64::MIN;
    let mut bottom = i64::MIN;
    for (sprite, [x, y]) in glyphs {
        let x = i64::from(*x) + i64::from(sprite.trim[0]);
        let y = i64::from(*y) + i64::from(sprite.trim[1]);
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + sprite.width as i64);
        bottom = bottom.max(y + sprite.height as i64);
    }
    let width: usize = (right - left).try_into().ok()?;
    let height: usize = (bottom - top).try_into().ok()?;
    if width == 0 || height == 0 {
        return Some(Vec::new());
    }
    if width > limit[0] + 2 || height > limit[1] + 2 {
        return None;
    }
    let trim = [left.try_into().ok()?, top.try_into().ok()?];
    let mut pixels = vec![Pixel::default(); width * height];
    let mut shade_alpha = None;
    for (sprite, position) in glyphs {
        let x = i64::from(position[0]) + i64::from(sprite.trim[0]) - left;
        let y = i64::from(position[1]) + i64::from(sprite.trim[1]) - top;
        for (i, &source) in sprite.pixels.iter().enumerate() {
            let alpha = source[3];
            if alpha == 0 {
                continue;
            }
            let at = (y as usize + i / sprite.width) * width + x as usize + i % sprite.width;
            let pixel = &mut pixels[at];
            if alpha == 255 {
                pixel.rgb = std::array::from_fn(|c| {
                    ((u32::from(source[c]) * u32::from(color[c]) + 127) / 255) as u8
                });
                pixel.opaque = true;
                pixel.shades = 0;
            } else {
                if source[..3] != [0; 3] || shade_alpha.is_some_and(|a| a != alpha) {
                    return None;
                }
                shade_alpha = Some(alpha);
                if pixel.opaque {
                    pixel.rgb = pixel.rgb.map(|v| attenuate(v, alpha));
                } else {
                    pixel.shades = pixel.shades.checked_add(1)?;
                }
            }
        }
    }
    let maximum = pixels.iter().map(|p| p.shades).max().unwrap_or(0);
    let alpha = shade_alpha.unwrap_or(0);
    // 黑边是单调的通道变换；最大输入已归零时，所有底色都可精确替换为不透明黑。
    let mut largest = 255;
    let mut zero_after = None;
    for count in 1..=maximum {
        largest = attenuate(largest, alpha);
        if largest == 0 {
            zero_after = Some(count);
            break;
        }
    }
    let count = zero_after.map_or(maximum, |k| maximum.min(k - 1)).max(1);
    let mut sprites = Vec::new();
    for layer in 0..count {
        let data: Vec<_> = pixels
            .iter()
            .map(|pixel| {
                if layer == 0 && pixel.opaque {
                    return [pixel.rgb[0], pixel.rgb[1], pixel.rgb[2], 255];
                }
                let black = zero_after.is_some_and(|k| pixel.shades >= k);
                if layer == 0 && black {
                    return [0, 0, 0, 255];
                }
                if !pixel.opaque && !black && pixel.shades > layer {
                    [0, 0, 0, alpha]
                } else {
                    [0; 4]
                }
            })
            .collect();
        if data.iter().all(|p| p[3] == 0) {
            continue;
        }
        sprites.push(Sprite {
            width,
            height,
            trim,
            canvas: [width as i32, height as i32],
            pixels: Arc::new(data),
            additive: Default::default(),
            raster: Default::default(),
        });
    }
    Some(sprites)
}

impl Font {
    /// 按原字形顺序及整行加粗顺序构建缓存；位置独立于绝对屏幕坐标，裁剪仍交给公共画布。
    pub(super) fn cached_outline_line(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        x: i32,
        y: i32,
        style: TextStyle,
    ) -> Result<bool> {
        let color = [style.rgba[0], style.rgba[1], style.rgba[2]];
        let key = (style.bold, color);
        if let Some(cached) = self
            .outline_cache
            .get_mut(&key)
            .and_then(|lines| lines.get_mut(text))
        {
            cached.frame = self.frame;
            for sprite in &cached.sprites {
                canvas.sprite(sprite, x, y);
            }
            return Ok(true);
        }
        let baseline = if self.cell_scale.is_some() {
            0
        } else {
            self.baseline
        };
        let mut glyphs = Vec::new();
        for bold in 0..if style.bold { 2 } else { 1 } {
            let mut pen = bold;
            for ch in text.chars().filter(|c| !matches!(c, '\r' | '\n')) {
                let glyph = self.glyph(ch)?;
                if let Some(image) = &glyph.image {
                    glyphs.push((
                        glyph.sprite(true).expect("glyph image exists").clone(),
                        [pen - 1, baseline - image.placement.top - 1],
                    ));
                }
                let Some(next) = pen.checked_add(glyph.advance) else {
                    return Ok(false);
                };
                pen = next;
            }
        }
        let Some(sprites) = compose(&glyphs, color, [canvas.width, canvas.height]) else {
            return Ok(false);
        };
        for sprite in &sprites {
            canvas.sprite(sprite, x, y);
        }
        self.outline_cache.entry(key).or_default().insert(
            text.into(),
            Cached {
                sprites,
                frame: self.frame,
            },
        );
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 所有目标通道值与多种黑边 Alpha、正文交错及重复描边，必须匹配独立的原序列混合。
    #[test]
    fn overlapping_shades_preserve_every_rounding() {
        for alpha in [1, 17, 128, 204, 254] {
            let source = Sprite {
                width: 7,
                height: 5,
                trim: [0, 0],
                canvas: [7, 5],
                pixels: Arc::new(
                    (0..35)
                        .map(|i| match i % 7 {
                            0 => [0; 4],
                            1..=3 => [0, 0, 0, alpha],
                            _ => [255; 4],
                        })
                        .collect(),
                ),
                additive: Default::default(),
                raster: Default::default(),
            };
            let glyphs = vec![
                (source.clone(), [-1, 1]),
                (source.clone(), [0, 1]),
                (source.clone(), [2, 0]),
                (source.clone(), [1, 1]),
                (source.clone(), [1, 1]),
                (source.clone(), [1, 1]),
                (source, [1, 1]),
            ];
            let color = [211, 151, 77];
            let layers = compose(&glyphs, color, [19, 13]).unwrap();
            for value in 0..=255 {
                let background = ((value as u32) << 16)
                    | ((((value * 73) & 255) as u32) << 8)
                    | (((value * 199) & 255) as u32);
                for clip in [None, Some([3, 2, 9, 7])] {
                    let mut expected = Canvas::new(19, 13).unwrap();
                    let mut actual = Canvas::new(19, 13).unwrap();
                    expected.clear(background);
                    actual.clear(background);
                    expected.clip(clip);
                    actual.clip(clip);
                    for (sprite, [x, y]) in &glyphs {
                        for (i, &p) in sprite.pixels.iter().enumerate() {
                            expected.blend(
                                4 + x + (i % sprite.width) as i32,
                                3 + y + (i / sprite.width) as i32,
                                [
                                    ((u32::from(p[0]) * u32::from(color[0]) + 127) / 255) as u8,
                                    ((u32::from(p[1]) * u32::from(color[1]) + 127) / 255) as u8,
                                    ((u32::from(p[2]) * u32::from(color[2]) + 127) / 255) as u8,
                                    p[3],
                                ],
                            );
                        }
                    }
                    for sprite in &layers {
                        actual.sprite(sprite, 4, 3);
                    }
                    assert_eq!(actual.pixels, expected.pixels, "{alpha} {value} {clip:?}");
                }
            }
        }
    }
}
