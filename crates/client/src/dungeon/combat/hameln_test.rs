//! 从 6401 经过两次假领主，沿原通道折返，重建经过的普通房为最终领主房。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::player::PlayerData;

/// 通知 38 在假领主倒下时揭示下一格。重复到达不得消费第二次，未清小怪不能过门。
fn confirm_room(
    scene: &mut DungeonScene,
    assets: &mut Assets,
    active: &mut ActiveCharacter,
    target: Option<[u8; 2]>,
) -> Result<()> {
    let mut rows = scene
        .combat
        .battle
        .monsters
        .iter()
        .map(|m| m.info.clone())
        .collect::<Vec<_>>();
    rows.sort_by_key(|m| m.monster_type != 3);
    let previous = scene.entry.layout().unwrap().info.boss_position;
    for m in rows {
        let uid = m.monster_unique_id;
        let dummy = m.monster_index == 1078;
        if m.monster_type == 3 {
            assert_eq!(dummy, target.is_some());
            assert_eq!(scene.combat.battle.has_clear_boss(uid), !dummy);
            assert_eq!(previous, scene.combat.position);
        }
        let died = MonsterDied {
            uid,
            drops: vec![],
            marks: 0,
            boss: if dummy { target } else { None },
        };
        let frame = Frame {
            kind: 0,
            opcode: MONSTER_DIED,
            body: died.body()?,
        };
        if dummy {
            let bad = MonsterDied {
                boss: Some(previous),
                ..died
            };
            let rejected = Frame {
                kind: 0,
                opcode: MONSTER_DIED,
                body: bad.body()?,
            };
            assert!(scene.battle_frame(assets, &rejected, 0, active).is_err());
            assert_eq!(scene.entry.layout().unwrap().info.boss_position, previous);
            assert!(
                scene
                    .battle_frame(
                        assets,
                        &Frame {
                            kind: 0,
                            opcode: BOSS_CHECK,
                            body: vec![0, 21]
                        },
                        0,
                        active
                    )?
                    .is_none()
            );
        }
        scene.battle_frame(assets, &frame, 0, active)?;
        if dummy {
            assert!(scene.battle_frame(assets, &frame, 0, active)?.is_none());
            assert_eq!(
                scene.entry.layout().unwrap().info.boss_position,
                target.unwrap()
            );
            assert!(!scene.combat.battle.open());
            assert!(!scene.combat.gates_open);
            assert!(scene.combat.battle.final_strike(0).is_some());
            assert!(scene.combat.battle.boss_checked(uid, true).is_err());
        }
    }
    assert!(scene.combat.battle.open() && scene.combat.gates_open);
    Ok(())
}

/// 通过真实通道状态机发出移动请求，检验 29 的复用、新建和重建。三次领主房都走桌面宽屏绘制。
#[test]
fn hameln_boss_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) =
        crate::dungeon::benchmark_room::setup_level(&mut assets, 0, 1, (7, 51), 27675, 60)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut canvas = Canvas::desktop()?;
    let mut font = Font::new(assets.font()?)?;
    let mut data = PlayerData::default();
    data.fatigue = Some(dnf_protocol::town::Fatigue {
        used: 1,
        maximum: 156,
        cumulative: 1,
        buff: 0,
    });
    let ready = Notification::FinishLoading.frame()?;
    scene.await_finish()?;
    scene.confirm(&assets, &maps, &ready, 0)?;
    let mut uid = 10001;
    let mut stages = Vec::new();
    for (i, pos) in [
        [2, 3],
        [1, 3],
        [1, 2],
        [1, 1],
        [2, 1],
        [2, 0],
        [1, 0],
        [0, 0],
        [0, 1],
        [0, 0],
        [1, 0],
    ]
    .into_iter()
    .enumerate()
    {
        let target = match scene.entry.room().unwrap().map_index {
            6420 => Some([0, 1]),
            6418 => Some([1, 0]),
            _ => None,
        };
        confirm_room(&mut scene, &mut assets, &mut active, target)?;
        let gates = scene.entry.room().unwrap().gates.clone();
        let gate = gates
            .iter()
            .find(|g| g.destination == Some(pos.map(i32::from)))
            .unwrap();
        let [x, y, w, h] = gate.area();
        // 6420 右门中心与碰撞区相交，必须从玩家落脚点连通的区域内取真实触发点。
        let area = scene
            .world
            .collision_map()
            .walkable_area(active.player.runtime.collision_footprint())
            .context("角色没有可达区域")?;
        let point = (y..y + h)
            .flat_map(|py| (x..x + w).map(move |px| [px, py]))
            .find(|&p| gate.contains(p) && area.contains(p))
            .with_context(|| format!("没有通往 {pos:?} 的可达触发点"))?;
        let command = scene
            .combat
            .walk_to_gate(&gates, point)
            .context("通道仍被领主阻塞")?;
        assert_eq!(command.position, pos);
        let layout = scene.entry.layout().unwrap();
        let old = scene.entry.loaded_room(pos);
        let charge = u16::from(old.is_none());
        let reload = layout.reload_boss(pos);
        let mut seed = i as u32 + 1;
        let info = if let Some(room) = old
            && !reload
        {
            seed = room.start.map_random_seed;
            MapInfo::Reuse
        } else {
            let map_index = layout
                .rooms
                .iter()
                .find(|r| r.position == pos)
                .unwrap()
                .maps[0];
            let (monsters, next) = maps.monster_rows(&scene.entry, map_index, 1, uid, &[])?;
            uid = next;
            let created = MapCreateInfo {
                map_index,
                monsters,
                items: vec![],
                hell_enabled: 0,
            };
            if reload {
                let stale = StartMap {
                    position: pos,
                    map_random_seed: seed,
                    dungeon_flags: 0,
                    info: MapInfo::Reuse,
                };
                assert!(
                    scene
                        .entry
                        .notify(&assets.pvf, &maps, &Notification::StartMap(stale).frame()?)
                        .is_err()
                );
                MapInfo::Recreate(created)
            } else {
                MapInfo::Create(created)
            }
        };
        let before = data.fatigue.as_ref().unwrap().used;
        let start = StartMap {
            position: pos,
            map_random_seed: seed,
            dungeon_flags: 0,
            info,
        };
        let now = (i as i32 + 1) * 100;
        active.player.runtime.resources.now_ms = now;
        scene.change_room(
            &mut assets,
            &maps,
            &Notification::StartMap(start).frame()?,
            &mut active,
            &mut data,
            now,
        )?;
        scene.await_finish()?;
        scene.confirm(&assets, &maps, &ready, now as u64)?;
        assert_eq!(data.fatigue.as_ref().unwrap().used, before + charge);
        if let Some(boss) = scene.combat.battle.monsters.iter().find(|m| m.map_boss()) {
            stages.push((
                scene.entry.room().unwrap().map_index,
                boss.info.monster_index,
                boss.clear_boss(),
            ));
            let mut view = scene.scene(&mut assets, &mut font, &active)?;
            view.render(&mut assets, &mut font, &mut canvas)?;
            assert!(canvas.pixels.iter().any(|p| *p != canvas.pixels[0]));
        }
    }
    assert_eq!(
        stages,
        [(6420, 1078, false), (6418, 1078, false), (6423, 1077, true)]
    );
    assert_eq!(scene.entry.layout().unwrap().dummy_remaining(), 0);
    assert_eq!(data.fatigue.unwrap().used, 10);
    Ok(())
}
