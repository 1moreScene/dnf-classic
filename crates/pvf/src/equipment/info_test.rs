use super::*;
/// 逐项验证本地完整注册表，显式运行，常规单测无需客户端。
#[test]
#[ignore]
fn registered_items() -> Result<()> {
    let raw = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dnf-client/Script.pvf"
    ))?;
    let archive = Archive::from_bytes(raw, &Default::default())?;
    let catalog = Catalog::load(&archive)?;
    for &id in catalog.0.keys().chain(catalog.1.stackables.keys()) {
        catalog.item_info(&archive, id)?;
    }
    Ok(())
}
