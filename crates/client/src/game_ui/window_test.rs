/// 自动化回放可选导出完整逻辑画布，正常单测也经过实际的字体和 IMG 消费者。
pub(super) fn snapshot(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
) -> Result<Vec<u32>> {
    scene.enable_wide_preview();
    let mut canvas = crate::canvas::Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    scene.render(assets, font, &mut canvas)?;
    if let Some(directory) = std::env::var_os("DNF_WINDOW_FRAMES") {
        canvas.save(&std::path::Path::new(&directory).join(format!("{name}.png")))?;
    }
    Ok(canvas.pixels)
}
