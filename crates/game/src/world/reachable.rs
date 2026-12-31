//! 根据现有的地面碰撞规则划分角色能走到的区域，供散射结束时批量校正落点。
use crate::global::motion::IsMovablePosCollisionObject;
use super::{CNRDMap, CollisionFootprint};

/// 仅在足迹跨越格边、虚拟移动区或被动对象边缘时通行结果才会变化。
pub struct WalkableArea {
    xs: Vec<i32>,
    ys: Vec<i32>,
    connected: Vec<bool>,
}

/// 每个区间左闭右开，末尾的地图上界只用于裁剪。
fn interval(edges: &[i32], value: i32) -> Option<usize> {
    let i = edges.partition_point(|&v| v <= value);
    (i < edges.len()).then_some(i)?.checked_sub(1)
}

impl CNRDMap {
    /// 使用实际角色宽深和队伍。空中角色按地面落脚点计算，不允许把悬空格当作地面。
    pub fn walkable_area(&self, mut actor: CollisionFootprint) -> Option<WalkableArea> {
        let [x, y] = self.character_spawn_position(actor, 0)?;
        let [left, top, right, bottom] = CollisionFootprint {
            position: [0; 3],
            ..actor
        }
        .bounds();
        let w = self.columns() as i32 * 16;
        let h = self.rows() as i32 * 12;
        let mut xs = vec![0, w];
        let mut ys = vec![0, h];
        if self.virtual_movable_area.is_empty() {
            for x in (16..w).step_by(16) {
                xs.extend([x - left, x - right]);
            }
            for y in (12..h).step_by(12) {
                ys.extend([y - top, y - bottom]);
            }
        } else {
            for &[l, t, width, height] in &self.virtual_movable_area {
                xs.extend([l, l + width]);
                ys.extend([t, t + height]);
            }
        }
        for object in &self.passive_objects {
            let [l, t, r, b] = object.footprint.bounds();
            // 4F8700 相交含右下端点，所以解除阻挡在下一像素。
            xs.extend([l - right, r - left + 1]);
            ys.extend([t - bottom, b - top + 1]);
        }
        for (edges, end) in [(&mut xs, w), (&mut ys, h)] {
            edges.retain(|v| (0..=end).contains(v));
            edges.sort_unstable();
            edges.dedup();
        }
        let nx = xs.len() - 1;
        let ny = ys.len() - 1;
        let mut connected = vec![false; nx * ny];
        let mut seen = vec![false; nx * ny];
        let mut pending = vec![(interval(&xs, x)?, interval(&ys, y)?)];
        while let Some((i, j)) = pending.pop() {
            if i >= nx || j >= ny || std::mem::replace(&mut seen[j * nx + i], true) {
                continue;
            }
            actor.position = [xs[i], ys[j], 0];
            if !IsMovablePosCollisionObject(self, &actor, 0, &[]) {
                continue;
            }
            connected[j * nx + i] = true;
            pending.extend([
                (i.wrapping_sub(1), j),
                (i + 1, j),
                (i, j.wrapping_sub(1)),
                (i, j + 1),
            ]);
        }
        Some(WalkableArea { xs, ys, connected })
    }
}

impl WalkableArea {
    /// 连通区按水平和垂直相邻扩展，禁止从两个障碍夹角斜穿。
    pub fn contains(&self, [x, y]: [i32; 2]) -> bool {
        let (Some(i), Some(j)) = (interval(&self.xs, x), interval(&self.ys, y)) else {
            return false;
        };
        self.connected[j * (self.xs.len() - 1) + i]
    }

    /// 优先沿用 4A2164 的五像素轮廓和三百像素范围。过窄或范围外则取连通区内最近的点。
    pub fn landing(&self, point: [i32; 2]) -> [i32; 2] {
        if let Some(p) = CNRDMap::find_position_step(point, 300, 5, |x, y| self.contains([x, y])) {
            return p;
        }
        let nx = self.xs.len() - 1;
        let [x, y] = point;
        self.connected
            .iter()
            .enumerate()
            .filter(|(_, ok)| **ok)
            .map(|(n, _)| {
                let (i, j) = (n % nx, n / nx);
                [
                    x.clamp(self.xs[i], self.xs[i + 1] - 1),
                    y.clamp(self.ys[j], self.ys[j + 1] - 1),
                ]
            })
            .min_by_key(|&[a, b]| {
                (i64::from(a) - i64::from(x)).pow(2) + (i64::from(b) - i64::from(y)).pow(2)
            })
            .expect("walkable area contains its origin")
    }
}

/// 同时覆盖孤岛、脚底跨格、物件边界、退到搜索半径外和狭窄移动区。
#[test]
fn dungeon_loot_walkable() {
    use super::PassiveObjectCollision;
    let mut map = CNRDMap {
        tiles: vec![vec![[0; 14]; 10]; 3],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for row in &mut map.tiles[0] {
        row[7] = 2;
    }
    map.passive_objects.push(
        PassiveObjectCollision::new([60, 60, 0], Some([12, 30]), Some("[do not pass]"), None)
            .unwrap(),
    );
    let actor = CollisionFootprint {
        position: [16, 60, 0],
        width: 20,
        depth: 10,
        team: 0,
        bounded_by_map: true,
    };
    let area = map.walkable_area(actor).unwrap();
    for x in 0..150 {
        for y in 0..120 {
            let valid = map.can_place_character(
                &CollisionFootprint {
                    position: [x, y, 0],
                    ..actor
                },
                0,
                &[],
            );
            assert_eq!(area.contains([x, y]), valid && x < 112);
        }
    }
    for p in [[110, 60], [60, 60], [150, 60], [630, 60], [-30, 140]] {
        assert!(!area.contains(p));
        assert!(area.contains(area.landing(p)));
    }
    assert_eq!(area.landing([16, 60]), [16, 60]);
    map.virtual_movable_area = vec![[16, 60, 1, 1], [30, 60, 1, 1]];
    assert_eq!(
        map.walkable_area(actor).unwrap().landing([30, 60]),
        [16, 60]
    );
}
