/// 对照 72EE90 六次随机调用和 4FA610 实参，包含左右、正负 Y 与各增量上界。
#[test]
fn witch_frost_spin_original() -> Result<()> {
    let a = crate::test_archive()?;
    let template = moving::load_motion(&a, "character/mage/particle/frostspin.ptl")?;
    let original: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../../../docs/pvf-script/evidence/witch-exe.json"
    ))?;
    for row in original["frost_spin"].as_array().unwrap() {
        let mut doc = template.as_ref().clone();
        let draws: [u32; 6] = serde_json::from_value(row["draw"].clone())?;
        let mut iter = draws.into_iter();
        let (variant, right) = frost_spin(&mut doc, || iter.next().unwrap());
        assert!(iter.next().is_none());
        let motion = moving::movement(&doc, [450, 230, 135], right)?;
        assert_eq!(serde_json::json!(motion.first.map(|p| p[0])), row["axes"]);
        assert_eq!(motion.raw_block()[88], row["left"].as_u64().unwrap() as u8);
        assert_eq!(variant, row["variant"].as_i64().unwrap() as i32);
    }
    Ok(())
}
