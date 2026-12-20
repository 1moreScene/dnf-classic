//! MAP 机关召唤走同一房间的 16、怪物工厂和通行消费者。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SUMMON_MONSTER};

/// 两个机关分别计数。只发起方取号，接收方复核来源、字段与身份。
#[test]
fn object_pass_list_summon() -> Result<()> {
    let (pvf, room, mut host, party) = map_fixture(3, 30)?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    let map = &room.collision;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let mut local = actor(&pvf, 11, [500, 180, 0])?;
    let mut remote = actor(&pvf, 11, [500, 180, 0])?;
    let mut world = ObjectWorld::default();
    let mut replica = ObjectWorld::default();
    for (objects, controlled) in [(&mut world, false), (&mut replica, true)] {
        objects.install_map_control(Arc::from([]), controlled);
        for (row, index) in [(1, 817), (2, 1000)] {
            objects.create_stationary(
                ObjectDefinition::load(&pvf, index)?.into(),
                [500, 180, 0], true, 0, 0, (MAP_OBJECT_NETWORK, Some(row)),
            )?;
        }
    }
    for (now, expected) in [(6000, None), (6001, Some(1)), (12002, Some(1)), (15000, None),
        (15001, Some(2)), (20001, None), (22502, Some(2)), (32000, None)]
    {
        assert!(!guest.update_map_summons(&pvf, map, &mut remote, &mut replica, now)?);
        assert_eq!(host.update_map_summons(&pvf, map, &mut local, &mut world, now)?, expected.is_some());
        let Some(row) = expected else { continue; };
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        let packet = out.iter().find(|p| p.opcode == SUMMON_MONSTER).unwrap();
        let p = SummonPacket::decode_body(&packet.body)?;
        assert_eq!(p.source, [MAP_OBJECT_NETWORK, row]);
        assert_eq!(p.team, 100);
        let m = &p.monsters[0];
        assert_eq!(m.position, [500, 181, 0]);
        assert_eq!(m.level, 30);
        assert!(if row == 1 { m.index == 600 } else { matches!(m.index, 220 | 221) });
        let mut bad = p.clone();
        bad.monsters[0].position[1] -= 1;
        assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, bad, now)?);
        assert!(guest.receive_map_summon(&pvf, map, &remote, &mut replica, p.clone(), now)?);
        assert!(!guest.receive_map_summon(&pvf, map, &remote, &mut replica, p, now)?);
        let mob = host.monsters.last().unwrap();
        assert_eq!(mob.identity(), guest.monsters.last().unwrap().identity());
        assert_eq!(mob.source(), Some([MAP_OBJECT_NETWORK, row]));
        let mut obstacle = crate::world::PassiveObjectCollision::from_instance(
            &world.instances[usize::from(row - 1)]).unwrap();
        assert_eq!(obstacle.pass_type, crate::world::PassType::PassOnlyFloatType);
        assert_eq!(mob.data.floating_height, if row == 1 { 40 } else { 30 });
        assert!(obstacle.blocks(&mob.footprint(), 0, &mob.passage));
        assert!(!obstacle.blocks(&mob.footprint(), mob.data.floating_height, &mob.passage));
        obstacle.pass_type = crate::world::PassType::DoNotPass;
        assert!(!obstacle.blocks(&mob.footprint(), 0, &mob.passage));
        assert!(obstacle.blocks(&mob.footprint(), 0, &guest.monsters.last().unwrap().passage));
    }
    Ok(())
}

/// 使用洛兰地图与动态快照。释放方仅放行自己的实例，邻居仍阻挡，重新生成的同号物品没有权限。
#[test]
fn object_pass_list_scatter() -> Result<()> {
    use crate::dungeon::buildings::{Contents, DropMotion};
    use crate::world::PassiveObjectCollision;
    use dnf_protocol::dungeon::MapItem;
    let (pvf, room, _, _) = fixture()?;
    let mut map = room.collision;
    let mut world = ObjectWorld::default();
    let position = [500, 180, 0];
    let source = ObjectDefinition::load(&pvf, 1046)?;
    let contents = Contents {
        seed: 350,
        position,
        height: 101,
        items: vec![MapItem {
            script_line_num: 0, item_unique_id: 1, item_index: 1000, data: 1,
            durability: 0, amplify_type: 0, amplify_value: 0,
        }],
        ..Default::default()
    };
    let toss = || DropMotion::scatter(&contents, 9, 0).next().unwrap();
    let mut allowed = toss();
    let mut adjacent = toss();
    let mut stranger = toss();
    let original = map.passive_objects.len();
    let source = Arc::new(source);
    for i in [9, 10] {
        world.create_stationary(source.clone(), position, true, 1, 0, (MAP_OBJECT_NETWORK, Some(i)))?;
        if i == 9 {
            allowed.register_source(&mut world.instances[0]);
            adjacent.register_source(&mut world.instances[0]);
        }
        map.passive_objects.truncate(original);
        map.passive_objects.extend(world.instances.iter().filter_map(PassiveObjectCollision::from_instance));
        if i == 9 {
            let target = toss().advance(100)?.0;
            assert!(target[0] > position[0]);
            assert_eq!(allowed.advance_on_map(100, Some(&map))?.0, target);
            assert_eq!(stranger.advance_on_map(100, Some(&map))?.0[0], position[0]);
        } else {
            assert_eq!(adjacent.advance_on_map(100, Some(&map))?.0[0], position[0]);
            assert_eq!(adjacent.advance_on_map(1000, Some(&map))?.0, position);
        }
    }
    Ok(())
}
