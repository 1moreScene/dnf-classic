use super::*;

/// 与 Python 隔离执行 B2C390 的每一步对应，包含同分方向、浮空和两种队伍格。
#[test]
fn ai_map_path() {
    let down = &[[4, 4], [4, 5], [5, 6], [6, 5], [7, 4], [8, 3]][..];
    let up = &[[4, 2], [5, 1], [6, 2], [7, 3], [8, 3]][..];
    let straight = &[[4, 3], [5, 3], [6, 3], [7, 3], [8, 3]][..];
    let mut map = CNRDMap {
        original_gate_cells: Default::default(),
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
