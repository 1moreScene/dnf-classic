//! 491680 在 Closeback 物件之前按列提交普通图块和扩展行。
//! 缓存世界坐标和已解析的图像声明。解码像素仍由 Assets 的预算统一管理。
use super::*;
use dnf_pvf::ui::parameters::{Image, SpriteRef};

pub(super) struct TileColumn {
    images: Vec<(Control, Parameters)>,
}

impl TileColumn {
    /// 保留每次 IMAGE 声明和原控件名，不合并可能覆盖其它列的透明图像。
    fn append(&mut self, tile: &Tile, position: [i32; 2], name: &str) -> Result<()> {
        for (image, (path, frame)) in tile.images.iter().enumerate() {
            if path.is_empty() {
                continue;
            }
            let spec = Parameters::Image(Image {
                sprite: SpriteRef {
                    path: path.clone(),
                    frame: *frame,
                },
                effect: 0,
            });
            let control = Control::new(format!("{name}-{image}"), position, spec.clone())?;
            self.images.push((control, spec));
        }
        Ok(())
    }

    /// 491680 → 43A220 的普通图块没有物件的 120 偏移，扩展图块从通行表下边界开始。
    pub(super) fn prepare(tiles: &[Tile], extended: &[Tile], map: &CNRDMap) -> Result<Vec<Self>> {
        tiles
            .iter()
            .enumerate()
            .map(|(column, tile)| {
                let x = column as i32 * TILE_WIDTH;
                let mut block = Self { images: Vec::new() };
                block.append(tile, [x, 0], &format!("map-tile-{column}"))?;
                for row in 0..map.extension_rows() {
                    let y = WORLD_Y_OFFSET + map.base_rows() as i32 * 12 + row as i32 * 120;
                    let extension = extended
                        .get(row * tiles.len() + column)
                        .context("missing extended tile")?;
                    block.append(extension, [x, y], &format!("map-extended-{row}-{column}"))?;
                }
                Ok(block)
            })
            .collect()
    }
}

impl MapScene {
    /// 仅投影可见的列，边界外只重用图像，不登记通行、物件或动画实例。
    fn install_mobile_tiles(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        let x = self.mobile_camera_x();
        let y = self.camera[1];
        let first = scene.states.len();
        let last = self.tile_columns.len() as i32 - 1;
        let end = (x + mobile::width() + TILE_WIDTH - 1).div_euclid(TILE_WIDTH);
        // 面板下方的末列由同相位的静态地面绘制，不往 MAP、通行表或物件列表添加任何内容。
        let panel_floor = self.right_panel_width() > 0
            && self.mobile_town.terrain.as_ref().is_some_and(|t| t.panel_floor.is_some());
        for col in x.div_euclid(TILE_WIDTH)..end {
            if panel_floor && col >= last {
                break;
            }
            let source = col.clamp(0, last);
            if source != col && self.mobile_town.terrain.as_ref().is_some_and(|t| t.sides.is_some()) {
                continue;
            }
            for (control, spec) in &self.tile_columns[source as usize].images {
                let mut instance = control.clone();
                if source != col {
                    instance.name.push_str(&format!("-margin-{col}"));
                }
                instance.position[0] += (col - source) * TILE_WIDTH - x - mobile::inset();
                instance.position[1] -= y;
                let mirror = source != col && self.mobile_town.reflect;
                if mirror { instance.position[0] += TILE_WIDTH; }
                let id = scene.add_prepared(instance, spec.clone(), assets)?;
                if mirror { scene.set_image_scale(id, [0,0], [-1.,1.])?; }
            }
        }
        scene.tile_controls = first..scene.states.len();
        scene.tile_camera = [x, y];
        Ok(())
    }

    /// 按半开视口直接选列。只平移可见实例，场景控件仍保留各自的句柄和屏幕位置。
    pub(super) fn install_tiles(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        if self.mobile_wide {
            return self.install_mobile_tiles(scene, assets);
        }
        let [x, y] = self.camera;
        let start = x.div_euclid(TILE_WIDTH).max(0) as usize;
        let end = x
            .saturating_add(VIEW_WIDTH + TILE_WIDTH - 1)
            .div_euclid(TILE_WIDTH)
            .max(0) as usize;
        let first = scene.states.len();
        for column in self.tile_columns.iter().take(end).skip(start) {
            for (control, spec) in &column.images {
                let mut instance = control.clone();
                instance.position[0] -= x;
                instance.position[1] -= y;
                scene.add_prepared(instance, spec.clone(), assets)?;
            }
        }
        scene.tile_controls = first..scene.states.len();
        scene.tile_camera = self.camera;
        Ok(())
    }
}
