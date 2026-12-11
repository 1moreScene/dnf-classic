//! 公共控件绘制：十五种参数共用图片、字体、按钮、编辑、列表和滚动实现。
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
    edit::EditBuffer,
    font::Font,
    scene::{Action, ControlId, Hit, Report, Scene},
};
use anyhow::{Context, Result};
use dnf_pvf::ui::{
    Parameters, TextStyle,
    parameters::{Button, ListBox, NumberSet, Scroll},
};
const COMMON: &str = "interface/windowcommon.img";
const POPUP: &str = "interface/popup.img";

impl Scene {
    /// 使用同一矩形规则登记按钮、列表行和拖动区域。
    pub(crate) fn add_hit(&mut self, index: usize, part: usize, rect: [i32; 4], action: Action) {
        self.hits.push(Hit {
            control: index,
            part,
            rect,
            action,
        });
    }
    /// 计算原四态按钮帧序号，禁用状态优先。
    fn button_state(&self, index: usize, part: usize, rect: [i32; 4]) -> usize {
        if self.states[index].disabled {
            return 3;
        }
        if self.states[index].tab_selected == Some(true) {
            return 2;
        }
        let hover = self
            .pointer
            .is_some_and(|p| crate::input::contains(rect, p));
        if hover && self.pressed == Some((index, part)) {
            2
        } else if hover {
            1
        } else {
            0
        }
    }
    /// 绘制四态按钮并保留逻辑画布命中范围，-1 帧表示没有该状态图像。
    fn draw_button(
        &mut self,
        assets: &mut Assets,
        canvas: &mut Canvas,
        id: (usize, usize),
        button: &Button,
        position: [i32; 2],
        action: Action,
    ) -> Result<[i32; 4]> {
        let (index, part) = id;
        let normal = assets.sprite(&button.path, button.frames[0])?;
        let rect = [position[0], position[1], normal.canvas[0], normal.canvas[1]];
        let state = if matches!(action, Action::ScrollUp | Action::ScrollDown)
            && matches!(self.specs[index], Parameters::VScroll(_))
            && self.states[index].range_max == 0
        {
            3
        } else {
            self.button_state(index, part, rect)
        };
        let frame = button.frames[state];
        if frame >= 0 {
            canvas.sprite(
                &assets.sprite(&button.path, frame)?,
                position[0],
                position[1],
            );
        }
        self.add_hit(
            index,
            part,
            rect,
            if state == 3 { Action::Disabled } else { action },
        );
        Ok(rect)
    }
    /// 数字组使用负号帧和后续十个数字帧，间距与左右方向来自公共数字对象。
    fn draw_numbers(
        assets: &mut Assets,
        canvas: &mut Canvas,
        spec: &NumberSet,
        value: i32,
        position: [i32; 2],
        alpha: u8,
    ) -> Result<i32> {
        let maximum = 10i64.pow(spec.digits) - 1;
        let value = i64::from(value).clamp(-maximum, maximum);
        let raw = value.unsigned_abs().to_string();
        let text = if spec.zero_pad {
            format!("{:0>width$}", raw, width = spec.digits as usize)
        } else {
            raw
        };
        let mut frames = Vec::new();
        if value < 0 {
            frames.push(spec.first_frame);
        }
        frames.extend(
            text.bytes()
                .map(|c| spec.first_frame + i32::from(c - b'0') + 1),
        );
        let mut sprites = Vec::new();
        for frame in frames {
            sprites.push(assets.sprite(&spec.path, frame)?);
        }
        let width = sprites.iter().fold(0i32, |n, s| {
            n.saturating_add(s.canvas[0]).saturating_add(spec.spacing)
        });
        let [x, y] = position;
        let mut pen = match spec.alignment {
            1 => x.saturating_sub(width / 2),
            2 => x.saturating_sub(width),
            _ => x,
        };
        for s in sprites {
            canvas.sprite_styled(
                &s,
                [pen, y],
                SpriteStyle {
                    rgba: [255, 255, 255, alpha],
                    ..Default::default()
                },
            );
            pen = pen.saturating_add(s.canvas[0]).saturating_add(spec.spacing);
        }
        Ok(width)
    }
    /// 绘制原列表使用的九块边框，伸缩部分只平铺相应边和中心图像。
    fn panel(
        assets: &mut Assets,
        canvas: &mut Canvas,
        rect: [i32; 4],
        selected: bool,
    ) -> Result<()> {
        let first = if selected { 93 } else { 63 };
        let [x, y, w, h] = rect;
        let a = assets.sprite(POPUP, first)?;
        let z = assets.sprite(POPUP, first + 8)?;
        let (left, top, right, bottom) = (a.canvas[0], a.canvas[1], z.canvas[0], z.canvas[1]);
        let widths = [left, (w - left - right).max(0), right];
        let heights = [top, (h - top - bottom).max(0), bottom];
        let mut yy = y;
        for (row, height) in heights.into_iter().enumerate() {
            let mut xx = x;
            for (column, width) in widths.into_iter().enumerate() {
                canvas.tile(
                    &assets.sprite(POPUP, first + (row * 3 + column) as i32)?,
                    [xx, yy, width, height],
                );
                xx = xx.saturating_add(width);
            }
            yy = yy.saturating_add(height);
        }
        Ok(())
    }
    /// 复用编辑框左右端及中心条，保持字体渲染和提交缓冲分离。
    fn edit_border(assets: &mut Assets, canvas: &mut Canvas, rect: [i32; 4]) -> Result<()> {
        let [x, y, w, h] = rect;
        let l = assets.sprite(COMMON, 63)?;
        let m = assets.sprite(COMMON, 64)?;
        let r = assets.sprite(COMMON, 65)?;
        canvas.sprite(&l, x - 3, y - 2);
        canvas.tile(&m, [x, y - 2, w, h + 4]);
        canvas.sprite(&r, x.saturating_add(w), y - 2);
        Ok(())
    }
    /// B92070 非编辑组合框在 y+1 绘制完整边框，按钮覆盖右端内部，不能复用编辑框外扩边框。
    fn combo_border(assets: &mut Assets, canvas: &mut Canvas, rect: [i32; 4]) -> Result<()> {
        let [x, y, w, _] = rect;
        let top = y.saturating_add(1);
        canvas.sprite(&assets.sprite(COMMON, 63)?, x, top);
        canvas.tile(
            &assets.sprite(COMMON, 64)?,
            [x.saturating_add(2), top, w.saturating_sub(4), 18],
        );
        canvas.sprite(
            &assets.sprite(COMMON, 65)?,
            x.saturating_add(w.max(4)).saturating_sub(2),
            top,
        );
        Ok(())
    }
    /// 通过公共字距选择可见文本、选择背景、光标及输入法预编辑；不改字体样式。
    fn draw_editor(
        font: &mut Font,
        canvas: &mut Canvas,
        editor: &mut EditBuffer,
        rect: [i32; 4],
        focused: bool,
        blink: bool,
        disabled: bool,
    ) -> Result<()> {
        let [x, y, w, h] = rect;
        let mut chars: Vec<_> = editor.display().chars().collect();
        let selection = editor.selection();
        let composing = focused && !editor.preedit.is_empty();
        let mut caret = editor.cursor;
        let mut composition = 0..0;
        if composing {
            let preedit = if editor.password {
                "*".repeat(editor.preedit.chars().count())
            } else {
                editor.preedit.clone()
            };
            let inserted: Vec<_> = preedit.chars().collect();
            composition = selection.start..selection.start + inserted.len();
            let cursor_byte = editor
                .preedit_cursor
                .map_or(editor.preedit.len(), |(_, end)| end);
            let cursor_chars = editor
                .preedit
                .char_indices()
                .take_while(|(byte, _)| *byte < cursor_byte)
                .count();
            caret = selection.start + cursor_chars.min(inserted.len());
            chars.splice(selection.clone(), inserted);
        }
        editor.scroll = editor.scroll.min(caret);
        while font.width(&chars[editor.scroll..caret].iter().collect::<String>())?
            > w.saturating_sub(2)
            && editor.scroll < caret
        {
            editor.scroll += 1;
        }
        let old = canvas.clip(Some(rect));
        let mut pen = x;
        for (at, ch) in chars.iter().enumerate().skip(editor.scroll) {
            let width = font.width(&ch.to_string())?;
            if !composing && selection.contains(&at) {
                canvas.rect(pen, y, width, h, [49, 67, 102, 255]);
            }
            if composing && composition.contains(&at) {
                canvas.rect(
                    pen,
                    y.saturating_add(h).saturating_sub(1),
                    width,
                    1,
                    [255; 4],
                );
            }
            pen = pen.saturating_add(width);
            if pen >= x.saturating_add(w) {
                break;
            }
        }
        let display: String = chars.iter().skip(editor.scroll).collect();
        let style = TextStyle {
            string_id: 0,
            width: u16::MAX,
            alignment: 0,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: if disabled {
                [140, 140, 140, 255]
            } else {
                [221, 197, 147, 255]
            },
        };
        font.draw(canvas, &display, x, y, style)?;
        let cursor_x =
            x.saturating_add(font.width(&chars[editor.scroll..caret].iter().collect::<String>())?);
        if focused && blink {
            canvas.rect(cursor_x, y, 1, h, [255; 4]);
        }
        canvas.clip(old);
        Ok(())
    }
    /// 绘制列表公共条目，组合框弹出列表在最后绘制并最后命中。
    fn draw_list(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        index: usize,
        config: &ListBox,
        position: [i32; 2],
    ) -> Result<()> {
        let state = &self.states[index];
        let count = state.items.len();
        let rows = self.visible_rows(index);
        let width = state.size.map_or(config.width, |s| s[0]).clamp(0, 4096);
        let height = if matches!(self.specs[index], Parameters::BasicComboBox(_)) {
            (rows as i32 * 16).min(4096)
        } else {
            state.size.map_or((rows as i32 * 16).min(4096), |s| s[1])
        };
        let rect = [position[0], position[1], width, height];
        Self::panel(assets, canvas, rect, false)?;
        let scroll = self.states[index].scroll.min(count.saturating_sub(rows));
        self.states[index].scroll = scroll;
        let text_width = (width - if config.scroll_bar { 8 } else { 0 }).max(0);
        let old = canvas.clip(Some(rect));
        for row in 0..rows.min(height.max(0) as usize / 16) {
            let item_index = scroll + row;
            let Some(item) = self.states[index].items.get(item_index).cloned() else {
                break;
            };
            let row_rect = [
                position[0],
                position[1].saturating_add(row as i32 * 16),
                text_width,
                16,
            ];
            let hover = self
                .pointer
                .is_some_and(|p| crate::input::contains(row_rect, p));
            let selected = self.states[index].selection == item_index as i32;
            if selected {
                Self::panel(assets, canvas, row_rect, true)?;
            }
            let rgba = if !item.enabled || self.states[index].disabled {
                [140, 140, 140, 255]
            } else if hover || selected {
                [255, 255, 184, 255]
            } else {
                [221, 197, 147, 255]
            };
            let alignment = match config.alignment {
                1 => 2,
                2 => 1,
                _ => 0,
            };
            font.draw(
                canvas,
                &item.text,
                row_rect[0] + 3,
                row_rect[1] + 2,
                TextStyle {
                    string_id: 0,
                    width: text_width.saturating_sub(6) as u16,
                    alignment,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba,
                },
            )?;
            self.add_hit(
                index,
                item_index,
                row_rect,
                if item.enabled {
                    Action::ListRow(item_index)
                } else {
                    Action::Disabled
                },
            );
        }
        canvas.clip(old);
        if config.scroll_bar && count > rows {
            let maximum = count.saturating_sub(rows) as u32;
            self.draw_list_scroll(
                assets,
                canvas,
                index,
                [position[0] + width - 9, position[1], 9, height],
                maximum,
            )?;
        }
        Ok(())
    }
    /// 列表滚动条复用相同的范围、箭头、拖动和滚轮机制。
    fn draw_list_scroll(
        &mut self,
        assets: &mut Assets,
        canvas: &mut Canvas,
        index: usize,
        rect: [i32; 4],
        maximum: u32,
    ) -> Result<()> {
        let spec = Scroll {
            up: Button {
                path: COMMON.into(),
                frames: [16, 17, 18, 18],
            },
            down: Button {
                path: COMMON.into(),
                frames: [22, 23, 24, 24],
            },
            track: dnf_pvf::ui::parameters::SpriteRef {
                path: COMMON.into(),
                frame: 28,
            },
            thumb_frame: 20,
            range_max: maximum,
        };
        self.draw_scroll(assets, canvas, index, &spec, rect, true)
    }
    /// 以原公共箭头和滑块图像绘制滚动条，区域命中先登记轨道，再登记滑块与箭头。
    fn draw_scroll(
        &mut self,
        assets: &mut Assets,
        canvas: &mut Canvas,
        index: usize,
        spec: &Scroll,
        rect: [i32; 4],
        list: bool,
    ) -> Result<()> {
        let [x, y, w, h] = rect;
        let up = assets.sprite(&spec.up.path, spec.up.frames[0])?;
        let down = assets.sprite(&spec.down.path, spec.down.frames[0])?;
        let track_image = assets.sprite(&spec.track.path, spec.track.frame)?;
        let thumb = (spec.thumb_frame >= 0)
            .then(|| assets.sprite(&spec.track.path, spec.thumb_frame))
            .transpose()?;
        let up_h = up.canvas[1];
        let down_h = down.canvas[1];
        let track = [
            x,
            y.saturating_add(up_h),
            w,
            h.saturating_sub(up_h + down_h).max(0),
        ];
        let maximum = if list {
            spec.range_max
        } else {
            self.states[index].range_max
        };
        let value = if list {
            self.states[index].scroll as u32
        } else {
            self.states[index].value.max(0) as u32
        };
        let thumb_h = thumb.as_ref().map_or(0, |s| s.canvas[1].min(track[3]));
        let travel = track[3].saturating_sub(thumb_h).max(0);
        let at = if maximum > 0 {
            (i64::from(travel) * i64::from(value) / i64::from(maximum)) as i32
        } else {
            0
        };
        self.add_hit(index, usize::MAX - 1, track, Action::Track);
        // BC5970：第一张图是逐行重复的轨道，第二张图是独立移动的滑块。
        canvas.tile(&track_image, track);
        if track[3] > 0 {
            let thumb_rect = [x, track[1] + at, w, thumb_h];
            if let Some(thumb) = thumb {
                let hover = self
                    .pointer
                    .is_some_and(|p| crate::input::contains(thumb_rect, p));
                if list && hover && !self.states[index].disabled {
                    canvas.sprite(&assets.sprite(COMMON, 21)?, thumb_rect[0], thumb_rect[1]);
                } else {
                    canvas.sprite(&thumb, thumb_rect[0], thumb_rect[1]);
                }
            }
            self.add_hit(index, usize::MAX - 2, thumb_rect, Action::Thumb);
        }
        self.draw_button(
            assets,
            canvas,
            (index, usize::MAX - 3),
            &spec.up,
            [x, y],
            Action::ScrollUp,
        )?;
        self.draw_button(
            assets,
            canvas,
            (index, usize::MAX - 4),
            &spec.down,
            [x, y.saturating_add(h - down_h)],
            Action::ScrollDown,
        )?;
        Ok(())
    }
    /// 穷尽处理全部十五种工厂控件，不以 pending 或占位文本代替消费者。
    pub(crate) fn draw_controls(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<Report> {
        canvas.clip(None);
        canvas.clear(0x27232b);
        self.hits.clear();
        let mut drawn = 0;
        for index in 0..self.states.len() {
            if !self.states[index].alive || !self.states[index].visible {
                continue;
            }
            let [x, y] = self.states[index].position;
            let spec = self.specs[index].clone();
            match spec {
                Parameters::Text(style) => {
                    let text = self.states[index]
                        .text
                        .as_ref()
                        .or_else(|| assets.strings.get(&style.string_id))
                        .context("UI text string missing")?;
                    font.draw(canvas, text, x, y, style)?;
                }
                Parameters::Image(image) => {
                    let image_ref = self.states[index].image.as_ref().unwrap_or(&image.sprite);
                    let sprite = assets.sprite(&image_ref.path, image_ref.frame)?;
                    canvas.sprite_styled(
                        &sprite,
                        [x, y],
                        SpriteStyle {
                            effect: image.effect,
                            rgba: [255, 255, 255, self.states[index].alpha],
                            ..Default::default()
                        },
                    );
                }
                Parameters::Button(button) => {
                    self.draw_button(
                        assets,
                        canvas,
                        (index, 0),
                        &button,
                        [x, y],
                        Action::Activate,
                    )?;
                }
                Parameters::TextButton { button, string_id } => {
                    let rect = self.draw_button(
                        assets,
                        canvas,
                        (index, 0),
                        &button,
                        [x, y],
                        Action::Activate,
                    )?;
                    let text = self.states[index]
                        .text
                        .as_ref()
                        .or_else(|| assets.strings.get(&string_id))
                        .context("text button string missing")?;
                    font.button_label(canvas, text, rect, self.button_state(index, 0, rect))?;
                }
                Parameters::BasicButton { string_id } => {
                    let text = self.states[index]
                        .text
                        .as_ref()
                        .or_else(|| assets.strings.get(&string_id))
                        .context("basic button string missing")?
                        .clone();
                    let len = text.encode_utf16().count();
                    let first = if (9..13).contains(&len) {
                        90
                    } else if (13..17).contains(&len) {
                        66
                    } else {
                        12
                    };
                    let rect = self.draw_button(
                        assets,
                        canvas,
                        (index, 0),
                        &Button {
                            path: COMMON.into(),
                            frames: [first, first + 1, first + 2, first + 3],
                        },
                        [x, y],
                        Action::Activate,
                    )?;
                    font.button_label(canvas, &text, rect, self.button_state(index, 0, rect))?;
                }
                Parameters::CheckBox { button, .. } => {
                    self.draw_check(assets, canvas, (index, 0), &button, [x, y], None)?
                }
                Parameters::BasicCheckBox { .. } => self.draw_check(
                    assets,
                    canvas,
                    (index, 0),
                    &Button {
                        path: COMMON.into(),
                        frames: [49, 50, 51, 52],
                    },
                    [x, y],
                    None,
                )?,
                Parameters::RadioButton { path, options, .. } => {
                    for (part, option) in options.iter().enumerate() {
                        self.draw_check(
                            assets,
                            canvas,
                            (index, part),
                            &Button {
                                path: path.clone(),
                                frames: option.frames,
                            },
                            [
                                x.saturating_add(option.position[0]),
                                y.saturating_add(option.position[1]),
                            ],
                            Some(part),
                        )?;
                    }
                }
                Parameters::Animation { .. } => {
                    let player = self.players[index].as_mut().expect("animation created");
                    let initial = if !player.started {
                        player.started = true;
                        Some(player.clip.frames[player.state.frame].clone())
                    } else {
                        None
                    };
                    if let Some(frame) = initial {
                        if let Some(flag) = frame.flag {
                            self.players[index]
                                .as_mut()
                                .expect("animation created")
                                .state
                                .flag = Some(flag);
                            self.emit(index, crate::scene::EventKind::AnimationFlag(flag));
                        }
                        if let Some(sound) = frame.sound {
                            self.emit(index, crate::scene::EventKind::Sound(sound));
                        }
                        self.states[index].animation = Some(
                            self.players[index]
                                .as_ref()
                                .expect("animation created")
                                .state
                                .clone(),
                        );
                    }
                    let mut frame = self.players[index]
                        .as_ref()
                        .expect("animation created")
                        .visual();
                    frame.rgba[3] =
                        ((u32::from(frame.rgba[3]) * u32::from(self.states[index].alpha) + 127)
                            / 255) as u8;
                    if let Some((path, number)) = &frame.image {
                        let sprite = assets.sprite(path, *number)?;
                        let pos = [
                            x.saturating_add(frame.position[0]),
                            y.saturating_add(frame.position[1]),
                        ];
                        let old = if let Some(c) = frame.clip {
                            canvas.clip(Some([
                                x.saturating_add(i32::from(c[0])),
                                y.saturating_add(i32::from(c[1])),
                                i32::from(c[2]),
                                i32::from(c[3]),
                            ]))
                        } else {
                            None
                        };
                        canvas.sprite_styled(
                            &sprite,
                            pos,
                            SpriteStyle {
                                rgba: frame.rgba,
                                scale: frame.scale,
                                rotation: frame.rotation,
                                flip: frame.flip,
                                effect: frame.effect,
                                effect_rgb: frame.effect_rgb,
                            },
                        );
                        if frame.clip.is_some() {
                            canvas.clip(old);
                        }
                    }
                }
                Parameters::NumberSet(spec) => {
                    Self::draw_numbers(
                        assets,
                        canvas,
                        &spec,
                        self.states[index].value,
                        [x, y],
                        self.states[index].alpha,
                    )?;
                }
                Parameters::Time(spec) => {
                    let mut pen = x;
                    for part in (0..3).rev() {
                        let mut numbers = spec.numbers.clone();
                        numbers.alignment = 2;
                        let width = Self::draw_numbers(
                            assets,
                            canvas,
                            &numbers,
                            self.states[index].time[part],
                            [pen, y],
                            self.states[index].alpha,
                        )?;
                        pen = pen.saturating_sub(width + spec.gap / 2);
                        if part > 0 {
                            let separator =
                                assets.sprite(&spec.separator.path, spec.separator.frame)?;
                            pen = pen.saturating_sub(separator.canvas[0]);
                            canvas.sprite(&separator, pen, y);
                            pen = pen.saturating_sub(spec.gap / 2);
                        }
                    }
                }
                Parameters::EditBox(spec) => {
                    if let Some(bg) = spec.background {
                        canvas.sprite(&assets.sprite(&bg.path, bg.frame)?, x, y);
                    }
                    let [w, h] = self.states[index].size.unwrap_or(spec.size);
                    let focused = self.focus == Some(ControlId(index));
                    let disabled = self.states[index].disabled;
                    Self::draw_editor(
                        font,
                        canvas,
                        self.states[index].editor.as_mut().expect("editor created"),
                        [x, y, w, h],
                        focused,
                        self.elapsed_ms % 1000 < 500,
                        disabled,
                    )?;
                    self.add_hit(index, 0, [x, y, w, h], Action::Edit);
                }
                Parameters::VScroll(spec) => {
                    let up = assets.sprite(&spec.up.path, spec.up.frames[0])?;
                    let down = assets.sprite(&spec.down.path, spec.down.frames[0])?;
                    let thumb = assets.sprite(&spec.track.path, spec.track.frame)?;
                    let [w, h] = self.states[index].size.unwrap_or([
                        up.canvas[0],
                        up.canvas[1] + down.canvas[1] + thumb.canvas[1],
                    ]);
                    self.draw_scroll(assets, canvas, index, &spec, [x, y, w, h], false)?;
                }
                Parameters::BasicListBox(config) => {
                    self.draw_list(assets, font, canvas, index, &config, [x, y])?
                }
                Parameters::BasicComboBox(config) => {
                    let width = self.states[index]
                        .size
                        .map_or(config.list.width, |s| s[0])
                        .clamp(0, 4096);
                    let rect = [x, y, width, 20];
                    if config.editable {
                        Self::edit_border(assets, canvas, [x, y, width, 14])?;
                        let focused = self.focus == Some(ControlId(index));
                        let disabled = self.states[index].disabled;
                        Self::draw_editor(
                            font,
                            canvas,
                            self.states[index]
                                .editor
                                .as_mut()
                                .expect("combo editor created"),
                            [x, y, width, 14],
                            focused,
                            self.elapsed_ms % 1000 < 500,
                            disabled,
                        )?;
                        self.add_hit(index, 0, [x, y, width, 14], Action::Edit);
                    } else {
                        Self::combo_border(assets, canvas, rect)?;
                        let text = self.states[index]
                            .items
                            .get(self.states[index].selection as usize)
                            .map(|i| i.text.as_str())
                            .unwrap_or("");
                        font.draw(
                            canvas,
                            text,
                            x.saturating_add(6),
                            y.saturating_add(5),
                            TextStyle {
                                string_id: 0,
                                width: width.saturating_sub(20) as u16,
                                alignment: match config.list.alignment {
                                    1 => 2,
                                    2 => 1,
                                    _ => 0,
                                },
                                bold: false,
                                outline: false,
                                line_limit: 1,
                                rgba: [230, 230, 230, 255],
                            },
                        )?;
                        self.add_hit(index, 0, rect, Action::Combo);
                        // B930B4：只有 without edit 分支创建箭头，横向扣原帧宽，纵向加 2。
                        let arrow = assets.sprite(COMMON, 59)?;
                        self.draw_button(
                            assets,
                            canvas,
                            (index, usize::MAX),
                            &Button {
                                path: COMMON.into(),
                                frames: [59, 60, 61, 61],
                            },
                            [
                                x.saturating_add(width).saturating_sub(arrow.canvas[0]),
                                y.saturating_add(2),
                            ],
                            Action::Combo,
                        )?;
                    }
                }
            }
            drawn += 1;
        }
        if let Some(index) = self.open_combo
            && self.states[index].alive
            && self.states[index].visible
        {
            let config = self.list_config(index).expect("combo config").clone();
            let [x, y] = self.states[index].position;
            let offset = match &self.specs[index] {
                Parameters::BasicComboBox(c) if c.editable => 16,
                _ => assets.sprite(COMMON, 59)?.canvas[1].saturating_add(2),
            };
            self.draw_list(
                assets,
                font,
                canvas,
                index,
                &config,
                [x, y.saturating_add(offset)],
            )?;
        }
        Ok(Report {
            path: self.path.clone(),
            controls: self.states.iter().filter(|s| s.alive).count(),
            drawn,
            pending: Vec::new(),
            hits: self.hits.clone(),
            states: self.states.clone(),
            focus: self.focus,
            events: self.events.clone(),
            elapsed_ms: self.elapsed_ms,
            parameters: self.specs.clone(),
            tab_groups: self.tab_groups.clone(),
        })
    }
    /// 复选框和单选项共用原四帧选择规则。
    fn draw_check(
        &mut self,
        assets: &mut Assets,
        canvas: &mut Canvas,
        id: (usize, usize),
        button: &Button,
        position: [i32; 2],
        radio: Option<usize>,
    ) -> Result<()> {
        let (index, part) = id;
        let image = assets.sprite(&button.path, button.frames[0])?;
        let rect = [position[0], position[1], image.canvas[0], image.canvas[1]];
        let checked = radio.map_or(self.states[index].checked, |n| {
            self.states[index].selection == n as i32
        });
        let state = if self.states[index].disabled {
            3
        } else if checked {
            2
        } else {
            self.button_state(index, part, rect)
        };
        if button.frames[state] >= 0 {
            canvas.sprite(
                &assets.sprite(&button.path, button.frames[state])?,
                position[0],
                position[1],
            );
        }
        self.add_hit(
            index,
            part,
            rect,
            radio.map_or(Action::Check, Action::Radio),
        );
        Ok(())
    }
}
