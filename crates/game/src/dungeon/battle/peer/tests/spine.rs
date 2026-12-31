//! 第二脊椎的激光龙头炮、锯角撞车与 GBL 教徒。沿用地图下标和频道身份。
use super::*;

/// 只共享原始归档和地图表。战斗状态、频道席位与对象编号按用例独立构建。
pub(super) fn catalog() -> &'static (Archive, MapCatalog) {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )
        .unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    &DATA
}

/// 从实际 MAP 取一条摆放，不重复扫描整份 PVF。
pub(super) fn fixture(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = catalog();
    let (room, battle, group) = placement_with_maps(pvf, maps, map, row, level)?;
    Ok((pvf, room, battle, group))
}

/// 4001 的激光龙头炮同时保留两种主体，05 先于瞄准线，发射时按动画身份撤层。
#[test]
fn spine_laser_peers() -> Result<()> {
    let (pvf, mut room, _, group) = fixture(4001, 2, 37)?;
    room.monster_difficulty.dungeon_index = Some(26);
    let (_, maps) = catalog();
    let map = &room.collision;
    for (slot, right) in [(3, false), (4, true)] {
        let mut host = Battle::load(pvf, maps, &room, false, 0)?;
        let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        peer.install_control(22, Some(group.clone()), 0);
        let mut a = actor(pvf, 11, [300, 210, 0])?;
        let mut b = actor(pvf, 22, [350, 210, 0])?;
        for battle in [&mut host, &mut peer] {
            let m = &mut battle.monsters[0];
            assert_eq!(m.info.monster_index, 273);
            m.set_master(Some(11), 0);
            m.right = right;
        }
        host.monsters[0].probe_attack(slot, 0)?;
        let [x, y, z] = host.monsters[0].position();
        let mut created = vec![];
        let mut started = false;
        for now in (0..=6000).step_by(10) {
            host.update(&mut a, map, now, &[&b])?;
            let mut packets = vec![];
            host.collect_peer([0x111, 11], [3, 1], now, &mut packets)?;
            for msg in packets {
                match msg.opcode {
                    SET_STATE => {
                        let state = SetStatePacket::decode_body(&msg.body)?;
                        assert_eq!(state.arguments[0], slot as i32);
                        assert!(peer.receive_object(11, ObjectMessage::State(state), map)?);
                        started = true;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        assert!(started);
                        let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!(
                            p.position.map(i32::from),
                            [x + if right { 85 } else { -85 }, y, z + 50]
                        );
                        assert_eq!(
                            p.parameter,
                            (if right {
                                map.columns() as i32 * 16 - x
                            } else {
                                x
                            }) / 100
                        );
                        assert!(!peer.receive_laser(22, &p, map, now)?);
                        assert!(peer.receive_laser(11, &p, map, now)?);
                        assert!(!peer.receive_laser(11, &p, map, now)?);
                        let obj = peer.monsters[0].objects.instances.last().unwrap();
                        assert!(!obj.isMyControlObject());
                        assert!(obj.inherited_attack.is_some());
                        assert_eq!(obj.source_level, 37);
                        assert_eq!(obj.laser_segments().count(), p.parameter as usize);
                        created.push(p.index);
                    }
                    _ => {}
                }
            }
            peer.update(&mut b, map, now, &[&a])?;
            assert!(peer.summons.created.is_empty());
            if now == 0 {
                assert_eq!(created, [48029]);
                for battle in [&host, &peer] {
                    let m = &battle.monsters[0];
                    assert_eq!(m.attached.len(), 2);
                    for (layer, _) in &m.attached {
                        assert_eq!(layer.clock.speed_percent, m.animation.speed_percent);
                    }
                }
            }
            if host.monsters[0].native.fired {
                for battle in [&host, &peer] {
                    let m = &battle.monsters[0];
                    assert_eq!(m.native.received_laser, 1 | (1 << 4));
                    assert!(m.attached.is_empty());
                }
                break;
            }
        }
        assert_eq!(created, [48029, 30036]);
    }
    Ok(())
}

/// 6CBB40 先置位，6CBB90 比较创建时间。未接触的激光不空转重启时钟。
#[test]
fn spine_laser_history() -> Result<()> {
    let (_, room, battle, _) = fixture(4001, 2, 37)?;
    let definition = &battle.monsters[0].data.native.as_ref().unwrap().lasers[&4];
    for stuck in [true, false] {
        let mut world = ObjectWorld::default();
        world.create_at_level(definition.clone(), [600., 260., 50.], true, 0, 4)?;
        world.advance_on_map(501, [0; 3], true, Some(&room.collision))?;
        let obj = &mut world.instances[0];
        obj.history.objects.insert(12);
        obj.hit_result(502, stuck)?;
        world.advance_on_map(503, [0; 3], true, Some(&room.collision))?;
        assert!(world.instances[0].history.objects.is_empty());
        world.instances[0].history.objects.insert(12);
        world.advance_on_map(1003, [0; 3], true, Some(&room.collision))?;
        assert!(world.instances[0].history.objects.contains(&12));
        world.advance_on_map(1004, [0; 3], true, Some(&room.collision))?;
        assert!(world.instances[0].history.objects.is_empty());
    }
    Ok(())
}

/// 4033 锯角撞车连续两次 STUCK 通知各出一次碎片，单纯切换受击状态不再重复触发。
#[test]
fn spine_ram_contact() -> Result<()> {
    let (pvf, room, mut host, _) = fixture(4033, 1, 37)?;
    host.install_control(11, None, 0);
    let m = &mut host.monsters[0];
    assert_eq!(m.info.monster_index, 271);
    let [x, y, _] = m.position();
    let mut a = actor(pvf, 11, [x - 30, y, 0])?;
    a.runtime.attack_enabled = true;
    let hp = m.hp;
    for _ in 0..2 {
        let before = a.particles.particles.len();
        a.runtime.resources.motions.hit_history.reset_for_attack();
        let p = crate::global::network::SendHitObjectPacket(
            &mut a,
            [0x111, 11],
            m.identity(),
            CollisionBox::from_bounds([x, y, 10, 1, 1, 1]),
            true,
        );
        assert!(m.receive_attack(&mut a, &p, true, &host.rules, &mut host.effects, None)?);
        // 520160 先登记发射器，由同一帧的场景推进把单批粒子展开。
        a.particles.advance(pvf, &mut a.objects, 0)?;
        assert!(a.particles.particles.len() > before);
        assert_eq!(m.hp, hp);
    }
    let before = a.particles.particles.len();
    m.switch(State::Damage, 1)?;
    host.update(&mut a, &room.collision, 1, &[])?;
    a.particles.advance(pvf, &mut a.objects, 1)?;
    assert_eq!(a.particles.particles.len(), before);
    Ok(())
}

/// 4005 的祭司和主教由各自的 +60C 自然进入祈祷，召唤物以施法者等级和身份出现。
#[test]
fn spine_natural_prayer() -> Result<()> {
    for (row, caster, child) in [(12, 261, 602), (13, 262, 603)] {
        let (pvf, room, mut battle, _) = fixture(4005, row, 37)?;
        battle.install_control(11, None, 0);
        let owner = &battle.monsters[0];
        assert_eq!(owner.info.monster_index, caster);
        let source = owner.identity();
        let mut target = actor(pvf, 11, owner.position())?;
        target.runtime.damage.clock = || 0;
        target.runtime.damage.random.borrow_mut().seed = 219;
        target.runtime.hit_enabled = false;
        target.runtime.attack_enabled = false;
        let mut cast = false;
        for now in (0..=120000).step_by(20) {
            let m = &mut battle.monsters[0];
            if now == 10000 {
                m.hp = m.max_hp() / 2;
            }
            target.runtime.physics.axes[0].position =
                m.position[0] + if m.right { 120. } else { -120. };
            target.runtime.physics.axes[1].position = m.position[1];
            target.runtime.resources.now_ms = now;
            battle.update(&mut target, &room.collision, now, &[])?;
            battle.resolve_zealots(pvf, &room.collision, &mut target, now)?;
            battle.resolve_act_summons(pvf, &room.collision, &mut target, now)?;
            cast |= battle.monsters[0].praying();
            if battle.monsters.len() > 1 {
                break;
            }
        }
        assert!(cast, "{caster}");
        assert_eq!(battle.monsters.len(), 2, "{caster}");
        let summoned = &battle.monsters[1];
        assert_eq!(summoned.source(), Some(source));
        assert_eq!(
            (summoned.info.monster_index, summoned.info.monster_level),
            (child, 37)
        );
    }
    Ok(())
}

/// 任务房的少女沿用原编号与当前血量过图，玛格尼留在原房。两者均从 MAP 读取 AIC。
#[test]
fn spine_apc_transfer() -> Result<()> {
    use crate::dungeon::{Direction, PathGate};
    for (map, id, level, friendly, dest) in [
        (3821, 15404, 20, true, 3820),
        (4033, 11400, 37, false, 4037),
    ] {
        let (pvf, mut room, _, _) = fixture(map, 0, 37)?;
        let (_, maps) = catalog();
        let MapInfo::Create(create) = &mut room.start.info else {
            unreachable!()
        };
        let row = &mut create.monsters[0];
        row.monster_index = id;
        row.monster_level = level;
        row.monster_type = 5;
        row.monster_unique_id = 10001;
        let mut previous = Battle::load(pvf, maps, &room, false, 0)?;
        previous.install_control(11, None, 0);
        let apc = &mut previous.apcs[0];
        assert_eq!(apc.hostile(), !friendly);
        let hp = apc.player.runtime.hp.value / 2;
        apc.player.runtime.assign_hp(hp, false);
        let (_, room, mut next, _) = fixture(dest, 0, 37)?;
        next.install_control(11, None, 0);
        let [x, y, _] = next.monsters[0].position();
        let gate = PathGate {
            direction: Direction::Left,
            position: [x, y],
            object: 0,
            destination: None,
        };
        let ids = next.transfer_apcs(
            &mut previous,
            &mut Default::default(),
            &room,
            &gate,
            &[],
            1000,
        )?;
        assert_eq!(next.apcs.len(), usize::from(friendly));
        assert_eq!(ids.get(&10001).copied(), friendly.then_some(10001));
        if friendly {
            assert_eq!(next.apcs[0].player.runtime.hp.value, hp);
            assert_eq!(next.apcs[0].info.monster_index, id);
        }
    }
    Ok(())
}

/// 在两种主体的炮口外站位，预瞄没有伤害，30036 可以用中段击中角色。
#[test]
fn spine_laser_contact() -> Result<()> {
    for (right, slot) in [(false, 3), (true, 4)] {
        let (pvf, room, mut battle, _) = fixture(4001, 2, 37)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        let mut player = actor(pvf, 11, [x + if right { 240 } else { -240 }, y, 0])?;
        let hp = player.runtime.hp.value;
        player.runtime.damage.clock = || 0;
        player.runtime.damage.random.borrow_mut().seed = 123;
        m.right = right;
        m.probe_attack(slot, 0)?;
        let mut fired = false;
        for now in (0..=6000).step_by(10) {
            player.update(now, &Default::default(), Some(&room.collision))?;
            battle.update(&mut player, &room.collision, now, &[])?;
            fired |= battle.monsters[0]
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 30036);
            if !fired {
                assert_eq!(player.runtime.hp.value, hp);
            }
            if player.runtime.hp.value < hp {
                break;
            }
        }
        assert!(fired);
        assert!(
            player.runtime.hp.value < hp,
            "槽 {slot} 朝右 {right} 未命中"
        );
    }
    Ok(())
}

/// 瞄准后立刻打断发射。48029 前三帧各 100 毫秒，透明末帧没有 [DELAY]。
#[test]
fn spine_interrupted_guide() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture(4001, 2, 37)?;
    battle.install_control(11, None, 0);
    let mut a = actor(pvf, 11, [350, 210, 0])?;
    let m = &mut battle.monsters[0];
    m.right = false;
    m.probe_attack(3, 0)?;
    battle.update(&mut a, &room.collision, 0, &[])?;
    battle.monsters[0].switch(State::Damage, 1)?;
    for now in [1, 299, 301] {
        battle.update(&mut a, &room.collision, now, &[])?;
        let objects = &battle.monsters[0].objects.instances;
        assert_eq!(
            objects
                .iter()
                .any(|o| o.definition.index == 48029 && !o.dead),
            now < 300,
            "瞄准线在 {now} 毫秒时的存活状态"
        );
        assert!(!objects.iter().any(|o| o.definition.index == 30036));
    }
    Ok(())
}
