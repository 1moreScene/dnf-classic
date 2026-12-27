//! 全部十五种控件的公开 API 示例；Python 调用此程序核对工厂、状态与资源绘制。
use anyhow::Result;
use dnf_client::{
    assets::Assets,
    canvas::Canvas,
    edit::{EditBuffer, EditSkin},
    font::Font,
    scene::{Item, Scene},
};
use dnf_pvf::ui::{Control, Document, Parameters as P, TextStyle, parameters::*};
use std::path::Path;

/// 使用具名参数创建全部控件，演示共享资源、公共状态和事件绑定。
fn main() -> Result<()> {
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let common = "interface/windowcommon.img";
    let digits = "interface/pvptimecount.img";
    let button = Button {
        path: common.into(),
        frames: [12, 13, 14, 15],
    };
    let check = Button {
        path: common.into(),
        frames: [49, 50, 51, 52],
    };
    let numbers = NumberSet {
        path: digits.into(),
        first_frame: -1,
        digits: 2,
        spacing: 1,
        alignment: 0,
        value: 42,
        zero_pad: true,
    };
    let list = ListBox {
        width: 150,
        rows: 3,
        alignment: 0,
        scroll_bar: true,
        selection: -1,
    };
    let definitions = vec![
        ("button", [20, 40], P::Button(button.clone())),
        (
            "image",
            [200, 40],
            P::Image(Image {
                sprite: SpriteRef {
                    path: common.into(),
                    frame: 49,
                },
                effect: 0,
            }),
        ),
        (
            "text",
            [400, 40],
            P::Text(TextStyle {
                string_id: 5420,
                width: 140,
                alignment: 0,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba: [255; 4],
            }),
        ),
        (
            "animation",
            [600, 40],
            P::Animation {
                path: "ui/expertjob/new2readyequipmenteffect.ani".into(),
            },
        ),
        ("numberset", [20, 130], P::NumberSet(numbers.clone())),
        (
            "editbox",
            [200, 130],
            P::EditBox(EditBox {
                background: None,
                size: [140, 17],
                max_units: 32,
                text_width_limit: 140,
                string_id: 5420,
            }),
        ),
        (
            "vscroll",
            [400, 130],
            P::VScroll(Scroll {
                up: Button {
                    path: common.into(),
                    frames: [16, 17, 18, 18],
                },
                down: Button {
                    path: common.into(),
                    frames: [22, 23, 24, 24],
                },
                track: SpriteRef {
                    path: common.into(),
                    frame: 28,
                },
                thumb_frame: 20,
                range_max: 10,
            }),
        ),
        (
            "checkbox",
            [600, 130],
            P::CheckBox {
                button: check.clone(),
                checked: false,
            },
        ),
        (
            "radiobutton",
            [20, 240],
            P::RadioButton {
                // 原 PVF ui/test/testbutton.ui 的单选组使用聊天按钮素材。
                path: "interface/chatting/chatting2.img".into(),
                options: vec![
                    RadioOption {
                        frames: [18, 18, 19, 20],
                        position: [0, 0],
                    },
                    RadioOption {
                        frames: [18, 18, 19, 20],
                        position: [44, 0],
                    },
                    RadioOption {
                        frames: [18, 18, 19, 20],
                        position: [88, 0],
                    },
                ],
                selection: 0,
            },
        ),
        (
            "basic button",
            [200, 240],
            P::BasicButton { string_id: 5420 },
        ),
        (
            "basic check box",
            [400, 290],
            P::BasicCheckBox { checked: true },
        ),
        (
            "basic combo box",
            [20, 340],
            P::BasicComboBox(ComboBox {
                list: list.clone(),
                editable: false,
                max_units: 30,
            }),
        ),
        ("basic list box", [220, 340], P::BasicListBox(list)),
        (
            "text button",
            [20, 440],
            P::TextButton {
                button,
                string_id: 5420,
            },
        ),
        (
            "time",
            [700, 420],
            P::Time(Time {
                numbers: numbers.clone(),
                separator: SpriteRef {
                    path: digits.into(),
                    frame: 10,
                },
                gap: 2,
            }),
        ),
    ];
    let controls = definitions
        .into_iter()
        .map(|(name, position, spec)| Control::new(name, position, spec))
        .collect::<Result<Vec<_>>>()?;
    let document = Document {
        encoding: "utf-8-bom",
        controls,
    };
    let bytes = document.encode()?;
    let reparsed = Document::parse(&bytes)?;
    let mut scene = Scene::from_document("programmatic/all-controls.ui", reparsed, &mut assets)?;
    let items = vec![
        Item {
            text: "First".into(),
            value: 11,
            enabled: true,
        },
        Item {
            text: "Second".into(),
            value: 22,
            enabled: true,
        },
        Item {
            text: "Disabled".into(),
            value: 33,
            enabled: false,
        },
    ];
    scene.set_items(scene.find("basic list box")?, items.clone())?;
    scene.set_items(scene.find("basic combo box")?, items)?;
    scene.set_selection(scene.find("basic combo box")?, 1)?;
    // B92FE4..B92FF5 与 BA27C0：复用原 CNEdit 的三段皮肤，不把 PVF 单图背景改成三段。
    scene.set_edit_skin(
        scene.find("editbox")?,
        Some(EditSkin {
            path: common.into(),
            frames: [63, 64, 65],
        }),
        &mut assets,
    )?;
    scene.set_text(scene.find("editbox")?, "地下城中文测试 ABC", &mut font)?;
    scene.set_size(scene.find("vscroll")?, [9, 120])?;
    scene.set_value(scene.find("vscroll")?, 5)?;
    scene.set_checked(scene.find("checkbox")?, true)?;
    scene.set_time(scene.find("time")?, [1, 2, 3])?;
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

    scene.render(&mut assets, &mut font, &mut canvas)?;
    scene.advance(125);
    if let Some(selection) = std::env::args().nth(2) {
        scene.set_selection(scene.find("radiobutton")?, selection.parse()?)?;
    }
    canvas.begin_frame();
    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
    decorate(&scene, &mut font, &mut canvas)?;
    canvas.finish_frame();
    if let Some(output) = std::env::args().nth(1) {
        canvas.save(Path::new(&output))?;
    }
    // 编辑缓冲单独验证 UTF-16 容量；不要求素材字体包含测试用代理对字形。
    let editor = EditBuffer::new("A😀B".into(), 3, 65536);
    let mut value = serde_json::to_value(report)?;
    value["utf16_capacity"] = serde_json::to_value(editor)?;
    value["encoded_bytes"] = bytes.len().into();
    value["edit_font_height"] = font.height.into();
    serde_json::to_writer_pretty(std::io::stdout(), &value)?;
    let _events = scene.drain_events();
    Ok(())
}

/// 在每帧展示原工厂名称及当前单选状态，使手工验证可以直接观察互斥结果。
fn decorate(scene: &Scene, font: &mut Font, canvas: &mut Canvas) -> Result<()> {
    // 示例标注只说明控件名称，不加入 PVF 工厂或改变游戏素材。
    let label_style = TextStyle {
        string_id: 0,
        width: 360,
        alignment: 0,
        bold: false,
        outline: false,
        line_limit: 1,
        rgba: [180, 180, 180, 255],
    };
    for control in &scene.document().controls {
        let [x, y] = control.position;
        let label_x = if control.name == "time" { 400 } else { x };
        font.draw(canvas, &control.name, label_x, y - 18, label_style)?;
    }
    let selected = scene.state(scene.find("radiobutton")?)?.selection;
    font.draw(
        canvas,
        &format!("Radio group: A / B / C; selected = {}", selected),
        20,
        270,
        label_style,
    )?;
    Ok(())
}
