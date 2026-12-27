//! 原生页签示例：代码创建 CNTabGroup 对应组合，不向 PVF 添加虚构标签。
use anyhow::Result;
use dnf_client::{assets::Assets, canvas::Canvas, font::Font, scene::Scene, tabs::Tab};
use dnf_pvf::ui::{Control, Document, Parameters as P, TextStyle, parameters::*};
use std::path::Path;

/// 使用原客户端页签素材，验证两页按钮、页面可见性和鼠标公共输入路径。
fn main() -> Result<()> {
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    // 98F49E 把预载图像 70 保存至窗口 +68；963EDD 由该字段取 29/30/31 等帧创建页签。
    let skin = "interface/windowcommon.img";
    // 963F1D 与 963FCE 分别用父窗口 x+2、x+61 定位；60 像素页签相邻重叠 1 像素。
    let first_tab_x = 30;
    let second_tab_x = first_tab_x + (0x3d - 2);
    let header = |name, x, frames| {
        Control::new(
            name,
            [x, 50],
            P::TextButton {
                button: Button {
                    path: skin.into(),
                    frames,
                },
                string_id: 5420,
            },
        )
    };
    let editor = |name| {
        Control::new(
            name,
            [30, 110],
            P::EditBox(EditBox {
                background: None,
                size: [300, 17],
                max_units: 64,
                text_width_limit: 65536,
                string_id: 0,
            }),
        )
    };
    let document = Document {
        encoding: "utf-8-bom",
        controls: vec![
            header("tab-a", first_tab_x, [29, 30, 31, -1])?,
            header("tab-b", second_tab_x, [29, 30, 31, -1])?,
            editor("page-a")?,
            editor("page-b")?,
        ],
    };
    let mut scene = Scene::from_document("native/tabs", document, &mut assets)?;
    let a = scene.find("tab-a")?;
    let b = scene.find("tab-b")?;
    let page_a = scene.find("page-a")?;
    let page_b = scene.find("page-b")?;
    scene.set_text(a, "Tab A", &mut font)?;
    scene.set_text(b, "Tab B", &mut font)?;
    scene.set_text(page_a, "Page A: editable text", &mut font)?;
    scene.set_text(page_b, "Page B: editable text", &mut font)?;
    let group = scene.add_tab_group(vec![
        Tab {
            button: a,
            controls: vec![page_a],
        },
        Tab {
            button: b,
            controls: vec![page_b],
        },
    ])?;
    let mut canvas = Canvas::desktop()?;
    scene.enable_wide_preview();
    let mode = std::env::args().nth(1);
    if matches!(mode.as_deref(), Some("--interactive" | "--window-smoke")) {
        let smoke = mode.as_deref() == Some("--window-smoke");
        let frames = dnf_client::window::open(assets, font, scene, canvas, smoke, Some(decorate))?;
        if smoke {
            println!("example_window_smoke: presented {frames} frame(s)");
        }
        return Ok(());
    }

    let before = scene.render(&mut assets, &mut font, &mut canvas)?;
    scene.focus(Some(page_a))?;
    scene.ime_preedit("temporary".into(), Some((9, 9)), &mut font);
    // 同一公共鼠标路径切换到 B 页，旧页的未提交输入应立即取消。
    scene.pointer_move(Some([second_tab_x + 10, 60]), &mut font)?;
    scene.mouse(true, &mut font)?;
    scene.mouse(false, &mut font)?;
    canvas.begin_frame();
    let after = scene.render(&mut assets, &mut font, &mut canvas)?;
    decorate(&scene, &mut font, &mut canvas)?;
    canvas.finish_frame();
    if let Some(path) = std::env::args().nth(1) {
        canvas.save(Path::new(&path))?;
    }
    serde_json::to_writer_pretty(
        std::io::stdout(),
        &serde_json::json!({"group":group.index(),"before":before,"after":after}),
    )?;
    Ok(())
}

/// 标出页签分组和当前页码，交互模式不会自动切页或注入预编辑。
fn decorate(scene: &Scene, font: &mut Font, canvas: &mut Canvas) -> Result<()> {
    font.draw(
        canvas,
        "Native CNTab / CNTabGroup",
        30,
        20,
        TextStyle {
            string_id: 0,
            width: 360,
            alignment: 0,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: [220; 4],
        },
    )?;
    let group = scene.tab_group(scene.tab_group_id(0)?)?;
    font.draw(
        canvas,
        &format!("Selected tab: {}; click A / B to switch", group.selection),
        30,
        145,
        TextStyle {
            string_id: 0,
            width: 360,
            alignment: 0,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: [180, 180, 180, 255],
        },
    )?;
    Ok(())
}
