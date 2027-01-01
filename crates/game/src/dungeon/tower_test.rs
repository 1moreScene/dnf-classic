/// 两座塔走真实 154/155 和 40/30，完整创建每层的怪物与玩家角色，测试不扣线上门票。
#[test]
#[ignore = "由 tests/test_apc_modes.py 回放登记楼层"]
fn apc_tower_floors() -> Result<()> {
    use super::*;
    use crate::jobs::player::PlayerCharacter;
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let equipment = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let mut total = [0; 4];
    let mut failures = Vec::new();
    for (id, count) in [(11000, 45), (11001, 25)] {
        let mut entry = DungeonEntry::from_selection(
            &pvf,
            60,
            SelectDungeon {
                dungeon_index: id,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        assert_eq!(entry.tower_floor(), Some((0, count)));
        let rates = dnf_pvf::parameter::TowerEqualization::load(&pvf, entry.script())?;
        assert_eq!(rates.tower_cube, id == 11000);
        assert_eq!(rates.skills.skill_damage_rate, 0.75);
        assert_eq!(rates.slave_hp_rate, 0.2);
        assert_eq!(rates.rate(60, 2, 0, 0x111), 11.4);
        assert_eq!(rates.rate(60, 2, 100, 0x111), 19.);
        assert_eq!(
            rates.rate(60, 2, 100, 0x211),
            if id == 11000 { 7.6 } else { 6.84 }
        );
        assert_eq!(rates.rate(-1, 2, 100, 0x111), 1.);
        let header = entry.tower_info().unwrap().frame()?;
        assert_eq!(header.body.len(), 6);
        entry.notify(&pvf, &maps, &header)?;
        let mut uid = 10000;
        while let Some((floor, map_index, _)) = entry.next_tower_map() {
            let (mut rows, mut next) = maps.monster_rows(&entry, map_index, 1, uid, &[])?;
            let before = rows.len();
            maps.append_random_apcs(map_index, &mut rows, &mut next, || 0.)?;
            assert_eq!(usize::from(next - uid), rows.len());
            uid = next;
            let random = rows.len() - before;
            let dungeon = &maps.maps[&map_index].map.dungeon;
            if dungeon.apc_random_point.is_some_and(|p| p > 0) {
                total[1] += 1;
                assert!(random > 0);
                assert!(dungeon.hostile_row(64, true));
                assert_eq!(dungeon.drop_counts(64, true), Some([0, 0]));
                let mut bad = rows.clone();
                bad[before].list_index = 128;
                assert!(maps.random_apc_positions(map_index, &bad).is_err());
                bad[before] = rows[before].clone();
                bad.truncate(before + 1);
                bad.push(MapMonster {
                    list_index: 65,
                    ..rows[before].clone()
                });
                assert!(maps.random_apc_positions(map_index, &bad).is_err());
            }
            let expected = rows.iter().filter(|m| m.is_apc()).count();
            let n = rows.len();
            let msg = Notification::StartDeathTowerMap {
                floor,
                map_random_seed: u32::from(map_index),
                map: MapCreateInfo {
                    map_index,
                    monsters: rows,
                    items: vec![],
                    hell_enabled: 0,
                },
            };
            let frame = msg.frame()?;
            assert_eq!(frame.body.len(), 10 + n * 9);
            assert_eq!(Notification::parse(&frame)?, msg);
            let mut wrong = frame.clone();
            wrong.body[0] = 0;
            assert!(entry.notify(&pvf, &maps, &wrong).is_err());
            wrong.body.push(0);
            assert!(Notification::parse(&wrong).is_err());
            entry.notify(&pvf, &maps, &frame)?;
            let percent = match (id, floor) {
                (11000, 1..=5) => 25.,
                (11000, 6..=10) => 15.,
                (11000, 11..=40) => 6.,
                (11000, _) => 0.,
                (11001, 1..=10) => 100.,
                _ => 50.,
            };
            assert_eq!(entry.tower_recovery_rate(10_000), percent * 0.01);
            assert!(entry.notify(&pvf, &maps, &frame).is_err());
            let room = entry.room().unwrap();
            let run = (|| -> Result<()> {
                let mut player = PlayerCharacter::load_job_in_mode(
                    &pvf,
                    0,
                    [0.; 3],
                    0,
                    0,
                    60,
                    0,
                    room.skill_mode(),
                )?;
                player.install_tower_skills(&pvf, &rates, &[])?;
                use crate::character::skill_use::SkillUseEnvironment;
                assert!(player.skill_environment.is_local_player());
                assert_eq!(
                    player.skill_environment.resolve_item(3037)?,
                    if id == 11000 { 6515 } else { 3037 }
                );
                assert_eq!(player.skill_environment.resolve_item(3036)?, 3036);
                let hp = player.runtime.hp.value;
                player.register_tower(&rates, 0)?;
                assert_eq!(player.runtime.hp.value, hp);
                assert_eq!(
                    player.runtime.regeneration_scene.hp_scale,
                    f64::from(11.4_f32)
                );
                player.runtime.network_identity = Some([0x111, 11]);
                let foot = player.runtime.collision_footprint();
                player.place_in_room(room, 0, room.spawn(11, [foot.width, foot.depth])?)?;
                let mut battle = battle::Battle::load_with_equipment(
                    &pvf,
                    &maps,
                    room,
                    false,
                    0,
                    Some(&equipment),
                )?;
                assert_eq!(battle.apcs.len(), expected);
                for m in &battle.monsters {
                    assert_eq!(m.hp, m.max_hp());
                    assert_eq!(battle.registered_level(m.identity()), i32::from(m.info.monster_level));
                }
                for actor in &mut battle.apcs {
                    assert!(!actor.player.skill_environment.is_local_player());
                    assert_eq!(actor.player.skill_environment.modifier.mode, 10);
                    let expected_hp =
                        rates.rate(actor.player.runtime.level.into(), 2, actor.team, 0x111);
                    assert_eq!(
                        actor.player.runtime.regeneration_scene.hp_scale,
                        f64::from(expected_hp)
                    );
                    assert_eq!(
                        actor.player.runtime.hp.value,
                        actor.player.runtime.attributes.integer("[hp max]")?
                    );
                    if actor.info.list_index >= 64 {
                        assert_eq!(actor.team, 100);
                    }
                }
                battle.install_control(11, None, 0);
                for now in (0..=1000).step_by(20) {
                    player.update(now, &Default::default(), Some(&room.collision))?;
                    battle.update(&mut player, &room.collision, now, &[])?;
                    battle.finish_solo_frame()?;
                }
                Ok(())
            })();
            if let Err(e) = run {
                failures.push(format!("{id}/{floor} MAP {map_index}: {e:#}"));
            }
            entry.finish_loading(&FinishLoading { values: [0; 2] }.body())?;
            entry.notify(&pvf, &maps, &Notification::FinishLoading.frame()?)?;
            total[0] += 1;
            total[2] += expected - random;
            total[3] += random;
        }
        assert_eq!(entry.tower_floor(), Some((count, count)));
    }
    println!("楼层、随机楼层、固定和随机 APC 数 {:?}", total);
    assert_eq!(&total[..2], &[70, 17]);
    ensure!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
