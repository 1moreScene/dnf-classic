//! 用真实导弹模板检查 DC0590 的距离、随机模板和倒序提交路径。
use super::super::launcher_bomb::CNDrawFootprint;
use crate::random::SeededRandom;
use anyhow::Result;
use dnf_pvf::{Archive, passive_object::PassiveObjectDocument};

/// 87F5F9 的严格大于分支，距离按 Y 减 Z，插值时分别截断三轴。重复绘制不重复新增样本。
#[test]
fn at_mechanic_footprint_distance() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (owner, d) = PassiveObjectDocument::load(&pvf, 22271)?;
    let resources = super::Resources::load(&pvf, &owner, &d, 22271)?;
    let mut trail = CNDrawFootprint::new(0., SeededRandom { seed: 42 });
    let mut positions = Vec::new();
    for (t, point, n) in [
        (0, [100, 230, 50], 1),
        (0, [100, 230, 50], 1),
        (1, [100, 210, 65], 1),
        (2, [100, 210, 100], 2),
        (3, [30, 220, 75], 3),
    ] {
        positions.clear();
        trail.draw(Some(point), 35, t, &resources.smoke, |_, a| {
            assert!(a.path.contains("/tempester/missilesmoke"));
            positions.push(a.position);
            Ok(())
        })?;
        assert_eq!(positions.len(), n);
    }
    assert_eq!(positions, [[65, 220, 75], [100, 220, 75], [100, 230, 50]]);
    Ok(())
}
