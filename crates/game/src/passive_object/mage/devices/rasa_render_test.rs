/// 原 23062 工厂加载全部高度段。时间跨过首击和重播时刻，独立验证六个槽的帧和淡出。
#[test]
fn witch_rasa_render_layers() -> Result<()> {
    use crate::interval_timer::IntervalTimer;
    let a = crate::test_archive()?;
    let mut world = ObjectWorld::default();
    world.create(
        Arc::new(ObjectDefinition::load(&a, 23062)?),
        [350., 230., 0.],
        false,
        0,
    )?;
    let o = &mut world.instances[0];
    let id = [100, 10000];
    let key = Key::Monster(id);
    let mut target = Candidate {
        key,
        kind: crate::action::Kind::Monster(1),
        network: Some(id),
        alive: true,
        position: [400, 220, 20],
        ..o.candidate()
    };
    for (height, size) in [(100, 1), (101, 2), (200, 2), (201, 3)] {
        let mut s = Device {
            phase: 3,
            interval: [500; 2],
            ..Default::default()
        };
        let mut timer = IntervalTimer::new(s.interval[0], -1, false, true);
        timer.resetInstant(70);
        s.rasa.insert(id, timer);
        s.rasa_bound.insert(id, 0);
        o.scene = [target].into();
        o.hold_targets = [HoldTarget {
            key,
            height,
            hittable: true,
            grabbable: true,
            grabbable_without_flag: true,
        }]
        .into();
        for now in [0, 69, 70, 140, 209, 210, 499, 500, 510, 560, 609, 610] {
            if now == 510 {
                s.phase = 4;
                s.start = now;
            }
            if now <= 510 {
                o.advance_rasa_holds(&mut s, now)?;
            } else {
                o.advance_rasa_layers(&mut s, now)?;
            }
            if now == 610 {
                assert!(o.scene_effects.is_empty());
                break;
            }
            assert_eq!(o.scene_effects.len(), 2);
            for (i, node) in o.scene_effects.iter().enumerate() {
                let r = node.reference.unwrap();
                assert_eq!((r.object, r.before), (GraphicObject::Network(id), i == 0));
                assert_eq!(node.position, [400, 220, 20 + height / 2]);
                assert!(node.right && node.independent && !node.ground);
                assert!(
                    node.path
                        .ends_with(&format!("hold{size}-{}.ani", 3 * i + 1))
                );
                assert_eq!(node.attached.len(), 2);
                for (n, c) in std::iter::once(&node.animation)
                    .chain(node.attached.iter().map(|a| &a.clock))
                    .enumerate()
                {
                    assert_eq!(c.flip_type, None);
                    assert_eq!(
                        c.alpha_rate,
                        match now {
                            560 => Some(127),
                            609 => Some(2),
                            _ => None,
                        }
                    );
                    if now == 140 {
                        assert_eq!(c.finished, i == 0 && n == 0);
                    }
                    if now == 499 {
                        assert!(c.finished);
                    }
                    if now == 500 {
                        assert_eq!((c.finished, c.frame), (false, Some(0)));
                    }
                }
            }
        }
        target.right = !target.right;
    }
    Ok(())
}
