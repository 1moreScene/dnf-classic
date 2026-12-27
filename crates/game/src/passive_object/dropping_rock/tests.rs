//! 使用实际工厂和攻击资料，分别推进触发器、落点和派生物件。
use super::*;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, MAP_OBJECT_NETWORK};

/// 一张首尾不可抽样的五块地图。两行触发器共用触发标记。
fn room(pvf: &Archive, remote: bool) -> Result<(ObjectWorld, CNRDMap)> {
    let mut world = ObjectWorld::default();

    world.install_map_control(Arc::from([]), remote);
    let def = Arc::new(ObjectDefinition::load_map(pvf, 1028, false)?);
    for row in 0..2 {
        world.create_stationary(
            def.clone(),
            [400 + i32::from(row) * 160, 200, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(row)),
        )?;
    }
    let map = CNRDMap {
        tiles: vec![vec![[0; 14]; 30]; 5],
        extended_tiles: vec![],
        virtual_movable_area: vec![[0, 0, 1120, 420]],
        passive_objects: vec![],
    };
    Ok((world, map))
}

/// 用公共的 93F9D0 取得命中种子，包括严格小于阈值的相邻两项。
fn seed(sample: u32) -> u32 {
    (0..)
        .find(|&n| crate::random::room_random(n, 0x9350, 100) == sample)
        .unwrap()
}

/// 6268A0 使用严格小于，6267A0 只在非触发时清除历史。未触发时保留十秒以后的攻击框。
#[test]
fn purgatory_trigger() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let (mut world, map) = room(&pvf, false)?;
    let o = &mut world.instances[0];
    assert!(o.device_attack() && o.target_controlled_field());
    assert_eq!(o.team, Some(100));
    o.history.objects.insert(1);
    o.rock_trigger_hit(0, seed(30));
    for t in [3000, 3001, 10001] {
        world.advance_on_map(t, [0; 3], true, Some(&map))?;
        assert_eq!(world.instances.len(), 2);
        let o = &world.instances[0];
        assert_eq!(o.history.objects.contains(&1), t == 3000);
        assert_eq!(o.attack_boxes(), [[-68, -51, 0, 138, 100, 260]]);
    }
    for (hit, tick, remaining) in [(1, 2, 1), (3001, 5001, 0), (3001, 5002, 2)] {
        let (mut world, map) = room(&pvf, false)?;
        world.instances[1].rock_trigger_hit(hit, seed(29));
        world.instances[0].rock_trigger_hit(hit, seed(29));
        assert_eq!(
            world
                .instances
                .iter()
                .flat_map(|o| &o.outputs)
                .filter(|(_, _, _, c)| matches!(c, Command::Shake([4, 2000])))
                .count(),
            1
        );
        assert!(
            world.instances[1]
                .outputs
                .iter()
                .any(|(_, _, _, c)| matches!(c, Command::Sound(s) if s=="TAU_EQUAKE"))
        );
        world.advance_on_map(tick, [0; 3], true, Some(&map))?;
        if remaining == 2 {
            assert_eq!(world.instances.len(), 2);
            assert!(world.map_device_children.is_empty());
        } else {
            assert_eq!(world.instances.len(), 1);
            assert_eq!(
                world.instances[0].local_identity(),
                [MAP_OBJECT_NETWORK, remaining]
            );
            assert!(!world.map_device_children.is_empty());
        }
    }
    Ok(())
}

/// 每个中间图块固定抽两次第五种，校验 15h 预警配对、位置、变体、计数和父对象注销顺序。
#[test]
fn purgatory_creation() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let (mut host, map) = room(&pvf, false)?;
    let (mut guest, _) = room(&pvf, true)?;
    guest.advance_on_map(0, [0; 3], true, Some(&map))?;
    guest.instances[0].rock_trigger_hit(1, seed(0));
    guest.advance_on_map(2, [0; 3], true, Some(&map))?;
    assert!(guest.map_device_children.is_empty() && guest.instances.len() == 2);
    let mut local = ObjectWorld::default();
    let mut remote = ObjectWorld::default();
    let mut requests = vec![];
    host.instances[0].drop_rocks(&map, &[], &mut requests, || 4);
    assert_eq!(requests.len(), 12);
    host.create_device_children(requests, 2)?;
    host.instances[0].destroy()?;
    host.advance_on_map(2, [0; 3], true, Some(&map))?;
    host.update_devices(&pvf, 1, &mut local, 2)?;
    let messages = host.take_messages();
    assert_eq!(messages.len(), 13);
    assert_eq!(messages[12].opcode, DESTROY_OBJECT);
    let parent = &mut guest.instances[0];
    for (i, m) in messages.iter().take(12).enumerate() {
        assert_eq!(m.opcode, CREATE_PASSIVE_OBJECT);
        let p = StationaryObjectPacket::<0>::decode_body(&m.body)?;
        let (index, param, z) = if i % 2 == 0 {
            (48012, 1, 0)
        } else {
            (1029, 4, 504)
        };
        assert_eq!(
            (p.index, p.parameter, p.position),
            (index, param, [(i as i16 / 4 + 1) * 224 + 4, 104, z])
        );
        let mut invalid = p.clone();
        invalid.position[0] = 0;
        assert!(!parent.receive_rock_child(&invalid, &mut remote, 2)?);
        invalid = p.clone();
        invalid.parameter += 1;
        assert!(!parent.receive_rock_child(&invalid, &mut remote, 2)?);
        assert!(parent.receive_rock_child(&p, &mut remote, 2)?);
        assert!(!parent.receive_rock_child(&p, &mut remote, 2)?);
    }
    for (a, b) in local.instances.iter().zip(&remote.instances) {
        assert_eq!(
            (a.position(), a.peer_id, a.motion.right),
            (b.position(), b.peer_id, b.motion.right)
        );
        if a.definition.index == 1029 {
            assert!(a.target_controlled_field() && b.target_controlled_field());
            assert_eq!(a.attack.as_ref().unwrap().damage, 100.);
        }
    }
    Ok(())
}

/// 八个 ANI 使用各自的攻击框。无警告的小石块也播碎裂声，只有前四种产生 PTL。
#[test]
fn purgatory_rocks() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let (host, map) = room(&pvf, false)?;
    for (variant, damage) in [200., 180., 150., 120., 100., 0., 0., 0.]
        .into_iter()
        .enumerate()
    {
        let mut requests = vec![];
        host.instances[0].drop_rocks(&map, &[], &mut requests, || variant as u32);
        assert_eq!(
            requests.len(),
            3 * (1 + variant % 3) * (1 + usize::from(variant < 5))
        );
        let mut rocks = ObjectWorld::default();
        requests
            .last()
            .unwrap()
            .install(&mut rocks, None, false, 0)?;
        let o = &mut rocks.instances[0];
        assert_eq!(o.level, variant as i32);
        assert_eq!(o.motion.right, variant % 2 != 0);
        assert_eq!(!o.attack_boxes().is_empty(), variant < 5);
        assert_eq!(o.z_acceleration, Some(-1200));
        o.rock_contact(None);
        assert_eq!(o.attack.as_ref().unwrap().damage, damage);
        for (kind, team, multiplier) in [
            (0, 1, 0.1),
            (0, 0, 1.),
            (1, 0, 0.),
            (2, 1, 0.),
            (3, 1, 0.),
            (4, 1, 0.1),
            (5, 1, 0.1),
            (6, 1, 0.),
            (7, 0, 0.),
            (8, 1, 0.),
        ] {
            o.rock_contact(Some((kind, team)));
            let atk = o.attack.as_ref().unwrap();
            assert_eq!(atk.damage, damage * multiplier);
            if atk.damage == 0. {
                assert_eq!(atk.damage_reaction, 0);
            }
        }
        o.destroy()?;
        assert!(
            o.outputs
                .iter()
                .any(|(_, _, _, c)| matches!(c, Command::Sound(s) if s=="TRAP_STONE_BREAK"))
        );
        assert_eq!(
            o.outputs
                .iter()
                .any(|(_, _, _, c)| matches!(c, Command::Particle(..))),
            variant < 4
        );
    }
    Ok(())
}

/// 炼狱各类箱、罐、椅。抽中精灵时立刻释放，石化和失明气体等待感叹号结束后才生效。
#[test]
fn purgatory_containers() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (index, hp, child, level, status) in [
        (300, 300, 0, 0, 0),
        (774, 500, 0, 0, 0),
        (775, 1, 48019, 5, 7),
        (775, 1, 48019, 21, 7),
        (800, 1, 48022, 21, 5),
        (775, 1, 2210, 1, 0),
        (800, 1, 2011, 1, 0),
    ] {
        let mut world = ObjectWorld::default();
        world.create_stationary(
            ObjectDefinition::load_map(&pvf, index, true)?.into(),
            [400, 240, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(7)),
        )?;
        let o = &mut world.instances[0];
        assert_eq!(o.hp, Some(hp));
        if child != 0 {
            o.bind_trap(&pvf, child, level)?;
        }
        if hp > 1 {
            o.damage(hp - 1, true, 1)?;
            assert!(!o.dead && o.hp == Some(1));
        }
        o.damage(1, true, 2)?;
        let until = o.stage.warning_until;
        assert_eq!(until.is_some(), status != 0);
        if let Some(t) = until {
            assert!(!o.dead && o.damage_boxes().is_empty());
            world.advance_on_map(t - 1, [0; 3], true, None)?;
            assert!(
                !world
                    .outputs
                    .iter()
                    .any(|o| matches!(o.3, Command::Create(_)))
            );
        }
        let t = until.unwrap_or(2);
        world.advance_on_map(t, [0; 3], true, None)?;
        assert!(world.instances.is_empty());
        assert_eq!(world.take_map_releases(), [[MAP_OBJECT_NETWORK, 7]]);
        let mut actor = ObjectWorld::default();
        actor.install_scene([0x111, 11], false, Arc::from([]));
        world.route_map_children(0, &mut actor);
        crate::particle_scene::ParticleScene::default().advance(&pvf, &mut actor, t)?;
        assert_eq!(actor.instances.len(), usize::from(child != 0));
        if let Some(o) = actor.instances.first() {
            assert_eq!((o.definition.index, o.level), (child, level));
            if status == 0 {
                assert!(o.fairy().is_some());
            } else {
                assert!(o.target_controlled_field() && o.device_attack());
                assert!(
                    o.attack
                        .as_ref()
                        .unwrap()
                        .active_status
                        .iter()
                        .any(|s| s.status == status
                            && s.duration > 0
                            && s.level == o.source_level + level)
                );
            }
        }
    }
    Ok(())
}
