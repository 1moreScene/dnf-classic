use super::*;
use std::collections::BTreeSet;

/// 47 行共对应 54 个编号，分别验证空备选、共用行、相同动画与不同偏移。
#[test]
fn title_balloon_catalog() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rows = TitleBalloonInfo::load(&archive)?.entries;
    assert_eq!(rows.len(), 47);
    let ids = rows.iter().flat_map(|r| r.equipment).filter(|&id| id != -1);
    assert_eq!(ids.clone().count(), 54);
    assert_eq!(ids.collect::<BTreeSet<_>>().len(), 54);
    assert_eq!(rows[0].equipment, [26029, -1]);
    assert_eq!(rows[0].offset, [-50, -22]);
    assert_eq!(rows[6].equipment, [26070, 26080]);
    assert_eq!(
        rows[6].animations,
        ["SeaBalloonSharkStay.ani", "SeaBalloonSharkMove.ani"]
    );
    assert_eq!(rows[16].offset, [-49, -22]);
    assert_eq!(rows[28].animations, ["Sosi_Candy.ani"; 2]);
    assert_eq!(rows[46].equipment, [26234, -1]);
    assert_eq!(rows[46].offset, [-59, -22]);
    Ok(())
}

/// 列宽和结束标签缺失都会破坏后续称号对应关系，必须在读表时拒绝。
#[test]
fn title_balloon_structure() {
    for data in [
        "1 -1 `a` `b` -59 [/title balloon info]",
        "1 `a` `b` -59 -22 [/title balloon info]",
        "1 -1 `a` `b` -59 -22",
        "1 -1 `a` `b` -59 -22 [/title balloon info] 2",
    ] {
        let raw = format!("[title balloon info] {data}");
        assert!(TitleBalloonInfo::parse(raw.as_bytes()).is_err(), "{data}");
    }
}
