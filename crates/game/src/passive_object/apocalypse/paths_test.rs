/// 使用测试脚本逐段运行同版原始 B3B170 的返回值，覆盖负坐标和总时长截断后的尾段。
#[test]
fn priest_awakening_paths() -> anyhow::Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/priest-awakening.json"
    )))?;
    let duration = data["static"][4].as_i64().unwrap() as i32;
    for (i, beam) in data["beams"].as_array().unwrap().iter().enumerate() {
        for point in beam.as_array().unwrap() {
            let [t, x, y]: [i32; 3] = serde_json::from_value(point.clone())?;
            assert_eq!(sample(i, t, duration), [x, y], "beam={i} age={t}");
        }
    }
    Ok(())
}
