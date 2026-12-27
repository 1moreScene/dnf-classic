//! 非 Windows 的对话框使用平台 UI 字体和简体中文回退，沿用原窗口的行高。
use super::{DialogFonts, Font, FontFaceSource, FontSource};
use anyhow::Result;
use fontique::{Collection, GenericFamily, QueryStatus, Script, SourceCache};
use std::sync::Arc;
use swash::FontRef;

// 对应 BA7D30 的标题行高和项目指定的正文增量，见 docs/resources/ui-fonts.md。
pub(super) const TITLE_HEIGHT: i32 = 14;
const BODY_HEIGHT: i32 = TITLE_HEIGHT + 3;

/// 从平台字体集合选择正文和中文字体，保留 TTC 中实际匹配的字面序号。
pub(super) fn system_faces() -> (Vec<FontFaceSource>, bool) {
    let mut collection = Collection::new(Default::default());
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let families = collection.family_ids().collect::<Vec<_>>();
    let mut cache = SourceCache::default();
    let mut query = collection.query(&mut cache);
    query.set_families([GenericFamily::SystemUi, GenericFamily::SansSerif]);
    query.set_fallbacks((Script::from_bytes(*b"Hani"), "zh-CN"));
    let mut faces = Vec::new();
    let mut need_latin = true;
    let mut need_han = true;
    // 部分旧系统没有登记语言回退，只在正常匹配缺字时继续查询本机字面。
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let passes = [false, true];
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let passes = [false];
    for scan in passes {
        if scan {
            if !need_latin && !need_han {
                break;
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            query.set_families(families.iter().copied());
        }
        query.matches_with(|candidate| {
            let index = candidate.index as usize;
            let Some(font) = FontRef::from_index(candidate.blob.as_ref(), index) else {
                return QueryStatus::Continue;
            };
            let map = font.charmap();
            let latin = need_latin && map.map('A') != 0;
            let han = need_han && "简体中文".chars().all(|ch| map.map(ch) != 0);
            if latin || han {
                faces.push(FontFaceSource {
                    raw: Arc::new(candidate.blob.as_ref().to_vec().into()),
                    index,
                    pixel_size: TITLE_HEIGHT as f32,
                    preferred_ranges: vec![],
                });
                need_latin &= !latin;
                need_han &= !han;
            }
            if need_latin || need_han {
                QueryStatus::Continue
            } else {
                QueryStatus::Stop
            }
        });
    }
    (faces, need_latin || need_han)
}

impl DialogFonts {
    /// 系统缺少汉字时使用现有界面字库补字，不让 ASCII 优先范围覆盖系统字体。
    pub(crate) fn system(fallback: impl FnOnce() -> Result<FontSource>) -> Result<Self> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let faces = fallback()?.faces;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let faces = {
            let (mut faces, needs_fallback) = system_faces();
            if needs_fallback {
                faces.extend(fallback()?.faces);
            }
            faces
        };
        let sized = |height: i32| -> Result<Font> {
            let mut sources = faces.clone();
            for face in &mut sources {
                face.preferred_ranges.clear();
                face.pixel_size = height as f32;
            }
            let mut font = Font::with_faces(sources.into(), false)?;
            // 使用系统字体自身的基线，将额外行距平均分到行框两侧。
            font.baseline -= (font.height - height) / 2;
            font.height = height;
            #[cfg(target_os = "ios")]
            if let Some(primary) = &font.pingfang {
                font.baseline = primary.baseline(height);
            }
            Ok(font)
        };
        Ok(Self {
            title: sized(TITLE_HEIGHT)?,
            body: sized(BODY_HEIGHT)?,
        })
    }
}

/// macOS 的系统字体和中文回退应可独立绘制对话，无需 Windows 字体配置。
#[cfg(all(test, target_os = "macos"))]
#[test]
fn system_dialog_uses_platform_fonts() -> Result<()> {
    let mut fonts = DialogFonts::system(|| anyhow::bail!("missing macOS dialog fonts"))?;
    for font in [&mut fonts.title, &mut fonts.body] {
        for ch in "林纳斯，简体中文ABC123".chars() {
            let glyph = font.glyph(ch)?;
            assert!(
                glyph
                    .image
                    .as_ref()
                    .is_some_and(|image| image.data.iter().any(|&a| a > 0)),
                "{ch}"
            );
        }
    }
    assert!(Arc::ptr_eq(
        &fonts.title.faces[0].raw,
        &fonts.body.faces[0].raw
    ));
    Ok(())
}
