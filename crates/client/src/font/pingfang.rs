//! iOS 由 CoreText 按 PostScript 名称选取苹方，直接生成公共字形缓存所需的灰阶遮罩。
use super::{Glyph, Image, cached_outline};
use objc2_core_foundation::{CFRetained, CFString, CGPoint};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo};
use objc2_core_text::{CTFont, CTFontOrientation};
use std::ptr::{self, NonNull};

const NAME: &str = "PingFangSC-Regular";

pub(super) struct PingFang {
    face: CFRetained<CTFont>,
    gray: CFRetained<CGColorSpace>,
}

impl PingFang {
    /// CoreText 可能在匹配失败时替换字体，必须核实实际返回的名称。
    pub(super) fn new(size: f32) -> Option<Self> {
        // SAFETY: 字号经过公共字体配置校验，空矩阵表示使用字体默认变换。
        let face =
            unsafe { CTFont::with_name(&CFString::from_str(NAME), size.into(), ptr::null()) };
        // SAFETY: face 由上面的强引用持有。
        let actual = unsafe { face.post_script_name() };
        if actual.to_string() != NAME {
            eprintln!("CoreText expected {NAME}, got {actual}, using fallback");
            return None;
        }
        let gray = CGColorSpace::new_device_gray()?;
        eprintln!("CoreText font={actual} size={size}");
        Some(Self { face, gray })
    }

    /// 保留界面既有行高，基线按苹方上下延伸量居中，避免被后备字体的行距影响。
    pub(super) fn baseline(&self, height: i32) -> i32 {
        // SAFETY: 两项度量来自当前字号的同一有效字面。
        let delta = unsafe { self.face.ascent() - self.face.descent() };
        ((f64::from(height) + delta) / 2.).round() as i32
    }

    /// 每个字号仅在字符首次出现时绘制。空格只记录字距，缺字交给已有系统和随包回退。
    pub(super) fn glyph(&self, ch: char) -> Option<Glyph> {
        let mut units = [0; 2];
        let text = ch.encode_utf16(&mut units);
        let mut ids = [0u16; 2];
        let glyphs = NonNull::from(&mut ids).cast::<u16>();
        let horizontal = CTFontOrientation::Horizontal;
        // SAFETY: 一个 Unicode 标量最多两个 UTF-16 单元，输出数组同长。
        // 后续接口只读取首个字形，空指针表示不需要逐字形度量数组。
        let (advance, bounds) = unsafe {
            if !self.face.glyphs_for_characters(
                NonNull::from(&mut *text).cast::<u16>(),
                glyphs,
                text.len() as _,
            ) || ids[0] == 0
            {
                return None;
            }
            (
                self.face
                    .advances_for_glyphs(horizontal, glyphs, ptr::null_mut(), 1),
                self.face
                    .bounding_rects_for_glyphs(horizontal, glyphs, ptr::null_mut(), 1),
            )
        };
        let image = if bounds.size.width > 0. && bounds.size.height > 0. {
            let left = bounds.origin.x.floor();
            let bottom = bounds.origin.y.floor();
            let top = (bounds.origin.y + bounds.size.height).ceil();
            let width = ((bounds.origin.x + bounds.size.width).ceil() - left) as usize;
            let height = (top - bottom) as usize;
            let mut image = Image::new();
            image.placement.left = left as i32;
            image.placement.top = top as i32;
            image.placement.width = width as u32;
            image.placement.height = height as u32;
            image.data.resize(width.checked_mul(height)?, 0);
            // SAFETY: 每像素一个灰度字节。上下文在缓冲区移动或释放前销毁，绘制位置与
            // 字形数组各有一个有效元素。Core Graphics 使用向上的 Y 轴，首行是字形顶部。
            unsafe {
                let context = CGBitmapContextCreate(
                    image.data.as_mut_ptr().cast(),
                    width,
                    height,
                    8,
                    width,
                    Some(&self.gray),
                    CGImageAlphaInfo::None.0,
                )?;
                CGContext::set_gray_fill_color(Some(&context), 1., 1.);
                CGContext::set_should_antialias(Some(&context), true);
                let mut origin = CGPoint::new(-left, -bottom);
                self.face
                    .draw_glyphs(glyphs, NonNull::from(&mut origin), 1, &context);
            }
            Some(image)
        } else {
            None
        };
        Some(Glyph {
            outline: image.as_ref().map(cached_outline),
            image,
            advance: advance.round() as i32,
            sprites: Default::default(),
        })
    }
}

/// 用本机苹方核对原崩溃字符、中英文、数字、空格、缺字与上下方向，覆盖逻辑和物理字号。
#[cfg(test)]
#[test]
fn pingfang_system_glyphs() {
    for size in [12., 14., 17., 33., 38.5, 46.75] {
        let font = PingFang::new(size).expect("未匹配到苹方-简");
        assert!(font.baseline(size as i32) > 0);
        for ch in "因账号密码林纳斯，简体中文ABC123".chars() {
            let glyph = font.glyph(ch).unwrap();
            let image = glyph.image.as_ref().unwrap();
            assert!(glyph.advance > 0 && image.data.iter().any(|&alpha| alpha != 0));
            assert!(glyph.sprite(true).is_some());
        }
        let space = font.glyph(' ').unwrap();
        assert!(space.advance > 0 && space.image.is_none());
        assert!(font.glyph('\u{10ffff}').is_none());
        let image = font.glyph('L').unwrap().image.unwrap();
        let rows: Vec<_> = image
            .data
            .chunks_exact(image.placement.width as usize)
            .map(|row| row.iter().map(|&v| u32::from(v)).sum::<u32>())
            .collect();
        let half = rows.len() / 2;
        assert!(rows[..half].iter().max() < rows[half..].iter().max());
    }
}
