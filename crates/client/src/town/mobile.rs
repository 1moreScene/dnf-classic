//! 横屏投影读取 PVF 声明的世界宽度与通行范围，不在场景内改写坐标。
use super::{MapScene, TILE_WIDTH, Tile, VIEW_WIDTH};

pub(crate) const HEIGHT: i32 = 480;
pub(crate) const WIDTH: i32 = (HEIGHT * 20 + 8) / 9;
thread_local! {
    // 每个窗口线程独立构建场景、投影与命中，测试线程也不共享尺寸。
    static CURRENT: std::cell::Cell<i32> = const { std::cell::Cell::new(
        if cfg!(mobile_platform) { WIDTH } else { (HEIGHT * 16 + 8) / 9 }
    ) };
    static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(cfg!(any(test, mobile_platform))) };
}

/// 游戏窗口、离屏回放和测试场景使用相同的宽屏投影。
pub(crate) fn active() -> bool { ACTIVE.get() }

/// 480 行换算到 16∶9 时向上取整，最终按窗口物理像素等比例呈现。
#[cfg(any(test, not(mobile_platform)))]
pub(crate) fn configure_desktop() {
    ACTIVE.set(true);
    configure(16,9);
}

/// 横屏按实际宽高比展开，480 行不变；超过约定的 20:9 不再暴露额外地图。
pub(crate) fn configure(w: u32, h: u32) -> i32 {
    if w != 0 && h != 0 {
        let columns = (u64::from(w) * HEIGHT as u64).div_ceil(u64::from(h));
        CURRENT.set(columns.clamp(VIEW_WIDTH as u64, WIDTH as u64) as i32);
    }
    width()
}

/// 当前窗口可以显示的逻辑列数。
pub(crate) fn width() -> i32 {
    CURRENT.get()
}

/// 旧界面保持在中央，多出的一列分给右侧。
pub(crate) fn inset() -> i32 {
    (width() - VIEW_WIDTH) / 2
}

/// 以居中界面为坐标系的可见画幅。右边界独立由宽度推算，保留奇数宽度的末列。
#[derive(Clone, Copy)]
pub(crate) struct ScreenView {
    pub left: i32,
    pub width: i32,
}

impl ScreenView {
    /// 保留画幅的地图和过场仍只显示中央 640 列。
    pub(crate) fn new(wide: bool, width: i32) -> Self {
        let width = if wide { width } else { VIEW_WIDTH };
        Self { left: -(width - VIEW_WIDTH) / 2, width }
    }

    /// 以屏幕点为锚的特效只换算横向位置，避免将眼睛和旋转光芒拉宽。
    pub(crate) fn point(self, [x, y]: [i32; 2]) -> [i32; 2] {
        [self.left + (x * self.width + VIEW_WIDTH / 2).div_euclid(VIEW_WIDTH), y]
    }

    /// 屏幕层从首列开始，按实际列数展开原 ANI 的 IMAGE RATE，纵向仍为原来的 480 行。
    pub(crate) fn fill(self, scale: &mut [f32; 2]) -> [i32; 2] {
        scale[0] *= self.width as f32 / VIEW_WIDTH as f32;
        [self.left, 0]
    }
}

/// 城镇边缘只保存装图时验证过的绘制参数。副本始终沿用原有审计结果。
#[derive(Default)]
pub(super) struct TownEdges {
    pub(super) terrain: Option<super::panorama::Terrain>,
    pub(super) reflect: bool,
    pub(super) right_panel: i32,
    // MAP 的静态墙段索引和地图外的装饰锚点。门框本身不进入续画清单。
    pub(super) gate_wall: Option<(usize, [i32; 3])>,
}

/// 单帧墙段与门框都按 ANI 的帧偏移和 IMG 实际裁剪确定边界。
fn static_column(
    assets: &mut crate::assets::Assets,
    path: &str,
) -> anyhow::Result<Option<([i32; 2], crate::assets::Sprite)>> {
    let clip = assets.animation(path)?;
    let [frame] = clip.frames.as_slice() else { return Ok(None) };
    let Some((image, index)) = &frame.image else { return Ok(None) };
    let sprite = assets.sprite(image, *index)?;
    if sprite.width != TILE_WIDTH as usize
        || frame.scale != [1.; 2]
        || frame.rotation != 0.
        || frame.flip != 0
        || frame.clip.is_some()
    {
        return Ok(None);
    }
    let offset = [frame.position[0] + sprite.trim[0], frame.position[1] + sprite.trim[1]];
    Ok(Some((offset, sprite)))
}

impl MapScene {
    /// 地图坐标已扣除 UI 留边，屏幕效果的原点和地面裁剪必须使用同一范围。
    pub(crate) fn screen_view(&self) -> ScreenView {
        ScreenView::new(self.mobile_wide, width())
    }

    /// 600FC9 的检查分支、79693A 和 63C3B1 共用普通层投影。ACT 闪屏跳过视口检查。
    pub(crate) fn in_view(&self, position: [i32; 3]) -> bool {
        self.in_view_with_margin(position,[0;2])
    }
    /// 75000D..75009A 屏幕覆盖效果按实际画幅与技能给定的水平、纵向半径判断交集。
    pub(crate) fn in_view_with_margin(&self, position: [i32; 3], [dx,dy]:[i32;2]) -> bool {
        let [x, y] = self.screen_position(position, dnf_pvf::town::Layer::Normal);
        let view = self.screen_view();
        (view.left-dx..view.left + view.width+dx).contains(&x) && (-dy..HEIGHT+dy).contains(&y)
    }

    /// 副本按实际视口取原图。原图不足部分单独准备静态地形，不扩大通行图。
    pub(crate) fn enable_mobile_view(
        &mut self,
        assets: &mut crate::assets::Assets,
    ) -> anyhow::Result<()> {
        self.mobile_wide = self.tiles.len() as i32 * TILE_WIDTH + 2 * TILE_WIDTH >= WIDTH;
        self.extend_static_rows(assets, false)?;
        if self.mobile_wide && self.mobile_town.terrain.is_none() {
            self.prepare_terrain(assets, self.can_expand())?;
        }
        Ok(())
    }

    /// 城镇使用自身的图块和背景声明，独立于副本的审计清单。
    pub(crate) fn enable_mobile_town(
        &mut self,
        assets: &mut crate::assets::Assets,
    ) -> anyhow::Result<()> {
        let n = self.tiles.len();
        let span = n as i32 * TILE_WIDTH;
        self.mobile_town = TownEdges::default();
        self.mobile_wide = self.can_expand();
        if span >= WIDTH {
            return Ok(());
        }
        if !self.mobile_wide && span + TILE_WIDTH >= WIDTH {
            // 当前视口足宽时直接使用原列，超出部分只反射贴边地形。
            self.mobile_wide = true;
            self.mobile_town.reflect = true;
        }
        self.extend_static_rows(assets, true)
    }

    /// 上门独占最外一列时，按门框的外缘和顶边对齐同层墙段，只在地图范围以外续画。
    fn outside_gate_wall(
        &self,
        assets: &mut crate::assets::Assets,
        row: &[(i32, usize)],
    ) -> anyhow::Result<Option<(usize, [i32; 3])>> {
        use dnf_pvf::town::Layer;
        let span = self.tiles.len() as i32 * TILE_WIDTH;
        if row.len() + 1 != self.tiles.len()
            || !row.windows(2).all(|w| w[1].0 - w[0].0 == TILE_WIDTH)
            || self.map_visuals[row[0].1].layer != Layer::Closeback
        {
            return Ok(None);
        }
        let (gap, outside) = match row[0].0 {
            TILE_WIDTH => (0, -TILE_WIDTH),
            0 => (span - TILE_WIDTH, span),
            _ => return Ok(None),
        };
        let Some([_, _, [x, y], _]) = self.map.dungeon.pathgate_pos else { return Ok(None) };
        let Some(frame) = self.objects.iter()
            .filter(|o| o.position == [x, y, 0] && o.map_row.is_none())
            .filter_map(|o| o.animations.first())
            .find(|a| a.layer == Layer::Closeback)
        else { return Ok(None) };
        let Some(([dx, dy], _)) = static_column(assets, &frame.path)? else { return Ok(None) };
        if x + dx != gap {
            return Ok(None);
        }
        // 破损墙段的缺口会露出后景。优先选原排内不透明像素占比最高的完整墙段。
        let mut best = None;
        for &(_, index) in row {
            let a = &self.map_visuals[index];
            let Some(([ox, oy], sprite)) = static_column(assets, &a.path)? else { continue };
            let opaque = sprite.pixels.iter().filter(|p| p[3] == 255).count();
            if opaque == 0 {
                continue;
            }
            let coverage = opaque as f64 / sprite.pixels.len() as f64;
            if best.as_ref().is_none_or(|&(score, _, _)| coverage > score) {
                best = Some((coverage, index, [outside - ox, y + dy - oy, 0]));
            }
        }
        Ok(best.map(|(_, index, position)| (index, position)))
    }

    /// 按图层、锚点和实际像素位置识别完整横排，允许同一排使用不同的墙面图案。
    fn extend_static_rows(
        &mut self,
        assets: &mut crate::assets::Assets,
        town: bool,
    ) -> anyhow::Result<()> {
        let n = self.tiles.len();
        self.mobile_edges.clear();
        self.mobile_town.gate_wall = None;
        if !self.mobile_wide || n as i32 * TILE_WIDTH >= WIDTH {
            return Ok(());
        }
        // 有些围墙和桥沿以单帧 ANI 逐列声明。只对整排铺满地图的图像补画两端。
        let mut rows = std::collections::BTreeMap::new();
        for (index, a) in self.map_visuals.iter().enumerate() {
            if !matches!(
                a.layer,
                dnf_pvf::town::Layer::Bottom | dnf_pvf::town::Layer::Closeback
            ) && !town
            {
                continue;
            }
            let [x, y, z] = a.position;
            let Some(([dx, _], _)) = static_column(assets, &a.path)? else { continue };
            let left = x + dx;
            rows.entry((a.layer.draw_order(), y, z))
                .or_insert_with(Vec::new)
                .push((left, index));
        }
        if !town {
            self.extend_scenery(assets)?;
        }
        for mut row in rows.into_values() {
            if row.len() < 2 {
                continue;
            }
            row.sort_unstable();
            // 副本的近景墙可比地砖多出一列，或在中间留有原版缺口。
            // 只续画已经抵达边沿的部分，不覆盖缺口和跨界的已有墙面。
            if !town
                && row.windows(2).all(|w| {
                    let step = w[1].0 - w[0].0;
                    step >= TILE_WIDTH - 1 && (step + 1) % TILE_WIDTH <= 2
                })
            {
                let (left, i) = row[0];
                let (right, j) = *row.last().unwrap();
                if self.mobile_town.gate_wall.is_none() {
                    self.mobile_town.gate_wall = self.outside_gate_wall(assets, &row)?;
                }
                if left <= 1 && left > -TILE_WIDTH {
                    self.mobile_edges.insert(i, vec![-TILE_WIDTH]);
                }
                // 上门占据首列时，借用本排完整墙段延伸到地图外，不能再绘制一个门。
                if left == TILE_WIDTH && right >= n as i32 * TILE_WIDTH {
                    self.mobile_edges.insert(j, vec![-TILE_WIDTH-right]);
                }
                let end = right + TILE_WIDTH - n as i32 * TILE_WIDTH;
                if end >= -1 && end < TILE_WIDTH {
                    self.mobile_edges.insert(j, vec![TILE_WIDTH]);
                }
                continue;
            }
            if row.len() != n {
                continue;
            }
            // 桥面最后两列相交一个像素，保持原锚点不动，在最外侧紧接下一列。
            if row
                .iter()
                .enumerate()
                .all(|(i, (x, _))| x.abs_diff(i as i32 * TILE_WIDTH) <= 1)
            {
                self.mobile_edges.insert(row[0].1, vec![-TILE_WIDTH]);
                self.mobile_edges.insert(row[n - 1].1, vec![TILE_WIDTH]);
            }
        }
        Ok(())
    }

    /// 宽图不补列；窄图只允许在两端各延伸一列同种图块。
    pub(super) fn can_expand(&self) -> bool {
        let n = self.tiles.len();
        let repeated = |row: &[Tile]| {
            row.len() == n
                && row[0].images == row[1].images
                && row[n - 1].images == row[n - 2].images
        };
        n as i32 * TILE_WIDTH >= WIDTH
            || (n >= 2
                && n as i32 * TILE_WIDTH + TILE_WIDTH * 2 >= WIDTH
                && repeated(&self.tiles)
                && self.extended_tiles.chunks(n).all(repeated))
    }

    /// 固定面板只在宽屏世界中预留位置，旧画幅的场景和命中范围不变。
    pub(super) fn right_panel_width(&self) -> i32 {
        if width() > VIEW_WIDTH { self.mobile_town.right_panel } else { 0 }
    }

    /// 在足宽地图的左右边界向内收镜，窄图居中。原相机值不回写。
    pub(super) fn mobile_camera_x(&self) -> i32 {
        let span = self.tiles.len() as i32 * TILE_WIDTH;
        let end = span - width();
        let panel = self.right_panel_width();
        if panel > 0 && span > VIEW_WIDTH {
            // 面板只占住右侧画面。按左右尽头换算相机行程，脚底投影和点击反算仍以像素为单位。
            let travel = (end + panel).max(0);
            let last = span - VIEW_WIDTH;
            let x = i64::from(self.camera[0].clamp(0, last)) * i64::from(travel);
            return ((x + i64::from(last / 2)) / i64::from(last)) as i32;
        }
        if end < 0 {
            end.div_euclid(2)
        } else {
            (self.camera[0] - inset()).clamp(0, end)
        }
    }
}

#[cfg(test)]
#[path = "mobile_test.rs"]
mod tests;

#[cfg(test)]
include!("mobile_support_test.rs");
