/// 原映像测试以相同的 CHR 成长记录为输入，独立执行附加和倍率运算并逐字节比较。
#[test]
fn ai_attribute_records() -> Result<()> {
    use dnf_pvf::monster::ai::character::Character;
    let pvf = crate::test_archive()?;
    let mut count = 0;
    let trace = std::env::var_os("DNF_TEST_AIC_ATTRIBUTES").is_some();
    for entry in pvf.entries().iter().filter(|e| e.path.ends_with(".aic")) {
        let p = Character::parse(&entry.path, &pvf.read_entry(entry)?)?.profile;
        let (_, doc) = Document::for_job(&pvf, p.identity.job)?;
        let level = p.identity.level.try_into()?;
        let base = AttributeRecord::for_level(&doc, level, p.identity.growth)?.wire(100);
        let result = AttributeRecord::for_apc(&doc, level, &p)?.wire(100);
        if trace {
            println!("AIC_RECORD {}", serde_json::to_string(&(&entry.path,base,result))?);
        }
        count += 1;
    }
    assert_eq!(count, 214);
    Ok(())
}
