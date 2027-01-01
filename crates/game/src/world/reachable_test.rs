/// 同时覆盖孤岛、脚底跨格、物件边界、退到搜索半径外和狭窄移动区。
#[test]
fn dungeon_loot_walkable() {
    use super::PassiveObjectCollision;
    let mut map = CNRDMap {
        original_gate_cells: Default::default(),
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
