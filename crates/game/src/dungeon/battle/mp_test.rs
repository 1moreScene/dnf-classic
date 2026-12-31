use super::*;

/// 输入与结果来自 test_monster_mp.py 直接执行的 MP 复制、等级插值及两个属性 getter。
#[test]
fn monster_mp_attributes() -> Result<()> {
    let original: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/resources/evidence/monster-mp.json"
    )))?;
    for row in original["attributes"].as_array().unwrap() {
        let [level, base, low, high, maximum, rate]: [i32; 6] =
            serde_json::from_value(row.clone())?;
        let doc =
            Doc::parse(format!("[level] 30 50 [MP regen speed] {low} {high}").as_bytes())?;
        let mp = Parameters::new(base, Parameters::regeneration(&doc, base, level)?);
        assert_eq!((mp.maximum, mp.regeneration), (maximum, rate));
    }
    Ok(())
}
