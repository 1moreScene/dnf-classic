//! 由 1502 的迷宫和原 MAP 坐标生成实际通道，分开验证 TIL、开关附件与过门请求。
use super::*;
use dnf_game::world::CNRDMap;

/// 对照原瓦片与同一场景第二次装配，覆盖地图左右两侧的壁和通道。
fn tile_values(map: &CNRDMap) -> Vec<i32> {
    (0..map.rows())
        .flat_map(|y| (0..map.columns()).map(move |x| map.pass_type(x, y)))
        .collect()
}

/// 单一首房敌人仅用来驱动公共清房门。每行坐标、目标、门对象及通行格从 1502 重新读取。
#[test]
fn noirpera_pathgate_obstacles() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, _) =
        crate::dungeon::benchmark_room::setup_level(&mut assets, 0, 1, (5, 1502), 27675, 60)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let script = dnf_pvf::town::dungeon::DungeonScript::load(&assets.pvf, 1502)?;
    let maze = &script.mazes[0];
    let ids = script.pathgate_object.context("missing 1502 passage")?;
    let mut rows = vec![];
    let mut total = 0;
    let mut probes = Vec::new();
    for (index, pos) in [
        (7101, [0, 0]),
        (7102, [1, 0]),
        (7103, [1, 1]),
        (7104, [2, 1]),
        (7105, [2, 0]),
        (7106, [3, 0]),
        (7107, [4, 0]),
        (60036, [3, 0]),
    ] {
        let entry = &maps.maps[&index];
        let room = scene.entry.loading_room()?;
        room.map_index = index;
        room.collision = CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?;
        room.gates = dnf_game::dungeon::path_gates(
            ids,
            entry
                .map
                .dungeon
                .pathgate_pos
                .context("missing MAP passage")?,
            maze.cell(pos)?,
            pos,
            maze.boss_map[0],
        );
        let base = tile_values(&room.collision);
        let closed = pathgates(&mut assets, room, false)?;
        let tiles = tile_values(&room.collision);
        assert!(base.iter().zip(&tiles).all(|(a, b)| a <= b));
        let raised = base.iter().zip(&tiles).filter(|(a, b)| a < b).count();
        total += raised;
        let open = pathgates(&mut assets, room, true)?;
        assert_eq!(tile_values(&room.collision), tiles);
        let mut objects = Vec::new();
        for ((gate, before), after) in room.gates.iter().zip(closed).zip(open) {
            assert_eq!(before.id, after.id);
            let paths = |o: &MapObject| {
                o.animations
                    .iter()
                    .map(|a| a.path.clone())
                    .collect::<Vec<_>>()
            };
            assert_ne!(before.animations.len(), 0);
            assert_eq!(paths(&before) != paths(&after), gate.destination.is_some());
            let [x, y, w, h] = gate.area();
            let center = [x + w / 2, y + h / 2];
            let key = match gate.direction {
                Direction::Left => LogicalKey::Left,
                Direction::Right => LogicalKey::Right,
                Direction::Up => LogicalKey::Up,
                Direction::Down => LogicalKey::Down,
            };
            let input = BTreeSet::from([key as i32]);
            scene.combat.locked = false;
            assert!(
                scene
                    .combat
                    .gate_request(&room.gates, center, &input)
                    .is_none()
            );
            probes.push((index, room.gates.clone(), center, input, gate.destination));
            objects.push(
                serde_json::json!({"object":gate.object,"destination":gate.destination,
                "closed":paths(&before),"open":paths(&after)}),
            );
        }
        rows.push(serde_json::json!({"map":index,"raised":raised,"gates":objects}));
    }
    assert!(total > 0);
    for monster in &mut scene.combat.battle.monsters {
        monster.confirm_death()?;
    }
    assert!(scene.combat.battle.open());
    for (index, gates, center, input, destination) in probes {
        scene.combat.moving = false;
        scene.combat.locked = false;
        assert!(
            scene
                .combat
                .gate_request(&gates, center, &BTreeSet::new())
                .is_none()
        );
        let request = scene.combat.gate_request(&gates, center, &input);
        assert_eq!(
            request.map(|p| p.position.map(i32::from)),
            destination,
            "{index} {center:?}"
        );
    }
    let out = root.join("../artifacts/noirpera");
    std::fs::create_dir_all(&out)?;
    std::fs::write(
        out.join("pathgates.json"),
        serde_json::to_vec_pretty(&rows)?,
    )?;
    Ok(())
}
