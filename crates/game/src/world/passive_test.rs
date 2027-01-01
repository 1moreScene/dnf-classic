use super::*;
use crate::{jobs::player::PlayerCharacter, passive_object::ObjectDefinition};
use std::collections::BTreeSet;

/// 名单不随模板、物件号或队伍传播，双向均禁止时登记一侧不足以放行。
#[test]
fn object_pass_list_identity() {
    let mut a = PassiveObjectCollision::new(
        [100, 60, 0], Some([60, 30]), Some("[do not pass]"), Some(100),
    ).unwrap();
    let mut b = a.clone();
    let mut other = b.clone();
    assert!(!a.passage.same_instance(&b.passage));
    a.passage.register_instance();
    assert!(a.passage.same_instance(&a.clone().passage));
    assert!(!a.passage.same_instance(&b.passage));
    a.passage.allow(&mut b.passage);
    assert!(!a.blocks(&b.footprint, 0, &b.passage));
    assert!(b.blocks(&a.footprint, 0, &a.passage));
    assert!(a.blocks(&other.footprint, 0, &other.passage));
    b.passage.allow(&mut a.passage);
    assert!(!b.blocks(&a.footprint, 0, &a.passage));
    a.pass_type = PassType::PassOnlyFloatType;
    assert!(a.blocks(&b.footprint, 0, &b.passage));
    a.pass_type = PassType::PassOnlyRedTeam;
    b.footprint.team = 0;
    assert!(a.blocks(&b.footprint, 1, &b.passage));
    drop(b);
    a.passage.allow(&mut other.passage);
    assert_eq!(a.passage.entries.as_deref().unwrap().len(), 1);
}

/// 同一真实 OBJ 经过动作实例创建、切换通行类型和销毁后，角色每帧使用最新的有效列表。
#[test]
fn active_passage() -> Result<()> {
    let pvf = crate::test_archive()?;
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 10]],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut player = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 0, 0, 1, 0)?;
    player.objects.create(
        ObjectDefinition::load(&pvf, 273)?.into(),
        [110., 60., 0.],
        true,
        0,
    )?;
    for (now, expected) in [(100, 171), (200, 160), (300, 171), (400, 160)] {
        if now == 200 {
            player.objects.instances[0].pass_type = Some("[pass all]".into());
        } else if now == 300 {
            player.objects.instances[0].pass_type = Some("[do not pass]".into());
        } else if now == 400 {
            player.objects.instances[0].destroy()?;
        }
        player.runtime.physics.axes[0].position = 180.;
        player.runtime.physics.axes[0].velocity = -200.;
        player.update(now, &BTreeSet::new(), Some(&map))?;
        assert_eq!(player.runtime.position()[0], expected, "time {now}");
    }
    Ok(())
}
