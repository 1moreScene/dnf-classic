/// 逐字节比较 695890 的独立原指令输出与 Rust 实际发送辅助函数。
#[test]
fn witch_devices_stone_bytes() -> Result<()> {
    use MovementDirection::*;
    let v: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/witch-devices.json"
    ))?;
    for row in v["stones"]["rows"].as_array().unwrap() {
        let mut stream = v["stones"]["samples"].as_array().unwrap().iter();
        let dirs = std::array::from_fn(|i| {
            Some([Left, Right, Up, Down, Stopped][row["directions"][i].as_u64().unwrap() as usize])
        });
        for (i, point) in LANDINGS.into_iter().enumerate() {
            let data = stone(
                &mut || stream.next().unwrap().as_u64().unwrap() as u32,
                [350, 230, 0],
                point,
                dirs,
                row["grade"].as_i64().unwrap() as i32,
                446,
                7,
            );
            let hex = data.iter().map(|b| format!("{b:02x}")).collect::<String>();
            assert_eq!(row["data"][i], hex, "石块 {i} {dirs:?}");
        }
        assert_eq!(stream.next(), None);
    }
    Ok(())
}
