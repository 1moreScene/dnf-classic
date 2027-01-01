/// 从实际 OBJ 建立单个 MAP 实例，不绕过构造器或预填 HP。
fn device_fixture(pvf: &Archive, id: u32) -> Result<ObjectWorld> {
    let mut world = ObjectWorld::default();
    world.create_stationary(
        ObjectDefinition::load(pvf, id)?.into(),
        [300, 180, 0],
        true,
        1,
        0,
        (dnf_protocol::peer::MAP_OBJECT_NETWORK, Some(7)),
    )?;
    Ok(world)
}

/// 比较普通破坏、底座保留、破损保留、零段移除和特殊行回退。只对实际移除的行计数。
#[test]
fn breakable_independent_devices() -> Result<()> {
    let pvf = crate::test_archive()?;
    for (id, hp) in [
        (262, 10),
        (263, 10),
        (264, 10),
        (1017, 10),
        (1018, 10),
        (270, 400),
        (804, 1),
        (805, 1),
        (840, 1),
        (843, 1),
        (1051, 1000),
        (1064, 20000),
        (832, 1000000),
        (833, 1000000),
        (837, 2000000),
        (838, 200000),
        (829, 900),
        (817, 500),
        (879, 100),
        (880, 100),
        (1016, 200000),
        (1061, 10000),
    ] {
        let mut world = device_fixture(&pvf, id)?;
        let o = &mut world.instances[0];
        assert!(!o.damage_boxes().is_empty(), "OBJ {id}");
        assert_eq!(o.hp, Some(hp), "OBJ {id}");
        if matches!(id, 1017 | 1018) {
            assert_eq!(o.attack.as_ref().unwrap().damage, 12.);
            let original = o.damage_boxes().to_vec();
            for speed in [200., -200., 200., -200.] {
                o.roll(speed, 0)?;
                assert_eq!(o.body_scale(), 0.65);
            }
            assert_eq!(o.damage_boxes(), original);
        }
        o.map_contact(false, true, 200, 1)?;
        o.damage(if matches!(id, 879 | 880) { 1 } else { hp }, true, 1)?;
        let retained = matches!(id, 804 | 805 | 840 | 1016 | 1061);
        assert_eq!(o.dead, !retained, "OBJ {id}");
        if retained && id != 1061 {
            assert!(!o.damage_box_enabled, "OBJ {id}");
        }
        world.advance_on_map(2, [0; 3], true, None)?;
        assert_eq!(
            world.destroyed_map_objects.len(),
            usize::from(!retained),
            "OBJ {id}"
        );
    }
    for (id, count) in [(258, 3), (799, 1)] {
        let mut world = device_fixture(&pvf, id)?;
        let o = &mut world.instances[0];
        for hit in 1..=count {
            assert!(o.map_contact(false, true, 200, hit)?);
            assert_eq!(o.damage_box_enabled, hit < count);
        }
        assert!(!o.dead);
    }
    Ok(())
}

/// 62899B…628A42 只选矩形内面向眼睛的角色。两端共用同一个状态消费者。
#[test]
fn breakable_observer() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut world = device_fixture(&pvf, 1051)?;
    let mut scene = Vec::new();
    for (id, x, y, right) in [
        (1, 620, 300, false),
        (2, 621, 180, false),
        (3, 310, 180, true),
        (4, 290, 180, true),
        (5, 290, 301, true),
        (6, 300, 180, true),
    ] {
        let mut c = world.instances[0].candidate();
        c.key = Key::Character([0x111, id]);
        c.network = Some([0x111, id]);
        c.kind = Kind::Character(0);
        c.position = [x, y, 0];
        c.right = right;
        c.team = Some(0);
        scene.push(c);
    }
    world.install_map_control(scene.into(), false);
    let o = &mut world.instances[0];
    for state in [2, 3, 0] {
        assert!(o.receive_device_state(state, &[], 1)?);
    }
    assert_eq!(o.stage.device.targets, [[0x111, 1], [0x111, 4]]);
    assert!(o.receive_device_state(3, &[], 2).is_err());
    Ok(())
}

/// 压力雷受击解除与成功踩中是两条路径。报警附层未播完不能提前创建子物件。
#[test]
fn breakable_pressure() -> Result<()> {
    let pvf = crate::test_archive()?;
    for stuck in [false, true] {
        let mut world = device_fixture(&pvf, 340)?;
        let o = &mut world.instances[0];
        assert!(o.device_attack() && !o.attack_boxes().is_empty());
        o.complete_hit(stuck, true)?;
        assert!(!o.dead && !o.device_attack() && o.attached.len() == 1);
        let mut children = Vec::new();
        o.advance_pressure_mine(&mut children)?;
        assert!(!o.stage.mechanism.started && children.is_empty());
        o.attached[0].clock.advance(1000)?;
        o.advance_pressure_mine(&mut children)?;
        assert!(o.dead && o.stage.mechanism.started && children.len() == 1);
    }
    let mut other = device_fixture(&pvf, 340)?;
    let o = &mut other.instances[0];
    assert!(o.trigger_contact(true, false, false, 1)?);
    assert!(o.dead && !o.stage.mechanism.started);
    Ok(())
}

/// 海草的受击许可和分段附层必须使用同一物件。三次生效后只保留底座。
#[test]
fn palace_object_grass() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut world = device_fixture(&pvf, 258)?;
    let o = &mut world.instances[0];
    let mut attack =
        crate::attack::AttackInfo::from_script(b"[hit info] `[blow]` `[no blood]` 0 1")?;
    assert_eq!(o.native_defense_response(&attack).kind, 3);
    attack.blood = true;
    assert_eq!(o.native_defense_response(&attack).kind, 0);
    for hit in 1..=3 {
        assert_eq!(o.object_flags(), 0x221);
        assert_eq!(o.attached.len(), 1);
        assert_eq!(o.attached[0].layer, 100);
        assert!(
            o.attached[0]
                .path
                .ends_with(&format!("seagrassmagic{hit}.ani"))
        );
        o.outputs.clear();
        assert!(o.map_contact(false, true, 200, hit)?);
        assert!(o.outputs.iter().any(|(_, _, _, cmd)| matches!(cmd,
            Command::Particle(path, [0, 0, 60]) if path.ends_with("seagrassdestroy.ptl"))));
        assert!(
            o.outputs
                .iter()
                .any(|(_, pos, _, cmd)| *pos == [300, 180, 0]
                    && matches!(cmd,
            Command::Particle(path, [0, 0, 0]) if path.ends_with("seagrassbubble.ptl")))
        );
    }
    assert_eq!(o.object_flags(), 0x21);
    assert!(o.animation_path().ends_with("seagrassbasestone.ani"));
    assert!(o.attached.is_empty() && o.damage_boxes().is_empty() && !o.dead);
    Ok(())
}

/// 对三种喷火方向验证发射原点、受击中断、已经产生的粒子及两次破损回调。
#[test]
fn palace_object_flame() -> Result<()> {
    use crate::particle_scene::ParticleScene;
    use dnf_protocol::peer::SET_STATE;
    let pvf = crate::test_archive()?;
    for id in [1037, 1041, 1045] {
        let mut world = device_fixture(&pvf, id)?;
        let o = &mut world.instances[0];
        o.bind_map_geometry(150, None);
        assert!(o.target_controlled_field());
        assert!(o.receive_device_state(3, &[], 0)?);
        let sign = if o.motion.right { 1 } else { -1 };
        let point = if id == 1045 {
            [300 + 42 * sign, 181, 55]
        } else {
            [300 + 80 * sign, 181, 50]
        };
        assert_eq!(o.motion_emitters[0].point, point);
        let mut particles = ParticleScene::default();
        particles.advance(&pvf, &mut world, 0)?;
        particles.advance(&pvf, &mut world, 100)?;
        let emitted = particles.particles.len();
        assert_ne!(emitted, 0);
        let o = &mut world.instances[0];
        o.damage(1, true, 101)?;
        assert!(!o.stage.damaged && !o.device_attack() && o.motion_emitters.is_empty());
        assert!(world.take_messages().iter().any(|m| m.opcode == SET_STATE
            && SetStatePacket::decode_body(&m.body).is_ok_and(|p| p.state == 0)));
        particles.advance(&pvf, &mut world, 200)?;
        assert_eq!(particles.particles.len(), emitted);
        let o = &mut world.instances[0];
        let threshold = o.definition.document.int_data[8];
        for amount in [o.hp.unwrap() - threshold, threshold] {
            o.outputs.clear();
            o.damage(amount, true, 201)?;
            assert_eq!(
                o.outputs
                    .iter()
                    .filter(|(_, pos, _, cmd)| *pos == [300, 180, 120] && matches!(cmd,
                Command::ParticleAt(path) if path.ends_with("flamedragonheaddestroy.ptl")))
                    .count(),
                1
            );
            assert!(o.stage.damaged && !o.device_attack());
        }
        assert!(o.dead);
    }
    Ok(())
}
