use super::*;

/// 与 test_monster_overhead.py 隔离执行的 926B40、929270 比较完整编号序列。
#[test]
fn champion_properties() -> anyhow::Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/resources/evidence/monster-overhead.json"
    ))?;
    assert_eq!(serde_json::json!(PROPERTIES), data["properties"]);
    for sample in data["samples"].as_array().unwrap() {
        let mut script = String::from("[common champion elemental property] ");
        for id in sample["elements"].as_array().unwrap() {
            let name = ["fire", "water", "dark", "light", "no"][id.as_u64().unwrap() as usize];
            script.push_str(&format!("`[{name} element]` "));
        }
        script.push_str("[/common champion elemental property]");
        let doc = Doc::parse(script.as_bytes())?;
        let codes: Vec<u32> = serde_json::from_value(sample["declared"].clone())?;
        let (element, result) = select(
            &doc,
            sample["level"].as_u64().unwrap() as u8,
            sample["seed"].as_u64().unwrap() as u32,
            &codes,
        );
        assert_eq!(element, sample["element"]);
        assert_eq!(serde_json::json!(result), sample["codes"]);
    }
    Ok(())
}
