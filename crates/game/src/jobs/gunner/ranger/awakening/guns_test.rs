/// 对照 tests/test_gunner_ranger_awakening.py 原指令内存样本，包含 Z 曲线在 375 前的截断。
#[test]
fn gunner_ranger_awakening_gun_tracks() -> Result<()> {
    let a = crate::test_archive()?;
    let mut guns = Guns::load(&a, 0)?;
    let sample = |guns: &Guns, i: usize, t| {
        Key::sample(&guns.tracks[i].points, t).map(|k| (k.alpha, k.position, k.red))
    };
    guns.build(0, |i| 100 * i, || 13);
    assert_eq!(guns.tracks[0].period, 163);
    assert_eq!(sample(&guns, 0, 99), None);
    assert_eq!(sample(&guns, 0, 266), Some((255, [35, 0, 113], false)));
    assert_eq!(sample(&guns, 0, 600), Some((255, [47, -2, 0], false)));
    assert_eq!(sample(&guns, 0, 800), None);
    assert_eq!(sample(&guns, 2, 800), Some((127, [30, 0, 374], false)));
    guns.build(1, |i| 100 * i, || 13);
    assert_eq!(guns.tracks[0].period, 526);
    assert_eq!(sample(&guns, 3, 0), Some((255, [-74, 0, 480], false)));
    assert_eq!(sample(&guns, 0, 100), Some((255, [44, 0, 106], true)));
    assert_eq!(sample(&guns, 3, 300), None);
    guns.build(2, |i| 100 * i, || 13);
    guns.destination(77);
    assert_eq!(sample(&guns, 2, 999), Some((255, [80, 0, 310], false)));
    assert_eq!(sample(&guns, 3, 999), Some((255, [40, 0, 310], false)));
    assert_eq!(sample(&guns, 2, 1300), None);
    Ok(())
}
