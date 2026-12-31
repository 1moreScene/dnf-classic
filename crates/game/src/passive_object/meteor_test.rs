/// 逐项核对原4FA3A0最终入参，覆盖左右、负偏移、不同高度和两次抽样的顺序。
#[test]
fn noirpera_braze_original_earth_fire() -> Result<()> {
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-ador.json"
    ))?)?;
    let mut checked = 0;
    for r in evidence["original_meteor"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["entry"] == "6C4130")
    {
        let sample = r["sample"].as_i64().unwrap() as i32;
        let expected = earth_fire_position(
            [400, 300, r["z"].as_i64().unwrap() as i32],
            r["right"] == 1,
            sample % 100 - 50,
        );
        let mut count = 0;
        for e in r["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e[0] == "stationary" && e[1] == 40003)
        {
            assert_eq!(
                expected,
                std::array::from_fn(|i| e[3 + i].as_i64().unwrap() as i32),
                "{r}"
            );
            count += 1;
        }
        assert_eq!(
            count,
            if r["started"] == 0 && r["controller"] == 1 {
                (sample & 3) + 2
            } else {
                0
            }
        );
        checked += count;
    }
    assert!(checked > 0);
    Ok(())
}
