/// 用同一组五 WORD 验证 5FCE20 的三条回收路径和接收端不会重新发射。
#[test]
fn reflect_guard_bead_lifetime() -> Result<()> {
    let a = crate::test_archive()?;
    let source = load_motion(&a, "character/swordman/particle/reflectguardbead.ptl")?;
    let def = Arc::new(ObjectDefinition::load(&a, 20032)?);
    let motion = dnf_protocol::peer::StraightParticle {
        position: [400, 200, 68],
        right: true,
        straight_x: true,
        speed: source.axes[0].first,
        yaw: 0,
        pitch: 0,
        roll: 0,
        life: 1600,
        alpha: [100; 2],
    };
    for mode in 0..5 {
        let mut world = ObjectWorld::default();
        world.remote = mode == 3;
        let obj = world.skill_particle(
            def.clone(),
            &source,
            &motion,
            -50,
            0,
            (mode == 3).then_some([99, 7]),
        )?;
        obj.reflect_guard_bead([150, 1250, 2, -40, 150], 0)?;
        assert_eq!(obj.attack.as_ref().unwrap().damage_bonus, -50);
        assert_eq!(obj.body_scale(), 1.25);
        obj.history.objects.insert(7);
        world.advance(149, [0; 3], true)?;
        assert!(world.instances[0].history.objects.contains(&7));
        if mode == 4 {
            world.instances[0].complete_hit(true, false)?;
        }
        world.advance(150, [0; 3], true)?;
        assert!(world.instances[0].history.objects.is_empty());
        match mode {
            0 => {
                world.advance(1300, [0; 3], true)?;
                assert!(
                    world.instances[0]
                        .animation_path()
                        .ends_with("eg-ball-end.ani")
                );
                assert_eq!(world.instances[0].body_scale(), 1.25);
                world.advance(1601, [0; 3], true)?;
                assert!(world.effects.is_empty());
            }
            1 => {
                world.instances[0].destroy()?;
                world.advance(170, [0; 3], true)?;
                assert_eq!(world.effects.len(), 1);
                assert!(world.effects[0].path.ends_with("eg-ball-end.ani"));
            }
            4 => {
                // STUCK 进入 4F9350，+80 的 150 毫秒重置照常触发。再次命中只延长剩余时间。
                let before = world.instances[0].position();
                let frame = world.instances[0].animation.as_ref().unwrap().frame;
                for now in [199, 248] {
                    world.advance(now, [0; 3], true)?;
                    let o = &mut world.instances[0];
                    assert_eq!(o.position(), before);
                    assert_eq!(o.animation.as_ref().unwrap().frame, frame);
                    assert_eq!(o.bead.as_ref().unwrap().hits, 0);
                    assert_eq!(o.motion.elapsed_ms(now), 149);
                    if now == 199 {
                        o.complete_hit(true, false)?;
                        o.complete_hit(true, false)?;
                    }
                }
                world.advance(349, [0; 3], true)?;
                assert_eq!(world.instances[0].position()[0], before[0] + 9);
                world.advance(1449, [0; 3], true)?;
                assert!(world.instances[0].animation_path().ends_with("eg-ball.ani"));
                world.advance(1450, [0; 3], true)?;
                assert!(world.instances[0].animation_path().ends_with("eg-ball-end.ani"));
                world.advance(1751, [0; 3], true)?;
                assert!(world.effects.is_empty());
            }
            _ => {
                for _ in 0..2 {
                    let bounds =
                        crate::collision::CollisionBox::from_bounds([480, 201, 68, 10, 15, 23]);
                    world.instances[0].contact_effect(bounds,super::ContactTarget{position:[500,200,0],height:0,identity:None},170)?;
                    world.instances[0].complete_hit(false, false)?;
                }
                world.advance(180, [0; 3], true)?;
                assert_eq!(world.effects.len(), 2);
                assert_eq!(world.effects[0].position, [480, 201, 68]);
                assert!(world.effects[0].path.ends_with("damage.ani"));
            }
        }
        assert!(world.instances.is_empty());
        assert_eq!(world.bead_explosions.len(), usize::from(mode == 2));
        if let Some(e) = world.bead_explosions.first() {
            assert_eq!(e.data, [150, 0, 216, 255]);
            let body = Arc::new(ObjectDefinition::load(&a, 20048)?);
            world.create_at_level(body, e.position.map(|v| v as f32), e.right, 180, 0)?;
            let exp = &mut world.instances[0];
            exp.apply_creation_data(&[150, 0, 216, 255])?;
            assert_eq!(exp.attack.as_ref().unwrap().damage_bonus, -40);
            assert_eq!(exp.body_scale(), 1.5);
        }
    }
    Ok(())
}
