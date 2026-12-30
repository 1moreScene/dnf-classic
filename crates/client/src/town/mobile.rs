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

    /// 601090、79693A 和 63C3B1 共用普通层投影，只有当前可见的来源才提交屏幕效果。
    pub(crate) fn in_view(&self, position: [i32; 3]) -> bool {
        self.in_view_with_margin(position,[0;2])
    }
    /// 75000D..75009A 屏幕覆盖效果按实际画幅与技能给定的水平、纵向半径判断交集。
    pub(crate) fn in_view_with_margin(&self, position: [i32; 3], [dx,dy]:[i32;2]) -> bool {
        let [x, y] = self.screen_position(position, dnf_pvf::town::Layer::Normal);
        let view = self.screen_view();
        (view.left-dx..view.left + view.width+dx).contains(&x) && (-dy..HEIGHT+dy).contains(&y)
    }

    /// 仅用于离屏诊断保留地图，不在正式客户端启用探测性的补列。
    #[cfg(test)]
    pub(crate) fn audit_edges(
        &mut self,
        assets: &mut crate::assets::Assets,
        reflect: bool,
    ) -> anyhow::Result<()> {
        self.mobile_wide = true;
        self.mobile_town.reflect = reflect;
        self.extend_static_rows(assets, false)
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
mod tests {
    use super::*;
    use crate::{assets::Assets, canvas::Canvas, font::Font};
    use anyhow::{Result, ensure};
    use dnf_pvf::town::{Layer, Map};
    use std::path::Path;

    /// 物理像素、负坐标、左右裁剪和 UI 中心都走窗口使用的实际代码。
    #[test]
    fn viewport_and_clip() -> Result<()> {
        configure(20, 9);
        let mut c = Canvas::mobile()?;
        for [w, h] in [[2400, 1080], [2800, 1260], [1600, 720]] {
            assert_eq!(c.viewport(w, h), Some([0, 0, w, h]));
            assert_eq!(
                c.pointer(w as f64 / 2., h as f64 / 2., w, h),
                Some([320, 240])
            );
            assert_eq!(c.pointer(0., 0., w, h), None);
        }
        c.begin_frame();
        c.clear(0);
        c.clip(Some([-213, 0, 10, 12]));
        c.rect(-230, 0, 1200, 480, [255, 0, 0, 255]);
        c.clip(None);
        c.rect(853, 0, 1, 1, [0, 255, 0, 255]);
        c.mask_mobile_edges(true);
        c.finish_frame();
        assert_eq!(c.pixels[0], 0xff0000);
        assert_eq!(c.pixels[10], 0);
        assert_eq!(c.pixels[1066], 0x00ff00);
        assert_eq!(c.pointer(0., 0., 2400, 1080), Some([-213, 0]));
        assert_eq!(c.pointer(2399., 1079., 2400, 1080), Some([853, 479]));
        assert_eq!(c.pointer(0., 0., 1920, 1080), None);
        assert_eq!(
            Canvas::desktop()?.viewport(2400, 1080),
            Some([239, 0, 1921, 1080])
        );
        Ok(())
    }

    /// 使用实际入口页面、私人房间和桥面，验证桌面、iPhone 16 Pro Max 和最宽画幅的右缘按钮。
    #[test]
    fn mobile_pages() -> Result<()> {
        use crate::characters::{CharacterFlow, Page};
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        for name in [
            "town",
            "town-area",
            "town-object",
            "game-ui",
            "ui",
            "account",
            "channel",
        ] {
            assets.mount(&format!("{name}-resources.json"))?;
        }
        let mut font = Font::new(assets.font()?)?;
        let mut flow = CharacterFlow::new(&mut assets, &mut font, None)?;
        flow.state.channel = Some(dnf_protocol::channel::ChannelInfo {
            name: "洛兰".into(),
            number: 1,
            group: 0,
        });
        let dir = std::env::var_os("DNF_WIDE_CASES").map(std::path::PathBuf::from);
        for (w, h, expected) in [(1200, 675, 854), (2868, 1320, 1043), (2400, 1080, 1067)] {
            assert_eq!(configure(w, h), expected);
            let (w, h) = (w as usize, h as usize);
            let mut c = Canvas::mobile()?;
            assert_eq!(c.viewport(w, h), Some([0, 0, w, h]));
            for page in [
                Page::Login,
                Page::Register,
                Page::Select,
                Page::Create,
                Page::Channel,
            ] {
                assets.begin_frame();
                flow.state.page = page;
                let mut scene = flow.rebuild(&mut assets, &mut font)?;
                assert!(scene.mobile_wide);
                c.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut c)?;
                c.finish_frame();
                for x in [0, c.width - 1] {
                    let edge = c.pixels.chunks_exact(c.width).map(|row| row[x]);
                    assert!(edge.clone().any(|p| p != c.pixels[x]), "画面侧边未覆盖");
                }
                if let Some(dir) = &dir {
                    c.save(&dir.join(format!("{page:?}-{expected}.png")))?;
                }
                assets.finish_frame();
            }
            for name in [
                "gate_hendon",
                "d_hendon",
                "hendon2north",
                "sky_westcoast",
                "sky_westcoast2",
                "hendon_ura",
                "d_stormpass",
                "d_stormpass2",
            ] {
                assets.begin_frame();
                let area = if name.starts_with("d_stormpass") {
                    "stormpass"
                } else {
                    "hendonmyre"
                };
                let path = format!("map/{area}/{name}.map");
                let map = Map::parse(&assets.pvf.read(&path)?)?;
                let mut world = MapScene::load(&mut assets, path, map, vec![], None)?;
                world.enable_mobile_town(&mut assets)?;
                assert!(world.mobile_wide);
                let mut scene = world.scene(&mut assets)?;
                flow.test_mobile_title(&mut scene, &mut assets, &mut font)?;
                c.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut c)?;
                c.finish_frame();
                for x in [0, c.width - 1] {
                    let edge = c.pixels.chunks_exact(c.width).map(|row| row[x]);
                    assert!(edge.clone().any(|p| p != c.pixels[x]), "画面侧边未覆盖");
                }
                if let Some(dir) = &dir {
                    c.save(&dir.join(format!("{name}-{expected}.png")))?;
                }
                let id = scene.find("claim:open")?;
                let [x, y] = scene.state(id)?.position;
                let shift = expected - VIEW_WIDTH - inset();
                assert_eq!(
                    scene.state(scene.find("channel-orb")?)?.position[0],
                    600 + shift
                );
                let point = c.pointer(
                    (x + inset() + 8) as f64 * w as f64 / expected as f64,
                    (y + 8) as f64 * h as f64 / HEIGHT as f64,
                    w,
                    h,
                );
                scene.pointer_move(Some([x + 8 - shift, y + 8]), &mut font)?;
                assert_ne!(scene.hit(), Some((id.index(), 0)));
                // 上一处悬停仍在旧位置，首个触摸事件必须直接命中移动后的控件。
                use crate::window::TouchPhase;
                let mut finger = None;
                for phase in [TouchPhase::Started, TouchPhase::Ended] {
                    assert!(crate::touch_pad::pointer(&mut finger, &mut scene, &mut font, 1, phase, point)?);
                    assert_eq!(scene.hit(), Some((id.index(), 0)));
                }
                let report = scene.render(&mut assets, &mut font, &mut c)?;
                assert!(scene.pointer.is_none());
                assert!(report.cursor.is_none_or(|cursor| !cursor.visible));
                assets.finish_frame();
            }
        }
        Ok(())
    }

    /// 复用真实副本入口核对两种地图和战斗评分。
    #[test]
    fn dungeon_hud() -> Result<()> {
        crate::dungeon::minimap::mobile_hud()
    }

    /// 后画图片的透明留白跨过半行文字时，物理字形与未叠图时逐像素相同。
    #[test]
    fn text_transparent_overlap() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let assets = Assets::open(&root)?;
        let mut font = Font::new(assets.font()?)?;
        configure(1988, 1130);
        let mut c = Canvas::mobile()?;
        let mut pixels = vec![[0; 4]; 64 * 36];
        pixels[32 * 64..].fill([200, 125, 70, 255]);
        let sprite = crate::assets::Sprite {
            width: 64,
            height: 36,
            trim: [0; 2],
            canvas: [64, 36],
            pixels: std::sync::Arc::new(pixels),
            additive: Default::default(),
            raster: Default::default(),
        };
        let mut render = |overlap| -> Result<_> {
            c.begin_frame();
            c.begin_text(1988, 1130);
            c.clear(0x986337);
            font.draw(
                &mut c,
                "Lv.60 剑圣    修理商德利拉",
                12,
                10,
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 300,
                    alignment: 0,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: [255; 4],
                },
            )?;
            if overlap {
                c.sprite(&sprite, 45, 0);
            }
            c.finish_text();
            c.finish_frame();
            if overlap && let Some(folder) = std::env::var_os("DNF_WIDE_CASES") {
                c.save_physical(&Path::new(&folder).join("text-overlap.png"))?;
            }
            Ok(c.text_pixels().to_vec())
        };
        let clean = render(false)?;
        assert!(clean.iter().any(|&p| p != 0));
        assert!(clean == render(true)?, "透明留白导致一部分字形退出物理文字层");
        Ok(())
    }

    /// 对比同一文字连续提交、移动、窗口覆盖、再显示和改变视口时的合成结果。
    #[test]
    fn text_cache() -> Result<()> {
        configure(20, 9);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let assets = Assets::open(&root)?;
        let mut font = Font::new(assets.font()?)?;
        let mut c = Canvas::mobile()?;
        let mut render = |x, covered, w, h| -> Result<_> {
            c.begin_frame();
            c.begin_text(w, h);
            c.clear(0);
            font.draw(
                &mut c,
                "洛兰",
                x,
                20,
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 100,
                    alignment: 0,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: [255; 4],
                },
            )?;
            if covered {
                c.rect(0, 0, 200, 100, [1, 2, 3, 255]);
            }
            c.finish_text();
            c.finish_frame();
            Ok((c.text_revision(), c.text_pixels().to_vec()))
        };
        let a = render(12, false, 2400, 1080)?;
        assert!(a.1.iter().any(|&v| v != 0));
        assert_eq!(a, render(12, false, 2400, 1080)?);
        assert_ne!(a.1, render(14, false, 2400, 1080)?.1);
        assert!(render(12, true, 2400, 1080)?.1.iter().all(|&v| v == 0));
        assert_eq!(a.1, render(12, false, 2400, 1080)?.1);
        assert_ne!(a.1, render(12, false, 2800, 1260)?.1);
        Ok(())
    }

    /// 遍历原版城镇登记表，包括共用地图的不同区域，检查两种端点宽度。
    #[test]
    fn town_areas() -> Result<()> {
        use dnf_pvf::town::Town;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        for name in [
            "town",
            "town-area",
            "town-object",
            "town-player",
            "ui",
            "game-ui",
        ] {
            assets.mount(&format!("{name}-resources.json"))?;
        }
        let ids = dnf_pvf::appearance::numbered_paths(&assets.pvf.read("town/town.lst")?)?;
        let mut font = Font::new(assets.font()?)?;
        let mut count = 0;
        let dir = std::env::var_os("DNF_WIDE_CASES").map(std::path::PathBuf::from);
        for &id in ids.keys() {
            let town = Town::load(&assets.pvf, id.try_into()?)?;
            for area in &town.areas {
                assets.begin_frame();
                let (path, map) = Map::load(&assets.pvf, area)?;
                let mut world = MapScene::load(&mut assets, path.clone(), map, vec![], None)?;
                world.enable_mobile_town(&mut assets)?;
                ensure!(world.mobile_wide, "城镇未启用宽屏 {path}");
                {
                    for (w, h) in [(16, 9), (2560, 1456), (2400, 1080)] {
                        let width = configure(w, h);
                        let mut c = Canvas::mobile()?;
                        let mut scene = world.scene(&mut assets)?;
                        c.begin_frame();
                        scene.render_frame(&mut assets, &mut font, &mut c)?;
                        c.finish_frame();
                        if let Some(folder) = &dir {
                            let name = Path::new(&path).file_stem().unwrap().to_string_lossy();
                            c.save(&folder.join(format!("town-{name}-{width}.png")))?;
                        }
                        for x in 0..c.width {
                            ensure!(
                                !c.pixels
                                    .chunks_exact(c.width)
                                    .take(HEIGHT as usize / 2)
                                    .all(|row| row[x] == 0x27232b),
                                "城镇背景缺列 {path} x={x}"
                            );
                            ensure!(
                                c.pixels
                                    .chunks_exact(c.width)
                                    .any(|row| row[x] != c.pixels[x]),
                                "未绘制城镇边界 {path} {x}"
                            );
                        }
                    }
                }
                count += 1;
                assets.finish_frame();
            }
        }
        eprintln!("mobile town areas {count}");
        Ok(())
    }

    /// 两幅宽屏使用相同的世界投影，逐行核对补列前后原地图范围内的全部像素。
    #[test]
    fn map_pixels() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        let dir = std::env::var_os("DNF_WIDE_CASES").map(std::path::PathBuf::from);
        let packs = if let Some(folder) = &dir {
            std::fs::read_to_string(folder.join("packs.txt"))?
        } else {
            "town\ntown-area\ntown-object\ndungeon\ndungeon-maps\ndungeon-entry\ndungeon-breakable\ndungeon-mechanism".into()
        };
        for name in packs.lines() {
            assets.mount(&format!("{name}-resources.json"))?;
        }
        let mut font = Font::new(assets.font()?)?;
        configure(20, 9);
        let mut plain = Canvas::mobile()?;
        let mut wide = Canvas::mobile()?;
        let gpu = std::env::var_os("DNF_WIDE_GPU").is_some();
        let mut wide_read = gpu.then(|| wide.map_readback()).transpose()?;
        let mut base_read = gpu.then(|| plain.map_readback()).transpose()?;
        let cases = if let Some(folder) = &dir {
            std::fs::read_to_string(folder.join("cases.txt"))?
        } else {
            "1\tmap/mirkwooddeep/409.map\n1\tmap/draconiantower/(2,0)d1601.map\n1\tmap/sunderland/s601.map".to_owned()
        };
        let mut counts = [0usize; 3];
        for line in cases.lines() {
            let (allowed, path) = line.split_once('\t').unwrap();
            assets.begin_frame();
            let map = Map::parse(&assets.pvf.read(path)?)?;
            let mut world = MapScene::load(&mut assets, path.to_owned(), map, vec![], None)?;
            let width = world.tiles.len() as i32 * TILE_WIDTH;
            let focus = matches!(
                path,
                "map/mirkwooddeep/409.map"
                    | "map/draconiantower/(2,0)d1601.map"
                    | "map/sunderland/s601.map"
                    | "map/genteastgate/06normal(2,2).map"
                    | "map/outergent/06normal1(1,0).map"
                    | "map/outergent/02easy1(1,2).map"
                    | "map/outergent/03easy1(3,2).map"
                    | "map/outergent/10hard(0,1).map"
            );
            let mut views = vec![(0, 0)];
            if focus {
                views.extend([
                    ((width - VIEW_WIDTH) / 2, 10500),
                    (width - VIEW_WIDTH, 39999),
                ]);
            }
            for (x, ms) in views {
                world.camera = [x, 0];
                let logical = world.logical_position([330, 220, 0], Layer::Normal);
                world.enable_mobile_view(&mut assets)?;
                assert_eq!(
                    world.logical_position([330, 220, 0], Layer::Normal),
                    logical
                );
                ensure!(world.mobile_wide == (allowed == "1"), "宽屏选择 {path}");
                if width >= WIDTH {
                    ensure!(world.mobile_edges.is_empty(), "原图足宽时不应再补列 {path}");
                }
                let enabled = world.mobile_wide;
                let cam = if enabled { world.mobile_camera_x() } else { x };
                for point in [[0, 0], [width / 2, 233], [width - 1, 300]] {
                    let pos = world.screen_position([point[0], point[1], 0], Layer::Normal);
                    assert_eq!(world.ground_position(pos), point);
                }
                // 保留同一宽屏相机和背景滚动，仅移除补列、边缘减光。
                let mut original = world.scene(&mut assets)?;
                original.mobile_edges.clear();
                world.install_reference_backing(&mut original);
                original.advance(ms);
                plain.begin_frame();
                if gpu {
                    plain.gpu_recording = true;
                }
                if std::env::var_os("DNF_WIDE_TRACE").is_some() {
                    eprintln!("{} {path} {ms}", plain.width);
                }
                original.render_frame(&mut assets, &mut font, &mut plain)?;
                if let Some(draw) = &mut base_read {
                    draw(&mut plain)?;
                } else {
                    plain.finish_frame();
                }
                let mut scene = world.scene(&mut assets)?;
                scene.advance(ms);
                wide.begin_frame();
                if gpu {
                    wide.gpu_recording = true;
                }
                if std::env::var_os("DNF_WIDE_TRACE").is_some() {
                    eprintln!("wide {path} {ms}");
                }
                scene.render_frame(&mut assets, &mut font, &mut wide)?;
                if let Some(draw) = &mut wide_read {
                    draw(&mut wide)?;
                } else {
                    wide.finish_frame();
                }
                assert_eq!(world.camera, [x, 0]);
                let (start, end) = if enabled {
                    (0, (width - cam).min(WIDTH) as usize)
                } else {
                    (inset() as usize, (inset() + VIEW_WIDTH) as usize)
                };
                // 以墙面原锚点为界。第一列实际起于世界 x=1 时，补列还覆盖 x=0 的背景缝。
                let mut skip = if enabled { (-cam).max(0) as usize } else { 0 };
                if enabled && cam < 0 {
                    for (&i, offsets) in &world.mobile_edges {
                        if offsets.contains(&-TILE_WIDTH) {
                            let a = &world.map_visuals[i];
                            let clip = assets.animation(&a.path)?;
                            let f = &clip.frames[0];
                            let (p, k) = f.image.as_ref().unwrap();
                            let left =
                                a.position[0] + f.position[0] + assets.sprite(p, *k)?.trim[0];
                            if !(-TILE_WIDTH..=1).contains(&left){continue;}
                            skip = skip.max((left - cam).max(0) as usize);
                        }
                    }
                }
                for (y, (row, old)) in wide
                    .pixels
                    .chunks_exact(WIDTH as usize)
                    .zip(plain.pixels.chunks_exact(plain.width))
                    .enumerate()
                {
                    if let Some(i) = row[start + skip..end]
                        .iter()
                        .zip(&old[start + skip..end])
                        .position(|(a, b)| a != b)
                    {
                        anyhow::bail!("像素差异 {path} x={} y={y} cam={cam} ms={ms}", i + skip);
                    }
                    if !enabled {
                        assert!(
                            row[..start]
                                .iter()
                                .chain(&row[end..])
                                .all(|p| *p == 0x101010)
                        );
                    }
                }
                if focus && let Some(folder) = &dir {
                    let name = Path::new(path).file_stem().unwrap().to_string_lossy();
                    wide.save(&folder.join(format!("{name}-{ms}.png")))?;
                }
                if ms == 0 {
                    counts[if !enabled {
                        0
                    } else if width < WIDTH {
                        1
                    } else {
                        2
                    }] += 1;
                }
            }
            assets.finish_frame();
        }
        eprintln!("mobile maps {counts:?}");
        Ok(())
    }
}
