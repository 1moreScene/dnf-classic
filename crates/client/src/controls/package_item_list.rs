//! CNRDPackageItemSelectionList 的物品行。共用列表输入，独立绘制礼盒底图和选中、悬停层。
use crate::global::draw::{releaseClip, setClip};
use super::{Action, Assets, COMMON, Canvas, Font, ListBox, Result, Scene, SpriteStyle, TextStyle};
use crate::assets::Sprite;
use serde::Serialize;

// 586349–5863AE 设置行高和间隔，586636–586642、586737–586742 设置图标与名称偏移。
pub(crate) const HEIGHT: i32 = 40;
const GAP: i32 = 3;
pub(crate) const ICON: i32 = 5;
const NAME: [i32; 2] = [41, 15];

#[derive(Clone, Debug, Serialize)]
pub(crate) struct PackageItemList {
    pub right: i32,
    pub colors: Vec<[u8; 4]>,
}

/// AD3550 以行高加间隔为步长。
pub(crate) fn offset(row: usize) -> i32 {
    row as i32 * (HEIGHT + GAP)
}

/// 最后一行后没有空隙，滚动条下沿与底图对齐。
pub(crate) fn height(rows: usize) -> i32 {
    (offset(rows) - GAP).max(0)
}

/// 只计入能显示完整底图的行。
pub(crate) const fn rows_in(height: i32) -> usize {
    if height < HEIGHT {
        return 0;
    }
    (height.saturating_add(GAP) / (HEIGHT + GAP)) as usize
}

/// 原帧为 216×40。宽列表保留两端的圆角与边线，中间按原像素重复且不重复混合。
fn background(canvas: &mut Canvas, sprite: &Sprite, [x, y, width]: [i32; 3], style: SpriteStyle) {
    let native = sprite.canvas[0];
    if width < 2 {
        return;
    }
    if width == native {
        canvas.sprite_styled(sprite, [x, y], style);
        return;
    }
    let edge = (native / 2).min(width / 2);
    let mut dx = 0;
    while dx < width {
        let (source, len) = if dx == 0 {
            (0, edge)
        } else if width - dx <= edge {
            (native - edge, edge)
        } else {
            let len = (width - dx - edge).min(native / 2);
            ((native - len) / 2, len)
        };
        let old = setClip(canvas, [x + dx, y, len, HEIGHT]);
        canvas.sprite_styled(sprite, [x + dx - source, y], style);
        releaseClip(canvas, old);
        dx += len;
    }
}

impl Scene {
    /// AD2FC0、AD3580 和 AD3600 分别提交行内容、普通底图与两层加法边框。
    pub(super) fn draw_package_item_list(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        index: usize,
        config: &ListBox,
        [x, top]: [i32; 2],
    ) -> Result<()> {
        let base = assets.sprite(COMMON, 26)?;
        let glow = assets.sprite(COMMON, 27)?;
        let state = &self.states[index];
        let width = state.size.map_or(config.width, |size| size[0]);
        let layout = state.list_layout.as_ref().expect("package list layout");
        anyhow::ensure!(
            base.canvas == glow.canvas && base.canvas[0] >= 2 && base.canvas[1] == HEIGHT,
            "invalid package list frames"
        );
        anyhow::ensure!(
            layout.colors.len() == state.items.len(),
            "missing package item colors"
        );
        let text_width = (width - NAME[0] - layout.right).max(0) as u16;
        let rows = self.visible_rows(index);
        let scroll = state.scroll.min(state.items.len().saturating_sub(rows));
        for row in 0..rows {
            let i = scroll + row;
            let state = &self.states[index];
            let Some(item) = state.items.get(i) else {
                break;
            };
            let enabled = item.enabled && !state.disabled;
            let y = top + offset(row);
            let rect = [x, y, width, HEIGHT];
            background(canvas, &base, [x, y, width], SpriteStyle::default());
            let hover = enabled
                && index >= self.modal_start
                && self.pointer.is_some_and(|p| {
                    crate::input::contains(rect, p) && self.window_allows_hover(index, p)
                });
            // AD3652 和 AD37C3：选中边框在 190～255 间往返，指针所在行另叠加 120。
            let selected = enabled && state.selection == i as i32;
            if selected || hover {
                let phase = crate::animation::triangle_phase(self.elapsed_ms, 1000)?;
                let pulse = 190 + (65 * phase / 1000) as u8;
                for alpha in [selected.then_some(pulse), hover.then_some(120)]
                    .into_iter()
                    .flatten()
                {
                    background(
                        canvas,
                        &glow,
                        [x, y, width],
                        SpriteStyle {
                            effect: 2,
                            rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                            ..Default::default()
                        },
                    );
                }
            }
            let rgba = state.list_layout.as_ref().unwrap().colors[i];
            font.draw(
                canvas,
                &item.text,
                x + NAME[0],
                y + NAME[1],
                TextStyle {
                    string_id: 0,
                    width: text_width,
                    alignment: 0,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba,
                },
            )?;
            self.add_hit(
                index,
                i,
                rect,
                if enabled {
                    Action::ListRow(i)
                } else {
                    Action::Disabled
                },
            );
        }
        Ok(())
    }
}
