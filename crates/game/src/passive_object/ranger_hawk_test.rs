/// 662A26 的十二种入参以同版 EXE 隔离执行值为准，不能将自动档改成高档。
#[test]
fn at_ranger_hawk_effect_grade() -> Result<()> {
    for (stage, row) in [[150, 100, 50, 2500], [120, 80, 40, 2000], [90, 60, 30, 1500]].into_iter().enumerate() {
        for (grade, expected) in row.into_iter().enumerate() {
            assert_eq!(shot_interval(stage, grade)?, expected);
        }
    }
    assert!(shot_interval(0, 4).is_err() && shot_interval(3, 0).is_err());
    Ok(())
}
