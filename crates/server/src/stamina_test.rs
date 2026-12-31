use super::*;
use dnf_pvf::{Archive, appearance::numbered_paths, town::dungeon::DungeonScript};

/// 用本地脚本全表验证字段类型，教学入口豁免只属于会话，不修改 DGN。
#[test]
fn script_rules() -> Result<()> {
    let pvf = Archive::from_bytes(
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../dnf-client/Script.pvf"
        ))?,
        &Default::default(),
    )?;
    let list = numbered_paths(&pvf.read("dungeon/dungeon.lst")?)?;
    assert_eq!(list.len(), 64);
    for &id in list.keys() {
        let script = DungeonScript::load(&pvf, id)?;
        assert_eq!(script.uses_fatigue(), !matches!(id, 11000 | 11001), "{id}");
        assert_eq!(
            script.weakness_exempt(),
            matches!(id, 33 | 62..=64 | 1500..=1502 | 3000..=3002 | 11000 | 11001),
            "{id}"
        );
    }
    Ok(())
}

/// 校验以秒为单位的恢复边界、余秒、上限以及东八区六点的切换。
#[test]
fn recovery() {
    assert_eq!(recover(10, 100, 159, false), (10, 100));
    assert_eq!(recover(10, 100, 221, false), (28, 220));
    assert_eq!(recover(10, 100, 112, true), (12, 112));
    assert_eq!(recover(99, 100, 161, false), (100, 161));
    assert_eq!(recover(10, 0, 999, true), (10, 999));
    assert_eq!(day(79199), 0);
    assert_eq!(day(79200), 1);
}
