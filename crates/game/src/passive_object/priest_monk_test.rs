/// 对照原 6A8E96…6A8FC5 的 x87 写回位模式，包含斜向和某轴最大速度为零。
#[test]
fn monk_apparition_velocity() -> Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/pvf-script/evidence/monk-apparition.json"
    ))?;
    for c in data["movement"].as_array().unwrap() {
        let [x, y, sx, sy] = std::array::from_fn(|i| c[i].as_i64().unwrap() as i32);
        let v = hurricane_velocity([400, 230, 0], Some([400 + x, 230 + y, 0]), [sx, sy]);
        assert_eq!(
            v.map(f32::to_bits),
            [
                c[4].as_u64().unwrap() as u32,
                c[5].as_u64().unwrap() as u32,
                0
            ]
        );
    }
    Ok(())
}
