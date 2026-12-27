//! 只验证通知 29 到达后的消费，不代替频道决定第二类事件是否开启。
use super::*;

/// 在真实常驻行旁追加一条事件行，核对等级、声明和普通怪物类型的共同入口。
#[test]
fn noirpera_event_monster_map_and_last_action() -> Result<()> {
    replay_events(1502, 7102, 58, 61728, None)
}

/// 6008 和 60025 都在普通行接收 61727，另一份模拟通知在第 102 行接收 61459 并播放最后动作。
#[test]
fn bloodhell_event_last_action() -> Result<()> {
    for map in [6008, 60025] {
        replay_events(27, map, 39, 61727, Some((102, [660, 245, 0])))?;
    }
    Ok(())
}

/// 斯顿雪域只检验 29 已含事件行时的客户端行为。等级取自各 DGN 的 [basis level]。
#[test]
fn charnak_event_rows() -> Result<()> {
    for (dgn, map, basis) in [
        (40, 5601, 43), (41, 5801, 43), (42, 9001, 45), (43, 9201, 47),
        (44, 9102, 50), (45, 9304, 57), (141, 16010, 49),
    ] {
        replay_events(dgn, map, basis, 61728, None)
            .with_context(|| format!("DGN {dgn} MAP {map}"))?;
    }
    Ok(())
}

/// 复用同一套事件等级、类型、位置与最后动作验证，附加坐标只供第二类事件的有效行使用。
fn replay_events(
    dungeon: u16,
    map: u16,
    basis: u8,
    golden: u16,
    extra: Option<(u8, [i32; 3])>,
) -> Result<()> {
    let (pvf, mut room, initial, _) = placement_fixture(map, 0, basis)?;
    let maps = MapCatalog::load(&pvf)?;
    room.monster_difficulty.dungeon_index = Some(dungeon);
    for (id, level, kind, allowed) in [
        (61001, basis, 0, false),
        (golden, basis - 1, 0, false),
        (61459, basis, 1, false),
        (golden, basis, 0, true),
        (61459, basis, 0, true),
    ] {
        let MapInfo::Create(start) = &mut room.start.info else {
            unreachable!()
        };
        start.monsters.truncate(1);
        let mut row = start.monsters[0].clone();
        row.monster_index = id;
        row.monster_level = level;
        row.monster_type = kind;
        row.monster_unique_id += 1;
        let mut pos = initial.monsters[0].position();
        if id == 61459
            && allowed
            && let Some((index, point)) = extra
        {
            row.list_index = index;
            pos = point;
        }
        start.monsters.push(row);
        let loaded = Battle::load(&pvf, &maps, &room, false, 0);
        if !allowed {
            assert!(
                loaded
                    .err()
                    .is_some_and(|e| e.to_string().contains("invalid spawn")),
                "{id} {level} {kind}"
            );
            continue;
        }
        let mut battle = loaded?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[1];
        assert_eq!(m.info.monster_index, id);
        assert_eq!(m.position(), pos);
        assert!(m.is_map_monster());
        if id == golden {
            assert_eq!(m.data.attack_slot(0), Some(0));
            continue;
        }
        assert!(m.data.attack_slot(0).is_none());
        m.confirm_death()?;
        let mut player = actor(&pvf, 11, [410, 284, 0])?;
        let mut scene = death::DeathScene::load(&pvf)?;
        let mut explosion = None;
        let mut particles = Vec::new();
        for now in (0..=1000).step_by(10) {
            player.runtime.resources.now_ms = now;
            battle.update(&mut player, &room.collision, now, &[])?;
            battle.resolve_monster_summons(
                &pvf,
                &room.collision,
                &mut player,
                &mut scene.scene,
                now,
            )?;
            let m = &mut battle.monsters[1];
            if let Some(o) = m
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 8889)
            {
                explosion.get_or_insert(o.position());
            }
            for (_, _, _, cmd) in &m.objects.outputs {
                if let crate::action::Command::Particle(path, offset) = cmd {
                    particles.push((
                        path.rsplit('/').next().unwrap().to_ascii_lowercase(),
                        *offset,
                    ));
                }
            }
            scene.scene.advance_monster_particles(
                &pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
        }
        assert_eq!(explosion, Some([pos[0], pos[1], pos[2] + 60]));
        assert_eq!(
            particles,
            [
                ("bak2.ptl".to_string(), [0, 0, 70]),
                ("pop.ptl".to_string(), [40, 0, 70]),
                ("pop.ptl".to_string(), [0, 0, 70]),
                ("pop.ptl".to_string(), [-40, 0, 70]),
            ]
        );
        assert!(!scene.scene.particles.is_empty());
    }
    Ok(())
}
