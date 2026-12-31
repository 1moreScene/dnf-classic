/// 与 6842F7 和 6846DC 的十二组实测逐项比较。奇数横距在 68453C 按世界坐标取整，左右角度会略有差异。
#[test]
fn gunner_mechanic_air_missile() -> Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/pvf-script/evidence/gunner-mechanic-air.json"
    ))?;
    let cases = data["missiles"]
        .as_array()
        .context("missing missile evidence")?;
    assert_eq!(cases.len(), 12);
    for case in cases {
        let right = case["right"].as_bool().unwrap();
        let target: [i32; 3] = serde_json::from_value(case["target"].clone())?;
        let flight = ArcFlight::new([700, 320, 80], target, 120, right);
        assert_eq!(serde_json::to_value(flight.via)?, case["via"]);
        assert_eq!(serde_json::to_value(flight.apex)?, case["apex"]);
        let samples: Vec<[i64; 5]> = serde_json::from_value(case["samples"].clone())?;
        for [t, x, y, z, rotation] in samples {
            let (pos, angle) = flight.sample(t as i32);
            let reference = f32::from_bits(rotation as u32);
            assert_eq!(pos.map(i64::from), [x, y, z], "t={t} {target:?} {right}");
            assert!(
                (angle - reference).abs() < 0.00001,
                "t={t} {target:?} {right} {angle} {reference}"
            );
        }
        assert_eq!(flight.sample(0).0, flight.origin);
        assert_eq!(flight.sample(700).0, target);
        assert!(flight.sample(350).0[2] > flight.origin[2]);
    }
    Ok(())
}
