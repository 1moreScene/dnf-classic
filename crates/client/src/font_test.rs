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
