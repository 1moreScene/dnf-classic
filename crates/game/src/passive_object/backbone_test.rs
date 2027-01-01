use super::*;
use crate::world::CNRDMap;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, MAP_OBJECT_NETWORK};

/// 核对同版原始 OBJ、附层和 ATK，构造真实模板。
fn archive() -> Result<Archive> {
    Ok(crate::test_archive()?)
}

/// 每块 TIL 14 列，以 1120 宽的房间核对两端的边界。
fn room() -> CNRDMap {
    CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 40]; 5],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    }
}

/// 两个普通 MAP 行，一个特殊行，分别创建控制端或接收端。
fn fields(a: &Archive, index: u32, remote: bool) -> Result<(ObjectWorld, ObjectWorld)> {
    let mut map = ObjectWorld::default();
    let mut actor = ObjectWorld::default();
    map.install_map_control(Arc::from([]), remote);
    actor.install_scene([0x111, 11], remote, Arc::from([]));
    for (i, x) in [(0, 310), (1, 950), (2, 1080)] {
        map.create_stationary(
            ObjectDefinition::load_map(a, index, i == 2)?.into(),
            [x, 190, 0],
            true,
            0,
            0,
            (MAP_OBJECT_NETWORK, Some(i)),
        )?;
    }
    map.advance_on_map(0, [0; 3], true, Some(&room()))?;
    assert!(map.instances[0].device_attack() && map.instances[0].target_controlled_field());
    assert!(!map.instances[0].attack_box_slice().is_empty());
    assert!(!map.instances[2].target_controlled_field());
    Ok((map, actor))
}

/// 搜索恰好等于门限或比门限小一的种子，避免依赖本机时钟。
fn seed(outcome: u32) -> u32 {
    (0..)
        .find(|seed| SeededRandom { seed: *seed }.next_value() % 100 == outcome)
        .unwrap()
}

/// 6331C0 读首槽、附层与退出边界，第二段仍要保留第一段的附层进度。
#[test]
fn sweeping_leg() -> Result<()> {
    let a = archive()?;
    for (index, right, start, dx) in [(1025, true, -50, 105), (1072, false, 1170, -105)] {
        let mut w = ObjectWorld::default();
        w.install_scene([0x111, 11], false, Arc::from([]));
        crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(&mut w,
            [MAP_OBJECT_NETWORK, 8],
            passive_network(0),
            ObjectSpawn {
                definition: ObjectDefinition::load(&a, index)?.into(),
                level: 1,
                master: Some(Key::Passive(None, 8)),
            },
            [400, 191, 0],
            dnf_protocol::peer::ObjectDirection::Neutral,
            0,
        )?;
        w.advance_on_map(0, [0; 3], true, Some(&room()))?;
        let o = &w.instances[0];
        assert_eq!(
            (o.position(), o.motion.right, o.team),
            ([start, 191, 0], right, Some(100))
        );
        assert!(o.device_attack() && o.stage.looping && o.target_controlled_field());
        assert_eq!(o.attached.len(), 1);
        assert_eq!(o.attached[0].layer, 100);
        assert_eq!(o.attack_box_slice().len(), 7);
        w.advance_on_map(210, [0; 3], true, Some(&room()))?;
        let o = &w.instances[0];
        assert_eq!(o.position()[0], start + dx);
        assert_eq!(o.attached[0].clock.frame, Some(3));
        assert_eq!(o.animation.as_ref().unwrap().frame, Some(0));
        for t in 2..=14 {
            w.advance_on_map(t * 210, [0; 3], true, Some(&room()))?;
            let x = start + dx * t;
            let active = if right { x <= 1220 } else { x >= 100 };
            assert_eq!(
                w.instances.iter().any(|o| !o.dead),
                active,
                "{index} at {x}"
            );
        }
        assert_eq!(
            w.take_messages()
                .into_iter()
                .filter(|m| m.opcode == DESTROY_OBJECT)
                .count(),
            1
        );
    }
    Ok(())
}

/// 633420 触发器只在未锁定时抽取，回放不读取时钟或重投，15 在 17 前。
#[test]
fn sweep_trigger() -> Result<()> {
    let a = archive()?;
    let (mut host, mut actor) = fields(&a, 1032, false)?;
    let (mut guest, mut peer) = fields(&a, 1032, true)?;
    host.map_random_seed = 151;
    let clock = seed(49).wrapping_sub(host.map_random_seed + 310 + 190);
    for o in &mut host.instances[..2] {
        o.complete_hit(false, true)?;
    }
    host.update_backbone(&a, 0, &mut actor, 1, || clock)?;
    assert!(host.instances[0].dead && !host.instances[1].dead);
    let messages = host.take_messages();
    assert_eq!(
        messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [CREATE_PASSIVE_OBJECT, DESTROY_OBJECT]
    );
    let mut p = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
    assert_eq!(
        (p.owner, p.index, p.parameter, p.position),
        (Some([MAP_OBJECT_NETWORK, 0]), 1025, 0xffff, [0, 0, 1000])
    );
    p.position[1] = 190;
    assert_eq!(
        guest.receive_factory_child(&a, &p, &mut peer, 1)?,
        Some(false)
    );
    p.position[1] = 0;
    assert_eq!(
        guest.receive_factory_child(&a, &p, &mut peer, 1)?,
        Some(true)
    );
    assert_eq!(
        guest.receive_factory_child(&a, &p, &mut peer, 1)?,
        Some(false)
    );
    guest.receive_destroy(p.owner.unwrap())?;
    for w in [&mut actor, &mut peer] {
        w.advance_on_map(1, [0; 3], true, Some(&room()))?;
        assert_eq!(w.instances[0].position(), [-50, 190, 0]);
        assert!(w.take_messages().is_empty());
    }
    actor.instances[0].destroy()?;
    host.instances[1].complete_hit(false, true)?;
    let clock = seed(50).wrapping_sub(host.map_random_seed + 1 + 950 + 190);
    host.update_backbone(&a, 0, &mut actor, 2, || clock)?;
    let messages = host.take_messages();
    assert_eq!(
        messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [DESTROY_OBJECT]
    );
    Ok(())
}

/// 54D240 切换重力不改速度，固定模式保留受击修正，显式轴在技能结束前保持原值。
#[test]
fn gravity_actor() -> Result<()> {
    use crate::character::state::GravityMode;
    let a = archive()?;
    let mut p =
        crate::jobs::player::PlayerCharacter::load_job(&a, 0, [400., 215., 0.], 0, 0, 35, 0)?;
    let r = &mut p.runtime;
    r.resources.attributes.gravity.actor_adjustment = 100;
    r.resources.attributes.gravity.jump_speed = 120;
    r.resources.attributes.gravity.jump_speed_multiplier = 1.;
    r.physics.axes[2].velocity = 250.;
    for (mode, adjustment, expected) in [
        (GravityMode::Fixed, -600, -2000),
        (GravityMode::WeightAdjusted, 600, -960),
        (GravityMode::Explicit, -600, -777),
    ] {
        r.action
            .SetZAccel(mode, -777, &mut r.physics, &mut r.resources)?;
        r.set_map_gravity(adjustment)?;
        assert_eq!(r.physics.axes[2].acceleration, expected);
        assert_eq!(r.physics.axes[2].velocity, 250.);
    }
    r.leave_room_objects(0)?;
    assert_eq!(r.resources.attributes.gravity.map_adjustment, Some(0));
    Ok(())
}

/// 62B0F0 状态重放、同一次插值、音效与云层计时。无效目标不得回收。
#[test]
fn gravity_changer() -> Result<()> {
    let a = archive()?;
    let (mut host, mut actor) = fields(&a, 1027, false)?;
    let (mut guest, mut peer) = fields(&a, 1027, true)?;
    let o = &mut host.instances[0];
    assert_eq!(o.gravity_pair(0), [600, 12000]);
    assert_eq!(o.gravity_pair(99), [1000, 8000]);
    o.finish_native_contact(0x11)?;
    host.update_backbone(&a, 0, &mut actor, 0, || unreachable!())?;
    assert!(!host.instances[0].dead);
    for (i, now, state, sign) in [(0, 100, 2, -1), (1, 12100, 3, 1)] {
        let o = &mut host.instances[i];
        o.random.seed = seed(49);
        o.finish_native_contact(0x111)?;
        host.update_backbone(&a, 0, &mut actor, now, || 0)?;
        let messages = host.take_messages();
        assert_eq!(
            messages.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [SET_STATE, DESTROY_OBJECT]
        );
        let mut p = SetStatePacket::decode_body(&messages[0].body)?;
        assert_eq!(p.state, state);
        let args = p.arguments.clone();
        p.arguments = vec![600, 8000];
        assert!(guest.receive_object_state(&p, now).is_err());
        p.arguments = args.clone();
        guest.receive_object_state(&p, now)?;
        assert!(guest.receive_object_state(&p, now).is_err());
        guest.receive_destroy([MAP_OBJECT_NETWORK, i as u16])?;
        for (m, w) in [(&mut host, &mut actor), (&mut guest, &mut peer)] {
            assert_eq!(m.map_gravity().adjustment, sign * args[0]);
            m.update_backbone(&a, 0, w, now + args[1] - 1, || unreachable!())?;
            assert!(
                m.instances
                    .iter()
                    .all(|o| o.definition.map_fallback || !o.device_attack())
            );
            m.update_backbone(&a, 0, w, now + args[1], || unreachable!())?;
            assert_eq!(m.map_gravity().adjustment, 0);
            assert_eq!(m.map_gravity().wave_time(1_000_000), 0);
            assert_eq!(
                m.map_gravity().offset(100, 4),
                if sign < 0 { 4 } else { 96 }
            );
        }
    }
    Ok(())
}
