//! 陌路者要塞。按 DGN 选出含本图的迷宫，保留通知 29 的等级、行号、类型与友军目标。
use super::*;
use crate::dungeon::DungeonEntry;
use dnf_protocol::dungeon::{DungeonInfo, SelectDungeon};
use dnf_pvf::town::WorldMap;

/// 只共用只读 PVF 和 MAP 目录。每次回放新建战斗、怪物、计时和随机序列。
pub(super) fn archive() -> &'static (Archive, MapCatalog) {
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

/// 以正式选图和建房路径构造单人房间，按需要隔离受测行，保留原始怪物编号而不重排。
pub(super) fn room(
    dungeon_index: u16,
    map_index: u16,
    rows: &[u8],
    dungeon_difficulty: u8,
) -> Result<(&'static Archive, Room, Battle)> {
    let (pvf, maps) = archive();
    let world = WorldMap::load(pvf, 10)?;
    let entry = DungeonEntry::select(
        pvf,
        &world,
        60,
        SelectDungeon {
            dungeon_index,
            dungeon_difficulty,
            mode: 0,
        },
    )?;
    let script = entry.script();
    for (index, maze) in script.mazes.iter().enumerate() {
        // 对应频道选图的任务难度下限。普通难度不可借用勇士、王者专属的任务布局。
        if let Some((0, _, Some(minimum))) = maze.quest_connection
            && i32::from(entry.difficulty()) < minimum
        {
            continue;
        }
        let layout = maps.layout(
            script,
            DungeonInfo {
                dungeon_index,
                dungeon_difficulty,
                maze_index: index.try_into()?,
                boss_position: maze.boss_map[0].map(|v| v as u8),
                seal_door_position: [0; 2],
            },
        )?;
        let Some(cell) = layout.rooms.iter().find(|c| c.maps.contains(&map_index)) else {
            continue;
        };
        let (mut monsters, _) = maps.monster_rows(&entry, map_index, 1, 10000, &[])?;
        if !rows.is_empty() {
            monsters.retain(|m| rows.contains(&m.list_index));
            ensure!(
                monsters.len() == rows.len(),
                "MAP {map_index} 缺少行 {rows:?}"
            );
        }
        let room = layout.room(
            pvf,
            maps,
            script,
            StartMap {
                position: cell.position,
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    monsters,
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        )?;
        let battle = Battle::load(pvf, maps, &room, false, 0)?;
        return Ok((pvf, room, battle));
    }
    anyhow::bail!("DGN {dungeon_index} 未找到 MAP {map_index}")
}

/// 在目标附近寻找允许该角色落脚的点，避免场外位置或障碍物造成不可达的攻击条件。
pub(super) fn place_player(
    room: &Room,
    player: &mut PlayerCharacter,
    point: [i32; 2],
) -> Result<[i32; 3]> {
    let foot = player.runtime.collision_footprint();
    let [x, y] = crate::global::motion::SimpleMoveToNearMovablePos(point, 100, |x, y| {
        room.collision.can_place_character(
            &crate::world::CollisionFootprint {
                position: [x, y, 0],
                ..foot
            },
            player.runtime.floating_height,
            &[],
        )
    })
    .with_context(|| format!("目标附近没有通行位置 {point:?}"))?;
    let pos = [x, y, 0];
    for (axis, value) in player.runtime.physics.axes.iter_mut().zip(pos) {
        axis.position = value as f32;
    }
    Ok(pos)
}

/// 遍历返回值、两侧分支和全部导入。即使忽略冷却和概率也不能凭空增加其他攻击入口。
fn attack_returns(
    node: &dnf_pvf::monster::ai::Decision,
    slots: &mut std::collections::BTreeSet<usize>,
) {
    use dnf_pvf::monster::ai::Decision;
    match node {
        Decision::Return(n) => {
            if let Ok(index) = usize::try_from(*n) {
                slots.insert(index);
            }
        }
        Decision::Import(root) => attack_returns(root, slots),
        Decision::Think(_, yes, no) => {
            attack_returns(yes, slots);
            attack_returns(no, slots);
        }
    }
}

/// 7AC9EE 与 7ACCE0 分别消费动作和事件。四难度都展开，忽略概率与距离限制，求可达的上界。
#[test]
fn fortress_ai_attack_graph() -> Result<()> {
    use dnf_pvf::monster::ai::{Decision, OperatingValues};
    use std::collections::BTreeSet;

    let (pvf, _) = archive();
    let paths = Doc::paths(pvf)?;
    let values = OperatingValues::load(pvf)?;
    for (dungeon, map, line, id, roots, links, unused) in [
        (
            60,
            11118,
            4,
            56301,
            &[0, 1, 2, 4, 5, 7][..],
            &[(4, 6), (5, 6)][..],
            &[3][..],
        ),
        (
            60,
            11123,
            3,
            61708,
            &[0, 9, 10, 11, 12, 13],
            &[
                (13, 1),
                (1, 15),
                (15, 2),
                (2, 16),
                (16, 3),
                (3, 14),
                (14, 0),
            ],
            &[4, 5, 6, 7, 8],
        ),
        (
            61,
            11218,
            4,
            56034,
            &[0, 1, 2, 3, 4, 5, 6, 7, 9, 10],
            &[(8, 0)],
            &[8],
        ),
    ] {
        let (_, _, battle) = room(dungeon, map, &[line], 0)?;
        let monster = &battle.monsters[0];
        assert_eq!(monster.info.monster_index, id);
        let data = &monster.data;
        assert!(data.come_in.is_none());
        let (owner, mob) = Doc::load(pvf, &paths, id)?;
        let pattern = mob.pattern(&owner)?;
        let mut reachable = BTreeSet::new();
        for difficulty in 0..4 {
            let scripts = pattern.scripts(difficulty)?;
            let mut slots = BTreeSet::new();
            for entry in [0, 2] {
                let path = scripts[entry].as_deref().context("缺少怪物 AI")?;
                let tree = Decision::load(pvf, &values, &owner, path)?.context("缺少决策树")?;
                attack_returns(&tree, &mut slots);
            }
            assert_eq!(
                slots.iter().copied().collect::<Vec<_>>(),
                roots,
                "{id} 难度 {difficulty}"
            );
            reachable.extend(slots);
        }
        // 检查所有 ACT，包括非攻击动作。只要出现新的切招入口或命令，都必须重新核对。
        let mut edges = BTreeSet::new();
        for row in &mob.0 {
            for (index, file) in row
                .values
                .iter()
                .enumerate()
                .filter(|(_, f)| f.to_ascii_lowercase().ends_with(".act"))
            {
                let doc =
                    dnf_pvf::action::ActionDocument::parse(&pvf.read(&relative(&owner, file)?)?)?;
                for pair in doc.declarations.windows(2) {
                    if pair[0].tag != "[SET ACTION]" || pair[1].tag != "[ATTACK]" {
                        continue;
                    }
                    assert!(
                        matches!(row.tag.as_str(), "[attack action]" | "[action list]"),
                        "{file}"
                    );
                    let next = usize::try_from(pair[1].integer(0)?)?;
                    let skill = &data.skills[data.attack_slot(index).context("缺少原攻击槽")?];
                    let program = skill.motion.movement.as_ref().context("未装载攻击 ACT")?;
                    // 书架 Rage 用 WHICH ME → CHECKUP OBJECT，不是直接 DO BEHAVIOR ME。
                    assert!(program.declarations().any(|cmd| matches!(cmd, crate::action::Command::AttackAction(n, _) if n.contains(next as i32))), "{file}");
                    edges.insert((index, next));
                }
            }
        }
        assert_eq!(edges, links.iter().copied().collect(), "MOB {id}");
        loop {
            let before = reachable.len();
            for &(source, target) in &edges {
                if reachable.contains(&source) {
                    reachable.insert(target);
                }
            }
            if reachable.len() == before {
                break;
            }
        }
        let missing = data
            .skills
            .iter()
            .map(|s| s.index)
            .filter(|k| !reachable.contains(k))
            .collect::<Vec<_>>();
        assert_eq!(missing, unused, "MOB {id}");
        for &n in unused {
            let slot = data.attack_slot(n).context("原槽没有装入")?;
            assert!(
                matches!(monster.attack_timers[slot], AttackTimer::Ready),
                "MOB {id} 槽 {n} 初始开关 {:?}",
                monster.attack_timers[slot]
            );
        }
        eprintln!("{id} AI 返回 {roots:?}，动作跳转 {edges:?}，没有入口 {missing:?}");
    }
    Ok(())
}
