//! 固定 EXE 的十五种控件参数映射；保留原记录中的附加参数和原始拼写。
use super::{Control, ControlKind as Kind, TextStyle};
use anyhow::{Result, ensure};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SpriteRef {
    pub path: String,
    pub frame: i32,
}
#[derive(Debug, Clone, Serialize)]
pub struct Button {
    pub path: String,
    pub frames: [i32; 4],
}
#[derive(Debug, Clone, Serialize)]
pub struct Image {
    pub sprite: SpriteRef,
    pub effect: i16,
}
#[derive(Debug, Clone, Serialize)]
pub struct NumberSet {
    pub path: String,
    pub first_frame: i32,
    pub digits: u32,
    pub spacing: i32,
    pub alignment: i32,
    pub value: i32,
    pub zero_pad: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct EditBox {
    pub background: Option<SpriteRef>,
    pub size: [i32; 2],
    pub max_units: u32,
    pub text_width_limit: u32,
    pub string_id: i32,
}
#[derive(Debug, Clone, Serialize)]
pub struct Scroll {
    pub up: Button,
    pub down: Button,
    pub track: SpriteRef,
    pub thumb_frame: i32,
    pub range_max: u32,
}
#[derive(Debug, Clone, Serialize)]
pub struct RadioOption {
    pub frames: [i32; 4],
    pub position: [i32; 2],
}
#[derive(Debug, Clone, Serialize)]
pub struct ListBox {
    pub width: i32,
    pub rows: i32,
    pub alignment: u8,
    pub scroll_bar: bool,
    pub selection: i32,
}
#[derive(Debug, Clone, Serialize)]
pub struct ComboBox {
    pub list: ListBox,
    pub editable: bool,
    pub max_units: i32,
}
#[derive(Debug, Clone, Serialize)]
pub struct Time {
    pub numbers: NumberSet,
    pub separator: SpriteRef,
    pub gap: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "parameters", rename_all = "snake_case")]
pub enum Parameters {
    Button(Button),
    Image(Image),
    Text(TextStyle),
    Animation {
        path: String,
    },
    NumberSet(NumberSet),
    EditBox(EditBox),
    VScroll(Scroll),
    CheckBox {
        button: Button,
        checked: bool,
    },
    RadioButton {
        path: String,
        options: Vec<RadioOption>,
        selection: i32,
    },
    BasicButton {
        string_id: i32,
    },
    BasicCheckBox {
        checked: bool,
    },
    BasicComboBox(ComboBox),
    BasicListBox(ListBox),
    TextButton {
        button: Button,
        string_id: i32,
    },
    Time(Time),
}

impl Control {
    /// 用具名参数创建官方记录；控件创建与 PVF 写回共用同一参数转换，不要求调用方填写整数索引。
    pub fn new(
        name: impl Into<String>,
        position: [i32; 2],
        parameters: Parameters,
    ) -> Result<Self> {
        let number_args = |n: &NumberSet| {
            vec![
                n.first_frame,
                n.digits as i32,
                n.spacing,
                n.alignment,
                n.value,
                i32::from(n.zero_pad),
            ]
        };
        let (kind, strings, integers) = match parameters {
            Parameters::Button(b) => (Kind::Button, vec![b.path], b.frames.to_vec()),
            Parameters::Image(i) => {
                ensure!((0..=5).contains(&i.effect), "invalid image effect");
                let effect = ["NONE", "DODGE", "LINEARDODGE", "DARK", "XOR", "MONOCHROME"]
                    [i.effect as usize];
                (
                    Kind::Image,
                    vec![i.sprite.path, effect.into()],
                    vec![i.sprite.frame, 1],
                )
            }
            Parameters::Text(t) => (
                Kind::Text,
                vec![],
                vec![
                    t.string_id,
                    i32::from(t.width),
                    i32::from(t.alignment),
                    i32::from(t.outline),
                    i32::from(t.bold),
                    i32::from(t.line_limit),
                    i32::from(t.rgba[0]),
                    i32::from(t.rgba[1]),
                    i32::from(t.rgba[2]),
                ],
            ),
            Parameters::Animation { path } => (Kind::Animation, vec![path], vec![]),
            Parameters::NumberSet(n) => {
                let mut args = number_args(&n);
                args.push(1);
                (Kind::NumberSet, vec![n.path], args)
            }
            Parameters::EditBox(e) => {
                ensure!(
                    e.background.as_ref().is_none_or(|s| s.frame > 0),
                    "edit background requires a positive frame; use None for no background"
                );
                let (path, frame) = e
                    .background
                    .map_or((String::new(), 0), |s| (s.path, s.frame));
                ensure!(frame >= 0, "negative edit background frame");
                (
                    Kind::EditBox,
                    vec![path],
                    vec![
                        frame,
                        e.size[0],
                        e.size[1],
                        e.max_units as i32,
                        if e.text_width_limit == 65536 {
                            0
                        } else {
                            e.text_width_limit as i32
                        },
                        e.string_id,
                    ],
                )
            }
            Parameters::VScroll(s) => {
                ensure!(
                    crate::normalize_path(&s.up.path) == crate::normalize_path(&s.down.path),
                    "vscroll arrows require the same IMG"
                );
                let mut args = s.up.frames.to_vec();
                args.extend(s.down.frames);
                args.extend([s.track.frame, s.thumb_frame, s.range_max as i32]);
                (Kind::VScroll, vec![s.up.path, s.track.path], args)
            }
            Parameters::CheckBox { button: b, checked } => {
                let mut args = b.frames.to_vec();
                args.push(i32::from(checked));
                (Kind::CheckBox, vec![b.path], args)
            }
            Parameters::RadioButton {
                path,
                options,
                selection,
            } => {
                let mut args = vec![i32::try_from(options.len())?];
                for option in options {
                    args.extend(option.frames);
                    args.extend(option.position);
                }
                args.push(selection);
                (Kind::RadioButton, vec![path], args)
            }
            Parameters::BasicButton { string_id } => (Kind::BasicButton, vec![], vec![string_id]),
            Parameters::BasicCheckBox { checked } => {
                (Kind::BasicCheckBox, vec![], vec![i32::from(checked)])
            }
            Parameters::BasicComboBox(c) => {
                ensure!(c.list.alignment <= 2, "invalid list alignment");
                (
                    Kind::BasicComboBox,
                    vec![
                        ["left", "right", "center"][c.list.alignment as usize].into(),
                        if c.editable {
                            "with edit"
                        } else {
                            "without edit"
                        }
                        .into(),
                        if c.list.scroll_bar {
                            "with scroll bar"
                        } else {
                            "without scroll bar"
                        }
                        .into(),
                    ],
                    vec![c.list.width, c.list.rows, c.max_units, c.list.selection],
                )
            }
            Parameters::BasicListBox(l) => {
                ensure!(l.alignment <= 2, "invalid list alignment");
                (
                    Kind::BasicListBox,
                    vec![
                        ["left", "right", "center"][l.alignment as usize].into(),
                        if l.scroll_bar {
                            "with scroll bar"
                        } else {
                            "without scroll bar"
                        }
                        .into(),
                    ],
                    vec![l.width, l.rows, l.selection],
                )
            }
            Parameters::TextButton {
                button: b,
                string_id,
            } => {
                let mut args = b.frames.to_vec();
                args.push(string_id);
                (Kind::TextButton, vec![b.path], args)
            }
            Parameters::Time(t) => {
                ensure!(
                    crate::normalize_path(&t.numbers.path)
                        == crate::normalize_path(&t.separator.path),
                    "time separator must share the digit IMG"
                );
                let mut args = number_args(&t.numbers);
                args.extend([1, t.gap, t.separator.frame]);
                (Kind::Time, vec![t.numbers.path], args)
            }
        };
        let type_name = match kind {
            Kind::Button => "[button]",
            Kind::Image => "[image]",
            Kind::Text => "[text]",
            Kind::Animation => "[animation]",
            Kind::NumberSet => "[numberset]",
            Kind::EditBox => "[editbox]",
            Kind::VScroll => "[vscroll]",
            Kind::CheckBox => "[checkbox]",
            Kind::RadioButton => "[radiobutton]",
            Kind::BasicButton => "[basic button]",
            Kind::BasicCheckBox => "[basic check box]",
            Kind::BasicComboBox => "[basic combo box]",
            Kind::BasicListBox => "[basic list box]",
            Kind::TextButton => "[text button]",
            Kind::Time => "[time]",
        };
        let control = Self {
            kind,
            type_name: type_name.into(),
            name: name.into(),
            position,
            strings,
            integers,
            line: 0,
            utf8_start: 0,
            utf8_end: 0,
        };
        control.validate()?;
        Ok(control)
    }
    /// 将已验证记录映射为带名称的控件参数，不重新解释多余整数或未知字符串。
    pub fn parameters(&self) -> Result<Parameters> {
        self.validate()?;
        let p = &self.integers;
        let s = &self.strings;
        let sprite = |frame| SpriteRef {
            path: s[0].clone(),
            frame,
        };
        let button = || Button {
            path: s[0].clone(),
            frames: [p[0], p[1], p[2], p[3]],
        };
        let numbers = || NumberSet {
            path: s[0].clone(),
            first_frame: p[0],
            digits: (p[1] as u32).min(7),
            spacing: p[2],
            alignment: p[3],
            value: p[4],
            zero_pad: p[5] != 0,
        };
        Ok(match self.kind {
            Kind::Button => Parameters::Button(button()),
            Kind::Image => Parameters::Image(Image {
                sprite: sprite(p[0]),
                effect: match s.get(1).map(String::as_str) {
                    Some("DODGE") => 1,
                    Some("LINEARDODGE") => 2,
                    Some("DARK") => 3,
                    Some("XOR") => 4,
                    Some("MONOCHROME") => 5,
                    _ => 0,
                },
            }),
            Kind::Text => Parameters::Text(self.text_style().expect("validated text")),
            Kind::Animation => Parameters::Animation { path: s[0].clone() },
            Kind::NumberSet => Parameters::NumberSet(numbers()),
            Kind::EditBox => Parameters::EditBox(EditBox {
                background: (p[0] > 0).then(|| sprite(p[0])),
                size: [p[1], p[2]],
                max_units: p[3] as u32,
                text_width_limit: if p[4] == 0 { 65536 } else { p[4] as u32 },
                string_id: p[5],
            }),
            Kind::VScroll => Parameters::VScroll(Scroll {
                up: Button {
                    path: if s[0].is_empty() {
                        "interface/skillbuywindow.img".into()
                    } else {
                        s[0].clone()
                    },
                    frames: if s[0].is_empty() {
                        [4, 4, 5, 4]
                    } else {
                        [p[0], p[1], p[2], p[3]]
                    },
                },
                down: Button {
                    path: if s[0].is_empty() {
                        "interface/skillbuywindow.img".into()
                    } else {
                        s[0].clone()
                    },
                    frames: if s[0].is_empty() {
                        [6, 6, 7, 6]
                    } else {
                        [p[4], p[5], p[6], p[7]]
                    },
                },
                track: SpriteRef {
                    path: s[1].clone(),
                    frame: p[8],
                },
                thumb_frame: p[9],
                range_max: p[10] as u32,
            }),
            Kind::CheckBox => Parameters::CheckBox {
                button: button(),
                checked: p[4] != 0,
            },
            Kind::RadioButton => Parameters::RadioButton {
                path: s[0].clone(),
                options: (0..p[0] as usize)
                    .map(|i| {
                        let at = 1 + i * 6;
                        RadioOption {
                            frames: [p[at], p[at + 1], p[at + 2], p[at + 3]],
                            position: [p[at + 4], p[at + 5]],
                        }
                    })
                    .collect(),
                selection: *p.last().expect("validated selection"),
            },
            Kind::BasicButton => Parameters::BasicButton { string_id: p[0] },
            Kind::BasicCheckBox => Parameters::BasicCheckBox { checked: p[0] != 0 },
            Kind::BasicComboBox | Kind::BasicListBox => {
                let combo = self.kind == Kind::BasicComboBox;
                let mut list = ListBox {
                    width: *p.first().unwrap_or(&150),
                    rows: *p.get(1).unwrap_or(&10),
                    alignment: 0,
                    scroll_bar: true,
                    selection: *p.get(if combo { 3 } else { 2 }).unwrap_or(&100),
                };
                let mut editable = true;
                for option in s {
                    // 原工厂按顺序匹配字符串前缀，后出现的选项覆盖之前的设置。
                    if option.starts_with("left") {
                        list.alignment = 0;
                    } else if option.starts_with("right") {
                        list.alignment = 1;
                    } else if option.starts_with("center") {
                        list.alignment = 2;
                    } else if combo && option.starts_with("with edit") {
                        editable = true;
                    } else if combo && option.starts_with("without edit") {
                        editable = false;
                    } else if option == "with scroll bar" {
                        list.scroll_bar = true;
                    } else if option == "without scroll bar" {
                        list.scroll_bar = false;
                    }
                }
                if !list.scroll_bar {
                    list.rows = 0;
                }
                if combo {
                    Parameters::BasicComboBox(ComboBox {
                        list,
                        editable,
                        max_units: *p.get(2).unwrap_or(&30),
                    })
                } else {
                    Parameters::BasicListBox(list)
                }
            }
            Kind::TextButton => Parameters::TextButton {
                button: button(),
                string_id: p[4],
            },
            Kind::Time => Parameters::Time(Time {
                numbers: numbers(),
                separator: sprite(p[8]),
                gap: p[7],
            }),
        })
    }

    /// 按各消费者的可选显示字段计算初始可见性，time 的最后一次非零判断优先。
    pub fn initially_visible(&self) -> bool {
        let slot = match self.kind {
            Kind::Image => Some(1),
            Kind::Animation => Some(0),
            Kind::NumberSet => Some(6),
            _ => None,
        };
        if self.kind == Kind::Time {
            return self.integers.get(6).is_none_or(|v| *v != 0);
        }
        slot.and_then(|i| self.integers.get(i))
            .is_none_or(|v| *v == 1)
    }
}
