//! 副本宽屏的装图缓存。只取已装入的地形和静态背景，不复制场景对象与通道。
mod adjacent;
use super::{
    MapScene, TILE_WIDTH, WORLD_Y_OFFSET,
    mobile::{self, HEIGHT, WIDTH},
};
use crate::{
    assets::{Assets, Sprite},
    canvas::Canvas,
    scene::Scene,
};
use anyhow::Result;
use dnf_pvf::town::Layer;

const COL: usize = TILE_WIDTH as usize;
type Color = [u8; 4];

/// 仅在装图时分配。画面复制 Sprite 时共享像素、软件行缓存及 GPU 纹理。
fn sprite(width: usize, pixels: Vec<Color>) -> Sprite {
    let height = pixels.len() / width;
    Sprite {
        width,
        height,
        canvas: [width as i32, height as i32],
        trim: [0, 0],
        pixels: std::sync::Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
    }
}

#[derive(Clone, Default)]
pub(super) struct Terrain {
    pub(super) sides: Option<[Sprite; 2]>,
    pub(super) panel_floor: Option<Sprite>,
    // 普通砖比视口矮时，在最后一排扩展砖之后续接同一段实心崖壁。
    lower: Option<Sprite>,
    backing: Option<Sprite>,
    backdrop: Vec<(Layer, Sprite)>,
    shade: Option<[Sprite; 2]>,
}

pub(crate) struct View {
    data: Terrain,
    origin: [i32; 2],
    backdrop_x: Vec<i32>,
    span: i32,
}

impl View {
    /// 最底层只在原有各层都缺像素时可见，按世界坐标与地面同步。
    pub(crate) fn back(&self, c: &mut Canvas) {
        for ((_, s), &start) in self.data.backdrop.iter().zip(&self.backdrop_x) {
            let step = s.width as i32;
            let mut x = start;
            while x > -c.origin_x() {
                x -= step;
            }
            while x < c.width as i32 - c.origin_x() {
                c.sprite(s, x, self.origin[1]);
                x += step;
            }
        }
        if let Some(s) = &self.data.backing {
            let mut x = self.origin[0];
            while x > -c.origin_x() {
                x -= s.width as i32;
            }
            while x < c.width as i32 - c.origin_x() {
                c.sprite(s, x, self.origin[1]);
                x += s.width as i32;
            }
        }
    }

    /// 材质边列先于地图近景和所有角色绘制，保证墙段可以正常遮挡地面。
    pub(crate) fn sides(&self, c: &mut Canvas) {
        if let Some([l, r]) = &self.data.sides {
            let [x, y] = self.origin;
            c.sprite(l, x - l.width as i32, y);
            c.sprite(r, x + self.span, y);
        }
        if let Some(lower) = &self.data.lower {
            c.sprite(lower, self.origin[0], self.origin[1]);
        }
        if let Some(floor) = &self.data.panel_floor {
            c.sprite(floor, self.origin[0] + self.span - TILE_WIDTH, self.origin[1]);
        }
    }

    /// 向地图外逐渐减光，区分门外的装饰区域。原图内的地面和 HUD 不参与。
    pub(crate) fn shade(&self, c: &mut Canvas) {
        if let Some([l, r]) = &self.data.shade {
            c.sprite(l, self.origin[0] - l.width as i32, 0);
            c.sprite(r, self.origin[0] + self.span, 0);
        }
    }
}

/// 从同一横排选择同方向的衔接列。比较一小段原图而非单个像素，稳定砖缝和图案周期。
fn period(rows: &[Color], width: usize, right: bool, need: usize, limit: usize) -> usize {
    let at = |d: usize| if right { width - 1 - d } else { d };
    let overlap = width / COL;
    let score = |step: usize| {
        rows.chunks_exact(width)
            .step_by(2)
            .map(|row| {
                (0..overlap)
                    .map(|j| {
                        let a = row[at(j)];
                        let b = row[at(step + j)];
                        a.iter()
                            .zip(b)
                            .map(|(x, y)| u64::from(x.abs_diff(y)))
                            .sum::<u64>()
                    })
                    .sum::<u64>()
            })
            .sum::<u64>()
    };
    // 地砖原生周期匹配时不搜索远处图案，避免把中间的独立装饰带到两端。
    if need <= COL && score(COL) == 0 {
        return COL;
    }
    (need..=limit)
        .min_by_key(|&x| (score(x), x.abs_diff(COL)))
        .unwrap_or(COL)
}

/// 在原地图以外衔接普通行和扩展行。输出始终和原图同向，边缝只在补入侧过渡。
fn continuation(tile: &[Color], width: usize, height: usize, base: usize, need: usize, right: bool) -> Sprite {
    let mut out = vec![[0; 4]; need * height];
    let edge = if right { width - 1 } else { 0 };
    let mut y = 0;
    while y < height {
        let end = (y + if y == 0 {
            base
        } else {
            WORLD_Y_OFFSET as usize
        })
        .min(height);
        let part = &tile[y * width..end * width];
        // 斜坡相邻两行会把完全相同的地砖左右错开一列。只有整列含不透明像素、
        // 与邻行内侧地砖逐点一致且本行不是平铺时，才沿斜向取下一列。
        let edge_x = if right { width - COL } else { 0 };
        let inner_x = if right { width - 2 * COL } else { COL };
        let same = |other: usize| {
            part.chunks_exact(width).enumerate().all(|(j, row)| {
                let start = (other + j) * width + inner_x;
                row[edge_x..edge_x + COL] == tile[start..start + COL]
            })
        };
        let step_y = WORLD_Y_OFFSET as usize;
        let diagonal = if y >= base && !same(y)
            && part.chunks_exact(width).any(|row| row[edge_x..edge_x + COL].iter().any(|p| p[3] == 255))
        {
            [y.checked_add(step_y), y.checked_sub(step_y)].into_iter().flatten()
                .find(|&v| v >= base && v + end - y <= height && same(v))
        } else {
            None
        };
        let step = if diagonal.is_some() { COL } else { period(part, width, right, need, 2 * COL) };
        for (j, row) in part.chunks_exact(width).enumerate() {
            for d in 0..need {
                let target = if right { d } else { need - 1 - d };
                let from = if right {
                    width - step + d
                } else {
                    step - 1 - d
                };
                let mut color = if let Some(other) = diagonal {
                    tile[(other + j) * width + from]
                } else {
                    row[from]
                };
                // 非重复材质在原边缘保留原来的轮廓，过渡宽度取一格地砖的宽度。
                let blend = COL / 14;
                if d < blend && diagonal.is_none() && (step != COL || color[3] != row[edge][3]) {
                    for (ch, v) in color.iter_mut().zip(row[edge]) {
                        *ch = ((usize::from(*ch) * d + usize::from(v) * (blend - d)) / blend) as u8;
                    }
                }
                out[(y + j) * need + target] = color;
            }
        }
        y = end;
    }
    sprite(need, out)
}

/// 把原地砖按 IMG 的真实裁剪位置叠入静态边列采样图，透明区域继续透出远景。
fn stamp(dst: &mut [Color], width: usize, s: &Sprite, x: i32, y: i32) {
    let left = x + s.trim[0];
    let top = y + s.trim[1];
    let start = (-left).max(0) as usize;
    let end = (width as i32 - left).clamp(0, s.width as i32) as usize;
    if start >= end {
        return;
    }
    for (j, row) in s.pixels.chunks_exact(s.width).enumerate() {
        let dy = top + j as i32;
        if dy < 0 || dy as usize >= dst.len() / width {
            continue;
        }
        let at = dy as usize * width + (left + start as i32) as usize;
        for (p, &v) in dst[at..].iter_mut().zip(&row[start..end]) {
            if v[3] == 0 {
                continue;
            }
            if v[3] == 255 || p[3] == 0 {
                *p = v;
                continue;
            }
            let a = u32::from(v[3]) * 255;
            let b = u32::from(p[3]) * (255 - u32::from(v[3]));
            for i in 0..3 {
                p[i] = ((u32::from(v[i]) * a + u32::from(p[i]) * b) / (a + b)) as u8;
            }
            p[3] = ((a + b) / 255) as u8;
        }
    }
}

impl MapScene {
    /// 末砖截断的装饰不能在面板下重复。匹配整段相邻地面，保留吊灯、栏杆和地板的共同相位。
    pub(super) fn prepare_panel_floor(&mut self, assets: &mut Assets, panel: usize) -> Result<()> {
        let width = self.tiles.len().saturating_sub(1) * COL;
        let need = panel + COL;
        if width < need + COL || !self.extended_tiles.is_empty() {
            return Ok(());
        }
        let mut rows = vec![[0; 4]; width * HEIGHT as usize];
        for (column, tile) in self.tiles.iter().take(width / COL).enumerate() {
            for (image, index) in &tile.images {
                if !image.is_empty() {
                    stamp(&mut rows, width, &assets.sprite(image, *index)?, (column * COL) as i32, 0);
                }
            }
        }
        let step = period(&rows, width, true, need, width - COL);
        let mut pixels = Vec::with_capacity(need * HEIGHT as usize);
        for row in rows.chunks_exact(width) {
            pixels.extend_from_slice(&row[width - step..width - step + need]);
        }
        self.mobile_town.terrain.get_or_insert_with(Terrain::default)
            .panel_floor = Some(sprite(need, pixels));
        Ok(())
    }

    /// 等待室和战场共用。按远景定帧的实际裁剪宽度续画底层，保留原动画的画布周期和滚动率。
    pub(crate) fn prepare_trimmed_backdrop(&mut self, assets: &mut Assets) -> Result<()> {
        for bg in &self.map.background_animations {
            if bg.layer != Layer::Distantback || !bg.below {
                continue;
            }
            let clip = assets.animation(&super::resolve(&self.map_path, &bg.path)?)?;
            let [frame] = clip.frames.as_slice() else { continue };
            if frame.scale != [1.; 2] || frame.rotation != 0. || frame.flip != 0 || frame.clip.is_some() {
                continue;
            }
            let Some((path, index)) = &frame.image else { continue };
            let mut image = assets.sprite(path, *index)?;
            if image.width == 0 || image.width as i32 >= image.canvas[0] {
                continue;
            }
            image.trim[0] += frame.position[0];
            image.trim[1] += frame.position[1];
            self.mobile_town.terrain.get_or_insert_with(Terrain::default)
                .backdrop.push((bg.layer, image));
        }
        Ok(())
    }

    /// 用原图准备侧面地形与缺底行。只处理不足目标宽度或普通通行行高不足画布的地图。
    pub(super) fn prepare_terrain(&mut self, assets: &mut Assets, repeat: bool) -> Result<()> {
        self.mobile_town.terrain = self.terrain_data(assets, repeat, true)?;
        Ok(())
    }

    /// 构造装图缓存。离屏对照可关闭上沿补图，保留同一套下沿、侧边、门外阴影。
    fn terrain_data(&self, assets: &mut Assets, repeat: bool, with_upper: bool) -> Result<Option<Terrain>> {
        let width = self.tiles.len() * COL;
        let need = (WIDTH as usize).saturating_sub(width).div_ceil(2);
        let base = WORLD_Y_OFFSET as usize + self.collision_map.base_rows() * 12;
        let height =
            HEIGHT as usize + self.collision_map.extension_rows() * WORLD_Y_OFFSET as usize;
        if need == 0 && base >= HEIGHT as usize {
            return Ok(None);
        }
        let mut data = Terrain::default();
        if need != 0 {
            // 以原门区外的宽度做平滑衰减，贴近门框时不产生竖向分界线。
            data.shade = Some([false, true].map(|right| {
                let mut pixels = Vec::with_capacity(need * HEIGHT as usize);
                for _ in 0..HEIGHT {
                    for i in 0..need {
                        let d = if right { i } else { need - 1 - i };
                        let t = d as f32 / need as f32;
                        pixels.push([0, 0, 0, (255. * t * t * (3. - 2. * t) * 0.68) as u8]);
                    }
                }
                sprite(need, pixels)
            }));
        }
        if !repeat || base < HEIGHT as usize {
            let mut raster = vec![[0; 4]; width * height];
            for (i, tile) in self.tiles.iter().chain(&self.extended_tiles).enumerate() {
                let x = (i % self.tiles.len()) * COL;
                let row = i / self.tiles.len();
                let y = if row == 0 {
                    0
                } else {
                    base + (row - 1) * WORLD_Y_OFFSET as usize
                };
                for (p, k) in &tile.images {
                    if !p.is_empty() {
                        stamp(
                            &mut raster,
                            width,
                            &assets.sprite(p, *k)?,
                            x as i32,
                            y as i32,
                        );
                    }
                }
            }
            let edges = adjacent::Edges::lookup(self);
            if need > 0 && raster.iter().any(|p| p[3] != 0) {
                let mut side = |right| -> Result<Sprite> {
                    if let Some(edges) = edges
                        && let Some(pixels) = edges.side(self, assets, right, [need, height, base])?
                    {
                        return Ok(sprite(need, pixels));
                    }
                    // 完整静态边砖没有相邻原画时，按原图帧号取靠墙的一侧，窄屏只裁外侧。
                    if !right && self.extended_tiles.is_empty()
                        && let [(path, frame)] = self.tiles[0].images.as_slice()
                        && let Some(left) = Assets::background_left(path, *frame)?
                        && left.width >= need && left.height == height
                    {
                        let pixels = left.pixels.chunks_exact(left.width)
                            .flat_map(|row| row[left.width - need..].iter().copied())
                            .collect();
                        return Ok(sprite(need, pixels));
                    }
                    Ok(continuation(&raster, width, height, base, need, right))
                };
                data.sides = Some([side(false)?, side(true)?]);
            }
            // 以原图中间一列的同高度地表垫在最底层。常规层存在时完全遮住垫图。
            let mut backing = vec![[0; 4]; COL * height];
            for (y, row) in raster.chunks_exact(width).enumerate() {
                let x = (width / COL / 2) * COL;
                backing[y * COL..(y + 1) * COL].copy_from_slice(&row[x..x + COL]);
            }
            // 无地砖的全景以实际画布宽度和滚动率延伸露出的上下缘，不能按地砖周期截断冰壁。
            let empty = self
                .tiles
                .iter()
                .all(|t| t.images.iter().all(|(p, _)| p.is_empty()));
            // 选垫底画面时优先用远景，不能让带透明洞的中景取代不透明的远景。
            let animations = &self.map.background_animations;
            let mut extended_sky = false;
            for bg in animations.iter().filter(|bg| bg.layer == Layer::Distantback)
                .chain(animations.iter().filter(|bg| bg.layer != Layer::Distantback))
            {
                let clip = assets.animation(&super::resolve(&self.map_path, &bg.path)?)?;
                let frame = &clip.frames[0];
                let Some((p, k)) = &frame.image else {
                    continue;
                };
                let s = assets.sprite(p, *k)?;
                if s.height == 0 {
                    continue;
                }
                let offset = frame.position[1] + s.trim[1];
                // 仅给单帧原尺寸背景补齐上方空白，按原 IMG 和帧号匹配，绝不挪动原图。
                let panorama = empty && s.width == s.canvas[0] as usize
                    && matches!(bg.layer, Layer::Middleback | Layer::Distantback);
                let strip = if with_upper && panorama && offset > 0 && clip.frames.len() == 1
                    && frame.scale == [1.; 2] && frame.rotation == 0. && frame.flip == 0
                    && frame.clip.is_none() && frame.position[0] + s.trim[0] == 0
                {
                    Assets::background_upper(p, *k)?.filter(|a| {
                        a.width == s.width && a.height == offset as usize && a.trim == [0; 2]
                            && a.pixels.len() == a.width * a.height
                    })
                } else {
                    None
                };
                if s.width < COL && strip.is_none() {
                    continue;
                }
                // 远景填底后，只延续上方缺行的静态中景。各层独立按原滚动率投影。
                let upper = !data.backdrop.is_empty() && offset > 0
                    && bg.layer == Layer::Middleback && clip.frames.len() == 1;
                // 远景已经补齐时，中景只叠加自身的上沿，禁止把底部积雪倒映到天空。
                if upper && extended_sky && strip.is_none() {
                    continue;
                }
                if panorama
                    && (data.backdrop.is_empty() || upper)
                    // 远景可以比视口窄，完整的原图按自身画布宽度循环。
                    && (strip.is_some() || s.width >= super::VIEW_WIDTH as usize
                        || (bg.layer == Layer::Distantback && s.pixels.iter().all(|c| c[3] == 255)))
                {
                    let depth = if upper { height.min(offset as usize) } else { height };
                    let mut pixels = Vec::with_capacity(s.width * depth);
                    if let Some(top) = strip {
                        extended_sky |= bg.layer == Layer::Distantback;
                        pixels.extend_from_slice(&top.pixels[..depth.min(top.height) * s.width]);
                    }
                    for y in pixels.len() / s.width..depth {
                        let pos = (y as i32 - offset).rem_euclid(2 * s.height as i32) as usize;
                        let row = pos.min(2 * s.height - 1 - pos);
                        pixels.extend_from_slice(&s.pixels[row * s.width..(row + 1) * s.width]);
                    }
                    data.backdrop.push((bg.layer, sprite(s.width, pixels)));
                    continue;
                }
                if s.width < COL {
                    continue;
                }
                for (y, row) in backing.chunks_exact_mut(COL).enumerate() {
                    let off = (y % s.height) * s.width;
                    for (px, &c) in row.iter_mut().zip(&s.pixels[off..off + COL]) {
                        if px[3] == 0 {
                            *px = c;
                        }
                    }
                }
            }
            for x in 0..COL {
                let mut last = None;
                for y in 0..height {
                    let i = y * COL + x;
                    if backing[i][3] == 255 {
                        last = Some(y);
                    } else if let Some(row) = last {
                        let step = (row + 1).min(WORLD_Y_OFFSET as usize);
                        backing[i] = backing[(row + 1 - step + (y - row - 1) % step) * COL + x];
                    }
                }
            }
            // 扩展地砖依通行表结束，屏幕底端还可能多出一整排。最后一排为实心
            // 地表时按原列宽续接，防止远处的冰山穿过悬崖底部。
            let end = base + self.collision_map.extension_rows() * WORLD_Y_OFFSET as usize;
            let band = WORLD_Y_OFFSET as usize;
            // 原 IMG 可能在裁剪边角留一个透明像素。非全不透明时，逐列检查末排
            // 是否封闭且每行都有地表，保留透明处的原有底图。
            if end < height && let Some(edges) = edges
                && let Some(tail) = edges.bottom(self, assets, need, height - end)?
            {
                let mut lower = sprite(width + 2 * need, tail);
                lower.canvas[1] = height as i32;
                lower.trim = [-(need as i32), end as i32];
                data.lower = Some(lower);
            } else if end < height && end >= band && self.collision_map.extension_rows() != 0
                && (raster[(end - band) * width..end * width].iter().all(|p| p[3] == 255)
                || self.extended_tiles.rchunks_exact(self.tiles.len()).next().is_some_and(|row|
                    row.iter().all(|tile| tile.pass_type.iter().flatten().all(|&v| v == 2)))
                && raster[(end - band) * width..end * width].chunks_exact(COL)
                    .all(|row| row.iter().any(|p| p[3] == 255)))
            {
                // 末排两侧同样缺一行，按各自贴边列的相位补齐，避免只盖住中间的远景。
                let full = width + 2 * need;
                let mut tail = Vec::with_capacity(full * (height - end));
                for y in end..height {
                    let src = (end - band + (y - end) % band) * width;
                    let row = &raster[src..src + width];
                    tail.extend((0..need).map(|x| row[(x + COL - need % COL) % COL]));
                    tail.extend_from_slice(row);
                    tail.extend((0..need).map(|x| row[width - COL + x % COL]));
                }
                let mut lower = sprite(full, tail);
                lower.canvas[1] = height as i32;
                lower.trim = [-(need as i32), end as i32];
                data.lower = Some(lower);
            }
            if data.backdrop.is_empty() {
                for x in 0..COL {
                    if let Some(first) = (0..height).find(|&y| backing[y * COL + x][3] == 255) {
                        for y in 0..first {
                            backing[y * COL + x] = backing[first * COL + x];
                        }
                    }
                }
                data.backing = Some(sprite(COL, backing));
            }
        }
        Ok(Some(data))
    }

    /// 宽度改变后仅重算投影，足宽时不用侧面地形。
    pub(super) fn install_terrain(&self, scene: &mut Scene) {
        self.install_terrain_data(scene, self.mobile_town.terrain.as_ref());
    }

    /// 只替换测试场景的上沿生成方式，不重新初始化粒子与地图物件。
    #[cfg(test)]
    pub(crate) fn audit_without_upper(&self, assets: &mut Assets, scene: &mut Scene) -> Result<()> {
        let original = self.terrain_data(assets, self.can_expand(), false)?;
        self.install_terrain_data(scene, original.as_ref());
        Ok(())
    }

    /// 实装和离屏对照使用相同的相机原点及背景滚动。
    fn install_terrain_data(&self, scene: &mut Scene, source: Option<&Terrain>) {
        if !self.mobile_wide {
            return;
        }
        if let Some(t) = source {
            let span = self.tiles.len() as i32 * TILE_WIDTH;
            let mut data = t.clone();
            if self.right_panel_width() == 0 {
                data.panel_floor = None;
            }
            if span >= mobile::width() {
                data.sides = None;
                data.shade = None;
            }
            let backdrop_x = data
                .backdrop
                .iter()
                .map(|(layer, _)| self.screen_position([0; 3], *layer)[0]).collect();
            scene.terrain = Some(View {
                data,
                backdrop_x,
                origin: [-self.mobile_camera_x() - mobile::inset(), -self.camera[1]],
                span,
            });
        }
    }

    /// 对照试验沿用宽屏的投影与底图，只移除画面两侧的补列、门外减光。
    #[cfg(test)]
    pub(super) fn install_reference_backing(&self, scene: &mut Scene) {
        if self.mobile_wide && let Some(data) = &self.mobile_town.terrain {
            let backdrop_x = data
                .backdrop
                .iter()
                .map(|(layer, _)| self.screen_position([0; 3], *layer)[0]).collect();
            scene.terrain = Some(View {
                data: Terrain {
                    backing: data.backing.clone(),
                    lower: data.lower.clone(),
                    backdrop: data.backdrop.clone(),
                    ..Default::default()
                },
                origin: [-self.mobile_camera_x() - mobile::inset(), -self.camera[1]],
                span: self.tiles.len() as i32 * TILE_WIDTH,
                backdrop_x,
            });
        }
    }

    /// 只延伸同一中远景静态素材组成的连续整排，时钟、门和碰撞体不复制。
    pub(super) fn extend_scenery(&mut self, assets: &mut Assets) -> Result<()> {
        let mut groups = std::collections::BTreeMap::new();
        for (i, a) in self.map_visuals.iter().enumerate() {
            if matches!(a.layer, Layer::Middleback | Layer::Distantback) {
                groups
                    .entry((a.layer.draw_order(), &a.path, a.position[1], a.position[2]))
                    .or_insert_with(Vec::new)
                    .push((a.position[0], i));
            }
        }
        let width = self.tiles.len() as i32 * TILE_WIDTH;
        for ((_, path, _, _), mut row) in groups {
            if row.len() < 2 {
                continue;
            }
            row.sort_unstable();
            let step = row[1].0 - row[0].0;
            if step < TILE_WIDTH || !row.windows(2).all(|w| w[1].0 - w[0].0 == step) {
                continue;
            }
            let clip = assets.animation(path)?;
            let [f] = clip.frames.as_slice() else {
                continue;
            };
            let Some((img, n)) = &f.image else { continue };
            let s = assets.sprite(img, *n)?;
            if s.canvas[0] != step
                || f.scale != [1.; 2]
                || f.rotation != 0.
                || f.flip != 0
                || f.clip.is_some()
            {
                continue;
            }
            let left = row[0].0 + f.position[0];
            let right = left + step * row.len() as i32;
            if left <= 0 && left > -step && right >= width {
                self.mobile_edges.insert(row[0].1, vec![-step]);
                self.mobile_edges.insert(row.last().unwrap().1, vec![step]);
            }
        }
        Ok(())
    }
}
