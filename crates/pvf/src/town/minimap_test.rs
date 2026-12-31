/// 同版本四份 MM 的标签总数与教程条目数独立取自归档清单。
#[test]
fn navigation_scripts() -> Result<()> {
    let archive = crate::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut counts = [0; 3];
    for path in [
        "etc/minimap.mm",
        "region/minimap/arad.mm",
        "region/minimap/heaven.mm",
        "region/minimap/warfare.mm",
    ] {
        let map = MiniMap::parse(&archive.read(path)?)?;
        assert_eq!(map.image.is_some(), path.starts_with("region/"));
        counts[0] += map.areas.len();
        counts[1] += map.worlds.len();
        counts[2] += map.npcs.len();
    }
    assert_eq!(counts, [75, 23, 80]);
    assert_eq!(
        super::tutorial::book(&archive.read("etc/tutorialbook.etc")?)?.len(),
        22
    );
    Ok(())
}
