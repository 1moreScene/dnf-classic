//! 公共字体缓存与文字样式；原 GDI 字形与跨平台光栅化的差异见字体调研文档。
mod border;
mod outline_cache;
#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
mod pingfang;
#[cfg(not(windows))]
mod system_dialog;
#[cfg(mobile_platform)]
mod mobile;
use crate::canvas::Canvas;
use anyhow::{Context, Result, ensure};
use dnf_pvf::ui::TextStyle;
use skrifa::{
    MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, HintingInstance, OutlinePen, Target},
};
use std::{collections::BTreeMap, sync::Arc};
use swash::{
    FontRef,
    scale::{
        Render, ScaleContext, Source, StrikeWith,
        image::{Content, Image},
    },
    zeno::{Command, Format, Mask, Origin, Point},
};

struct Glyph {
    image: Option<Image>,
    outline: Option<Vec<u16>>,
    advance: i32,
    sprites: [std::sync::OnceLock<crate::assets::Sprite>; 2],
}

impl Glyph {
    /// 字形正文与原十六位描边缓存只转换一次，再复用公共图像行合成器及相同 RGBA 调制。
    fn sprite(&self, outline: bool) -> Option<&crate::assets::Sprite> {
        let image = self.image.as_ref()?;
        Some(self.sprites[usize::from(outline)].get_or_init(|| {
            let width = image.placement.width as usize + if outline { 2 } else { 0 };
            let height = image.placement.height as usize + if outline { 2 } else { 0 };
            let pixels = if outline && cfg!(mobile_platform) {
                // 移动端将抗锯齿正文覆盖在原黑边上，保留细笔画的灰阶覆盖率。
                let mut pixels: Vec<_> = self.outline.as_ref().expect("glyph outline cached")
                    .iter().map(|&word| [0, 0, 0, ((word >> 12) * 17) as u8]).collect();
                for (i, &a) in image.data.iter().enumerate() {
                    let x = i % (width - 2) + 1;
                    let y = i / (width - 2) + 1;
                    if a != 0 {
                        let opacity = u32::from(a) + (255 - u32::from(a)) * 204 / 255;
                        let value = ((u32::from(a) * 255 + opacity / 2) / opacity) as u8;
                        pixels[y * width + x] = [value, value, value, opacity as u8];
                    }
                }
                pixels
            } else if outline {
                self.outline
                    .as_ref()
                    .expect("glyph outline cached")
                    .iter()
                    .map(|&word| {
                        let rgb = if word == 0xffff { 255 } else { 0 };
                        [rgb, rgb, rgb, ((word >> 12) * 17) as u8]
                    })
                    .collect()
            } else {
                image
                    .data
                    .iter()
                    .map(|&alpha| crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes())
                    .collect()
            };
            crate::assets::Sprite {
                width,
                height,
                canvas: [width as i32, height as i32],
                trim: [0, 0],
                pixels: Arc::new(pixels),
                additive: Default::default(),
                raster: Default::default(),
            }
        }))
    }
}

/// 按 BA6850 覆盖写入十六位缓存：八邻域黑色先写，白色中心最后写，重叠处不累积 Alpha。
fn cached_outline(image: &Image) -> Vec<u16> {
    let width = image.placement.width as usize;
    let stride = width + 2;
    let mut words = vec![0; stride * (image.placement.height as usize + 2)];
    // BA6871..BA689C 保留各通道高四位，C8000000 因而存储为 C000。
    let black = u16::from(200u8 >> 4) << 12;
    for (i, alpha) in image.data.iter().enumerate() {
        if alpha >> 4 == 0 {
            continue;
        }
        let (x, y) = (i % width, i / width);
        for dy in 0..3 {
            for dx in 0..3 {
                if (dx, dy) != (1, 1) {
                    words[(y + dy) * stride + x + dx] = black;
                }
            }
        }
    }
    // BA724E..BA725C 以 FFFFFFFF 再复制一次主体，不把黑边保留在半透明正文下方。
    for (i, alpha) in image.data.iter().enumerate() {
        if alpha >> 4 != 0 {
            words[(i / width + 1) * stride + i % width + 1] = 0xFFFF;
        }
    }
    words
}
#[derive(Clone)]
pub struct FontFaceSource {
    pub raw: Arc<dnf_pvf::FileBytes>,
    pub index: usize,
    pub pixel_size: f32,
    pub preferred_ranges: Vec<[u32; 2]>,
}
pub struct FontSource {
    pub faces: Vec<FontFaceSource>,
    pub monochrome: bool,
}

#[cfg(any(target_env = "ohos", target_os = "ios", all(test, not(target_os = "android"))))]
impl FontSource {
    /// 随包字体只补系统缺失的字形，不让桌面 ASCII 优先范围抢占系统字体。
    pub(crate) fn with_bundled_fallback(mut self, bundled: Self, size: f32) -> Self {
        self.faces.extend(bundled.faces.into_iter().map(|mut face| {
            face.preferred_ranges.clear();
            face.pixel_size = size;
            face
        }));
        self
    }
}

/// 由指定字体的 GetTextMetricsW 和 GetCharABCWidthsW 结果随字体正文一起登记。
#[cfg(windows)]
#[derive(serde::Deserialize)]
pub(crate) struct DialogFontMetrics {
    height: i32,
    ascent: i32,
    internal_leading: i32,
    max_abc_b: i32,
}
/// 标题与正文共享字体文件，分别缓存各自字号的字距和换行。
pub(crate) struct DialogFonts {
    pub title: Font,
    pub body: Font,
}

pub struct Font {
    #[cfg(target_os = "ios")]
    pingfang: Option<pingfang::PingFang>,
    faces: Arc<[FontFaceSource]>,
    #[cfg(any(test, mobile_platform))]
    physical: Option<(f32, Box<Font>)>,
    monochrome: bool,
    cache: BTreeMap<char, Glyph>,
    scale: ScaleContext,
    pub height: i32,
    baseline: i32,
    cell_scale: Option<(i32, f32)>,
    mono_hints: Vec<HintingInstance>,
    border_cache: BTreeMap<border::Key, border::Cached>,
    colored_cache: BTreeMap<(char, bool, [u8; 3]), ColoredGlyph>,
    outline_cache: outline_cache::Cache,
    layout_cache: BTreeMap<(u16, u16), BTreeMap<String, CachedLayout>>,
    frame: u64,
}

struct CachedLayout {
    width: i32,
    lines: Arc<[String]>,
    frame: u64,
}

struct ColoredGlyph {
    sprite: crate::assets::Sprite,
    frame: u64,
    offset: [i32; 2],
    advance: i32,
}

/// 按缓存格坐标缩小遮罩，先保留 Alpha 高四位；面积采样避免细笔画随取样位置消失。
fn scale_mask(image: &mut Image, baseline: i32, cell: i32, scale: f32) {
    let p = image.placement;
    let top = baseline - p.top;
    let first = (top as f32 * scale).floor() as i32;
    let end = ((top + p.height as i32) as f32 * scale).ceil() as i32;
    let width = (p.width as f32 * scale).ceil() as usize;
    let mut pixels = vec![0f32; width * (end - first) as usize];
    for (i, alpha) in image.data.iter().enumerate() {
        let source_row = top + (i / p.width as usize) as i32;
        if !(0..cell).contains(&source_row) {
            continue;
        }
        let x = (i % p.width as usize) as f32 * scale;
        let y = source_row as f32 * scale - first as f32;
        for row in y.floor() as usize..(y + scale).ceil() as usize {
            let dy = (y + scale).min((row + 1) as f32) - y.max(row as f32);
            for col in x.floor() as usize..(x + scale).ceil() as usize {
                let dx = (x + scale).min((col + 1) as f32) - x.max(col as f32);
                if col < width && row < (end - first) as usize {
                    pixels[row * width + col] += f32::from((alpha >> 4) * 17) * dx * dy;
                }
            }
        }
    }
    image.placement.width = width as u32;
    image.placement.height = (end - first) as u32;
    image.placement.top = -first;
    image.data = pixels.into_iter().map(|v| v.round() as u8).collect();
}

#[derive(Default)]
struct MonoPath(Vec<Command>);
impl OutlinePen for MonoPath {
    /// 保留字体提示后的起点坐标。
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::MoveTo(Point::new(x, y)));
    }
    /// 保留字体提示后的直线。
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::LineTo(Point::new(x, y)));
    }
    /// 保留字体提示后的二次曲线。
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0
            .push(Command::QuadTo(Point::new(cx, cy), Point::new(x, y)));
    }
    /// 保留字体提示后的三次曲线。
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.0.push(Command::CurveTo(
            Point::new(ax, ay),
            Point::new(bx, by),
            Point::new(x, y),
        ));
    }
    /// 闭合当前字形轮廓。
    fn close(&mut self) {
        self.0.push(Command::Close);
    }
}

/// 无点阵字形使用单色提示目标，避免平滑提示把细竖线压成低覆盖率后消失。
fn mono_outline(
    face: &FontFaceSource,
    glyph: u16,
    hint: &HintingInstance,
) -> Result<Option<Image>> {
    let font = skrifa::FontRef::from_index(&face.raw, face.index as u32)
        .context("invalid outline font")?;
    let outlines = font.outline_glyphs();
    let glyph = outlines
        .get(skrifa::GlyphId::new(u32::from(glyph)))
        .context("font outline missing")?;
    let mut path = MonoPath::default();
    glyph
        .draw(DrawSettings::hinted(hint, false), &mut path)
        .context("monochrome outline hinting failed")?;
    if path.0.is_empty() {
        return Ok(None);
    }
    let (data, mut placement) = Mask::new(path.0.as_slice())
        .format(Format::Alpha)
        .origin(Origin::BottomLeft)
        .render();
    // skrifa 的轮廓采用向上的 Y 轴；绘制端需要相对基线的字形顶端。
    placement.top += placement.height as i32;
    Ok(Some(Image {
        source: Source::Outline,
        content: Content::Mask,
        placement,
        data,
    }))
}

/// 有界读取字体表中的大端整数，零面积字形检查不解码或修改字体正文。
fn be_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        data.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

/// 有界读取字体表中的大端偏移。
fn be_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        data.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// 识别 EBLC/EBDT 合法零面积字形，避免底层解码器以零行跨度处理空格等字符。
fn empty_bitmap(font: FontRef<'_>, size: u16, glyph: u16) -> Option<bool> {
    let loc = font.table(u32::from_be_bytes(*b"EBLC"))?;
    let data = font.table(u32::from_be_bytes(*b"EBDT"))?;
    let count = (be_u32(loc, 4)? as usize).min(loc.len().saturating_sub(8) / 48);
    for i in 0..count {
        let strike = 8 + i * 48;
        if u16::from(*loc.get(strike + 45)?) != size {
            continue;
        }
        let array = be_u32(loc, strike)? as usize;
        let entries = (be_u32(loc, strike + 8)? as usize).min(loc.len().saturating_sub(array) / 8);
        for j in 0..entries {
            let entry = array + j * 8;
            let first = be_u16(loc, entry)?;
            if glyph < first || glyph > be_u16(loc, entry + 2)? {
                continue;
            }
            let sub = array.checked_add(be_u32(loc, entry + 4)? as usize)?;
            let index_format = be_u16(loc, sub)?;
            let image_format = be_u16(loc, sub + 2)?;
            if matches!(index_format, 2 | 5) && image_format == 5 {
                return Some(*loc.get(sub + 12)? == 0 || *loc.get(sub + 13)? == 0);
            }
            if !matches!(image_format, 1 | 2 | 6 | 7 | 8 | 9) {
                return None;
            }
            let index = usize::from(glyph - first);
            let relative = match index_format {
                1 => be_u32(loc, sub + 8 + index * 4)? as usize,
                3 => usize::from(be_u16(loc, sub + 8 + index * 2)?),
                4 => {
                    let count = (be_u32(loc, sub + 8)? as usize)
                        .min(loc.len().saturating_sub(sub + 12) / 4);
                    let mut found = None;
                    for n in 0..count {
                        if be_u16(loc, sub + 12 + n * 4)? == glyph {
                            found = Some(usize::from(be_u16(loc, sub + 14 + n * 4)?));
                            break;
                        }
                    }
                    found?
                }
                _ => return None,
            };
            let at = (be_u32(loc, sub + 4)? as usize).checked_add(relative)?;
            return Some(*data.get(at)? == 0 || *data.get(at + 1)? == 0);
        }
    }
    None
}

#[cfg(windows)]
impl DialogFonts {
    /// BA7A77 使用正高度。标题沿用 40D585 的缩放，正文按用户要求在显示字号上增加三像素。
    pub fn new(raw: dnf_pvf::FileBytes, index: usize, metrics: DialogFontMetrics) -> Result<Self> {
        const TITLE_SCALE: f32 = 0.6;
        const BODY_INCREASE: i32 = 3;
        ensure!(
            metrics.height == 30
                && (0..metrics.height).contains(&metrics.internal_leading)
                && (1..=metrics.height).contains(&metrics.ascent)
                && (1..=0x26).contains(&metrics.max_abc_b),
            "invalid dialog font metrics"
        );
        let faces: Arc<[FontFaceSource]> = Arc::new([FontFaceSource {
            raw: Arc::new(raw),
            index,
            pixel_size: (metrics.height - metrics.internal_leading) as f32,
            preferred_ranges: vec![],
        }]);
        // BA7C26 以最大 abcB 加二建立方格。BA7D30 行高为缩放后整数宽度减一。
        let scaled = |scale: f32| -> Result<Font> {
            ensure!(scale > 0. && scale <= 1., "invalid dialog font scale");
            let mut font = Font::with_faces(faces.clone(), false)?;
            font.baseline = metrics.ascent;
            font.height = (metrics.max_abc_b as f32 * scale) as i32 - 1;
            font.cell_scale = Some((metrics.max_abc_b + 2, scale));
            Ok(font)
        };
        let title = scaled(TITLE_SCALE)?;
        let body = scaled((title.height + 1 + BODY_INCREASE) as f32 / metrics.max_abc_b as f32)?;
        Ok(Self { title, body })
    }
}

impl Font {
    /// 从已校验的字体配置构建共用行框，主字体决定基线，缺字按已声明字体顺序查找。
    pub fn new(source: FontSource) -> Result<Self> {
        let font = Self::with_faces(source.faces.into(), source.monochrome)?;
        #[cfg(mobile_platform)]
        let font = {
            // 系统回退字库的最大行距可能超过原界面控件，沿用标题行框并以主字体居中。
            let mut font = font;
            let face = &font.faces[0];
            let metrics = FontRef::from_index(&face.raw, face.index).context("invalid UI font face")?
                .metrics(&[]).scale(face.pixel_size);
            font.height = system_dialog::TITLE_HEIGHT;
            font.baseline = ((font.height as f32 + metrics.ascent - metrics.descent) / 2.).round() as i32;
            #[cfg(target_os = "ios")]
            if let Some(primary) = &font.pingfang {
                font.baseline = primary.baseline(font.height);
            }
            font
        };
        Ok(font)
    }

    /// 同一字体正文可复用于多个字号，每个字号独立维护渲染状态。
    fn with_faces(faces: Arc<[FontFaceSource]>, monochrome: bool) -> Result<Self> {
        ensure!(!faces.is_empty(), "UI font configuration has no faces");
        let mut height = 0;
        let mut baseline = 0;
        let mut mono_hints = Vec::new();
        for (index, face) in faces.iter().enumerate() {
            ensure!(
                face.preferred_ranges
                    .iter()
                    .all(|[start, end]| start <= end && *end <= 0x10FFFF),
                "invalid UI font character range"
            );
            ensure!(
                face.pixel_size.is_finite() && (1.0..=128.0).contains(&face.pixel_size),
                "invalid UI font size"
            );
            let font =
                FontRef::from_index(&face.raw, face.index).context("invalid UI font face")?;
            let metrics = font.metrics(&[]).scale(face.pixel_size);
            // Swash 的 descent 是正距离；行框与基线必须使用同一份字体度量。
            height = height.max((metrics.ascent + metrics.descent).ceil() as i32);
            if index == 0 {
                baseline = metrics.ascent.round() as i32;
            }
            if monochrome {
                let font = skrifa::FontRef::from_index(&face.raw, face.index as u32)
                    .context("invalid outline font")?;
                mono_hints.push(
                    HintingInstance::new(
                        &font.outline_glyphs(),
                        Size::new(face.pixel_size),
                        LocationRef::default(),
                        Target::Mono,
                    )
                    .context("monochrome font hinting initialization failed")?,
                );
            }
        }
        Ok(Self {
            #[cfg(target_os = "ios")]
            pingfang: pingfang::PingFang::new(faces[0].pixel_size),
            faces,
            #[cfg(any(test, mobile_platform))]
            physical: None,
            monochrome,
            cache: BTreeMap::new(),
            scale: ScaleContext::new(),
            height,
            baseline,
            cell_scale: None,
            mono_hints,
            border_cache: BTreeMap::new(),
            colored_cache: BTreeMap::new(),
            outline_cache: BTreeMap::new(),
            layout_cache: BTreeMap::new(),
            frame: 0,
        })
    }

    /// 优先读取配置字号的内嵌位图，轮廓缺字回退遵循同一字体序列和单色开关。
    fn glyph(&mut self, ch: char) -> Result<&Glyph> {
        if !self.cache.contains_key(&ch) {
            // 同一套入口处理逻辑排版、物理像素缓存和 NPC 对话，缺字才查询文件字面。
            #[cfg(target_os = "ios")]
            if let Some(glyph) = self.pingfang.as_ref().and_then(|font| font.glyph(ch)) {
                return Ok(self.cache.entry(ch).or_insert(glyph));
            }
            // BA7A90/BA6E60 的字符范围优先于通用字体，缺字再按声明顺序查找。
            let (font, id, pixel_size, face_index) = [true, false]
                .into_iter()
                .find_map(|preferred| {
                    self.faces.iter().enumerate().find_map(|(index, face)| {
                        if preferred
                            && !face
                                .preferred_ranges
                                .iter()
                                .any(|[start, end]| (*start..=*end).contains(&(ch as u32)))
                        {
                            return None;
                        }
                        let font = FontRef::from_index(&face.raw, face.index)?;
                        let id = font.charmap().map(ch);
                        (id != 0 || ch == '\0').then_some((font, id, face.pixel_size, index))
                    })
                })
                .with_context(|| format!("UI fonts lack U+{:04X}", ch as u32))?;
            let mut scaler = self.scale.builder(font).size(pixel_size).hint(true).build();
            // 合法空字形只有字距；零宽位图不能交给解码器按零行跨度分块。
            let mut image = if empty_bitmap(font, pixel_size as u16, id) == Some(true) {
                None
            } else if self.monochrome
                && font
                    .alpha_strikes()
                    .find_by_exact_ppem(pixel_size as u16, id)
                    .is_none()
            {
                mono_outline(&self.faces[face_index], id, &self.mono_hints[face_index])?
            } else {
                Render::new(&[Source::Bitmap(StrikeWith::ExactSize), Source::Outline])
                    .render(&mut scaler, id)
            };
            if let Some(image) = &image {
                ensure!(
                    image.content == Content::Mask,
                    "unsupported glyph bitmap content"
                );
            }
            if self.monochrome
                && let Some(image) = &mut image
            {
                for alpha in &mut image.data {
                    *alpha = if *alpha >= 128 { 255 } else { 0 };
                }
            }
            if let Some(image) = &mut image {
                // BA6F84 以实际字形横向边界计算字距，位图缓存格两侧的空列不计入。
                let width = image.placement.width as usize;
                let occupied: Vec<_> = image
                    .data
                    .iter()
                    .enumerate()
                    .filter(|(_, alpha)| **alpha != 0)
                    .map(|(i, _)| i % width)
                    .collect();
                if let (Some(left), Some(right)) = (occupied.iter().min(), occupied.iter().max()) {
                    let cropped = right - left + 1;
                    if cropped < width {
                        image.data = image
                            .data
                            .chunks_exact(width)
                            .flat_map(|row| row[*left..=*right].iter().copied())
                            .collect();
                        image.placement.left += *left as i32;
                        image.placement.width = cropped as u32;
                    }
                }
            }
            // 原客户端从实际字形横向边界计算字距，再加 1；数字 1 额外加 2。
            let advance = if let Some(image) = image.as_mut().filter(|i| i.placement.width > 0) {
                // BA6F84 先缩放原字形非空列数并截断，再加间隔；不按重采样后的整数宽度排字。
                let mut width = image.placement.width as i32;
                if let Some((cell, scale)) = self.cell_scale {
                    width = (width as f32 * scale) as i32;
                    scale_mask(image, self.baseline, cell, scale);
                }
                width + 1 + if ch == '1' { 2 } else { 0 }
            } else if let Some((cell, scale)) = self.cell_scale {
                // BA7468 对没有正文的字符取含两侧留白的缓存格宽度的三分之一。
                (cell as f32 * scale / 3.) as i32
            } else {
                // 原 GDI 的空字形宽度依赖缓存格；跨平台暂用字体自身字距，差异明确记录。
                font.glyph_metrics(&[])
                    .scale(pixel_size)
                    .advance_width(id)
                    .round() as i32
            };
            // 移动端系统字体的标点、中文、数字使用本字面的字距，编辑框与绘制复用同一度量。
            let advance = if cfg!(mobile_platform) {
                font.glyph_metrics(&[]).scale(pixel_size).advance_width(id).round() as i32
            } else { advance };
            let outline = image.as_ref().map(cached_outline);
            self.cache.insert(
                ch,
                Glyph {
                    image,
                    outline,
                    advance,
                    sprites: Default::default(),
                },
            );
        }
        Ok(&self.cache[&ch])
    }

    /// 计算原始文字中单行宽度，不将描边或重复绘制造成的宽度加入字距。
    pub fn width(&mut self, text: &str) -> Result<i32> {
        let mut width = 0;
        for ch in text.chars().take_while(|c| !matches!(c, '\r' | '\n')) {
            width += self.glyph(ch)?.advance;
        }
        Ok(width)
    }

    /// 与描边文字共用基线和上下各一像素的边缘，供同行图标按实际字形对齐。
    pub(crate) fn outlined_glyph_span(&mut self, ch: char) -> Result<[i32; 2]> {
        let baseline = if self.cell_scale.is_some() {
            0
        } else {
            self.baseline
        };
        let glyph = self.glyph(ch)?;
        let image = glyph.image.as_ref().context("missing glyph image")?;
        Ok([
            baseline - image.placement.top - 1,
            image.placement.height as i32 + 2,
        ])
    }

    /// 编辑输入逐字验证当前字体，控制字符、缺字和不可绘制字形静默视为无效输入。
    pub fn accepts_input(&mut self, ch: char) -> bool {
        !ch.is_control() && self.glyph(ch).is_ok()
    }

    /// 按字符换行并处理行数为 1 时的省略号，参数来自公共文字样式。
    fn lines(&mut self, text: &str, style: TextStyle) -> Result<Vec<String>> {
        let limit = i32::from(style.width);
        if style.line_limit == 1 {
            if self.width(text)? <= limit + 5 {
                return Ok(vec![text.to_owned()]);
            }
            let mut line = String::new();
            let mut width = 0;
            let reserve = self.width("...")?;
            for ch in text.chars().filter(|c| !matches!(c, '\r' | '\n')) {
                let advance = self.glyph(ch)?.advance;
                if width + advance > limit - reserve {
                    break;
                }
                width += advance;
                line.push(ch);
            }
            line.push_str("...");
            return Ok(vec![line]);
        }
        let mut lines = vec![String::new()];
        let mut width = 0;
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                lines.push(String::new());
                width = 0;
                continue;
            }
            let advance = self.glyph(ch)?.advance;
            if width + advance > limit && !lines.last().is_none_or(|s| s.is_empty()) {
                lines.push(String::new());
                width = 0;
            }
            if style.line_limit > 0 && lines.len() > style.line_limit as usize {
                lines.pop();
                break;
            }
            lines.last_mut().expect("one line always exists").push(ch);
            width += advance;
        }
        Ok(lines)
    }

    /// 系统字面直接按屏幕像素字号光栅化。排版仍用逻辑字距，保持换行、光标和按钮命中不变。
    #[cfg(any(test, mobile_platform))]
    fn physical_line(&mut self, canvas:&mut Canvas, text:&str, [x,y]:[i32;2],
        style:TextStyle, scale:f32) -> Result<()> {
        if self.physical.as_ref().is_none_or(|(s,_)|*s!=scale) {
            let mut faces=self.faces.to_vec();
            for face in &mut faces {face.pixel_size=(face.pixel_size*scale).min(128.);}
            self.physical=Some((scale,Box::new(Self::with_faces(faces.into(),false)?)));
        }
        let baseline=y+self.baseline;
        let border=i32::from(style.outline);
        for bold in 0..if style.bold {2} else {1} {
            let mut pen=x+bold;
            for ch in text.chars().filter(|c| !matches!(c,'\r'|'\n')) {
                let g=self.glyph(ch)?;
                let advance=g.advance;
                let command=canvas.command_count();
                if let Some(image)=&g.image {
                    let sprite=g.sprite(style.outline).expect("字形已生成");
                    canvas.sprite_styled(sprite,[pen-border,baseline-image.placement.top-border],
                        crate::canvas::SpriteStyle{rgba:style.rgba,..Default::default()});
                    if canvas.command_count()>command {
                        let hd=self.physical.as_mut().unwrap().1.glyph(ch)?;
                        if let Some(img)=&hd.image {
                            let offset=[img.placement.left-border,-img.placement.top-border];
                            canvas.text_glyph(command,hd.sprite(style.outline).expect("字形已生成"),
                                [pen,baseline],offset,style.rgba);
                        }
                    }
                }
                pen+=advance;
            }
        }
        Ok(())
    }

    /// 每个缓存像素只合成一次，RGBA 同时调制正文与描边；加粗仍在 x+1 重复整行。
    fn line(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        x: i32,
        y: i32,
        style: TextStyle,
    ) -> Result<()> {
        #[cfg(any(test, mobile_platform))]
        if let Some(scale) = canvas.text_scale() {
            return self.physical_line(canvas,text,[x,y],style,scale);
        }
        if style.outline
            && !cfg!(mobile_platform)
            && style.rgba[3] == 255
            && self.cached_outline_line(canvas, text, x, y, style)?
        {
            return Ok(());
        }
        let draws = if style.bold { 2 } else { 1 };
        let baseline = if self.cell_scale.is_some() {
            0
        } else {
            self.baseline
        };
        // 原公共绘制器重复整行，避免后续字形的描边覆盖前一字形的第二次正文。
        for bold in 0..draws {
            let mut pen = x + bold;
            for ch in text.chars().filter(|c| !matches!(c, '\r' | '\n')) {
                let color = [style.rgba[0], style.rgba[1], style.rgba[2]];
                let colored = style.rgba[3] == 255 && color != [255; 3];
                // 复用字形相对基线的位置和字距，命中时不再查一次原字形或复制三个 Arc。
                if colored
                    && let Some(cached) = self.colored_cache.get_mut(&(ch, style.outline, color))
                {
                    cached.frame = self.frame;
                    canvas.sprite(&cached.sprite, pen + cached.offset[0], y + cached.offset[1]);
                    pen += cached.advance;
                    continue;
                }
                let glyph = self.glyph(ch)?;
                let advance = glyph.advance;
                if let Some(image) = &glyph.image {
                    let p = image.placement;
                    let left = pen;
                    let top = y + baseline - p.top;
                    let border = i32::from(style.outline);
                    let base = glyph.sprite(style.outline).expect("glyph image exists");
                    // 不透明文字先缓存原调色结果；描边 Alpha 保持原值，后续仍复用同一行混合算法。
                    if colored {
                        let source = base.clone();
                        let pixels = source
                            .pixels
                            .iter()
                            .map(|&pixel| {
                                [
                                    ((u32::from(pixel[0]) * u32::from(color[0]) + 127) / 255) as u8,
                                    ((u32::from(pixel[1]) * u32::from(color[1]) + 127) / 255) as u8,
                                    ((u32::from(pixel[2]) * u32::from(color[2]) + 127) / 255) as u8,
                                    pixel[3],
                                ]
                            })
                            .collect();
                        let cached = ColoredGlyph {
                            sprite: crate::assets::Sprite {
                                pixels: Arc::new(pixels),
                                additive: Default::default(),
                                raster: Default::default(),
                                ..source
                            },
                            frame: self.frame,
                            offset: [-border, baseline - p.top - border],
                            advance,
                        };
                        canvas.sprite(&cached.sprite, left - border, top - border);
                        self.colored_cache
                            .insert((ch, style.outline, color), cached);
                    } else {
                        canvas.sprite_styled(
                            base,
                            [left - border, top - border],
                            crate::canvas::SpriteStyle {
                                rgba: style.rgba,
                                ..Default::default()
                            },
                        );
                    }
                }
                pen += advance;
            }
        }
        Ok(())
    }

    /// 复用按钮的四态文字颜色和独立阴影；按下时正文及阴影整体偏移一个像素。
    pub fn button_label(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        rect: [i32; 4],
        state: usize,
    ) -> Result<()> {
        let pressed = i32::from(state == 2);
        let x = rect[0] + (rect[2] - self.width(text)?).max(0) / 2 + 1 + pressed;
        let y = rect[1] + (rect[3] - self.height).max(0) / 2 + pressed;
        let style = TextStyle {
            string_id: 0,
            width: u16::MAX,
            alignment: 0,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: [0, 0, 0, 255],
        };
        self.line(canvas, text, x, y + 1, style)?;
        let rgba = match state {
            0 => [221, 197, 141, 255],
            1 | 2 => [255, 255, 184, 255],
            _ => [140, 140, 140, 255],
        };
        self.line(canvas, text, x, y, TextStyle { rgba, ..style })
    }

    /// 按已核实的左、中、右对齐和字体高度加 2 的行距绘制文字。
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        x: i32,
        y: i32,
        style: TextStyle,
    ) -> Result<()> {
        let key = (style.width, style.line_limit);
        let (original_width, lines) = if let Some(cached) = self
            .layout_cache
            .get_mut(&key)
            .and_then(|lines| lines.get_mut(text))
        {
            cached.frame = self.frame;
            (cached.width, cached.lines.clone())
        } else {
            // 字体度量和换行规则不变；相同文字与宽度无需逐帧查字距、分配和复制行字符串。
            let width = self.width(text)?;
            let lines: Arc<[String]> = self.lines(text, style)?.into();
            self.layout_cache.entry(key).or_default().insert(
                text.into(),
                CachedLayout {
                    width,
                    lines: lines.clone(),
                    frame: self.frame,
                },
            );
            (width, lines)
        };
        let offset = match style.alignment {
            1 if style.width == u16::MAX => -original_width / 2,
            1 => (i32::from(style.width) - original_width).max(0) / 2,
            2 => (i32::from(style.width) - original_width).max(0),
            _ => 0,
        };
        for (line, text) in lines.iter().enumerate() {
            self.line(
                canvas,
                text,
                x + offset,
                y + line as i32 * (self.height + 2),
                style,
            )?;
        }
        Ok(())
    }

    /// BA7770 测量一行，BCA8F0 让越界的英文句点跟在行尾，并消耗断行处的一个空格。
    pub(crate) fn dialog_lines(&mut self, text: &str, limit: i32) -> Result<Vec<String>> {
        let mut chars = text.chars().peekable();
        let mut lines = Vec::new();
        let blank = self.cell_scale.map(|(cell, _)| cell / 3);
        while chars.peek().is_some() {
            let mut line = String::new();
            let mut width = 0;
            while let Some(&ch) = chars.peek() {
                if ch == '\n' || ch == '\r' {
                    chars.next();
                    if ch == '\r' {
                        chars.next_if_eq(&'\n');
                    }
                    break;
                }
                let glyph = self.glyph(ch)?;
                width += if glyph.image.is_none() {
                    blank.unwrap_or(glyph.advance)
                } else {
                    glyph.advance
                };
                if width > limit && !line.is_empty() {
                    if chars.next_if_eq(&'.').is_some() {
                        line.push('.');
                    }
                    match chars.peek() {
                        Some('\r') => {
                            chars.next();
                            chars.next_if_eq(&'\n');
                        }
                        Some(' ' | '\n') => {
                            chars.next();
                        }
                        _ => {}
                    }
                    break;
                }
                chars.next();
                line.push(ch);
                if ch == '%' {
                    while chars.next_if_eq(&'%').is_some() {
                        line.push('%');
                    }
                }
            }
            lines.push(line);
        }
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        Ok(lines)
    }

    /// BC2063 采纳文本控件的行距，A12880 以已显示的最后一行决定滚动起点。
    pub(crate) fn draw_scrolling(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        [x, y]: [i32; 2],
        style: TextStyle,
        gap: i32,
    ) -> Result<()> {
        self.draw_dialog_colors(canvas,text,[x,y],style,gap,&[])
    }

    /// BC2163..BC221D 对每行逐个查找第一个完整子串，先画底文，再从前缀像素宽度处叠字。
    pub(crate) fn draw_dialog_colors(&mut self, canvas:&mut Canvas,text:&str,[x,y]:[i32;2],style:TextStyle,gap:i32,colors:&[(String,[u8;4])])->Result<()> {
        let lines = self.dialog_lines(text, i32::from(style.width))?;
        let start = lines.len().saturating_sub(usize::from(style.line_limit));
        for (row, line) in lines[start..].iter().enumerate() {
            let top=y + row as i32 * (self.height + gap);
            self.line(canvas,line,x,top,style)?;
            for (word,rgba) in colors {
                if !word.is_empty() && let Some(start)=line.find(word.as_str()) {
                    let left=x+self.width(&line[..start])?;
                    self.line(canvas,word,left,top,TextStyle{rgba:*rgba,..style})?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use crate::{
        assets::Assets,
        game_ui::{GameUi, render_item_info},
    };
    use dnf_protocol::inventory::Item;

    /// 复现 iOS 未提供可用中文字面的情况，同时验证系统字体顺序和移动端字号。
    #[cfg(not(target_os = "android"))]
    #[test]
    fn ios_bundled_glyph_fallback() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let assets = Assets::open(&root)?;
        let bundled = assets.bundled_font()?;
        let size = bundled.faces[0].pixel_size;
        let primary = bundled.faces[0].clone();
        for faces in [vec![], vec![primary.clone()]] {
            let count = faces.len();
            let source = FontSource { faces, monochrome: false }
                .with_bundled_fallback(assets.bundled_font()?, size);
            assert!(!source.monochrome);
            if count != 0 {
                assert!(Arc::ptr_eq(&source.faces[0].raw, &primary.raw));
            }
            assert!(source.faces[count..].iter().all(|face|
                face.pixel_size == size && face.preferred_ranges.is_empty()));
            let mut font = Font::new(source)?;
            for ch in "因简体中文ABC".chars() {
                assert!(font.glyph(ch)?.image.as_ref().is_some_and(|img|
                    img.data.iter().any(|&alpha| alpha != 0)), "{ch}");
            }
        }
        Ok(())
    }

    /// 对照只渲染当前物品的新字体，旧预览的整行缓存必须释放，当前像素必须保持一致。
    #[test]
    fn preview_rendering_releases_unused_text() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.load_chinese_numbered_strings()?;
        GameUi::mount(&mut assets)?;
        let mut font = Font::new(assets.font()?)?;
        for id in [27900, 29000] {
            render_item_info(
                &mut assets,
                &mut font,
                &Item {
                    id,
                    ..Default::default()
                },
                0,
                None,
                false,
            )?;
        }
        let item = Item {
            id: 29000,
            ..Default::default()
        };
        let actual = render_item_info(&mut assets, &mut font, &item, 0, None, false)?;
        let mut fresh = Font::new(assets.font()?)?;
        let expected = render_item_info(&mut assets, &mut fresh, &item, 0, None, false)?;
        assert_eq!(actual.pixels, expected.pixels);
        assert_eq!(cached_lines(&font), cached_lines(&fresh));
        Ok(())
    }

    /// 只比较实际保留的布局键，不以进程工作集或分配器延迟回收推断缓存寿命。
    fn cached_lines(font: &Font) -> std::collections::BTreeSet<(u16, u16, String)> {
        font.layout_cache
            .iter()
            .flat_map(|(&(width, limit), lines)| {
                lines.keys().map(move |text| (width, limit, text.clone()))
            })
            .collect()
    }
}
