/// 4A61A0 每步三像素，半径最大为 318。对每种符号和余数，找一个能覆盖该组全部起点的合法点。
#[test]
fn seal_maps_cover_every_draw() -> Result<()> {
    use crate::dungeon::MapCatalog;
    use crate::world::CNRDMap;
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    use dnf_pvf::town::dungeon_map::SpecialObjectContent;
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut count = 0;
    for (&id, entry) in &maps.maps {
        for row in &entry.map.dungeon.special_passive_objects {
            if !row
                .contents
                .iter()
                .any(|c| matches!(c, SpecialObjectContent::HellParty(_)))
            {
                continue;
            }
            let map = CNRDMap::load(&pvf, &entry.path, &entry.map)?;
            let mut world = ObjectWorld::default();
            world.create_stationary(
                ObjectDefinition::load(&pvf, row.index.try_into()?)?.into(),
                row.position,
                true,
                1,
                0,
                (MAP_OBJECT_NETWORK, Some(0)),
            )?;
            let source = &world.instances[0];
            let [x, y, _] = source.position();
            for sign in [-1, 1] {
                for rx in 0..3 {
                    for ry in 0..3 {
                        // 同余起点的两个轴都在 [r, r+318] 内，区间中任一同余合法点均在搜索轮廓上。
                        let valid = (rx..=rx + 318).step_by(3).any(|a| {
                            (ry..=ry + 318)
                                .step_by(3)
                                .any(|b| source.seal_can_place(&map, x + sign * a, y + sign * b))
                        });
                        assert!(
                            valid,
                            "MAP {id} seal {} sign {sign} residues {rx}/{ry}",
                            row.index
                        );
                    }
                }
            }
            count += 1;
        }
    }
    assert_eq!(count, 43);
    Ok(())
}
