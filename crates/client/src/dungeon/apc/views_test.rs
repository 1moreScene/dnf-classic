//! 通过客户端的实际建房入口检查首帧所需的角色和词条资源。
use super::super::{combat::RoomCombat, *};
use dnf_game::{dungeon::battle::MonsterDifficulty, world::CNRDMap};
use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, MapMonster, StartMap};
use dnf_pvf::monster::MonsterDocument;
use std::collections::BTreeSet;

impl DungeonScene {
    /// 两进程共用原档地图行建立一名 APC，沿用已经连通的房间种子和真实席位。
    pub(crate) fn fixture_apc(
        &mut self,
        assets: &mut Assets,
        maps: &MapCatalog,
        index: i32,
        now: i32,
    ) -> Result<()> {
        ensure!(
            self.ready() && self.combat.battle.apcs.is_empty(),
            "test room"
        );
        let current = self.entry.room().context("test room missing")?;
        let (map_index, i) = maps
            .maps
            .iter()
            .find_map(|(&id, entry)| {
                entry
                    .map
                    .dungeon
                    .ai_characters
                    .iter()
                    .position(|row| row.index == index)
                    .map(|i| (id, i))
            })
            .context("test map APC")?;
        let list = "aicharacter/aicharacter.lst";
        let paths = dnf_pvf::appearance::numbered_paths(&assets.pvf.read(list)?)?;
        let path = relative(list, paths.get(&(index as u32)).context("test APC script")?)?;
        let doc = MonsterDocument::parse(&assets.pvf.read(&path)?)?;
        let actor = MapMonster {
            prefix: 0,
            list_index: i.try_into()?,
            monster_unique_id: 10000,
            monster_index: index.try_into()?,
            monster_level: doc.field("[minimum info]")?.integer(5)?.try_into()?,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let room = Room {
            map_index,
            gates: vec![],
            start_area: None,
            collision: current.collision.clone(),
            monster_difficulty: current.monster_difficulty,
            start: StartMap {
                position: current.start.position,
                map_random_seed: current.start.map_random_seed,
                dungeon_flags: current.start.dungeon_flags,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    monsters: vec![actor],
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        };
        let mut tmp = RoomCombat::load(assets, maps, &room, false, now)?;
        tmp.battle.enter_from(&self.combat.battle, now);
        ensure!(tmp.battle.apcs.len() == 1, "test APC missing");
        self.combat.apc_views.append(&mut tmp.apc_views);
        self.combat.battle.apcs.append(&mut tmp.battle.apcs);
        Ok(())
    }

    /// 只能在当前控制客户端给 APC 请求异常，接收方没有注入入口。
    pub(crate) fn fixture_controlled_apc(
        &mut self,
    ) -> Result<&mut dnf_game::jobs::player::PlayerCharacter> {
        let a = self.combat.battle.apcs.first_mut().context("test APC")?;
        ensure!(a.player.runtime.controlling, "test authority");
        Ok(&mut a.player)
    }
}

/// 从每种已登记的静态 APC 第一条地图记录构造独立创建通知。
#[test]
fn ai_map_views() -> Result<()> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    for manifest in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
        "initial-skill-resources.json",
        "throw-resources.json",
        "town-resources.json",
        "town-object-resources.json",
        "town-player-resources.json",
        "character-action-resources.json",
    ] {
        assets.mount(manifest)?;
    }
    let maps = MapCatalog::load(&assets.pvf)?;
    let list = "aicharacter/aicharacter.lst";
    let paths = dnf_pvf::appearance::numbered_paths(&assets.pvf.read(list)?)?;
    let mut seen = BTreeSet::new();
    let mut errors = vec![];
    for (&map_index, entry) in &maps.maps {
        let mut monsters = vec![];
        for (i, row) in entry.map.dungeon.ai_characters.iter().enumerate() {
            let Some(name) = paths.get(&(row.index as u32)) else {
                continue;
            };
            if !seen.insert(row.index) {
                continue;
            }
            let path = relative(list, name)?;
            let doc = MonsterDocument::parse(&assets.pvf.read(&path)?)?;
            let monster_level = doc.field("[minimum info]")?.integer(5)?.try_into()?;
            monsters.push(MapMonster {
                prefix: 0,
                list_index: i.try_into()?,
                monster_unique_id: 10000 + u16::try_from(i)?,
                monster_index: row.index.try_into()?,
                monster_level,
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            });
        }
        if monsters.is_empty() {
            continue;
        }
        let count = monsters.len();
        let room = Room {
            map_index,
            gates: vec![],
            start_area: None,
            collision: CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?,
            monster_difficulty: MonsterDifficulty::new(
                &dnf_pvf::town::dungeon::DungeonScript {
                    basis_level: Some(1),
                    ..Default::default()
                },
                0,
            )?,
            start: StartMap {
                position: [0; 2],
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    monsters,
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        };
        match RoomCombat::load(&mut assets, &maps, &room, false, 0) {
            Ok(combat) => assert_eq!(combat.battle.apcs.len(), count),
            Err(e) => errors.push(format!("{map_index} {e:#}")),
        }
    }
    assert_eq!(seen.len(), 89);
    assert!(
        errors.is_empty(),
        "{} views: {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
    Ok(())
}
