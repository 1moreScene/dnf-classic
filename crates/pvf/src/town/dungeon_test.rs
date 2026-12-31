/// 8AD1EF 后两组均读浮点，只有第一组使用 C5C294。
#[test]
fn tower_initial_cool_time() -> Result<()> {
    let mut reader = Reader::new(b"1.75 -1.75 0.5 1.25")?;
    assert!(matches!(Parameter::read("[tower high skill initial cool time]", &mut reader)?,
        Parameter::Integers(values) if values == [1, -1]));
    assert!(matches!(Parameter::read("[tower high skill initial cool time rate]", &mut reader)?,
        Parameter::Floats(values) if values == [0.5, 1.25]));
    assert!(!reader.more());
    Ok(())
}
