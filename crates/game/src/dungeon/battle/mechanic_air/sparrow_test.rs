/// 逐度与原 7CE2C0 的完整分档比对。另比对 7CF630 中 29% 的纵深修正和左右枪口。
#[test]
fn gunner_mechanic_air_sparrow_sector() -> Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../docs/pvf-script/evidence/gunner-mechanic-air.json"
    ))?;
    let sample = &data["sparrow"];
    let mut sectors = vec![];
    for angle in 0..360 {
        let (right, slot) = sector(angle);
        if angle == 0 || sector(angle - 1) != (right, slot) {
            sectors.push([angle, i32::from(right), slot as i32]);
        }
    }
    assert_eq!(serde_json::to_value(sectors)?, sample["sectors"]);
    let bearings: Vec<[i32; 3]> = serde_json::from_value(sample["bearings"].clone())?;
    for [x, y, expected] in bearings {
        assert_eq!(bearing([0; 3], [x, y, 0]), expected);
    }
    assert_eq!(muzzle([227, 310, 100], 180, false), ([207, 310, 98], 0));
    assert_eq!(muzzle([227, 310, 100], 0, true), ([247, 310, 98], 0));
    Ok(())
}
