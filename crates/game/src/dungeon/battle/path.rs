//! 505E20、545010 共用 B2C390。搜索器只提供下一格，实际移动和足迹碰撞仍由怪物和角色执行。
use crate::world::{CNRDMap, CollisionFootprint, ObjectPassList};
use std::collections::HashMap;

type Cell = [i32; 2];
const NEIGHBORS: [Cell; 8] = [
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
    [-1, 0],
    [-1, -1],
    [0, -1],
    [1, -1],
];

struct Node {
    cell: Cell,
    cost: i32,
    estimate: i32,
    parent: usize,
    closed: bool,
}

#[derive(Default)]
pub(super) struct Path {
    cache: Option<(Cell, Cell, bool, Cell)>,
    blockers: Vec<([i32; 4], u8)>,
    overlay: Vec<u8>,
    nodes: Vec<Node>,
    indices: HashMap<Cell, usize>,
    open: Vec<usize>,
    changes: Vec<(usize, usize)>,
}

/// B2BEE0 仅类型二恒阻塞；一号格需要 +214 大于零。三、四在此处均返回一。
fn pass(map: &CNRDMap, overlay: &[u8], [x, y]: Cell, floating: bool) -> bool {
    if x < 0 || y < 0 || x as usize >= map.columns() || y as usize >= map.rows() {
        return false;
    }
    let kind = overlay
        .get(y as usize * map.columns() + x as usize)
        .copied()
        .unwrap_or_default();
    match if kind == 0 {
        map.pass_type(x as usize, y as usize)
    } else {
        kind.into()
    } {
        1 => floating,
        2 => false,
        _ => true,
    }
}

/// B2C160 的八次调用从右侧开始，斜向的代价也为一。
fn neighbors([x, y]: Cell) -> impl Iterator<Item = Cell> {
    NEIGHBORS.map(move |[dx, dy]| [x + dx, y + dy]).into_iter()
}

impl Path {
    /// 项目脱困修正：物件扩大的寻路格可能包住实际可走的足迹。仅在原搜索失败时，
    /// 沿四个轴向逐像素检查到最近的可通行格，只提交方向，仍由正常步行处理速度和碰撞。
    fn exit_overlay(
        &self,
        map: &CNRDMap,
        foot: CollisionFootprint,
        height: i32,
        passage: &ObjectPassList,
    ) -> Cell {
        let valid = |f: &CollisionFootprint| map.can_place_instance(f, height, &[], passage);
        if !valid(&foot) {
            return [0; 2];
        }
        let mut axes = [[1, 0], [0, 1], [-1, 0], [0, -1]];
        let mut count = axes.len();
        let limit = (map.columns() * 16).max(map.rows() * 12) as i32;
        for distance in 1..limit {
            let mut remaining = 0;
            for i in 0..count {
                let mut candidate = foot;
                let [dx, dy] = axes[i];
                candidate.position[0] += dx * distance;
                candidate.position[1] += dy * distance;
                if !valid(&candidate) {
                    continue;
                }
                let [x, y, _] = candidate.position;
                if pass(map, &self.overlay, [x / 16, y / 12], height > 0) {
                    return axes[i];
                }
                axes[remaining] = axes[i];
                remaining += 1;
            }
            count = remaining;
            if count == 0 {
                break;
            }
        }
        [0; 2]
    }

    /// 5064C1…5065A8 将候选点和纵坐标加一的点送入 B2BEE0，沿用动态物件覆盖。
    pub(super) fn destination_open(&mut self, map: &CNRDMap, [x, y]: Cell, floating: bool) -> bool {
        self.refresh(map);
        let cell = [x / 16, y / 12];
        let next = [cell[0], (y + 1) / 12];
        pass(map, &self.overlay, cell, floating)
            && (next == cell || pass(map, &self.overlay, next, floating))
    }

    /// 怪物追击和脚本目的地共用，已到达、目标无效和地形封闭仍维持原搜索结果。
    pub(super) fn monster_direction(
        &mut self,
        map: &CNRDMap,
        foot: CollisionFootprint,
        to: Cell,
        height: i32,
        passage: &ObjectPassList,
    ) -> Cell {
        let [x, y, _] = foot.position;
        let step = self.direction(map, [x, y], to, height > 0);
        if step == [0; 2]
            && let Some((start, end, floating, _)) = self.cache
            && start != end
            && start != [to[0] / 16, to[1] / 12]
            && pass(map, &[], start, floating)
            && !pass(map, &self.overlay, start, floating)
        {
            return self.exit_overlay(map, foot, height, passage);
        }
        step
    }

    /// 490980…490B69 以对象登记顺序覆盖通行类型。只在格子范围或类型变化时更新并清空首步。
    fn refresh(&mut self, map: &CNRDMap) {
        let rows = map.passive_objects.iter().filter_map(|o| {
            let f = &o.footprint;
            if f.width == 0 || f.depth == 0 || o.pass_type as i32 == 0 {
                return None;
            }
            let [left, top, right, bottom] = f.bounds();
            Some((
                [left / 16 - 1, top / 12 - 1, right / 16 + 1, bottom / 12],
                o.pass_type as u8,
            ))
        });
        if self.blockers.iter().copied().eq(rows.clone()) {
            return;
        }
        self.cache = None;
        self.blockers.clear();
        self.blockers.extend(rows);
        self.overlay.clear();
        if self.blockers.is_empty() {
            return;
        }
        let width = map.columns();
        self.overlay.resize(width * map.rows(), 0);
        for &([left, top, right, bottom], kind) in &self.blockers {
            let x = left.max(0) as usize;
            let end = (right + 1).clamp(0, width as i32) as usize;
            if end <= x {
                continue;
            }
            for y in top.max(0)..=bottom.min(map.rows() as i32 - 1) {
                let offset = y as usize * width;
                self.overlay[offset + x..offset + end].fill(kind);
            }
        }
    }
    /// 5450BC 目标不可通行时依次试左、右和上次目标，起终格不变沿用首步。
    pub(super) fn direction(
        &mut self,
        map: &CNRDMap,
        from: Cell,
        to: Cell,
        floating: bool,
    ) -> Cell {
        let grid = |[x, y]: Cell| [x / 16, y / 12];
        self.refresh(map);
        let start = grid(from);
        let [x, y] = grid(to);
        let Some(end) = [[x, y], [x - 1, y], [x + 1, y]]
            .into_iter()
            .find(|&cell| pass(map, &self.overlay, cell, floating))
            .or_else(|| self.cache.map(|(_, end, _, _)| end))
        else {
            return [0; 2];
        };
        let next = match self.cache {
            Some((a, b, f, n)) if a == start && b == end && f == floating => n,
            _ => {
                let n = self.search(map, start, end, floating).unwrap_or(start);
                self.cache = Some((start, end, floating, n));
                n
            }
        };
        [next[0] - start[0], next[1] - start[1]]
    }

    /// B2BC30 只在遇到严格较大值时插入，同分保持登记顺序。已有节点降价不重新排队。
    fn insert(&mut self, cell: Cell, end: Cell, parent: usize, cost: i32) {
        let estimate = cost + (cell[0] - end[0]).abs() + (cell[1] - end[1]).abs();
        let index = self.nodes.len();
        self.nodes.push(Node {
            cell,
            cost,
            estimate,
            parent,
            closed: false,
        });
        self.indices.insert(cell, index);
        let at = self
            .open
            .iter()
            .position(|&i| self.nodes[i].estimate > estimate)
            .unwrap_or(self.open.len());
        self.open.insert(at, index);
    }

    /// B2BFA0、B2BC70。已展开节点改父节点后向已登记的邻居传播更短的距离。
    fn shorten(&mut self, index: usize, parent: usize) {
        self.changes.push((index, parent));
        while let Some((child, via)) = self.changes.pop() {
            let cost = self.nodes[via].cost + 1;
            let node = &mut self.nodes[child];
            if cost >= node.cost {
                continue;
            }
            node.parent = via;
            node.estimate += cost - node.cost;
            node.cost = cost;
            if node.closed {
                for cell in neighbors(node.cell) {
                    if let Some(&i) = self.indices.get(&cell) {
                        self.changes.push((i, child));
                    }
                }
            }
        }
    }

    /// B2C2D0 上限包含起点；B2C3EA 从终点逆推到深度一，失败时保留输入坐标。
    fn search(&mut self, map: &CNRDMap, start: Cell, end: Cell, floating: bool) -> Option<Cell> {
        if start == end {
            return Some(start);
        }
        self.nodes.clear();
        self.indices.clear();
        self.open.clear();
        self.insert(start, end, 0, 0);
        let limit = (i64::from((start[0] - end[0]).abs()) + 1) * map.columns() as i64
            + (i64::from((start[1] - end[1]).abs()) + 1) * map.rows() as i64;
        for _ in 0..500 {
            let &index = self.open.first()?;
            let node = &mut self.nodes[index];
            if node.cell == end || i64::from(node.cost) > limit {
                let mut i = index;
                while self.nodes[i].cost > 1 {
                    i = self.nodes[i].parent
                }
                return Some(self.nodes[i].cell);
            }
            self.open.remove(0);
            node.closed = true;
            let cost = node.cost + 1;
            for cell in neighbors(node.cell) {
                if !pass(map, &self.overlay, cell, floating) {
                    continue;
                }
                if let Some(&i) = self.indices.get(&cell) {
                    if cost < self.nodes[i].cost {
                        self.shorten(i, index)
                    }
                } else {
                    self.insert(cell, end, index, cost);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 与 Python 隔离执行 B2C390 的每一步对应，包含同分方向、浮空和两种队伍格。
    #[test]
    fn ai_map_path() {
        let down = &[[4, 4], [4, 5], [5, 6], [6, 5], [7, 4], [8, 3]][..];
        let up = &[[4, 2], [5, 1], [6, 2], [7, 3], [8, 3]][..];
        let straight = &[[4, 3], [5, 3], [6, 3], [7, 3], [8, 3]][..];
        let mut map = CNRDMap {
            tiles: vec![vec![[0; 14]; 8]],
            extended_tiles: vec![],
            virtual_movable_area: vec![],
            passive_objects: vec![],
        };
        for (gap, kind, floating, expected) in [
            (6, 2, false, down),
            (1, 2, false, up),
            (7, 1, true, straight),
            (6, 1, false, down),
            (6, 3, false, straight),
            (6, 4, false, straight),
        ] {
            for y in 0..8 {
                map.tiles[0][y][5] = if y == gap { 0 } else { kind };
            }
            let mut path = Path::default();
            let mut start = [3, 3];
            for &next in expected {
                let from = [start[0] * 16, start[1] * 12];
                for _ in 0..2 {
                    let [x, y] = path.direction(&map, from, [128, 36], floating);
                    assert_eq!([start[0] + x, start[1] + y], next);
                }
                start = next;
            }
        }
        for row in &mut map.tiles[0] {
            row[5] = 2;
        }
        let mut path = Path::default();
        assert_eq!(path.direction(&map, [48, 36], [128, 36], false), [0, 0]);
        assert_eq!(path.direction(&map, [48, 36], [80, 36], false), [1, 0]);
        assert_eq!(path.direction(&map, [64, 36], [80, 36], false), [0, 0]);
        for row in &mut map.tiles[0] {
            row[5] = 0;
        }
        let mut path = Path::default();
        let obstacle = crate::world::PassiveObjectCollision::new(
            [88, 41, 0],
            Some([8, 6]),
            Some("[do not pass]"),
            None,
        )
        .unwrap();
        map.passive_objects.push(obstacle);
        // 545010 写入方向键 (1,3)，即同时向右、向下。
        assert_eq!(path.direction(&map, [48, 36], [128, 36], false), [1, 1]);
        map.passive_objects.clear();
        assert_eq!(path.direction(&map, [48, 36], [128, 36], false), [1, 0]);
    }
}
