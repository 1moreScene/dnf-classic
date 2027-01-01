use super::*;
use crate::global::attack::AddHitObject;

/// 原 30571 运动块两端同向采样，验证往返经过同一位置时能重新命中目标。
#[test]
fn boomerang_return() -> Result<()> {
    let pvf = crate::test_archive()?;
    let shot = Projectile::load(&pvf, 30571, "monster/darkelf/particle/boomerang.ptl")?;
    let owner = [0x211, 10000];
    let point = [600, 180, 80];
    assert!(shot.needs_throw_identity());
    for right in [false, true] {
        let movement = shot.movement(point, right, 0)?;
        assert_eq!(
            (movement.first[0], movement.changing_term, movement.life),
            ([800, 0], 1000, 2100)
        );
        for remote in [false, true] {
            let mut world = ObjectWorld::default();
            let object = shot.fire(&mut world, 100, point, right, movement.life, [0; 2])?;
            object.peer_id = Some([dnf_protocol::peer::passive_network(0), 5]);
            object.set_monster_creator(owner);
            let mut source = Candidate {
                key: Key::Monster(owner),
                kind: Kind::Monster(1098),
                network: Some(owner),
                position: [600, 200, 0],
                master: None,
                ..object.candidate()
            };
            world.install_scene(owner, remote, Arc::from([source]));
            world.advance(350, point, true)?;
            let outbound = &mut world.instances[0];
            let [x, y, z] = outbound.position();
            assert_eq!((x > point[0], y, z), (right, 200, 80));
            assert!(!outbound.attack_boxes().is_empty());
            assert!(outbound.attack.as_ref().unwrap().can_combo());
            assert!(AddHitObject(&mut outbound.history, 7));
            world.advance(599, point, true)?;
            assert!(!AddHitObject(&mut world.instances[0].history, 7));
            world.advance(600, point, true)?;
            assert!(AddHitObject(&mut world.instances[0].history, 7));
            world.advance(1100, point, true)?;
            source.position[1] += 12;
            world.install_scene(owner, remote, Arc::from([source]));
            world.advance(1850, point, true)?;
            let inbound = &mut world.instances[0];
            assert_eq!(inbound.position(), [x, 212, 80]);
            assert!(AddHitObject(&mut inbound.history, 7));
            assert!(inbound.attack_enabled && !inbound.attack_boxes().is_empty());
            world.advance(2100, point, true)?;
            assert_eq!(world.instances[0].position()[0], point[0]);
            world.advance(2110, point, true)?;
            assert_eq!(world.instances.is_empty(), !remote);
        }
    }
    Ok(())
}

/// 同类 30411 仅读取 300 毫秒间隔，越过父物不会提前注销。两类受击都经 5EFBE0 停用。
#[test]
fn boomerang_disarm() -> Result<()> {
    let pvf = crate::test_archive()?;
    for (index, path, interval) in [
        (30411, "monster/skeleton/particle/boomerang.ptl", 300),
        (30571, "monster/darkelf/particle/boomerang.ptl", 500),
    ] {
        let shot = Projectile::load(&pvf, index, path)?;
        let mut world = ObjectWorld::default();
        let point = [600, 180, 80];
        let object = shot.fire(&mut world, 0, point, true, shot.lifetime().unwrap(), [0; 2])?;
        object.history.objects.insert(7);
        world.install_scene([0x211, 10000], false, Arc::from([]));
        world.advance(interval - 1, point, true)?;
        assert!(world.instances[0].history.objects.contains(&7));
        world.advance(interval, point, true)?;
        assert!(world.instances[0].history.objects.is_empty());
        if index == 30411 {
            world.advance(2010, point, true)?;
        }
        let object = &mut world.instances[0];
        assert!(
            object.native_damageable()
                && object.trigger_contact(false, false, false, object.last)?
        );
        assert!(!object.dead);
        assert!(object.trigger_contact(true, false, false, object.last)?);
        assert!(object.disarmed() && !object.attack_enabled && !object.damage_box_enabled);
    }
    Ok(())
}
