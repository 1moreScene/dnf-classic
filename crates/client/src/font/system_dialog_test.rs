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
