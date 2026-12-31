/// 528F38 只在达到下一次检查时抽取，成功时才消耗第二个数。释放状态后地面图仍按自身 ANI 到期。
#[test]
fn status_projection_poison_floor() -> Result<()> {
    use crate::{
        particle_scene::{ParticleRandom, Visual},
        passive_object::ObjectWorld,
        random::SeededRandom,
    };
    let archive = crate::test_archive()?;
    let random = ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    let mut scene = ParticleScene::default();
    scene.configure(Default::default(), &random);
    let mut floor = PoisonFloor::default();
    let mut objects = ObjectWorld::default();
    for (time, right, expected) in [
        (0, false, None),
        (300, false, Some(0)),
        (600, true, Some(1)),
    ] {
        let seed = (0..)
            .find(|&seed| {
                let mut r = SeededRandom { seed };
                (r.next_value() % 5 == 0).then(|| r.next_value() % 2) == expected
            })
            .unwrap();
        random.state.borrow_mut().seed = seed;
        let point = [100 + time, 123, 70];
        let count = scene.particles.len();
        floor.advance(&archive, &mut scene, time, point, right, time)?;
        assert_eq!(
            scene.particles.len(),
            count + usize::from(expected.is_some())
        );
        let after = random.state.borrow().seed;
        floor.advance(&archive, &mut scene, time + 299, [0; 3], !right, time + 299)?;
        assert_eq!(random.state.borrow().seed, after);
        let Some(index) = expected else { continue };
        let p = scene.particles.last().unwrap();
        let Visual::Animation(path, _) = &p.visual else {
            unreachable!()
        };
        assert!(path.ends_with(&format!("poisonfloor{}.ani", index + 1)));
        assert_eq!(p.layer()?, dnf_pvf::town::Layer::Bottom);
        assert_eq!(p.motion.position, [point[0] as f32, 123., 0.]);
        assert_eq!(p.motion.right, right);
    }
    drop(floor);
    scene.advance_instances(&mut objects, 1000)?;
    assert_eq!(scene.particles.len(), 2);
    scene.advance_instances(&mut objects, 10000)?;
    assert!(scene.particles.is_empty());
    Ok(())
}
