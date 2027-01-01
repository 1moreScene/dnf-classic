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
            level_separation: (map - 45000) as u8,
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

/// 将同一份房间表从一人待机扩展至原八席，经正式战斗工厂验证三档各 16 种 MOB 及控制席交接。
#[test]
fn war_room_catalog_and_control() -> Result<()> {
    use crate::jobs::player::PlayerCharacter;
    use dnf_protocol::warroom::{OPEN, READY, Seat, WAIT};
    use dnf_pvf::town::dungeon::{WarArea, WarRoomEqualize};
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let area = WarArea::load(&pvf)?;
    let equal = WarRoomEqualize::load(&pvf)?;
    assert_eq!(area.time_table, (1..24).step_by(2).collect::<Vec<_>>());
    assert_eq!(area.counter, vec![1; 12]);
    assert_eq!(area.ban_interval, 1800000);
    assert_eq!(equal.levels.len(), 3);
    assert_eq!(equal.slave_hp_equalization, 0.6);
    let empty = Seat {
        state: OPEN,
        actor: u16::MAX,
    };
    for (i, level) in equal.levels.iter().enumerate() {
        assert_eq!(
            (level.minimum, level.basis),
            [(20, 30), (30, 40), (40, 50)][i]
        );
        assert!(!level.accepts(level.minimum - 1) && level.accepts(level.minimum));
        assert!(!level.accepts(level.basis + 1) && level.accepts(level.basis));
        assert_eq!(area.fee(i as u8)?, [2500, 10000, 30000][i]);
        let mut info = WarRoomInfo {
            room: 17,
            dungeon_kind: 0,
            level_separation: i as u8,
            list_index: 0,
            state: WAIT,
            map: 45000 + i as u16,
            seats: [empty; 8],
        };
        info.seats[7] = Seat {
            state: READY,
            actor: 37,
        };
        let mut war = maps.war_room(&pvf, info)?;
        let entry = war.entry(&pvf, 13)?;
        assert_eq!(entry.phase(), EntryPhase::Loading);
        assert!(entry.layout().is_none());
        assert_eq!(war.dungeon, 2000 + i as u16);
        let room = entry.room().unwrap();
        assert_eq!(room.skill_mode(), 6);
        assert!(room.gates.is_empty());
        let start = WarNotification::Start.frame()?;
        assert!(war.notify(&start, 0).is_err());
        assert!(war.spawn(room, 0, [10, 10]).is_err());
        let mut battle = battle::Battle::load(&pvf, &maps, room, false, 0)?;
        battle.install_control(37, None, 0);
        battle.install_war_control(&war.info, 0)?;
        assert!(battle.is_host());
        let mut player = PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, level.minimum as i8, 0)?;
        player.install_war_room_skills(&pvf, level, &[])?;
        assert_eq!(player.runtime.resources.statuses.mode, 6);
        assert_eq!(player.skill_environment.modifier.mode, 6);
        let attr = player.growth_attributes(&pvf, level.minimum as i8, 0)?;
        assert_eq!(
            attr.primary_stats()?,
            player.runtime.attributes.primary_stats()?
        );
        assert!(attr.integer("[hp max]")? > player.runtime.attributes.integer("[hp max]")?);
        assert_eq!(attr.war_room_level, Some(i16::from(level.basis)));
        assert_eq!(
            attr.pvp.unwrap(),
            level.rows[usize::from(level.minimum - 1)]
        );
        assert_eq!(player.runtime.regeneration_scene.hp_scale, 1.);
        for skill in player.runtime.skills.skills.values() {
            assert_eq!(skill.registered_rate(0), attr.pvp.map(|rates| rates[0]));
        }
        let foot = player.runtime.collision_footprint();
        assert_eq!(seat_group(&war.info, 0), None);
        for seat in 0..8 {
            war.info.update_seats(&[(
                seat,
                Seat {
                    state: seat % 3,
                    actor: 30 + u16::from(seat),
                },
            )])?;
            assert_eq!(
                seat_group(&war.info, seat),
                Some([3, 0, 1, 6, 0, 1, 9, 0][seat as usize])
            );
            let point = war.spawn(room, seat, [foot.width, foot.depth])?;
            assert_eq!(
                point,
                room.spawn_seeded(
                    (30 + u32::from(seat)) * u32::from(seat),
                    [foot.width, foot.depth],
                    room.start_area.unwrap()
                )?
            );
        }
        battle.install_war_control(&war.info, 1)?;
        assert_eq!(battle.host_actor(), 30);
        war.notify(&start, 2)?;
        assert!(war.notify(&start, 3).is_err());
        assert_eq!(war.rules.spawn_prob, [75, 15, 8, 2]);
        assert_eq!(war.rules.spawn_cost, [10, 20, 30, 40]);
        assert_eq!(war.rules.resource_pool.len(), 11);
        assert_eq!(war.rules.interval_rate, [1., 1.5, 2., 2.5]);
        assert_eq!(war.rules.item_drop_prob, [5, 10, 15, 20]);
        assert_eq!(
            war.rules.exp_const,
            [1, 2, 3, 4].map(|n| n * [212, 365, 547][i])
        );
        assert_eq!(
            war.rules
                .spawn_weights(&pvf)?
                .map(|group| group.iter().sum::<u32>()),
            [100, 120, 100, 105]
        );
        let mut rows = Vec::new();
        for (kind, ids) in war.rules.monsters.iter().enumerate() {
            for sequence in 0..ids.len() {
                rows.push(Spawn {
                    uid: 100 + rows.len() as u16,
                    kind: kind as u8,
                    level: level.basis,
                    position: rows.len() as u8,
                    sequence: sequence as u8,
                    interval: 5,
                });
            }
        }
        let msg = WarNotification::Monsters(war.rules.max_monster, rows.clone()).frame()?;
        war.notify(&msg, 4)?;
        let resumed = war.resume_spawn(room, 7, [foot.width, foot.depth], 1, 20)?;
        assert_eq!(
            resumed,
            room.collision.getPVPStartPos(
                (37 + 17) * (7 + 1) * 9 + 20 + 8,
                [foot.width, foot.depth],
                room.start_area.unwrap(),
                0,
            )?
        );
        let mut bad = rows.clone();
        bad[1].position = 40;
        assert!(
            war.notify(&WarNotification::Monsters(1, bad).frame()?, 5)
                .is_err()
        );
        assert_eq!(war.spawn, rows);
        for (j, row) in rows.iter().enumerate() {
            assert!(war.spawn_next(&pvf, &mut battle, 4 + j as i32 * 5)?);
            let monster = &battle.monsters[j];
            assert_eq!(
                monster.info.monster_index,
                war.rules.monsters[row.kind as usize][row.sequence as usize]
            );
            assert_eq!(monster.master(), Some(if j == 0 { 30 } else { 31 }));
            assert_eq!(monster.team(), 100);
            assert_eq!(monster.position()[2], 0);
            assert_eq!(
                &monster.position()[..2],
                &war.area.map.dungeon.monster_spawn_pos[j][..2]
            );
            let command = battle.death_command(&monster.info, 37, 1)?;
            assert_eq!((command.uid, command.killer), (row.uid, 37));
            if j == 0 {
                if i == 0 {
                    // 本地席 7 和房主席 0 都推进正式帧。第二个端跨过两次普通地图的重分配间隔。
                    let mut host = battle::Battle::load(&pvf, &maps, room, false, 0)?;
                    host.install_control(30, None, 0);
                    host.install_war_control(&war.info, 0)?;
                    let (index, point) = war.resolve(*row)?;
                    host.spawn_war_monster(&pvf, war.dungeon, *row, index, point, 4)?;
                    let mut peers = Vec::new();
                    for seat in 0..7 {
                        let [x, y] = war.spawn(room, seat, [foot.width, foot.depth])?;
                        let mut peer = PlayerCharacter::load_job(
                            &pvf,
                            0,
                            [x as f32, y as f32, 0.],
                            0,
                            0,
                            level.minimum as i8,
                            0,
                        )?;
                        peer.install_war_room_skills(&pvf, level, &[])?;
                        peer.runtime.pvp_group = seat_group(&war.info, seat);
                        peer.runtime.network_identity = Some([0x111, 30 + u16::from(seat)]);
                        peers.push(peer);
                    }
                    player.runtime.network_identity = Some([0x111, 37]);
                    player.runtime.pvp_group = seat_group(&war.info, 7);
                    let mut objects = crate::passive_object::ObjectWorld::default();
                    battle.update_with_objects(
                        &mut player,
                        &room.collision,
                        4,
                        &peers.iter().collect::<Vec<_>>(),
                        Some(&mut objects),
                    )?;
                    let mut leader = peers.remove(0);
                    let mut others = peers.iter().collect::<Vec<_>>();
                    others.push(&player);
                    for now in [4, 2005, 4006] {
                        host.update_with_objects(
                            &mut leader,
                            &room.collision,
                            now,
                            &others,
                            Some(&mut objects),
                        )?;
                        assert_eq!(host.monsters[0].master(), Some(30));
                    }
                }
                war.info.update_seats(&[(0, empty)])?;
                battle.install_war_control(&war.info, 7)?;
                assert_eq!(battle.monsters[0].master(), Some(31));
                assert!(!battle.receive_master(31, [0x211, row.uid], 37));
                battle.install_war_control(&war.info, 8)?;
                assert_eq!(battle.monsters[0].master(), Some(31));
            }
            if j + 1 >= usize::from(war.limit) {
                assert!(!war.spawn_next(&pvf, &mut battle, 9 + j as i32 * 5)?);
                battle.monsters[j + 1 - usize::from(war.limit)].confirm_death()?;
            }
        }
        assert_eq!(battle.monsters.len(), 16);
    }
    Ok(())
}

/// 拒绝跨标签借值、计数错位及多余内容，防止损坏表造成客户端与频道档号错位。
#[test]
fn war_room_bad_scripts() -> Result<()> {
    use dnf_pvf::town::dungeon::{WarArea, WarRoomEqualize};
    let pvf = crate::test_archive()?;
    let raw = pvf.read("etc/warroomequalize.tbl")?;
    assert!(WarRoomEqualize::parse(&raw[..raw.len() / 2]).is_err());
    assert!(
        WarRoomEqualize::parse(
            b"[equalization] 1 20 30 `x` [/equalization] [slave hp equalization] 0.6"
        )
        .is_err()
    );
    assert!(WarArea::parse(b"[time table] 1 3 [/time table] [counter] 1 [/counter] [door fee] 0 0 5 [/door fee] [ban interval] 1").is_err());
    let mut script = DungeonScript::load(&pvf, 2000)?;
    script
        .parameters
        .retain(|(tag, _)| tag != "[monster type spawn cost]");
    assert!(script.war_room_rules().is_err());
    assert!(DungeonScript::load(&pvf, 1)?.war_room_rules()?.is_none());
    Ok(())
}

/// 562760 的原指令结果由 tests/test_warroom_pvf.py 传入。独立运行也验证空覆盖段与已知的原始命中结果。
#[test]
fn war_room_skill_damage() -> Result<()> {
    use crate::jobs::constants::swordman::UPPER_SLASH;
    use crate::skill::{CNRDSkill, SkillDataTables};
    use dnf_pvf::parameter::PvpEqualization;
    use dnf_pvf::skill::SkillDocument;
    use dnf_pvf::town::dungeon::WarRoomEqualize;
    use std::sync::Arc;
    let pvf = crate::test_archive()?;
    let doc = SkillDocument::parse(&pvf.read("skill/swordman/upperslash.skl")?)?;
    let data = SkillDataTables::from_document(&doc, 0, 6)?;
    assert_eq!(data, SkillDataTables::from_document(&doc, 0, 3)?);
    let mut skill = CNRDSkill::new(UPPER_SLASH, data);
    let table = WarRoomEqualize::load(&pvf)?;
    let rows = table
        .levels
        .iter()
        .map(|t| PvpEqualization::for_war_room(&pvf, t).map(Arc::new))
        .collect::<Result<Vec<_>>>()?;
    let cases: Vec<[i32; 6]> = if let Ok(raw) = std::env::var("DNF_WARROOM_REFERENCE") {
        let cases: Vec<[i32; 6]> = serde_json::from_str(&raw)?;
        assert_eq!(cases.len(), 72);
        cases
    } else {
        vec![
            [0, 20, 1, 0, 88, 59],
            [0, 20, 10, 1, 413, 278],
            [0, 30, 5, 2, 75, 75],
        ]
    };
    for [index, level, rank, column, percent, fixed] in cases {
        skill.register_pvp(level, &rows[index as usize]);
        skill.level = rank;
        assert_eq!(
            [
                skill.attack_percent(column, None),
                skill.fixed_damage(column, None)
            ],
            [percent, fixed],
            "{index} {level} {rank} {column}"
        );
    }
    Ok(())
}
