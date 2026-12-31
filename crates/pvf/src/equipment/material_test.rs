use super::*;

/// 缺失数量、字符串替代编号、重复字段和未闭合段都不能变成可入包的材料。
#[test]
fn malformed_material_declarations() -> Result<()> {
    let base = "[name] `test` [usable job] `[all]` [/usable job] [icon] `item.img` 0
                [move wav] `SOUND` [stackable type] `[material]` 1";
    for suffix in [
        "[need material] 123",
        "[need material] `123` 2",
        "[need material] 123 0",
        "[need material] 123 1 [need material] 123 2",
        "[stack limit] -1",
        "[expiration date] `1`",
        "[summon apc] 1 2 3",
        "[string data] `[weapon]`",
    ] {
        let fields = ItemFields::parse(format!("{base} {suffix}").as_bytes())?;
        assert!(Stackable::read(String::new(), &fields).is_err(), "{suffix}");
    }
    Ok(())
}
