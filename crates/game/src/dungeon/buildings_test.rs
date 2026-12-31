/// 环形方位使用同一初始种子。落地后的位移冻结，不再继续旋转。
#[test]
fn breakable_scatter() -> Result<()> {
    let mut row = Contents {
        seed: 348,
        position: [400, 120, 0],
        height: 101,
        ..Default::default()
    };
    for uid in 1..=3 {
        row.items.push(MapItem {
            script_line_num: 0,
            item_unique_id: uid,
            item_index: 1000,
            data: 1,
            durability: 0,
            amplify_type: 0,
            amplify_value: 0,
        });
    }
    let mut drops: Vec<_> = DropMotion::scatter(&row, 9, 0).collect();
    for (i, drop) in drops.iter_mut().enumerate() {
        assert_eq!(drop.motion.spawn.rotation[0], i as f32 * 120.);
        assert_eq!(drop.advance(0)?.0, [400, 120, 70]);
        let (position, spin) = drop.advance(200)?;
        assert!(position[2] > 70);
        assert_eq!(spin, if i == 0 { -2. } else { 2. });
        for t in (210..1000).step_by(10) {
            drop.advance(t)?;
        }
        let ground = drop.advance(1000)?;
        assert_eq!((ground.0[2], ground.1), (0, 0.));
        assert_eq!(ground, drop.advance(2000)?);
    }
    row.grass = true;
    for (i, mut drop) in DropMotion::scatter(&row, 9, 15).enumerate() {
        assert_eq!(drop.motion.spawn.rotation[0], 9. + i as f32 * 120.);
        assert_eq!(drop.advance(15)?.0, [400, 120, 60]);
    }
    let n = std::num::NonZeroU32::new(row.items.len().try_into()?).unwrap();
    for (item, angles) in row
        .items
        .iter()
        .zip([[407., 68.], [301., 77.], [474., 65.]])
    {
        let mut drop = DropMotion::monster(10001, n, &item.ground(), row.position, 42);
        assert_eq!(&drop.motion.spawn.rotation[..2], &angles);
        assert_eq!(drop.advance(42)?.0, [400, 120, 60]);
    }
    Ok(())
}
