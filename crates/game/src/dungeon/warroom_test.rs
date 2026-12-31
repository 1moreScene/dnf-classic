/// 对三个登记战场使用真实地图和脚本，复核战场对象受击、开战通知、生成上限和结果的单次提交。
#[test]
fn breakable_war_rooms() -> Result<()> {
    use crate::passive_object::{ObjectDefinition, ObjectWorld};
    use dnf_protocol::warroom::Seat;
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    for map in 45000..=45002 {
        let mut seats = [Seat {
            state: 255,
            actor: u16::MAX,
        }; 8];
        seats[0] = Seat {
            state: 1,
            actor: 11,
        };
        seats[1] = Seat {
            state: 2,
            actor: 22,
        };
        let info = WarRoomInfo {
            room: 17,
            dungeon_kind: 0,
            level_separation: 0,
            list_index: 0,
            state: 0,
            map,
            seats,
        };
        let msg = WarNotification::Rooms(vec![info.clone()]);
        assert_eq!(WarNotification::parse(&msg.frame()?)?, msg);
        let mut room = maps.war_room(&pvf, info)?;
        let collision = CNRDMap::load(&pvf, &room.area.path, &room.area.map)?;
        let mut objects = ObjectWorld::default();
        for (i, &[id, x, y, z]) in room.area.map.passive_objects.iter().enumerate() {
            if !matches!(id, 1054 | 1055) {
                continue;
            }
            objects.create_stationary(
                ObjectDefinition::load(&pvf, id.try_into()?)?.into(),
                [x, y, z],
                true,
                room.script.basis_level.unwrap(),
                0,
                (dnf_protocol::peer::MAP_OBJECT_NETWORK, Some(i.try_into()?)),
            )?;
            let o = objects.instances.last_mut().unwrap();
            assert!(!o.damage_boxes().is_empty(), "{id}");
            o.damage(o.hp.unwrap(), true, 1)?;
            assert!(o.dead);
        }
        objects.advance_on_map(2, [0; 3], true, Some(&collision))?;
        assert_eq!(objects.destroyed_map_objects.len(), 11);
        room.notify(&WarNotification::Start.frame()?, 0)?;
        let rows = (0..4)
            .map(|kind| Spawn {
                uid: 100 + u16::from(kind),
                kind,
                level: 30,
                position: kind,
                sequence: 0,
                interval: 100,
            })
            .collect();
        room.notify(&WarNotification::Monsters(1, rows).frame()?, 0)?;
        assert!(room.next_monster(0, 1)?.is_none());
        for i in 0..4 {
            assert_eq!(room.next_monster(i * 100, 0)?.unwrap().0.kind, i as u8);
            assert!(room.next_monster(i * 100 + 99, 0)?.is_none());
        }
        let frame = WarNotification::Result(WarRoomResult {
            finish_point: 1,
            sp: 0,
            original: 10,
            avatar: 0,
            premium: 0,
            channel: 0,
            member: 0,
        })
        .frame()?;
        room.notify(&frame, 500)?;
        assert!(room.notify(&frame, 501).is_err());
    }
    Ok(())
}
