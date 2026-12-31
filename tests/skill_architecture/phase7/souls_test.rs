use super::*;
use crate::combat::character_hit::HitCharacter;

/// 模拟已经核实死亡边沿后的角色受击回调，观察席、死亡和同源沼泽不得消耗本次余量。
#[test]
fn death_source_and_room() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 0, [500., 200., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.install_skills(&a, &[[87, 1]])?;
    let Profession::Swordman(s) = &mut p.profession else {
        unreachable!()
    };
    s.techniques.balls.begin_souls(2);
    for (index, host, dead, count) in [
        (20053, true, false, 0),
        (20054, false, false, 0),
        (20054, true, true, 0),
        (20054, true, false, 1),
        (20054, true, false, 1),
        (20054, true, false, 0),
    ] {
        p.runtime.controlling = host;
        p.runtime.hp.dead = dead;
        p.object_defeated_target(index, [-9, 70, 4], 101);
        let data = p.take_absorptions();
        assert_eq!(data.len(), count);
        if count > 0 {
            assert_eq!(data[0].data, [247, 255, 71, 0, 54, 0]);
            assert_eq!(data[0].skill, 87);
        }
        println!("P7 source {index} {host} {dead} {data:?}");
    }
    let Profession::Swordman(s) = &mut p.profession else {
        unreachable!()
    };
    s.techniques.balls.begin_souls(1);
    p.leave_room_objects(100)?;
    p.object_defeated_target(20054, [0; 3], 100);
    assert!(p.take_absorptions().is_empty());
    Ok(())
}
