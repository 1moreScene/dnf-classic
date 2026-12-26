//! 画幅外的静态地砖。清单只指定同一套 PVF 中能与整行或整列衔接的 TIL。
//! 不扩大 MAP、不读取新通行格、不注册门和物件。
use super::{Assets, COL, Color, MapScene, WORLD_Y_OFFSET, stamp};
use crate::town::{Tile, resolve};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Neighbours {
    boundary: Vec<String>,
    adjacent: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Edges {
    left: Vec<Neighbours>,
    right: Vec<Neighbours>,
    bottom: Vec<Neighbours>,
}

static EDGES: LazyLock<BTreeMap<String, Edges>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../dnf-client/native/wide-tiles.json"
    ))
    .expect("invalid embedded TIL adjacency table")
});

/// 仅匹配整组图块顺序，单块材质相同不足以判定邻接关系。
fn matching<'a>(
    rules: &'a [Neighbours],
    paths: impl Iterator<Item = &'a String> + Clone,
) -> Option<&'a [String]> {
    rules
        .iter()
        .find(|r| {
            r.boundary.len() == r.adjacent.len()
                && r.boundary.iter().map(String::as_str).eq(paths
                    .clone()
                    .map(|p| p.replace('\\', "/").to_ascii_lowercase()))
        })
        .map(|rule| rule.adjacent.as_slice())
}

/// 复用 TIL 的 IMAGE 顺序和 IMG 裁剪位置，保留逐像素镂空，不接入通行表。
fn paint(
    assets: &mut Assets,
    owner: &str,
    tile: &str,
    pixels: &mut [Color],
    width: usize,
    x: i32,
    y: i32,
) -> Result<()> {
    let path = resolve(owner, tile)?;
    let tile = Tile::parse(&assets.pvf.read(&path)?)?;
    for (p, k) in tile.images {
        if !p.is_empty() {
            stamp(pixels, width, &assets.sprite(&p, k)?, x, y);
        }
    }
    Ok(())
}

impl Edges {
    /// 相同图集在多张 MAP 共用，先按 PVF 所在目录缩小查询范围。
    pub(super) fn lookup(scene: &MapScene) -> Option<&'static Self> {
        let path = scene.map_path.replace('\\', "/").to_ascii_lowercase();
        EDGES.get(path.rsplit_once('/')?.0)
    }

    /// 每侧最多一列，左侧取邻砖右部，右侧取邻砖左部。
    pub(super) fn side(
        &self,
        scene: &MapScene,
        assets: &mut Assets,
        right: bool,
        size: [usize; 3],
    ) -> Result<Option<Vec<Color>>> {
        let [need, height, base] = size;
        let n = scene.map.tiles.len();
        let i = if right { n - 1 } else { 0 };
        let column = std::iter::once(&scene.map.tiles[i])
            .chain(scene.map.extended_tiles.chunks_exact(n).map(|row| &row[i]));
        let rules = if right { &self.right } else { &self.left };
        let Some(tiles) = matching(rules, column) else {
            return Ok(None);
        };
        ensure!(need > 0 && need <= COL, "invalid side width");
        let mut pixels = vec![[0; 4]; need * height];
        let x = if right { 0 } else { need as i32 - COL as i32 };
        for (j, tile) in tiles.iter().enumerate() {
            let y = if j == 0 {
                0
            } else {
                base + (j - 1) * WORLD_Y_OFFSET as usize
            };
            paint(
                assets,
                &scene.map_path,
                tile,
                &mut pixels,
                need,
                x,
                y as i32,
            )?;
        }
        Ok(Some(pixels))
    }

    /// 最末排有雪盖时只接崖壁。横向已扩到地图外的部分也按同一高度收尾。
    pub(super) fn bottom(
        &self,
        scene: &MapScene,
        assets: &mut Assets,
        need: usize,
        height: usize,
    ) -> Result<Option<Vec<Color>>> {
        let n = scene.map.tiles.len();
        let Some(row) = scene.map.extended_tiles.rchunks_exact(n).next() else {
            return Ok(None);
        };
        let Some(tiles) = matching(&self.bottom, row.iter()) else {
            return Ok(None);
        };
        let width = n * COL + 2 * need;
        let mut pixels = vec![[0; 4]; width * height];
        for i in 0..n + 2 {
            if need == 0 && (i == 0 || i == n + 1) {
                continue;
            }
            let tile = &tiles[i.saturating_sub(1).min(n - 1)];
            let x = (need + i * COL) as i32 - COL as i32;
            paint(assets, &scene.map_path, tile, &mut pixels, width, x, 0)?;
        }
        Ok(Some(pixels))
    }
}
