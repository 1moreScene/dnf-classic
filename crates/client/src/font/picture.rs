//! 原图内文字的本地化。保留原图画布、锚点与控件，按字框缓存 MSung 的独立绘制副本。
use super::*;
use crate::{
    assets::{Assets, Sprite},
    scene::{ControlId, Scene},
};
use dnf_pvf::ui::Parameters;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Erase {
    /// 纯字帧，透明区不变。
    All,
    /// 纯色面板在字框内恢复原 RGBA。
    Solid([i32; 4], [u8; 4]),
    /// 横向同色的渐变按钮，逐行取字框左侧一列。
    Rows([i32; 4]),
    /// 对没有无字版本的背景，仅在旧字框内按列插值上下边界。
    Columns([i32; 4]),
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Style {
    rect: [i32; 4],
    top: [u8; 3],
    middle: Option<[u8; 3]>,
    bottom: [u8; 3],
    outline: i32,
    shadow: [i32; 2],
    vertical: bool,
    fill_width: bool,
    align: i32,
}

pub(crate) struct Label<'a> {
    text: &'a str,
    style: Style,
}

impl<'a> Label<'a> {
    /// 以 IMG 有效像素左上为原点，给出含描边、阴影的完整文字范围。
    pub(crate) fn new(text: &'a str, rect: [i32; 4], rgb: [u8; 3]) -> Self {
        Self {
            text,
            style: Style {
                rect,
                top: rgb,
                middle: None,
                bottom: rgb,
                outline: 0,
                shadow: [0, 0],
                vertical: false,
                fill_width: false,
                align: 1,
            },
        }
    }
    /// 采用原图字身最下端的颜色。
    pub(crate) fn gradient(mut self, rgb: [u8; 3]) -> Self {
        self.style.bottom = rgb;
        self
    }
    /// 金色标题在笔画中部有一道独立的高光。
    pub(crate) fn highlight(mut self, rgb: [u8; 3]) -> Self {
        self.style.middle = Some(rgb);
        self
    }
    /// 黑边在整体遮罩上向外扩张，邻字不会互相覆盖。
    pub(crate) fn outline(mut self, radius: i32) -> Self {
        self.style.outline = radius;
        self
    }
    /// 按原字的阴影偏移留出边界。
    pub(crate) fn shadow(mut self, delta: [i32; 2]) -> Self {
        self.style.shadow = delta;
        self
    }
    /// 页签逐字自上往下排列，单字维持正向。
    pub(crate) fn vertical(mut self) -> Self {
        self.style.vertical = true;
        self
    }
    /// 横幅的原字身占满整段背景，保持其两端边界。
    pub(crate) fn fill_width(mut self) -> Self {
        self.style.fill_width = true;
        self
    }
    /// 脚本消息从原行首开始。
    pub(crate) fn left(mut self) -> Self {
        self.style.align = 0;
        self
    }
    /// 独立数字组前的标签以数字宽度反推右边界。
    pub(crate) fn right(mut self) -> Self {
        self.style.align = 2;
        self
    }
}

type CacheKey = (String, i32, Erase, Vec<(String, Style)>);
/// 控件可使用已合成文字的图，或只使用恢复好的底图，在渲染时交给公共文字按钮。
pub(crate) struct CaptionSprite {
    pub(crate) sprite: Sprite,
    pub(crate) button_label: bool,
}

pub(crate) struct PictureFont {
    #[cfg(mobile_platform)]
    pub(crate) button_font: Option<Font>,
    font: Font,
    cache: BTreeMap<CacheKey, Sprite>,
}

/// 对颜色和背景插值使用相同的按端点取样规则。
fn mix<const N: usize>(a: [u8; N], b: [u8; N], pos: i32, span: i32) -> [u8; N] {
    let span = span.max(1);
    std::array::from_fn(|i| {
        ((i32::from(a[i]) * (span - pos) + i32::from(b[i]) * pos + span / 2) / span) as u8
    })
}

/// 在透明的 IMG 上合成直通 Alpha，不能把正文预先混到黑色画布上。
fn over(dst: &mut [u8; 4], color: [u8; 3], alpha: u8) {
    if alpha == 0 {
        return;
    }
    let front = u32::from(alpha) * 255;
    let back = u32::from(dst[3]) * (255 - u32::from(alpha));
    let sum = front + back;
    for i in 0..3 {
        dst[i] = ((u32::from(color[i]) * front + u32::from(dst[i]) * back + sum / 2) / sum) as u8;
    }
    dst[3] = ((sum + 127) / 255) as u8;
}

impl Erase {
    /// 先在原图坐标中恢复底图，再扩展字框。画布和锚点保持原值。
    fn background(self, src: &Sprite, labels: &[Label<'_>]) -> Result<Sprite> {
        let [w, h] = [src.width as i32, src.height as i32];
        let mut extent = [0, 0, w, h];
        for label in labels {
            let [x, y, l, t] = label.style.rect;
            ensure!(l > 0 && t > 0, "empty image label");
            extent = [
                extent[0].min(x),
                extent[1].min(y),
                extent[2].max(x + l),
                extent[3].max(y + t),
            ];
        }
        let [left, top, right, bottom] = extent;
        let width = (right - left) as usize;
        let height = (bottom - top) as usize;
        let mut pixels = vec![[0; 4]; width * height];
        if self != Self::All {
            for (j, row) in src.pixels.chunks_exact(src.width).enumerate() {
                let start = (j + (-top) as usize) * width + (-left) as usize;
                pixels[start..start + row.len()].copy_from_slice(row);
            }
            let (Self::Solid(rect, _) | Self::Rows(rect) | Self::Columns(rect)) = self else {
                unreachable!()
            };
            let [x, y, rw, rh] = rect;
            ensure!(
                x >= 0 && y >= 0 && rw > 0 && rh > 0 && x + rw <= w && y + rh <= h,
                "caption outside source"
            );
            ensure!(
                !matches!(self, Self::Rows(_)) || x > 0,
                "missing background column"
            );
            ensure!(
                !matches!(self, Self::Columns(_)) || (y > 0 && y + rh < h),
                "missing background rows"
            );
            for j in y..y + rh {
                for i in x..x + rw {
                    pixels[(j - top) as usize * width + (i - left) as usize] = match self {
                        Self::Solid(_, color) => color,
                        Self::Rows(_) => src.pixels[(j * w + x - 1) as usize],
                        Self::Columns(_) => mix(
                            src.pixels[((y - 1) * w + i) as usize],
                            src.pixels[((y + rh) * w + i) as usize],
                            j - y + 1,
                            rh + 1,
                        ),
                        Self::All => unreachable!(),
                    };
                }
            }
        }
        Ok(Sprite {
            width,
            height,
            canvas: src.canvas,
            trim: [src.trim[0] + left, src.trim[1] + top],
            pixels: Arc::new(pixels),
            raster: Default::default(),
            additive: Default::default(),
        })
    }
}

impl PictureFont {
    /// 所有平台读取同一份已校验的 MSung 字面。高分辨率字形先按度量缓存，再按各图的字框面积采样。
    fn load(assets: &Assets) -> Result<Self> {
        let (raw, index, record) = assets.title_face()?;
        ensure!(
            record["family"] == "MSungPRC-Xbold",
            "MSungPRC-Xbold font required"
        );
        let size = record["height"].as_u64().context("missing font height")? as f32;
        let faces = Arc::new([FontFaceSource {
            raw: Arc::new(raw),
            index,
            pixel_size: size * 2.,
            preferred_ranges: vec![],
        }]);
        let font = Font::with_faces(faces, false)?;
        #[cfg(target_os = "ios")]
        let font = {
            let mut f = font;
            f.pingfang = None;
            f
        };
        Ok(Self {
            font,
            #[cfg(mobile_platform)]
            button_font: None,
            cache: Default::default(),
        })
    }

    /// 先按 MSung 的左右边距排版，再取整行的墨迹范围。缩小前保留标点和连续汉字的空隙。
    fn line_mask(
        &mut self,
        text: &str,
        [max_width, height]: [i32; 2],
        fill_width: bool,
    ) -> Result<(Vec<u8>, i32)> {
        ensure!(max_width > 0 && height > 0, "caption without glyph area");
        let faces = self.font.faces.clone();
        let face = &faces[0];
        let font = FontRef::from_index(&face.raw, face.index).context("invalid picture font")?;
        let metrics = font.glyph_metrics(&[]).scale(face.pixel_size);
        let chars = font.charmap();
        let mut glyphs = Vec::new();
        let (mut pen, mut top, mut bottom, mut start, mut end) =
            (0, i32::MAX, i32::MIN, i32::MAX, 0);
        for ch in text.chars() {
            let glyph = self.font.glyph(ch)?;
            if let Some(im) = &glyph.image {
                let p = im.placement;
                top = top.min(-p.top);
                bottom = bottom.max(p.height as i32 - p.top);
                let left = pen + p.left;
                start = start.min(left);
                end = end.max(left + p.width as i32);
                glyphs.push((ch, left));
            }
            pen += metrics.advance_width(chars.map(ch)).round() as i32;
        }
        ensure!(
            !glyphs.is_empty() && end > start && bottom > top,
            "empty picture text"
        );
        let width = if fill_width {
            max_width
        } else {
            (((end - start) as f32 * height as f32 / (bottom - top) as f32).round() as i32)
                .clamp(1, max_width)
        };
        let sx = width as f32 / (end - start) as f32;
        let sy = height as f32 / (bottom - top) as f32;
        let mut mask = vec![0f32; (width * height) as usize];
        for (ch, x) in glyphs {
            let im = self.font.glyph(ch)?.image.as_ref().unwrap();
            let w = im.placement.width as i32;
            for (n, &alpha) in im.data.iter().enumerate().filter(|(_, a)| **a != 0) {
                let dx = (x - start + n as i32 % w) as f32 * sx;
                let dy = (n as i32 / w - im.placement.top - top) as f32 * sy;
                for y in dy.floor() as i32..height.min((dy + sy).ceil() as i32) {
                    let ay = (dy + sy).min((y + 1) as f32) - dy.max(y as f32);
                    for i in dx.floor() as i32..width.min((dx + sx).ceil() as i32) {
                        let ax = (dx + sx).min((i + 1) as f32) - dx.max(i as f32);
                        mask[(y * width + i) as usize] += f32::from(alpha) * ax * ay;
                    }
                }
            }
        }
        Ok((mask.into_iter().map(|a| a.round() as u8).collect(), width))
    }

    /// 在同一遮罩上先落黑色外沿与阴影，再覆盖抗锯齿正文，不改变控件本身的透明度。
    fn paint(&mut self, image: &mut Sprite, text: &str, style: Style) -> Result<()> {
        let [x, y, w, h] = style.rect;
        if style.vertical {
            let count = text.chars().count() as i32;
            for (i, ch) in text.chars().enumerate() {
                let start = i as i32 * h / count;
                let end = (i as i32 + 1) * h / count;
                self.paint(
                    image,
                    ch.encode_utf8(&mut [0; 4]),
                    Style {
                        rect: [x, y + start, w, end - start],
                        vertical: false,
                        ..style
                    },
                )?;
            }
            return Ok(());
        }
        let radius = style.outline;
        let [dx, dy] = style.shadow;
        let room = w - 2 * radius - dx.abs();
        let height = h - 2 * radius - dy.abs();
        let (mask, width) = self.line_mask(text, [room, height], style.fill_width)?;
        let left = radius + (-dx).max(0) + (room - width) * style.align / 2;
        let top = radius + (-dy).max(0);
        let mut edge = vec![0u8; (w * h) as usize];
        for (n, &a) in mask.iter().enumerate().filter(|(_, a)| **a > 0) {
            let i = left + n as i32 % width;
            let j = top + n as i32 / width;
            if radius > 0 {
                for v in j - radius..=j + radius {
                    for u in i - radius..=i + radius {
                        let p = &mut edge[(v * w + u) as usize];
                        *p = (*p).max(a);
                    }
                }
            }
            if dx != 0 || dy != 0 {
                let p = &mut edge[((j + dy) * w + i + dx) as usize];
                *p = (*p).max(a);
            }
        }
        let pixels = Arc::make_mut(&mut image.pixels);
        for (n, &a) in edge.iter().enumerate().filter(|(_, a)| **a > 0) {
            let i = x + n as i32 % w;
            let j = y + n as i32 / w;
            over(
                &mut pixels[j as usize * image.width + i as usize],
                [0; 3],
                a,
            );
        }
        for j in 0..height {
            let last = height - 1;
            let rgb = match style.middle {
                Some(mid) if j <= last / 2 => mix(style.top, mid, j, last / 2),
                Some(mid) => mix(mid, style.bottom, j - last / 2, last - last / 2),
                None => mix(style.top, style.bottom, j, last),
            };
            for i in 0..width {
                let p = (y + top + j) as usize * image.width + (x + left + i) as usize;
                over(&mut pixels[p], rgb, mask[(j * width + i) as usize]);
            }
        }
        Ok(())
    }
}

/// 图片在建窗时完成本地化，后续倒计时、滚动和阶段切换复用同一张缓存，动画仍查原图编号。
pub(crate) fn picture_state(
    scene: &mut Scene,
    assets: &mut Assets,
    id: ControlId,
    state: usize,
    erase: Erase,
    labels: &[Label<'_>],
) -> Result<()> {
    let (path, frame) = match scene.parameters(id)? {
        Parameters::Image(i) => (i.sprite.path.as_str(), i.sprite.frame),
        Parameters::TextButton { button, .. } => (button.path.as_str(), button.frames[state]),
        _ => anyhow::bail!("image or text button required"),
    };
    let key = (
        path.to_owned(),
        frame,
        erase,
        labels
            .iter()
            .map(|l| (l.text.to_owned(), l.style))
            .collect(),
    );
    if assets.picture_font.is_none() {
        assets.picture_font = Some(PictureFont::load(assets)?);
    }
    let sprite = if let Some(hit) = assets.picture_font.as_ref().and_then(|f| f.cache.get(&key)) {
        hit.clone()
    } else {
        let source = assets.sprite(path, frame)?;
        let mut image = erase.background(&source, labels)?;
        let font = assets.picture_font.as_mut().unwrap();
        for label in labels {
            let mut style = label.style;
            for axis in 0..2 {
                style.rect[axis] += source.trim[axis] - image.trim[axis];
            }
            font.paint(&mut image, label.text, style)?;
        }
        font.cache.insert(key, image.clone());
        image
    };
    let button_label = labels.is_empty();
    // 桌面文字按钮使用项目随包宋体。移动端普通界面使用系统字体，此处单独挂载同一套宋体。
    #[cfg(mobile_platform)]
    if button_label
        && assets
            .picture_font
            .as_ref()
            .is_some_and(|p| p.button_font.is_none())
    {
        let source = assets.bundled_font()?;
        let font = Font::with_faces(source.faces.into(), source.monochrome)?;
        #[cfg(target_os = "ios")]
        let font = {
            let mut font = font;
            font.pingfang = None;
            font
        };
        assets.picture_font.as_mut().unwrap().button_font = Some(font);
    }
    scene.caption_sprites.insert(
        (id.index(), state),
        CaptionSprite {
            sprite,
            button_label,
        },
    );
    Ok(())
}

/// 非按钮的阶段图、榜单和静态图片共用第零状态。
pub(crate) fn picture_text(
    scene: &mut Scene,
    assets: &mut Assets,
    id: ControlId,
    erase: Erase,
    labels: &[Label<'_>],
) -> Result<()> {
    picture_state(scene, assets, id, 0, erase, labels)
}
