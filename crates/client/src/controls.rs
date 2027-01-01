//! 公共控件绘制：十五种参数共用图片、字体、按钮、编辑、列表和滚动实现。
use crate::global::draw::{DrawBox, releaseClip, setClip};
use dnf_game::global::motion::GetUniformVelocity;
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
    edit::EditBuffer,
    font::Font,
    scene::{Action, ControlId, Hit, Report, Scene, TextLayout},
};
use anyhow::{Context, Result};
use dnf_game::character::action_effects::ScreenPlacement;
use dnf_pvf::ui::{
    Parameters, TextStyle,
    parameters::{Button, ListBox, NumberSet, Scroll},
};
pub(crate) mod package_item_list;

const COMMON: &str = "interface/windowcommon.img";

/// 相邻物件、地图粒子和独立特效可复用同一张 IMG。只在更换来源时更新缓存键。
#[derive(Default)]
struct LastImage(Option<((String, i32), crate::assets::Sprite)>);

impl LastImage {
    /// 只裁掉完全不可见的帧。重复列、武器光环和覆盖颜色有独立边界或透明度。
    fn get(
        &mut self,
        assets: &mut Assets,
        image: &(String, i32),
        visible: impl Fn([i32; 2], [usize; 2]) -> bool,
    ) -> Result<Option<&crate::assets::Sprite>> {
        if let Some((key, sprite)) = &self.0 && key == image {
            if !visible(sprite.trim, [sprite.width, sprite.height]) {
                return Ok(None);
            }
        } else {
            let Some(sprite) = assets.sprite_if_visible(&image.0, image.1, visible)? else {
                return Ok(None);
            };
            if let Some((key, cached)) = &mut self.0 {
                key.0.clone_from(&image.0);
                key.1 = image.1;
                *cached = sprite;
            } else {
                self.0 = Some((image.clone(), sprite));
            }
        }
        Ok(self.0.as_ref().map(|(_, sprite)| sprite))
    }
}

/// 普通按钮的布局和四态绘制按同一份 UTF-16 长度规则选择底图。
pub(crate) fn basic_button_frame(text: &str) -> i32 {
    match text.encode_utf16().count() {
        9..=12 => 90,
        13..=16 => 66,
        _ => 12,
    }
}

impl Scene {
    /// 使用同一矩形规则登记按钮、列表行和拖动区域。
    pub(crate) fn add_hit(&mut self, index: usize, part: usize, rect: [i32; 4], action: Action) {
        let rect = self.hud_rect(index, rect);
        self.hits.push(Hit {
            control: index,
            part,
            rect,
            action,
        });
    }
    /// 触屏的独立按钮可登记比原图更大的命中区。组合控件的各部分仍使用原矩形。
    fn button_hit_rect(&self, index: usize, rect: [i32; 4]) -> [i32; 4] {
        if self.touch_controls
            && matches!(
                self.specs[index],
                Parameters::Button(_) | Parameters::TextButton { .. }
            )
        {
            return self.activation_rects.get(&index).copied().unwrap_or(rect);
        }
        rect
    }
    /// 计算原四态按钮帧序号，禁用状态优先。
    fn button_state(&self, index: usize, part: usize, rect: [i32; 4]) -> usize {
        if self.states[index].disabled {
            return 3;
        }
        if self.states[index].tab_selected == Some(true) {
            return 2;
        }
        let rect = self.button_hit_rect(index, rect);
        let hover = index >= self.modal_start
            && self.pointer.is_some_and(|p| {
                crate::input::contains(self.hud_rect(index, rect), p)
                    && self.window_allows_hover(index, p)
            });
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
        // 组合控件的 size 属于整个控件，不能扩大其内部箭头的命中范围。
        let size = match (&self.specs[index], self.states[index].size) {
            // 显式指定大小的按钮允许四个状态均无图，命中矩形独立于场景绘制。
            (Parameters::Button(_) | Parameters::TextButton { .. }, Some(size)) => size,
            _ => assets.sprite(&button.path, button.frames[0])?.canvas,
        };
        let rect = [position[0], position[1], size[0], size[1]];
        let state = if matches!(action, Action::ScrollUp | Action::ScrollDown)
            && matches!(self.specs[index], Parameters::VScroll(_))
            && self.states[index].range_max == 0
        {
            3
        } else {
            self.button_state(index, part, rect)
        };
        let frame = button.frames[state];
        if self.touch_controls && let Some(sprite) = self.touch_sprites.get(&index) {
            let shade = [255, 255, 182, 112][state];
            canvas.sprite_styled(sprite, position, SpriteStyle {
                rgba: [shade, shade, shade, self.states[index].alpha],
                ..Default::default()
            });
        }
        if frame >= 0 && !self.dragging_icon(index) {
            let mut image = match self.caption_sprites.get(&(index, state)) {
                Some(localized) => localized.sprite.clone(),
                None => assets.sprite(&button.path, frame)?,
            };
            if self.states[index].command_caption {
                // Popup 的原字与底图在同一帧。按列取字上方的同色背景，保留图标、左右边框及按下偏移。
                anyhow::ensure!((image.width, image.height) == (100, 21), "invalid command row");
                let pixels = std::sync::Arc::make_mut(&mut image.pixels);
                // popup.img 的 128..130、196..198 图标最右列为 24，原字含描边占 25..=97。
                let text_left = 25;
                let background = 2 * image.width + text_left..3 * image.width - 2;
                for y in 3..19 {
                    pixels.copy_within(background.clone(), y * image.width + text_left);
                }
                image.raster = Default::default();
                image.additive = Default::default();
            }
            canvas.sprite_styled(
                &image,
                position,
                SpriteStyle {
                    rgba: [255, 255, 255, self.states[index].alpha],
                    ..Default::default()
                },
            );
            // 98A214..98A26B 学习列表悬停时在底图上叠加发光帧。
            if matches!(state, 1 | 2)
                && self.window_focused
                && self.learning_previews.contains_key(&index)
            {
                canvas.sprite_styled(
                    &assets.sprite(&button.path, 27)?,
                    position,
                    SpriteStyle {
                        effect: 2,
                        ..Default::default()
                    },
                );
            }
        }
        // 返回原图矩形供 TextButton 绘制文字，触区扩展不改变贴图、文字和按压偏移。
        self.add_hit(
            index,
            part,
            self.button_hit_rect(index, rect),
            if state == 3 { Action::Disabled } else { action },
        );
        Ok(rect)
    }
    /// BB6AC0 与 BB6D10 共用数字帧选择及字距，供需要将符号紧贴数字的调用者测宽。
    pub(crate) fn number_sprites(
        assets: &mut Assets,
        spec: &NumberSet,
        value: i32,
    ) -> Result<(Vec<crate::assets::Sprite>, i32)> {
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
        Ok((sprites, width))
    }

    /// 数字组使用负号帧和后续十个数字帧，间距与左右方向来自公共数字对象。
    pub(crate) fn draw_numbers(
        assets: &mut Assets,
        canvas: &mut Canvas,
        spec: &NumberSet,
        value: i32,
        position: [i32; 2],
        alpha: u8,
    ) -> Result<i32> {
        let (sprites, width) = Self::number_sprites(assets, spec, value)?;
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
                    rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                    ..Default::default()
                },
            );
            pen = pen.saturating_add(s.canvas[0]).saturating_add(spec.spacing);
        }
        Ok(width)
    }
    /// B94C8B..B94E41 按行绘制 WindowCommon 118 或 119/120/121，不添加弹窗九块边框。
    fn list_row_background(
        assets: &mut Assets,
        canvas: &mut Canvas,
        rect: [i32; 4],
        selected: bool,
    ) -> Result<()> {
        let [x, y, w, h] = rect;
        if selected {
            canvas.sprite(&assets.sprite(COMMON, 119)?, x, y);
            canvas.tile(
                &assets.sprite(COMMON, 120)?,
                [x.saturating_add(2), y, w.saturating_sub(2), h],
            );
            canvas.sprite(
                &assets.sprite(COMMON, 121)?,
                x.saturating_add(w).saturating_sub(2),
                y,
            );
        } else {
            canvas.tile(&assets.sprite(COMMON, 118)?, rect);
        }
        Ok(())
    }
    /// 按 BA3220 复用原 CNEdit 三段皮肤，保留左右原帧并逐像素横向重复中段。
    fn edit_border(
        assets: &mut Assets,
        canvas: &mut Canvas,
        path: &str,
        frames: [i32; 3],
        rect: [i32; 4],
        font_height: i32,
    ) -> Result<()> {
        let [x, y, w, _] = rect;
        let l = assets.sprite(path, frames[0])?;
        let m = assets.sprite(path, frames[1])?;
        let r = assets.sprite(path, frames[2])?;
        let shift = ((m.height as u32).wrapping_sub(font_height as u32) >> 1).wrapping_add(1);
        let top = (y as u32).wrapping_sub(shift) as i32;
        canvas.sprite(&l, x.saturating_sub(l.width as i32).saturating_sub(3), top);
        // 用画布坐标剔除不可见的中段，提交时仍用居中界面坐标，保留宽屏左侧的负坐标。
        let screen_x = i64::from(canvas.origin_x()) + i64::from(x) + i64::from(m.trim[0]);
        let first = (-3i64).max(1 - screen_x - m.width as i64);
        let end = i64::from(w).min(canvas.width as i64 - screen_x);
        for offset in first..end {
            canvas.sprite(&m, (i64::from(x) + offset) as i32, top);
        }
        canvas.sprite(&r, x.saturating_add(w), top);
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
        let h = h.min(font.height).max(0);
        let mut chars: Vec<_> = editor.display().chars().collect();
        if !focused && chars.is_empty() && let Some(hint) = &editor.placeholder {
            chars.extend(hint.chars());
        }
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
        // 单行横向滚动，多行按整行滚动。两者共用选区、输入法预编辑和光标绘制。
        let wrapped;
        let single;
        let (starts, first, current, step, rows) = if let Some((step, rows)) = editor.multiline {
            wrapped = EditBuffer::line_starts(&chars, font, w)?;
            let current = wrapped.partition_point(|&v| v <= caret) - 1;
            let first = (wrapped.partition_point(|&v| v <= editor.scroll) - 1)
                .min(wrapped.len().saturating_sub(rows))
                .min(current)
                .max((current + 1).saturating_sub(rows));
            editor.scroll = wrapped[first];
            (wrapped.as_slice(), first, current, step, rows)
        } else {
            editor.scroll = editor.scroll.min(caret);
            while font.width(&chars[editor.scroll..caret].iter().collect::<String>())?
                > w.saturating_sub(2)
                && editor.scroll < caret
            {
                editor.scroll += 1;
            }
            single = [editor.scroll];
            (single.as_slice(), 0, 0, h, 1)
        };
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
                editor.color.unwrap_or([221, 197, 147, 255])
            },
        };
        for (line, &start) in starts.iter().enumerate().skip(first).take(rows) {
            let mut end = starts.get(line + 1).copied().unwrap_or(chars.len());
            if end > start && chars[end - 1] == '\n' {
                end -= 1;
            }
            let top = y + (line - first) as i32 * step;
            let old = canvas.clip(Some([x, top, w, h]));
            let mut pen = x;
            for (at, ch) in chars.iter().enumerate().take(end).skip(start) {
                let width = font.width(&ch.to_string())?;
                if !composing && selection.contains(&at) {
                    DrawBox(canvas, pen, top, width, h, [49, 67, 102, 255]);
                } else if composing && composition.contains(&at) {
                    DrawBox(canvas, pen, top + h - 1, width, 1, [255; 4]);
                }
                pen = pen.saturating_add(width);
                if pen >= x.saturating_add(w) {
                    break;
                }
            }
            let display: String = chars[start..end].iter().collect();
            font.draw(canvas, &display, x, top, style)?;
            if focused && blink && line == current {
                // BA33BE/BA3418 用正文宽度减一定位竖线，仅扩大光标裁剪范围。
                let left = font.width(&chars[start..caret].iter().collect::<String>())?;
                canvas.clip(Some([x.saturating_sub(1), top, w.saturating_add(1), h]));
                font.draw(canvas, "|", x.saturating_add(left).saturating_sub(1), top, style)?;
            }
            releaseClip(canvas, old);
        }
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
        if self.states[index].list_layout.is_some() {
            return self.draw_package_item_list(assets, font, canvas, index, config, position);
        }
        let state = &self.states[index];
        let count = state.items.len();
        let rows = self.visible_rows(index);
        let width = state.expanded_list_width.unwrap_or_else(|| state.size.map_or(config.width, |s| s[0])).clamp(0, 4096);
        let height = if matches!(self.specs[index], Parameters::BasicComboBox(_)) {
            (rows as i32 * 16 + 3).min(4096)
        } else {
            state
                .size
                .map_or((rows as i32 * 16 + 3).min(4096), |s| s[1])
        };
        // B93E50 将带滚动条的内部宽度减 8；B94B70 根据实际溢出恢复 8 或再减 1。
        let internal_width = (width - if config.scroll_bar { 8 } else { 0 }).max(0);
        let scrolling = config.scroll_bar && count > rows;
        let row_width = (internal_width
            + if scrolling {
                -1
            } else if config.scroll_bar {
                8
            } else {
                0
            })
        .max(0);
        let rect = [position[0], position[1], width.saturating_add(1), height];
        let scroll = self.states[index].scroll.min(count.saturating_sub(rows));
        self.states[index].scroll = scroll;
        let text_width = (internal_width - 10 - if config.scroll_bar { 5 } else { 0 }).max(0);
        let old = canvas.clip(Some(rect));
        for row in 0..rows {
            let item_index = scroll + row;
            let Some(item) = self.states[index].items.get(item_index).cloned() else {
                break;
            };
            let row_rect = [
                position[0].saturating_add(1),
                position[1].saturating_add(3 + row as i32 * 16),
                row_width,
                16,
            ];
            let hover = self
                .pointer
                .is_some_and(|p| crate::input::contains(row_rect, p));
            let selected = self.states[index].selection == item_index as i32;
            Self::list_row_background(
                assets,
                canvas,
                row_rect,
                item.enabled && !self.states[index].disabled && (hover || selected),
            )?;
            let rgba = if !item.enabled || self.states[index].disabled {
                [140, 140, 140, 255]
            } else if hover || selected {
                [255, 255, 184, 255]
            } else {
                [221, 197, 147, 255]
            };
            // B94E96..B94ED4 的对齐按原始文字宽及行背景宽计算，与截断宽度分开。
            let remaining = row_width
                .saturating_sub(font.width(&item.text)?)
                .saturating_sub(9);
            let offset = match config.alignment {
                1 => remaining,
                2 => remaining / 2,
                _ => 0,
            };
            let style = TextStyle {
                string_id: 0,
                width: text_width as u16,
                alignment: 0,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba,
            };
            // B93F00 开启公共文字阴影；B94F9B/B94FF0 相邻两次绘制相差一个纵向像素。
            font.draw(
                canvas,
                &item.text,
                row_rect[0] + 5 + offset,
                row_rect[1] + 4,
                TextStyle {
                    rgba: [0, 0, 0, 255],
                    ..style
                },
            )?;
            font.draw(
                canvas,
                &item.text,
                row_rect[0] + 5 + offset,
                row_rect[1] + 3,
                style,
            )?;
            self.add_hit(
                index,
                item_index,
                [
                    row_rect[0],
                    row_rect[1],
                    (row_width - if scrolling { 8 } else { 0 }).max(0),
                    16,
                ],
                if item.enabled {
                    Action::ListRow(item_index)
                } else {
                    Action::Disabled
                },
            );
        }
        releaseClip(canvas, old);
        if scrolling {
            let maximum = count.saturating_sub(rows) as u32;
            self.draw_list_scroll(
                assets,
                canvas,
                index,
                [
                    position[0] + internal_width - 8,
                    position[1] + 3,
                    13,
                    height - 3,
                ],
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
        if track[3] > 0 && (maximum > 0 || !self.states[index].disabled) {
            let thumb_rect = [x, track[1] + at, w, thumb_h];
            if let Some(thumb) = thumb {
                let hover = self.pointer.is_some_and(|p| {
                    index >= self.modal_start
                        && crate::input::contains(thumb_rect, p)
                        && self.window_allows_hover(index, p)
                });
                if hover
                    && !self.states[index].disabled
                    && let Some(sprite) = self.scroll_thumb_hover.get(&index)
                {
                    canvas.sprite(
                        &assets.sprite(&sprite.path, sprite.frame)?,
                        thumb_rect[0],
                        thumb_rect[1],
                    );
                } else if list && hover && !self.states[index].disabled {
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
    /// AD9425 与 AD9630 用同一 ANI 的时钟，沿四个方向再次提交当前帧，前后层分开绘制。
    fn draw_auras(
        effect: &dnf_pvf::parameter::UpgradeEffect,
        elapsed: u64,
        front: bool,
        mut submit: impl FnMut(i32, i32, [u8; 3], u8),
    ) {
        let half = u64::from(effect.half_period);
        for aura in &effect.auras {
            if aura.front != front {
                continue;
            }
            let [r, g, b, alpha] = aura.rgba;
            let alpha = if half == 0 {
                alpha
            } else {
                // AD9467、AD9668 在第二段交换起止点，BC7400 线性插值后 C5C294 向零截断。
                let phase = elapsed % (2 * half);
                let (from, to) = if phase < half {
                    (aura.low, aura.high)
                } else {
                    (aura.high, aura.low)
                };
                GetUniformVelocity(from as f32, to as f32, (phase % half) as i32, half as i32) as u8
            };
            if alpha != 0 {
                let d = aura.offset;
                for (dx, dy) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
                    submit(dx, dy, [r, g, b], alpha);
                }
            }
        }
    }

    /// 穷尽处理全部十五种工厂控件，不以 pending 或占位文本代替消费者。
    fn draw_content(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        cursor_visible: bool,
        hover: Option<crate::town::TownTarget>,
    ) -> Result<(usize, Option<crate::help::HelpReport>, bool)> {
        releaseClip(canvas, None);
        // 教学在插图显现前清全屏黑底。普通选图仍按原场景绘制，直到过场控件真正可见。
        let mut wide = self.mobile_wide && !self.fullscreen_cutscene
            || self.fullscreen_cutscene && self.area_cutscene.is_some_and(|id| {
                let state = &self.states[id.index()];
                state.alive && !state.visible
            });
        let view = crate::town::mobile::ScreenView::new(
            self.mobile_wide && !self.fullscreen_cutscene && canvas.mobile_surface,
            canvas.width as i32,
        );
        canvas.clear(if self.fullscreen_cutscene {
            0
        } else {
            0x27232b
        });
        if let Some(view) = &self.terrain { view.back(canvas); }
        self.hits.clear();
        let mut help = None;
        let mut drawn = 0;
        let item_hover = self.hovered_item();
        // AD93DB 使用与投影和粒子相同的当前特效档位。
        let show_auras = assets.effect_monitor.frame(assets.options.game.0[3]).grade > 0;
        // 同帧相邻物件常引用同一 IMG 帧。只借用已解码像素，各实例仍独立计算变换、颜色和裁剪。
        let mut last_image = LastImage::default();
        // 即使覆盖层后没有其他控件，也提交第二次绘制。
        let mut next_hit = 0;
        let mut next_particle = 0;
        #[cfg(not(mobile_platform))]
        let mut hud = canvas.take_hud(self.hud_layout, false)?;
        for index in 0..=self.states.len() {
            canvas.camera_zoom=None;
            // 72DEF0 在底栏绘制后、窗口绘制前提交派生技能，缩放时进入底栏的同一合成层。
            if let Some(c) = &self.bellatrix_commands && c.before == index {
                #[cfg(not(mobile_platform))]
                let canvas = hud.as_mut().map_or(&mut *canvas, |layer| &mut layer.canvas);
                c.draw(assets, font, canvas)?;
            }
            #[cfg(not(mobile_platform))]
            {
                let layout = self.hud_layout;
                if index == layout.end && let Some(layer) = hud.take() {
                    canvas.present_hud(layer, layout, false);
                }
                // 弹出菜单必须盖住中间的窗口，屏幕外部点击遮罩仍按整幅画面命中。
                let [first, end] = layout.menu;
                if first < end {
                    if index == first {
                        hud = canvas.take_hud(layout, true)?;
                    } else if index == end && let Some(layer) = hud.take() {
                        canvas.present_hud(layer, layout, true);
                    }
                }
            }
            // 上一控件后登记的同源粒子须先于本层结束处的遮罩、阴影和命中批次。
            let camera=self.camera_zoom.filter(|(end,_)|index<=*end).map(|(_,zoom)|zoom);
            canvas.camera_zoom=camera;
            while let Some(p) = self.map_particles.get(next_particle)
                && p.before == index
            {
                next_particle += 1;
                drawn += 1;
                let image = p.clip.frames[p.frame].image.as_ref().expect("map particle IMG");
                if let Some(sprite) = last_image.get(assets, image, |trim, size|
                    canvas.frame_visible(trim, size, p.position, p.offset, p.style))?
                {
                    crate::global::draw::DrawSpecificFrame(canvas, sprite, p.position, p.offset, p.style);
                }
            }
            canvas.camera_zoom=None;
            for &(order, frame, alpha) in &self.mono_layers {
                if self.map_layer_end[usize::from(order)] == index {
                    Self::draw_mono_layer(assets, canvas, frame, alpha)?;
                }
            }
            // 6011F0 从屏幕原点提交 FlashScreen.ani，使用其实际贴图帧、位置和 IMAGE RATE。
            for (n, &(order, effect, rgba)) in self.flashes.iter().enumerate() {
                let before = self.flash_before.get(n).copied().flatten()
                    .unwrap_or(self.map_layer_end[usize::from(order)]);
                if before != index {
                    continue;
                }
                let flash = assets.animation("common/commoneffect/animation/flashscreen.ani")?;
                let frame = flash.frames.first().context("missing flash frame")?;
                let (path, number) = frame.image.as_ref().context("missing flash image")?;
                let mono = assets.sprite(path, *number)?;
                let mut scale = frame.scale;
                let at = view.fill(&mut scale);
                crate::global::draw::DrawSpecificFrameEffect_SIMPLE(
                    canvas, &mono, at, frame.position, scale, rgba, effect,
                );
            }
            if let Some(view) = &self.terrain {
                if index == self.tile_controls.end { view.sides(canvas); }
                if index == self.foreground.start { view.shade(canvas); }
            }
            canvas.camera_zoom=camera;
            self.shadows.draw(index, self, assets, canvas)?;
            // 在后续控件和前景遮罩之前提交同一位置登记的命中批次。
            while let Some(batch) = self.hit_draws.get(next_hit)
                && batch.before == index
            {
                drawn += batch.render(canvas);
                next_hit += 1;
            }
            canvas.camera_zoom=None;
            if let Some([back, front]) = self.blind {
                if index == self.foreground.start {
                    back.draw(canvas);
                }
                if index == self.foreground.end {
                    front.draw(canvas);
                }
            }
            // 与底栏一起进入同一帧的局部重绘，弹窗、模态蒙层与提示均在触控之上。
            if canvas.mobile_surface && index == self.hud_layout.end
                && let Some(pad) = &self.touch_pad && !pad.editing() {
                pad.draw(canvas, assets, font)?;
            }
            if index == self.states.len() {
                break;
            }
            if let Some((before, color)) = self.modal_tint
                && before == ControlId(index)
            {
                DrawBox(
                    canvas,
                    -canvas.origin_x(),
                    0,
                    canvas.width as i32,
                    canvas.height as i32,
                    color,
                );
            }
            if self.screen_fade_before == Some(ControlId(index)) {
                self.draw_screen_fade(assets, canvas)?;
            }
            if let Some(window) = self
                .control_windows
                .iter()
                .find(|window| window.end == index)
            {
                help = self
                    .render_help(
                        assets,
                        font,
                        canvas,
                        cursor_visible,
                        Some((window.first, window.end)),
                    )?
                    .or(help);
            }
            self.add_window_hits(index);
            if let Some(target) = hover.filter(|target| target.first() == index) {
                target.draw_hover(self, assets, canvas)?;
            }
            let [x, y] = self.states[index].position;
            // 655246 的固定屏幕动画及后续 HUD 保持原倍率。
            if self.states[index].screen_placement.is_none() &&
                self.camera_zoom.is_some_and(|(end,_)|index<end) {canvas.camera_zoom=camera;}
            if !self.states[index].alive || !self.states[index].visible {
                // 整套外观登记在首层。短装备层缺帧或卸下时，剩余可见层仍须在主体之前描边。
                if self.states[index].alive && let Some(effects) = self.actor_effects.get(&index) {
                    effects.draw(self, index, assets, canvas)?;
                }
                continue;
            }
            #[cfg(not(mobile_platform))]
            let canvas = match hud.as_mut() {
                Some(layer) if self.hud_layout.contains(index) => &mut layer.canvas,
                _ => &mut *canvas,
            };
            let profile_start = canvas.profile_start();
            let outer_clip = self.visual_clips.get(&index).map(|rect| {
                setClip(
                    canvas,
                    [
                        x.saturating_add(rect[0]),
                        y.saturating_add(rect[1]),
                        rect[2],
                        rect[3],
                    ],
                )
            });
            // 技能槽登记命中时要可变借用场景，其余图片与动画只借用声明。
            if matches!(self.specs[index], Parameters::Image(_)) && self.skill_slots.contains_key(&index) {
                self.draw_skill_slot(index, assets, font, canvas)?;
            }
            match &self.specs[index] {
                Parameters::Text(style) => {
                    let style = *style;
                    if let Some(&rect) = self.activation_rects.get(&index) {
                        self.add_hit(index, 0, rect, Action::Activate);
                        if let Some(image) = self.activation_hover.get(&index)
                            && matches!(self.button_state(index, 0, rect), 1 | 2)
                        {
                            let sprite = assets.sprite(&image.sprite.path, image.sprite.frame)?;
                            // 命中矩形与加色帧原点独立，任务格在框内偏移两像素。
                            canvas.sprite_styled(&sprite, [x, y], SpriteStyle {
                                effect: image.effect,
                                ..Default::default()
                            });
                        }
                    }
                    let text = self.states[index].text.as_ref();
                    match self.states[index].text_layout {
                        None => font.draw(
                            canvas,
                            text.or_else(|| assets.strings.get(&style.string_id))
                                .context("UI text string missing")?,
                            x,
                            y,
                            style,
                        )?,
                        Some(TextLayout::Popup { selected }) => {
                            let popup = crate::help::PopupText::measure(
                                font, text.context("popup text missing")?, selected,
                            )?;
                            let [w, h] = popup.size();
                            popup.draw(assets, font, canvas, [x - w / 2, y - h], style.rgba)?;
                        }
                        Some(TextLayout::TextBoxBorder { rgba }) => {
                            let text = text.context("text box line missing")?;
                            font.draw_text_box_border(canvas, text, [x, y], style, rgba)?;
                        }
                        Some(TextLayout::DialogTitle) => assets.dialog_fonts()?.title.draw(
                            canvas,
                            text.context("dialog title missing")?,
                            x,
                            y,
                            style,
                        )?,
                        Some(TextLayout::DialogBody { line_gap }) => {
                            let body=&mut assets.dialog_fonts()?.body;
                            let value=text.context("dialog body missing")?;
                            if let Some(colors)=self.dialog_colors.get(&index) {
                                body.draw_dialog_colors(canvas,value,[x,y],style,line_gap,colors)?
                            } else {
                                body.draw_scrolling(canvas,value,[x,y],style,line_gap)?
                            }
                        }
                    }
                }
                Parameters::Image(image) => {
                    // 9F80A1、9F80BB 分别取 92B830(0) 的最低位。与城镇场景共用时钟和种子。
                    let [x, y] = if self.jitter_images.contains(&index) {
                        let rng = &mut assets.particle_random;
                        [x + (rng.next_value() & 1) as i32, y + (rng.next_value() & 1) as i32]
                    } else {
                        [x, y]
                    };
                    let state = &self.states[index];
                    let image_ref = state.image.as_ref().unwrap_or(&image.sprite);
                    let custom = self.sprite_styles.get(&index).copied();
                    let outline = self.sprite_outlines.get(&index).copied();
                    let tiled = custom.is_none() && self.tiled_images.contains(&index);
                    let tile = custom.is_none() && self.tile_controls.contains(&index)
                        && state.image_transform.is_none() && state.image_rgb == [255; 3]
                        && state.alpha == 255 && state.alpha_ref == 0 && image.effect == 0;
                    let ([ax, ay], scale) = state.image_transform.unwrap_or(([0; 2], [1.; 2]));
                    let position = [x + ax, y + ay];
                    let offset = [-ax, -ay];
                    let [r, g, b] = state.image_rgb;
                    let style = custom.unwrap_or(SpriteStyle {
                        scale, effect: image.effect, alpha_ref: state.alpha_ref,
                        rgba: [r, g, b, state.alpha], ..Default::default()
                    });
                    // PTL 可直接引用 IMG。平铺、地图列和描边的范围超出原图，保留各自的裁剪。
                    if let Some((id, sprite)) = &self.video_frame && id.index() == index {
                        canvas.sprite_anchored(sprite, position, offset, style);
                    } else if let Some(caption) = self.caption_sprites.get(&(index, 0)) {
                        canvas.sprite_anchored(&caption.sprite, position, offset, style);
                    } else if self.touch_controls && let Some(sprite) = self.touch_sprites.get(&index) {
                        canvas.sprite_anchored(sprite, position, offset, style);
                    } else if let Some(sprite) = assets.sprite_if_visible(&image_ref.path, image_ref.frame, |trim, size| {
                        tiled || tile || outline.is_some() || canvas.frame_visible(trim, size, position, offset, style)
                    })? {
                        if let Some(color) = outline {
                            let base = custom.unwrap_or(SpriteStyle { scale, ..Default::default() });
                            canvas.sprite_outline(&sprite, position, offset, SpriteStyle {
                                effect: 2, effect_rgb: Some(color), ..base
                            });
                        }
                        if tiled {
                            let [w, h] = state.size.expect("tile size");
                            canvas.tile(&sprite, [x, y, w, h]);
                        } else if tile {
                            canvas.map_tile(&sprite, [x, y], self.tile_camera);
                        } else if self.area_cutscene == Some(ControlId(index))
                            && canvas.mobile_surface
                            && let Some(picture) = assets.wide_cutscene(
                                &image_ref.path, image_ref.frame, &sprite, canvas.width,
                            )?
                        {
                            canvas.sprite_anchored(picture, position, offset, style);
                            wide = true;
                        } else {
                            if self.mobile_backgrounds.contains(&index) {
                                canvas.extend_backdrop(&sprite, position, offset, style);
                            }
                            canvas.sprite_anchored(&sprite, position, offset, style);
                        }
                    }
                }
                Parameters::Button(button) => {
                    let button = button.clone();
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
                    let button = button.clone();
                    let string_id = *string_id;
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
                    let state = self.button_state(index, 0, rect);
                    if self.states[index].command_caption {
                        // 原 Popup 四字命令中线在 x+60，文字使用与图中相同的米色和黑色描边。
                        let offset = i32::from(state == 2);
                        font.draw(canvas, text, x+20+offset, y+5+offset, TextStyle {
                            string_id:0, width:80, alignment:1, bold:false, outline:true,
                            line_limit:1, rgba:[189,159,126,255],
                        })?;
                    } else if let Some(caption) = self.caption_sprites.get(&(index, state)) {
                        if caption.button_label {
                            // 原图只恢复背景时，文字仍用公共按钮的宋体、四态颜色和投影。
                            #[cfg(mobile_platform)]
                            let font = assets.picture_font.as_mut().and_then(|p| p.button_font.as_mut())
                                .context("missing bundled button font")?;
                            font.button_label(canvas, text, rect, state)?;
                        }
                    } else {
                        font.button_label(canvas, text, rect, state)?;
                    }
                }
                Parameters::BasicButton { string_id } => {
                    let text = self.states[index]
                        .text
                        .as_ref()
                        .or_else(|| assets.strings.get(&string_id))
                        .context("basic button string missing")?
                        .clone();
                    let first = basic_button_frame(&text);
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
                    let button = button.clone();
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
                    let (path, options) = (path.clone(), options.clone());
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
                    if let Some(effects) = self.actor_effects.get(&index) {
                        effects.draw(self, index, assets, canvas)?;
                    }
                    let player = self.players[index].as_mut().expect("animation created");
                    let initial = if !player.started {
                        player.started = true;
                        let frame = &player.clip.frames[player.state.frame];
                        Some((frame.flag, frame.sound.clone()))
                    } else {
                        None
                    };
                    if let Some((flag, sound)) = initial {
                        if let Some(flag) = flag {
                            self.players[index]
                                .as_mut()
                                .expect("animation created")
                                .state
                                .flag = Some(flag);
                            self.emit(index, crate::scene::EventKind::AnimationFlag(flag));
                        }
                        if let Some(sound) = sound {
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
                    let (mut frame, image) = self.players[index]
                        .as_ref()
                        .expect("animation created")
                        .drawing_frame(self.mirrored_animations.contains(&index));
                    // 在可见性检查前换算锚点和比例，插值、裁剪和最终绘制使用同一帧。
                    let [x, y] = match self.states[index].screen_placement {
                        Some(ScreenPlacement::Fill) => view.fill(&mut frame.scale),
                        Some(ScreenPlacement::Point) => view.point([x, y]),
                        None => [x, y],
                    };
                    // AD7F30 覆盖当前帧的图形效果、颜色及透明度，保留控件的另外一层透明度。
                    if let Some([r, g, b, a]) = self.states[index].animation_color {
                        frame.effect = 2;
                        frame.effect_rgb = Some([r, g, b]);
                        frame.rgba = [255, 255, 255, a];
                    }
                    if let Some(rgba) = self.states[index].animation_dodge {
                        frame.effect = 2;
                        frame.effect_rgb = None;
                        frame.rgba = rgba;
                    }
                    // AD79D0 只写掩码选中的颜色通道，保留原帧的其他颜色和透明度。
                    if let Some(rgb) = self.states[index].animation_rgb {
                        for (channel, value) in frame.rgba.iter_mut().zip(rgb) {
                            if let Some(v) = value {
                                *channel = v;
                            }
                        }
                    }
                    if let Some(alpha) = self.states[index].animation_alpha {
                        frame.rgba[3] = alpha;
                    }
                    let style = frame.sprite_style(self.states[index].alpha, self.states[index].alpha_ref);
                    let repeat = self.background_periods.get(&index).copied();
                    if let Some(image) = image
                        && let Some(sprite) = last_image.get(assets, image, |trim, size| {
                            repeat.is_some() || self.states[index].weapon_attribute.is_some()
                                || self.states[index].animation_overlay.is_some()
                                || canvas.frame_visible(trim, size, [x, y], frame.position, style)
                        })?
                    {
                        let aura = match self.states[index].weapon_attribute {
                            Some(value) if show_auras => assets.weapon_effect(value)?,
                            _ => None,
                        };
                        let elapsed = self.players[index].as_ref().expect("animation created").state.elapsed_ms;
                        use crate::map_objects::BackgroundRepeat;
                        let y = y - repeat.map_or(Ok(0), |r| r.height(elapsed, self.map_gravity))?;
                        // 每列共用本帧的图像、颜色和时间，裁剪区域仍跟随各自的锚点。
                        let mut draw_at = |x: i32| {
                            let old = if let Some(c) = frame.clip {
                                setClip(
                                    canvas,
                                    [
                                        x.saturating_add(i32::from(c[0])),
                                        y.saturating_add(i32::from(c[1])),
                                        i32::from(c[2]),
                                        i32::from(c[3]),
                                    ],
                                )
                            } else {
                                None
                            };
                            let draw_aura = |canvas: &mut Canvas, front| {
                                if let Some(effect) = aura {
                                    Self::draw_auras(effect, elapsed, front, |dx, dy, rgb, alpha| {
                                        crate::global::draw::drawCurrentFrameEffect_SIMPLE(canvas, sprite, [x + dx, y + dy], frame.position, SpriteStyle {
                                            effect: 2,
                                            effect_rgb: Some(rgb),
                                            rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                                            ..style
                                        });
                                    });
                                }
                            };
                            draw_aura(canvas, false);
                            if self.mobile_backgrounds.contains(&index) {
                                canvas.extend_backdrop(sprite, [x, y], frame.position, style);
                            }
                            crate::global::draw::drawCurrentFrame(canvas, sprite, [x, y], frame.position, style);
                            if let Some(gate)=&self.states[index].draw_gate
                                && canvas.sprite_submission_visible(sprite,[x,y],frame.position,style) {gate.commit();}
                            // AD95AE → AD95E5 共用同一帧位置、翻转及裁剪，第二次绘制单独使用对象透明度。
                            if let Some((mode, rgba)) = self.states[index].animation_overlay {
                                crate::global::draw::DrawCurrentFrameEffect_SIMPLE(
                                    canvas, sprite, [x, y], frame.position, style, mode, rgba,
                                    self.states[index].animation_overlay_monochrome, self.states[index].alpha,
                                );
                            }
                            draw_aura(canvas, true);
                            if frame.clip.is_some() {
                                releaseClip(canvas, old);
                            }
                        };
                        if let Some(BackgroundRepeat::Viewport(width)) = repeat {
                            // 48FD1B..48FD70 在 ADABE0 更新插值后，用当前位移乘缩放判断左右边界。
                            let offset = (frame.position[0] as f32 * frame.scale[0]) as i32;
                            let mut anchor = x % width;
                            while anchor + offset > view.left {
                                anchor -= width;
                            }
                            while anchor + offset < view.left + view.width {
                                draw_at(anchor);
                                anchor += width;
                            }
                        } else if let Some(BackgroundRepeat::GravityChangeBack { step, limit, .. }) = repeat {
                            // 61D950 的附层 X 是相对物件的投影偏移，不能按视窗宽度折回负列。
                            for dx in (0..limit).step_by(step as usize) {
                                draw_at(x + dx);
                            }
                        } else {
                            draw_at(x);
                            if let Some(offsets) = self.mobile_edges.get(&index) {
                                for &dx in offsets { draw_at(x + dx); }
                            }
                        }
                    }
                }
                Parameters::NumberSet(spec) => {
                    let numbers = self.number_hover.get(&index)
                        .filter(|(owner, _)| self.window_focused
                            && owner.IsOver(self)
                            && self.pointer.is_some_and(|p| self.window_allows_hover(owner.index(), p)))
                        .map_or(spec, |(_, hover)| hover);
                    Self::draw_numbers(
                        assets,
                        canvas,
                        numbers,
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
                    if let Some(bg) = &spec.background {
                        canvas.sprite(&assets.sprite(&bg.path, bg.frame)?, x, y);
                    }
                    let [w, h] = self.states[index].size.unwrap_or(spec.size);
                    if let Some(skin) = &self.states[index].edit_skin {
                        // 边框采用创建时声明的宽度，允许可滚动编辑框独立放开正文像素限制。
                        let limit = spec.text_width_limit;
                        let skin_width = if limit == 65536 { 30 } else { limit as i32 };
                        Self::edit_border(
                            assets,
                            canvas,
                            &skin.path,
                            skin.frames,
                            [x, y, skin_width, h],
                            font.height,
                        )?;
                    }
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
                    self.draw_scroll(assets, canvas, index, &spec.clone(), [x, y, w, h], false)?;
                }
                Parameters::BasicListBox(config) => {
                    self.draw_list(assets, font, canvas, index, &config.clone(), [x, y])?
                }
                Parameters::BasicComboBox(config) => {
                    let config = config.clone();
                    let width = self.states[index]
                        .size
                        .map_or(config.list.width, |s| s[0])
                        .clamp(0, 4096);
                    let rect = [x, y, width, 20];
                    if config.editable {
                        if self.states[index].combo_skin.as_ref().is_none_or(|skin| skin.edit_border) {
                            Self::edit_border(assets, canvas, COMMON, [63, 64, 65],
                                [x, y, width, 14], font.height)?;
                        }
                        let focused = self.focus == Some(ControlId(index));
                        let disabled = self.states[index].disabled;
                        let skin = self.states[index].combo_skin.clone();
                        let edit_width = skin.as_ref().map_or(width, |s| s.arrow_offset[0].min(width));
                        Self::draw_editor(
                            font,
                            canvas,
                            self.states[index]
                                .editor
                                .as_mut()
                                .expect("combo editor created"),
                            [x, y, edit_width, 14],
                            focused,
                            self.elapsed_ms % 1000 < 500,
                            disabled,
                        )?;
                        self.add_hit(index, 0, [x, y, edit_width, 14], Action::Edit);
                        if let Some(skin) = skin {
                            let [dx, dy] = skin.arrow_offset;
                            self.draw_button(
                                assets, canvas, (index, usize::MAX), &skin.arrow,
                                [x + dx, y + dy], Action::Combo,
                            )?;
                        }
                    } else {
                        Self::combo_border(assets, canvas, rect)?;
                        let grey = self.states[index].grey_disabled_combo && self.states[index].disabled;
                        let text = self.states[index]
                            .items
                            .get(self.states[index].selection as usize)
                            .map(|i| i.text.as_str())
                            .or(self.states[index].text.as_deref())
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
                                rgba: if grey { [140, 140, 140, 255] } else { [230, 230, 230, 255] },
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
                                frames: [59, 60, 61, if grey { 62 } else { 61 }],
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
            if let Some(trail) = self.spectra.get(&index) {
                trail.draw(self, assets, canvas)?;
            }
            self.draw_item_decorations(index, assets, font, canvas)?;
            self.item_slot_hits(index);
            if let Some(hit) = &item_hover
                && hit.highlight_after(index)
            {
                hit.draw_highlight(assets, canvas)?;
            }
            if let Some(previous) = outer_clip {
                releaseClip(canvas, previous);
            }
            drawn += 1;
            canvas.profile_control(&self.document.controls[index].name, profile_start);
        }
        if let Some(window) = self
            .control_windows
            .last()
            .filter(|window| window.end == self.states.len())
        {
            help = self
                .render_help(
                    assets,
                    font,
                    canvas,
                    cursor_visible,
                    Some((window.first, window.end)),
                )?
                .or(help);
        }
        if let Some(index) = self.open_combo
            && self.states[index].alive
            && self.states[index].visible
        {
            let config = self.list_config(index).expect("combo config").clone();
            let [x, y] = self.states[index].position;
            // 独立行按钮与默认列表共用展开、选择、滚动和顶层命中顺序。
            if let Some(skin) = self.states[index].combo_skin.clone() {
                let [dx, dy] = skin.list_offset;
                let [tx, ty] = skin.text_offset;
                let [width, height] = assets.sprite(&skin.row.path, skin.row.frames[0])?.canvas;
                let first = self.states[index].scroll;
                for row in 0..self.visible_rows(index) {
                    let i = first + row;
                    let Some(item) = self.states[index].items.get(i) else { break };
                    let action = if item.enabled { Action::ListRow(i) } else { Action::Disabled };
                    let pos = [x + dx, y + dy + row as i32 * height];
                    self.draw_button(assets, canvas, (index, i), &skin.row, pos, action)?;
                    font.draw(canvas, &self.states[index].items[i].text, pos[0] + tx, pos[1] + ty,
                        TextStyle {
                            string_id: 0, width: (width - 2 * tx).max(0) as u16, alignment: 0,
                            bold: false, outline: false, line_limit: 1, rgba: [255; 4],
                        })?;
                }
                return Ok((drawn, help, wide));
            }
            let offset = match &self.specs[index] {
                Parameters::BasicComboBox(c) if c.editable => 16,
                _ => assets.sprite(COMMON, 59)?.canvas[1],
            };
            // 下方空间不够时向上展开，绘制和命中仍使用完全相同的列表矩形。
            let height = (self.visible_rows(index) as i32 * 16 + 3).min(4096);
            let below = y.saturating_add(offset);
            let top = if below.saturating_add(height) > canvas.height as i32 && y >= height {
                y - height
            } else {
                below
            };
            self.draw_list(assets, font, canvas, index, &config, [x, top])?;
        }
        Ok((drawn, help, wide))
    }
    /// 49331B 和 94FCC7 将 MonoLayer 第零帧按整倍数铺满视口，绘制顺序由所在场景指定。
    fn draw_screen_fade(&self, assets: &mut Assets, canvas: &mut Canvas) -> Result<()> {
        Self::draw_mono_layer(assets, canvas, 0, self.screen_fade)
    }
    /// 7A1379、49331B 都从屏幕原点按宽高整倍数展开原图，透明度归本次绘制所有。
    fn draw_mono_layer(assets: &mut Assets, canvas: &mut Canvas, frame: i32, alpha: u8) -> Result<()> {
        if alpha == 0 {
            return Ok(());
        }
        let mono = assets.sprite("Common/Etc/MonoLayer.img", frame)?;
        anyhow::ensure!(mono.width > 0 && mono.height > 0, "invalid MonoLayer size");
        let scale = [
            canvas.width / mono.width + 1,
            canvas.height / mono.height + 1,
        ];
        canvas.sprite_styled(
            &mono,
            [-canvas.origin_x(), 0],
            SpriteStyle {
                scale: scale.map(|s| s as f32),
                rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                ..Default::default()
            },
        );
        Ok(())
    }
    /// B20983 仅在指针可见时拾取。窗口命中随绘制登记，布局改变导致遮挡变化时，
    /// 用本帧命中结果重画一次，确保描边与最上层指针一致。动画时钟只在 render 推进。
    pub(crate) fn draw_controls(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        snapshot: bool,
    ) -> Result<Report> {
        // 业务层已消费释放坐标。抬手不留下悬停，也不将触点带到下一页。
        if matches!(self.contact, Some(crate::touch_pad::Contact::Released)) {
            self.contact = None;
            self.pointer_move(None, font)?;
        }
        self.update_hover_frames();
        for &(id, half, [from, to]) in &self.alpha_cycles {
            let phase = dnf_game::animation::triangle_phase(self.elapsed_ms, half)?;
            self.states[id.0].alpha =
                (((half - phase) * u64::from(from) + phase * u64::from(to)) / half) as u8;
        }
        let cursor_visible = self
            .cursor
            .as_mut()
            .map(|cursor| cursor.proc(self.pointer, self.window_focused, self.elapsed_ms, self.cursor_action))
            .unwrap_or(true);
        let pick = |scene: &Scene| {
            if cursor_visible && scene.cursor.is_some() {
                scene.town_target()
            } else {
                None
            }
        };
        let hover = pick(self);
        let mut content = self.draw_content(assets, font, canvas, cursor_visible, hover)?;
        let target = pick(self);
        if target != hover {
            content = self.draw_content(assets, font, canvas, cursor_visible, target)?;
        }
        self.resume_buttons(font)?;
        let (drawn, window_help, wide) = content;
        let help = self
            .render_help(assets, font, canvas, cursor_visible, None)?
            .or(window_help);
        let item_hover = self.hovered_item();
        let item_info =
            self.draw_item_info(assets, font, canvas, cursor_visible, item_hover.as_ref())?;
        let skill_info = self.draw_skill_info(assets, font, canvas, cursor_visible)?;
        // 触控编辑器拥有自己的点击区域，预览与设置必须在原有业务窗口之上。
        if canvas.mobile_surface && let Some(pad) = &self.touch_pad && pad.editing() {
            pad.draw(canvas, assets, font)?;
        }
        if self.screen_fade_before.is_none() {
            self.draw_screen_fade(assets, canvas)?;
        }
        self.draw_window_banner(canvas);
        let cursor = self.cursor.as_ref().map(|cursor| {
            use crate::{cursor::CursorHover, town::TownTarget};
            let hover = match target {
                Some(TownTarget::Player(_)) => Some(CursorHover::Player),
                Some(TownTarget::Npc(_, action)) => Some(action),
                None => None,
            };
            let action = self.effective_cursor(item_hover.as_ref());
            // 触摸后保留说明命中，不让普通手形压住文字。拖动物品和操作模式仍显示对应图标。
            let mouse = !self.touch_controls && self.contact.is_none();
            let visible = cursor_visible && (mouse || action != crate::cursor::CursorAction::Normal);
            cursor.report(self.window_focused && mouse, visible, self.elapsed_ms, action, hover)
        });
        if let Some(report) = &cursor {
            // A6C080 的可见门同时覆盖附加图和最后的手形。
            if cursor_visible {
                self.draw_dragged_icon(assets, canvas)?;
                if self.cursor_action.placing_store() {
                    report.render_store(assets, canvas, self.elapsed_ms)?;
                }
            }
            report.render(
                assets,
                canvas,
                item_info.as_ref().map_or(255, |r| r.cursor_alpha),
            )?;
        }
        canvas.mask_mobile_edges(wide);
        // 密码编辑框的正文和输入法预编辑只留在活跃控件，报告和检查点仅保留掩码。
        let mut states = if snapshot {
            self.states.clone()
        } else {
            Vec::new()
        };
        let mut events = if snapshot {
            self.events.clone()
        } else {
            Vec::new()
        };
        for (index, state) in states.iter_mut().enumerate() {
            if let Some(editor) = &mut state.editor
                && editor.password
            {
                editor.text = editor.display();
                editor.preedit = "*".repeat(editor.preedit.chars().count());
                editor.preedit_cursor = None;
                for event in events
                    .iter_mut()
                    .filter(|event| event.control.index() == index)
                {
                    if let crate::scene::EventKind::TextChanged(value)
                    | crate::scene::EventKind::Submitted(value) = &mut event.kind
                    {
                        *value = "*".repeat(value.chars().count());
                    }
                }
            }
        }
        Ok(Report {
            path: self.path.clone(),
            controls: self.states.iter().filter(|s| s.alive).count(),
            drawn,
            pending: Vec::new(),
            hits: if snapshot {
                self.hits.clone()
            } else {
                Vec::new()
            },
            states,
            focus: self.focus,
            events,
            elapsed_ms: self.elapsed_ms,
            parameters: if snapshot {
                self.specs.clone()
            } else {
                Vec::new()
            },
            tab_groups: if snapshot {
                self.tab_groups.clone()
            } else {
                Vec::new()
            },
            cursor,
            help,
            skill_info,
            item_hover,
            item_info,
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
        // 部分单选项的整幅图在逻辑画布左侧，按可见字形命中，避免点到相邻选项。
        let rect = if radio.is_none() && let Some([w, h]) = self.states[index].size {
            // 带文字的复选框可把键名纳入同一命中区，保持贴图原始大小。
            [position[0], position[1], w, h]
        } else if radio.is_some() && image.trim[0] < 0 {
            [
                position[0] + image.trim[0],
                position[1],
                image.width as i32,
                image.canvas[1],
            ]
        } else {
            [position[0], position[1], image.canvas[0], image.canvas[1]]
        };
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
