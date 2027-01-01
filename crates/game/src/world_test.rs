/// 普通格、悬空格、队伍限制格、扩展行及搜索失败都通过实际地图判定。
#[test]
fn breakable_drop_position() {
    let mut map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 10]],
        extended_tiles: vec![vec![[0; 14]; 10]],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    assert_eq!(map.drop_position([32, 60], false), Some([32, 60]));
    for kind in 1..=4 {
        map.tiles[0][5][2] = kind;
        assert_eq!(map.drop_position([32, 60], false), Some([29, 60]));
        assert_eq!(map.drop_position([32, 60], true), Some([27, 60]));
    }
    map.extended_tiles[0][0][2] = 2;
    assert_eq!(map.drop_position([32, 120], true), Some([27, 120]));
    assert_eq!(map.drop_position([-321, 60], false), None);
    assert_eq!(map.drop_position([-301, 60], true), None);
    assert_eq!(map.drop_position([-300, 60], true), Some([0, 60]));
}
