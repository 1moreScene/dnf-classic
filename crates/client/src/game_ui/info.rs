//! 33、42、119、128 号说明窗共用的字体、分行、边框和定位。
use super::quickslot::SIZE;
use crate::{assets::Assets, canvas::Canvas, font::Font};
use anyhow::Result;
use dnf_pvf::ui::TextStyle;
use serde::Serialize;

const WIDTH: i32 = 14 * 12;
const BORDER: i32 = 6;
const ROW: i32 = 13;
#[derive(Clone, Debug, Serialize)]
struct Entry {
    row: i32,
    alignment: u8,
    color: u32,
    text: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct InfoPage {
    pub rect: [i32; 4],
    pub rows: i32,
    entries: Vec<Entry>,
    /// 仅移动端属性比较需要用到原始数值，避免从中文说明反解数值与单位。
    #[serde(skip)]
    pub(super) stats: Vec<(String, f32)>,
}
impl InfoPage {
    /// 触屏说明在一列里滚动。保留原始行号及附加文字对齐，只复制当前可见的部分。
    pub(super) fn mobile_rows(&self, top: i32, visible: i32) -> Self {
        let mut page = Self { rows: self.rows.min(visible), ..Default::default() };
        for line in &self.entries {
            if (top..top+visible).contains(&line.row) {
                page.entries.push(Entry {row: line.row-top,..line.clone()});
            }
        }
        page
    }
    /// 移动侧栏按原行号、颜色和对齐方式滚动，不受桌面三十六行换列限制。
    pub(super) fn entries(&self) -> impl Iterator<Item = (i32, &str, u32, u8)> {
        self.entries.iter().map(|e| (e.row, e.text.as_str(), e.color, e.alignment))
    }
    /// 测试只检查真正提交给绘制器的行，避免另建套装状态报告。
    #[cfg(test)]
    pub(in crate::game_ui) fn lines(&self) -> impl Iterator<Item = (&str, u32)> {
        self.entries.iter().map(|e| (e.text.as_str(), e.color))
    }

    /// 9DAFF0 按行登记，施放时间和 MP 占同一行。
    pub(super) fn add(&mut self, text: &str, color: u32, alignment: u8) {
        self.entries.push(Entry {
            row: self.rows,
            alignment,
            color,
            text: text.to_owned(),
        });
    }

    /// 追加一行左对齐文字并移至下一行。
    pub(super) fn line(&mut self, text: &str, color: u32) {
        self.add(text, color, 0);
        self.rows += 1;
    }

    /// 原字体按实际字宽拆行，保留词条中的换行与首行缩进。连续百分号按一个字宽测量。
    pub(super) fn wrap(&mut self, font: &mut Font, text: &str, color: u32) -> Result<()> {
        for line in font.dialog_lines(text, WIDTH)? {
            self.line(&line.replace("%%", "%"), color);
        }
        Ok(())
    }

    /// 9D9360 和 9C0CD0 按图标矩形定位，上方放不下时尝试下方，再回到屏幕上沿。
    pub(super) fn anchor(&mut self, [x, y]: [i32; 2]) {
        self.anchor_size([x, y], SIZE);
    }

    /// 99FA70 通过窗口虚表传入悬停控件尺寸。学习列表使用 32，技能槽使用 28。
    pub(super) fn anchor_size(&mut self, [x, y]: [i32; 2], size: i32) {
        let columns = (self.rows.max(1) + 35) / 36;
        let w = WIDTH * columns + 2 * BORDER;
        let h = self.rows.min(36) * ROW + 2 * BORDER;
        let top = if y >= h {
            y - h
        } else if y + size + h <= 480 {
            y + size
        } else {
            0
        };
        self.rect = [(x - (w - size) / 2).clamp(0, (640 - w).max(0)), top, w, h];
    }

    /// 9902CE 类型一按 12×13 平铺，9904A6 在第 2 行叠加分隔线。文字由 9DAD83 逐行提交。
    pub(super) fn draw(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<()> {
        self.draw_page(assets, font, canvas, WIDTH, true)
    }

    /// 9902CE 共用类型一边框，正文的列宽和分隔线由实际窗口确定。
    fn draw_page(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        width: i32,
        separator: bool,
    ) -> Result<()> {
        let [x, y, w, h] = self.rect;
        for (r, (top, height)) in [
            (y, BORDER),
            (y + BORDER, h - 2 * BORDER),
            (y + h - BORDER, BORDER),
        ]
        .into_iter()
        .enumerate()
        {
            for (c, (left, width)) in [
                (x, BORDER),
                (x + BORDER, w - 2 * BORDER),
                (x + w - BORDER, BORDER),
            ]
            .into_iter()
            .enumerate()
            {
                canvas.tile(
                    &assets.sprite("interface/popup.img", 0x86 + (r * 3 + c) as i32)?,
                    [left, top, width, height],
                );
            }
        }
        if separator {
            canvas.tile(
                &assets.sprite("interface/popup.img", 0x90)?,
                [x + BORDER, y + BORDER + 2 * ROW, w - 2 * BORDER, 1],
            );
        }
        for entry in &self.entries {
            font.draw(
                canvas,
                &entry.text,
                x + 7 + (entry.row / 36) * (width + 2 * BORDER),
                y + 7 + ROW * (entry.row % 36 + if entry.row >= 36 { 3 } else { 0 }),
                TextStyle {
                    string_id: 0,
                    width: width as u16,
                    alignment: entry.alignment,
                    bold: false,
                    outline: true,
                    line_limit: 2,
                    // 与原角色页、NPC 对话相同，文字参数按 COLORREF 字节顺序提交。
                    rgba: entry.color.to_le_bytes(),
                },
            )?;
        }
        Ok(())
    }
}

/// CNRDActiveStatusPopupWindow 的 9E8BC3 按行数分配十列，9E84F0 从左上各七像素开始绘制。
pub(crate) fn draw_active_status_popup(
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    [x, y]: [i32; 2],
    text: &str,
) -> Result<[i32; 4]> {
    let mut page = InfoPage::default();
    let mut width = 10 * 12;
    for line in text.lines() {
        width = width.max(font.width(line)?);
        // 9E83D5..9E8469 先画有色数值，再覆盖相同行首的白色标签。
        if let Some((label, value)) = line.rsplit_once(" : ")
            && value.starts_with(['+', '-'])
            && let Ok(amount) = value.trim_end_matches('%').parse::<i32>()
        {
            page.add(line, if amount < 0 { 0xff0000ff } else { 0xff00ff00 }, 0);
            page.line(&format!("{label} : "), u32::MAX);
        } else {
            page.line(line, u32::MAX);
        }
    }
    // 9E8BC3..9E8BE6 每增加一行向上移十像素。
    page.rect = [x + 10, y - 10 * page.rows, width + 2 * BORDER, ROW * page.rows + 2 * BORDER];
    page.draw_page(assets, font, canvas, width, false)?;
    Ok(page.rect)
}

/// 44A260 先决定要显示的小数位数，实际格式化仍使用原数值。
pub(super) fn decimal(value: f32, precision: usize) -> String {
    let mut digits = (value * 10_f32.powi(precision as i32)).round() as i64;
    let mut places = precision;
    while places > 0 && digits % 10 == 0 {
        digits /= 10;
        places -= 1;
    }
    format!("{value:.places$}")
}
