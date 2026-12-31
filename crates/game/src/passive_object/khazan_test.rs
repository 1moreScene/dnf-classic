/// 只驱动真实 OBJ 的绘制阶段。萨亚和罗刹不借用卡赞属性或播放卡赞的声音。
#[test]
fn swordman_field_layers() -> Result<()> {
    let pvf = crate::test_archive()?;
    for index in [20011, 20012, 20013, 20040] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        let mut world = ObjectWorld::default();
        world.create(def.clone(), [0.; 3], true, 0)?;
        let rasa = index == 20040;
        let o = &mut world.instances[0];
        assert_eq!(o.animation.is_some(), rasa);
        let scale = 250. / 233.;
        o.start_field_motion(20000, scale)?;
        assert_eq!(o.body_scale(), if rasa { scale } else { 1. });
        assert_eq!(o.field_scale(), Some(scale));
        for (now, phase, alpha) in [
            (0, 0, 0),
            (520, 0, 90),
            (1040, 1, 180),
            (19680, 2, 180),
            (19840, 2, 90),
        ] {
            world.advance(now, [0; 3], true)?;
            let o = &world.instances[0];
            let mut slots = o
                .attached
                .iter()
                .map(|a| {
                    assert_eq!(o.ghost_alpha(&a.clock, now), (!a.ground).then_some(alpha));
                    let slot = def
                        .document
                        .motions
                        .iter()
                        .position(|name| a.path == relative(&def.owner, name).unwrap())
                        .unwrap();
                    (slot, a.layer, a.ground)
                })
                .collect::<Vec<_>>();
            // 主体换帧会重排附层容器。核对 +1C 地面遍历、+18 普通遍历各自的绘制次序。
            slots.sort_by_key(|&(_, order, ground)| (!ground, order));
            let expected = if rasa {
                vec![(phase, 1, true), (3, 2, false), (4, 3, false)]
            } else if phase == 0 {
                vec![(2, 1, true), (3, 2, true), (1, 1, false), (0, 2, false)]
            } else {
                vec![(3 + phase, 2, true), (1, 1, false), (0, 2, false)]
            };
            assert_eq!(slots, expected, "object {index} at {now}");
            assert!(world.object_auras().next().is_none());
        }
    }
    Ok(())
}
