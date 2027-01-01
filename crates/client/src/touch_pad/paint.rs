//! 触控叠层。底盘采用确认过的透明图，方向上的技能始终读取真实角色的图标与计时。
use crate::global::draw::DrawBox;
use super::{
    Overlay,
    editor::{self, Editor, Target},
    ring::{Group, Slot, WHEELS},
};
use crate::{
    assets::Assets,
    canvas::{Canvas, TouchImage},
    font::Font,
    game_ui::quickslot::draw_countdown,
};
use anyhow::Result;
use dnf_pvf::ui::TextStyle;
use std::borrow::Cow;
type Rect = [i32; 4];
type Color = [u8; 4];
const GOLD: Color = [255, 222, 153, 255];
const LIGHT: Color = [255, 242, 193, 255];
const RED: Color = [255, 102, 77, 255];
const DARK: Color = [20, 15, 16, 247];

/// 游戏字体沿用现有高清文字通道，使用居中排版并保留单行截断。
fn label(c: &mut Canvas, f: &mut Font, r: Rect, text: &str, color: Color) -> Result<()> {
    let [x, y, w, h] = r;
    let x = x + (w - f.width(text)?).max(0) / 2;
    let s = TextStyle {
        string_id: 0,
        width: w as u16,
        alignment: 0,
        bold: false,
        outline: true,
        line_limit: 1,
        rgba: color,
    };
    f.draw(c, text, x, y + (h - f.height) / 2, s)
}

/// 游戏选项第七号动作是第二技能键。默认空格使用中文键名，改键后跟随角色当前绑定。
fn second_key(a: &Assets) -> Result<Cow<'static, str>> {
    if a.options.keys.0[7] == 13 {
        Ok(Cow::Borrowed("空格"))
    } else {
        Ok(Cow::Owned(a.key_name(7)?.to_owned()))
    }
}

/// 长键名优先换行，避免小键盘及左右修饰键的末尾被单行省略号截掉。
fn key_label(c: &mut Canvas, f: &mut Font, r: Rect, text: &str, color: Color) -> Result<()> {
    let [x, y, w, h] = r;
    if f.width(text)? <= w || h < f.height * 2 {
        return label(c, f, r, text, color);
    }
    let lines = f.dialog_lines(text, w)?;
    let rows = (lines.len() as i32).min(h / f.height);
    let mut top = y + (h - f.height * rows) / 2;
    for line in lines.iter().take(rows as usize) {
        label(c, f, [x, top, w, f.height], line, color)?;
        top += f.height;
    }
    Ok(())
}

/// 统一菜单和滑轨的边缘亮暗层次。
fn panel(c: &mut Canvas, [x, y, w, h]: Rect, edge: Color, fill: Color) {
    DrawBox(c, x - 1, y - 1, w + 2, h + 2, [11, 6, 3, 230]);
    DrawBox(c, x, y, w, h, edge);
    DrawBox(c, x + 1, y + 1, w - 2, h - 2, fill);
    DrawBox(c, x + 2, y + 2, w - 4, 1, [255, 222, 166, 40]);
    DrawBox(c, x + 1, y + h - 3, w - 2, 2, [8, 3, 2, 95]);
}
/// 选择按钮的明暗边与图案使用相同的古铜色。
fn button(c: &mut Canvas, f: &mut Font, r: Rect, text: &str, on: bool) -> Result<()> {
    panel(
        c,
        r,
        if on { GOLD } else { [144, 106, 64, 255] },
        if on {
            [132, 74, 31, 255]
        } else {
            [48, 35, 29, 255]
        },
    );
    DrawBox(
        c,
        r[0] + 2,
        r[1] + 2,
        r[2] - 4,
        r[3] / 2 - 2,
        [255, 197, 133, 24],
    );
    label(c, f, r, text, if on { LIGHT } else { GOLD })
}

/// 按图像实际裁剪中心绘制，避免原快捷栏的透明留边令方向图案偏移。
fn icon(
    c: &mut Canvas,
    assets: &mut Assets,
    image: &(impl AsRef<str>, i32),
    [x, y]: [i32; 2],
    size: i32,
    alpha: u8,
) -> Result<()> {
    let sprite = assets.sprite(image.0.as_ref(), image.1)?;
    let scale = (size as f32 / sprite.width.max(sprite.height).max(1) as f32).min(2.);
    let offset = [
        -sprite.trim[0] - sprite.width as i32 / 2,
        -sprite.trim[1] - sprite.height as i32 / 2,
    ];
    c.touch_sprite(&sprite, [x, y], offset, scale, TouchImage::Icon, crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes());
    Ok(())
}
/// 读取 PVF 中当前技能名，绝不把示例人物名称或演示条件放入游戏。
fn title(assets: &Assets, slot: &Slot) -> Result<String> {
    Ok(slot
        .name
        .as_ref()
        .map(|v| assets.script_text(v))
        .transpose()?
        .unwrap_or_default())
}

impl Overlay {
    /// 编辑层由场景在业务窗口之后单独绘制。
    pub(crate) fn editing(&self) -> bool {
        self.editor.is_some()
    }
    /// 临时名称和蓄力条先沿用上下布局，碰到其它触点时改用同一按钮的侧方。
    pub(super) fn skill_label(&self, [cx, cy, d]: [i32; 3], width: i32) -> [i32; 2] {
        let top = self.geo.label_top();
        let left = self.geo.left + 4;
        let right = (self.geo.right - width - 4).max(left);
        let center = (cx - width / 2).clamp(left, right);
        let above = cy - d / 2 - 44;
        let below = cy + d / 2 + 4;
        let [l, t, r, b] = editor::ITEM_BOUNDS;
        let free = |&[x, y]: &[i32; 2]| {
            y >= top && y + 30 <= editor::BOTTOM && x >= left && x <= right
                && (x > r || y > b || x + width < l || y + 30 < t)
                && self.geo.circles.iter()
                    .chain(self.context.commands.iter().flatten().map(|(_, p)| p))
                    .chain(self.context.recovery.iter().map(|p| &p.circle))
                    .chain(self.creature.iter().map(|b| &b.circle))
                    .all(|&[u, v, size]| size <= 0 || !super::hit(
                        [u.clamp(x, x + width), v.clamp(y, y + 30)], [u, v], size,
                    ))
        };
        let side = [cx - d / 2 - 4 - width, cx + d / 2 + 4];
        [[center, above], [center, below], [side[0], cy - 15], [side[1], cy - 15]]
            .into_iter()
            .chain(side.into_iter().flat_map(|x| [[x, above], [x, below]]))
            .find(free)
            .or_else(|| self.geo.circles.iter().filter(|p| p[2] > 0)
                .flat_map(|&[x, _, size]| [
                    [x - size / 2 - 4 - width, cy - 15],
                    [x + size / 2 + 4, cy - 15],
                ])
                .filter(free)
                .min_by_key(|[x, _]| (x - center).abs()))
            .unwrap_or([center, if above < top { below } else { above }])
    }

    /// 底盘与图标分别绘制。蓄气状态下的角度仍是按下时选定的技能。
    fn wheel(
        &self,
        g: &Group,
        i: usize,
        c: &mut Canvas,
        assets: &mut Assets,
        f: &mut Font,
    ) -> Result<()> {
        let [cx, cy, base] = self.geo.circles[i + 4];
        let single = i >= WHEELS;
        let d = if g.pressed && !single {
            // 按住放大的外缘也不能覆盖血条和计时器。
            (base * 13 / 10)
                .min((cy - self.geo.label_top()) * 2)
                .max(base)
        } else {
            base
        };
        let alpha = if g.pressed {
            255
        } else {
            self.geo.alpha[i + 4]
        };
        let selected = g.selected.filter(|&k| {
            g.slots[k]
                .as_ref()
                .is_some_and(|s| s.reason.is_none() || g.locked)
        });
        let state = if g.full || (single && selected.is_some()) {
            2
        } else {
            usize::from(selected.is_some())
        };
        // 512 方图中的 416 单位为按钮本体，外围只保留高亮。
        c.touch_sprite(
            &self.art.wheels[state],
            [cx, cy],
            [-256, -256],
            d as f32 / 416.,
            TouchImage::Ring(if state > 0 { g.selected.unwrap_or(0) } else { 0 }),
            crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
        );
        for (k, entry) in g.slots.iter().enumerate() {
            if single && k != 0 {
                break;
            }
            let [vx, vy] = if single {
                [0, 0]
            } else {
                [[0, -1], [1, 0], [0, 1], [-1, 0]][k]
            };
            let x = cx + vx * d * 26 / 100;
            let y = cy + vy * d * 26 / 100;
            let Some(s) = entry else {
                DrawBox(c, x - 2, y - 2, 4, 4, [186, 144, 92, alpha / 2]);
                continue;
            };
            let disabled = !self.editing() && s.reason.is_some();
            let size = if single {
                d * 2 / 3
            } else {
                d * (if selected == Some(k) { 27 } else { 23 }) / 100
            };
            icon(c, assets, &s.icons[usize::from(disabled)], [x, y], size, alpha)?;
            if !self.editing() && s.duration_ms > 0 && s.remaining_ms > 0 {
                draw_countdown(assets, c, f, [x, y], s.remaining_ms, alpha)?;
            } else if disabled && s.reason == Some("mp") {
                label(c, f, [x - 20, y - 9, 40, 18], "MP", [255, 231, 171, alpha])?;
            }
        }
        if g.pressed
            && let Some(k) = g.selected
            && let Some(slot) = g.slots[k].as_ref()
        {
            let mut name = title(assets, slot)?;
            if g.locked && slot.charge {
                name.push_str(&format!("  {}%", (100. * g.progress).round() as i32))
            }
            let width = (f.width(&name)? + 26).clamp(124, 250);
            let [x, y] = self.skill_label([cx, cy, d], width);
            let charging = g.locked && slot.charge;
            panel(c, [x, y, width, 30], [160, 116, 55, 226], DARK);
            label(
                c,
                f,
                [x + 3, y, width - 6, if charging { 22 } else { 29 }],
                &name,
                if selected.is_some() { LIGHT } else { RED },
            )?;
            if charging {
                DrawBox(c, x + 8, y + 22, width - 16, 4, [7, 5, 4, 255]);
                let length = (g.progress * (width - 16) as f32).round() as i32;
                if length > 0 {
                    DrawBox(c, x + 8, y + 22, length, 4, [236, 152, 35, 255]);
                    DrawBox(c, x + 8, y + 22, length, 2, LIGHT);
                }
                // 外圈每格对应一次真实的进度采样，满蓄图案已经包含完整描边。
                if !g.full {
                    for n in 0..(g.progress * 96.) as usize {
                        let (sin, cos) = (std::f32::consts::TAU * n as f32 / 96.).sin_cos();
                        let r = d as f32 * 0.48;
                        DrawBox(
                            c,
                            cx + (sin * r).round() as i32 - 2,
                            cy - (cos * r).round() as i32 - 2,
                            4,
                            4,
                            LIGHT,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// 取该方向当前的真实图标，独立键与环内快捷槽互斥。
    fn slot(&self, pos: usize) -> Option<&Slot> {
        self.groups[pos / 4].slots[pos % 4]
            .as_ref()
            .or_else(|| self.groups[WHEELS + pos].slots[0].as_ref())
    }

    /// 选择轮廓、落点以及碰撞提示均以命中圆为准。
    fn outline(c: &mut Canvas, [x, y, d]: [i32; 3], color: Color) {
        for k in 0..64 {
            let (sin, cos) = (k as f32 * std::f32::consts::TAU / 64.).sin_cos();
            let r = (d / 2 + 3) as f32;
            DrawBox(
                c,
                x + (sin * r).round() as i32 - 1,
                y + (cos * r).round() as i32 - 1,
                3,
                3,
                color,
            );
        }
    }

    /// 三环的十二个方向一并显示，点两项交换槽位，不改动角色键盘配置。
    fn assign(&self, e: Editor, c: &mut Canvas, a: &mut Assets, f: &mut Font) -> Result<()> {
        panel(c, editor::PICKER, [195, 147, 77, 255], DARK);
        label(c, f, [60, 49, 520, 36], "编排技能", GOLD)?;
        for i in 0..12 {
            let r = editor::slot_rect(i);
            let (x, y) = (r[0], r[1]);
            let over = e.preview.is_some_and(|(_, p)| crate::input::contains(r, p));
            button(c, f, r, "", e.from == Some(i) || over)?;
            let name = if e.draft.detached[i].is_some() {
                format!("独立按键 {}", i + 1)
            } else {
                format!("{}  ·  {}", editor::NAMES[i / 4 + 4], editor::DIR[i % 4])
            };
            label(c, f, [x + 2, y + 2, r[2] - 4, 18], &name, GOLD)?;
            if let Some(slot) = self.slot(i) {
                icon(c, a, &slot.icons[0], [x + r[2] / 2, y + 38], 32, 255)?;
                label(c, f, [x + 3, y + 55, r[2] - 6, 21], &title(a, slot)?, LIGHT)?;
            } else {
                label(c, f, [x, y + 22, r[2], 38], "—", [166, 137, 94, 255])?;
            }
        }
        button(c, f, editor::RESET_ORDER, "恢复默认", false)?;
        if let Some(i) = e.from {
            let caption = if e.draft.detached[i].is_some() {
                "放回技能环"
            } else {
                "独立按键"
            };
            button(c, f, editor::TOGGLE, caption, true)?;
        }
        let (_, r, t) = editor::TOOLS.last().unwrap();
        button(c, f, *r, t, true)
    }

    /// 拖动时并排显示当前坐标和尺寸，冲突的所有圆都标红。
    fn tools(&self, e: Editor, c: &mut Canvas, a: &mut Assets, f: &mut Font) -> Result<()> {
        let g = self.geo;
        for (i, &circle) in g.circles.iter().enumerate() {
            let invalid = g.invalid(i);
            if circle[2] > 0 && (i == e.selected || invalid) {
                Self::outline(c, circle, if invalid { RED } else { LIGHT });
            }
        }
        panel(c, editor::BAR, [198, 151, 91, 255], DARK);
        for (i, name) in editor::NAMES.iter().enumerate() {
            button(c, f, editor::tab_rect(i), name, e.selected == i)?;
        }
        let tab = editor::tab_rect(editor::BUFF);
        let second = e.selected == editor::BUFF;
        let key = second_key(a)?;
        button(c, f, tab, "", second)?;
        key_label(c, f, tab, &key, if second { LIGHT } else { GOLD })?;
        let [x, y, d] = g.circles[e.selected];
        let mut caption = format!("{} , {}", x - g.left, y);
        if second {
            // 沿用 BasicCheckBox 未选中和选中的两帧，键名与勾选框共用同一触点。
            let [x, y, w, h] = editor::RETURN;
            let visible = !e.draft.buff_hidden;
            button(c, f, editor::RETURN, "", visible)?;
            let mark = a.sprite(crate::layout::COMMON, if visible { 51 } else { 49 })?;
            c.sprite(&mark, x + 6, y + (h - mark.canvas[1]) / 2);
            let pad = mark.canvas[0] + 9;
            key_label(c, f, [x + pad, y, w - pad - 3, h], &key, LIGHT)?;
        } else if let Some(pos) = e.skill {
            let detached = e.selected >= editor::BASE;
            if !detached {
                Self::outline(c, g.icon_circle(pos), LIGHT);
            }
            if let Some(slot) = self.slot(pos) {
                caption = title(a, slot)?;
            }
            button(
                c,
                f,
                editor::RETURN,
                if detached {
                    "放回技能环"
                } else {
                    "独立按键"
                },
                false,
            )?;
        }
        if d > 0 {
            label(c, f, [15, 86, 125, 34], &caption, GOLD)?;
            label(
                c,
                f,
                [145, 86, 125, 34],
                &format!("{d} × {d}"),
                if g.conflicts() { RED } else { GOLD },
            )?;
        }
        for (t, r, text) in editor::TOOLS {
            match t {
                Target::Alpha | Target::Size => {
                    let (lo, hi, val) = e.range(t);
                    let [x, y, w, h] = r;
                    label(c, f, [x, y, 54, h], text, GOLD)?;
                    let track = w - 109;
                    let n = track * (val - lo) / (hi - lo);
                    panel(c, [x + 58, y + 14, track, 7], [118, 92, 54, 255], DARK);
                    DrawBox(c, x + 59, y + 15, n, 5, [225, 156, 70, 255]);
                    panel(c, [x + 54 + n, y + 8, 10, 19], GOLD, [185, 119, 47, 255]);
                    label(c, f, [x + w - 48, y, 48, h], &format!("{val}%"), LIGHT)?;
                }
                Target::Back => {}
                Target::Save if g.conflicts() => label(c, f, r, text, [130, 103, 95, 255])?,
                Target::Buzz => button(
                    c,
                    f,
                    r,
                    if e.draft.buzz {
                        "振动  开"
                    } else {
                        "振动  关"
                    },
                    e.draft.buzz,
                )?,
                _ => button(c, f, r, text, t == Target::Save)?,
            }
        }
        Ok(())
    }

    /// 先画摇杆与按键，再绘制激活中的技能环，编辑器独立接收输入。
    pub(crate) fn draw(&self, c: &mut Canvas, a: &mut Assets, f: &mut Font) -> Result<()> {
        let geo = self.geo;
        if self.editing() {
            DrawBox(c, geo.left, 0, geo.right - geo.left, 480, [7, 5, 8, 116])
        }
        if !matches!(self.layout.mode, super::Mode::Reserve(_) | super::Mode::Revive(_)) {
            self.art.stick(
                c,
                self.layout.center,
                geo.size(0),
                self.motion,
                geo.alpha[0],
            );
        }
        for i in 0..self.layout.buttons.len() {
            if i == 1
                && let Some(p) = &self.context.airborne
            {
                self.prompt(c, a, p, geo.alpha[2], true)?;
                continue;
            }
            if let Some(icon) = self.layout.icon(i) {
                let index = super::button_index(i);
                self.art.button(
                    c,
                    self.layout.buttons[i],
                    geo.size(index),
                    icon,
                    self.pressed[i],
                    geo.alpha[index],
                );
                if index == editor::BUFF {
                    // 沿用对话正文的大字号和公共高清描边。缩小按钮或键名较长时改用界面字号。
                    let key = second_key(a)?;
                    let [x, y, d] = geo.circles[index];
                    let width = d * 3 / 4;
                    let pressed = self.pressed[i];
                    let rect = [
                        x - width / 2,
                        y - width / 2 + i32::from(pressed),
                        width,
                        width,
                    ];
                    let mut color = if pressed { [255; 4] } else { LIGHT };
                    color[3] = geo.alpha[index];
                    let large = &mut a.dialog_fonts()?.body;
                    if large.width(&key)? <= width {
                        label(c, large, rect, &key, color)?;
                    } else {
                        key_label(c, f, rect, &key, color)?;
                    }
                }
            }
        }
        if let Some(p) = &self.context.back_step {
            let [x, y, badge] = p.circle;
            let [ax, ay, d] = geo.circles[1];
            let alpha = if self.pressed[0] { 255 } else { geo.alpha[1] };
            self.prompt(c, a, p, alpha, false)?;
            let bottom = y - badge / 2;
            self.art.hints.arrow(
                c, [ax, (ay + d / 3).min(bottom - d / 5)], [x, bottom],
                d * 3 / 4, self.context.now.saturating_sub(p.since), alpha,
            );
        }
        if let Some(button) = self.creature {
            self.draw_creature(c, a, button)?;
        }
        if let Some(commands) = self.context.commands {
            for (i, (cmd, [x, y, d])) in commands.into_iter().enumerate() {
                let pressed = self.context.command_pressed(i);
                let alpha = if pressed { 255 } else { geo.alpha[3] };
                self.prompt_base(c, [x, y, d], pressed, alpha);
                icon(c, a, &(cmd.path, cmd.frame), [x, y], d * 2 / 3, alpha)?;
                if cmd.remaining_ms > 0 {
                    draw_countdown(a, c, f, [x, y], cmd.remaining_ms, alpha)?;
                }
            }
        }
        for pressed in [false, true] {
            for (i, g) in self
                .groups
                .iter()
                .enumerate()
                .filter(|(_, g)| g.pressed == pressed)
            {
                if self.geo.size(4 + i) > 0
                    && (self.editing() || g.slots.iter().any(Option::is_some))
                {
                    self.wheel(g, i, c, a, f)?;
                }
            }
        }
        if let Some(p) = &self.context.recovery {
            self.prompt(c, a, p, 255, true)?;
        }
        if let Some(e) = self.editor {
            if e.assigning {
                self.assign(e, c, a, f)?
            } else {
                self.tools(e, c, a, f)?
            }
            if let Some((pos, point)) = e.preview {
                if !e.assigning
                    && let Some((circle, valid)) = e.preview_circle(geo)
                {
                    Self::outline(c, circle, if valid { LIGHT } else { RED });
                }
                if let Some(slot) = self.slot(pos) {
                    icon(c, a, &slot.icons[0], point, 32, 255)?;
                }
            }
        }
        Ok(())
    }

    /// 受身与空中技能共用独立技能键的底图，外圈单独扩散，命中范围始终不变。
    fn prompt(&self, c: &mut Canvas, assets: &mut Assets, p: &super::context::Prompt,
        alpha: u8, pulse: bool) -> Result<()> {
        let [x, y, d] = p.circle;
        let pressed = self.context.pressed(p);
        let alpha = if pressed { 255 } else { alpha };
        if pulse {
            self.art.hints.pulse(c, [x, y], d, self.context.now.saturating_sub(p.since), alpha);
        }
        self.prompt_base(c, p.circle, pressed, alpha);
        icon(c, assets, &p.icon, [x, y], d * 2 / 3, alpha)
    }

    /// 临时技能和派生指令都沿用独立键的原始底图与按下帧。
    fn prompt_base(&self, c: &mut Canvas, [x, y, d]: [i32; 3], pressed: bool, alpha: u8) {
        c.touch_sprite(
            &self.art.wheels[if pressed { 2 } else { 0 }], [x, y], [-256; 2],
            d as f32 / 416., TouchImage::Ring(0), crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
        );
    }

    /// 触屏以原版种类头像区分宠物。蓄力槽在键内按同一比例缩放，保留两段各自的颜色。
    fn draw_creature(&self, c: &mut Canvas, a: &mut Assets, button: super::creature::Button) -> Result<()> {
        let [x, y, d] = button.circle;
        let pressed = button.finger.is_some();
        let alpha = if pressed { 255 } else { self.geo.alpha[3] };
        self.prompt_base(c, button.circle, pressed, alpha);
        let head = ("interface/creatureheadicon.img", i32::try_from(button.key.species)? - 1);
        icon(c, a, &head, [x, y], d * 2 / 3, if button.key.ready { alpha } else { alpha / 2 })?;
        if let Some((frame, width)) = button.key.charge {
            let ring = self.art.creature_charge.image(a, frame, width)?;
            let radius = ring.width as i32 / 2;
            let tint = crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes();
            c.touch_sprite(&ring, [x, y], [-radius; 2], d as f32 / ring.width as f32, TouchImage::Icon, tint);
        }
        Ok(())
    }
}

#[cfg(test)]
include!("paint_test.rs");
