/// 651C5B 在所有特效档只判断一次。先用足够高的发射点检查 PTL 全批，再验证空档切高也不补发。
#[test]
fn fighter_nen_flower_blast_quality() -> Result<()> {
    let a = crate::test_archive()?;
    let definition = Arc::new(ObjectDefinition::load(&a, 21021)?);
    for (quality, count) in [(0, 0), (1, 7), (2, 15)] {
        let mut world = ObjectWorld::default();
        let mut scene = ParticleScene::default();
        scene.quality = quality;
        let pos = [300, 200, 160];
        world.stationary_with_binding(
            ObjectSpawn {
                definition: definition.clone(),
                level: 7203,
                master: None,
            },
            pos,
            true,
            0,
            None,
        )?;
        world.instances[0].apply_creation_data(&[238, 2, 100])?;
        for t in [20, 40, 100, 300, 420, 620, 2000] {
            world.advance(t, pos, true)?;
            scene.advance(&a, &mut world, t)?;
            let arcs = world
                .effects
                .iter()
                .filter(|a| a.path.ends_with("/thunder1.ani"))
                .count();
            assert_eq!(
                arcs,
                usize::from(quality == 2 && t < 580),
                "quality={quality} t={t}"
            );
            if t <= 300 {
                assert_eq!(scene.particles.len(), count, "quality={quality} t={t}");
                assert!(
                    scene
                        .particles
                        .iter()
                        .all(|p| (0.8..=1.1).contains(&p.scale)
                            && (130.0..=290.0).contains(&p.motion.spawn.position[2]))
                );
                scene.quality = 2;
            }
        }
        assert!(world.instances.iter().all(|o| o.dead));
        assert!(world.effects.is_empty() && scene.particles.is_empty());
    }
    Ok(())
}
