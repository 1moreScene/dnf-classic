use super::*;
/// 覆盖全部实装 NPC 与商店，包含未登记的活动文件；sample 目录是带占位符的语法说明。
#[test]
fn npc_scripts() -> Result<()> {
    let archive = Archive::from_bytes(
        std::fs::read("../../dnf-client/Script.pvf")?,
        &Default::default(),
    )?;
    for e in archive.entries() {
        let p = e.path.to_ascii_lowercase().replace('\\', "/");
        if p.starts_with("npc/") && p.ends_with(".npc") {
            Npc::parse(&p, &archive.read_entry(e)?).with_context(|| p)?;
        } else if p.starts_with("itemshop/") && p.ends_with(".shp") {
            ItemShop::parse(&archive.read_entry(e)?).with_context(|| p)?;
        }
    }
    let registry = numbered_paths(&archive.read("npc/npc.lst")?)?;
    let mut missing = vec![];
    let mut registered = 0;
    for (&id, name) in &registry {
        if archive.read(&format!("npc/{name}")).is_err() {
            missing.push(id);
            continue;
        }
        let npc = Npc::load(&archive, id)?;
        archive.read(&npc.animation)?;
        registered += 1;
        for (role, key) in npc.roles {
            if matches!(
                role.as_str(),
                "[item shop]" | "[itemshop]" | "[product item]"
            ) {
                ItemShop::load(&archive, key.try_into()?)?;
            }
        }
    }
    assert_eq!(registered, 64);
    assert_eq!(missing, [16]);
    let npc = Npc::load(&archive, 1000)?;
    let shop = ItemShop::load(&archive, npc.role("[item shop]").unwrap().try_into()?)?;
    assert_eq!(shop.npc, 1000);
    assert_eq!(shop.kind, "[weapon shop]");
    assert_eq!(shop.items, [1016]);
    Ok(())
}
