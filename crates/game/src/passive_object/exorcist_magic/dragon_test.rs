/// 原始 x86 逐轴结果来自 tests/test_exorcist_magic.py，含所有关键点、半段和原表的零尾行。
#[test]
fn exorcist_magic_dragon_curves() -> Result<()> {
    let data: Vec<Vec<[i32; 4]>> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/exorcist-dragon.json"
    )))?;
    for (index, rows) in data.iter().enumerate() {
        for &[t, x, y, z] in rows {
            assert_eq!(sample(index, t), [x, y, z], "path={index}, t={t}");
        }
    }
    Ok(())
}
