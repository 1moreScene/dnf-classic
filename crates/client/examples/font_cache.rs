//! 公共字形缓存的透明度样本；Python 使用原始点阵和十六位缓存写入规则独立核对。
use anyhow::{Context, Result};
use dnf_client::{assets::Assets, canvas::Canvas, font::Font};
use dnf_pvf::ui::TextStyle;
use std::path::Path;

/// 在相同背景上绘制透明、半透明、实色与加粗文字，输出只使用公共字体接口。
fn main() -> Result<()> {
    let output = std::env::args().nth(1).context("missing PNG output path")?;
    let assets = Assets::open(Path::new("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    canvas.begin_frame();
    canvas.clear(0x51434d);
    for (index, (alpha, bold)) in [
        (0, false),
        (64, false),
        (128, false),
        (255, false),
        (128, true),
        (255, true),
        (255, false),
        (255, true),
    ]
    .into_iter()
    .enumerate()
    {
        font.draw(
            &mut canvas,
            "国田目ABC 123",
            30,
            40 + index as i32 * 40,
            TextStyle {
                string_id: 0,
                width: 600,
                alignment: 0,
                bold,
                outline: true,
                line_limit: 1,
                rgba: [211, 151, 77, alpha],
            },
        )?;
    }
    canvas.finish_frame();
    canvas.save(Path::new(&output))
}
