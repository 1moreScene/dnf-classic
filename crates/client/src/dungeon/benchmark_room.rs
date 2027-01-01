//! 测试与实时性能探针共用相同的选图、怪物登记和角色装备。
use super::*;
use dnf_game::character::{attribute_record::AttributeRecord, equipment_effects::probability_draw};
use dnf_protocol::{
    Character,
    dungeon::{
        DungeonInfo, MapCreateInfo, MapInfo, MapMonster, Notification, SelectDungeon, StartMap,
    },
    player::{CharacterDetails, CharacterStats, EquippedItem},
};
use dnf_pvf::town::WorldMap;

// WDM 选图门与 DGN 编号的对应关系见 docs/resources/return-town.md。
pub(super) const ASTRAY_THIEF: (i32, u16) = (7, 50);

/// 按 WDM、DGN 和起始 MAP 取得场景与怪物资料，在同一出生点安排不同网络编号的同种怪物。
pub(super) fn setup_monsters(
    assets: &mut Assets,
    draw: u32,
    count: u16,
    dungeon: (i32, u16),
) -> Result<(DungeonScene, ActiveCharacter)> {
    setup_weapon(assets, draw, count, dungeon, 27675)
}

/// 离屏装备回归从进图前开始穿戴，外观和实际参与结算的武器保持一致。
pub(super) fn setup_weapon(
    assets: &mut Assets,
    draw: u32,
    count: u16,
    (gate, dungeon_index): (i32, u16),
    weapon: u32,
) -> Result<(DungeonScene, ActiveCharacter)> {
    setup_level(assets,draw,count,(gate,dungeon_index),weapon,50)
}

/// 普通房间与塔层的离屏测试共同挂载角色、场地及界面清单。
pub(crate) fn mount_battle_assets(assets: &mut Assets) -> Result<()> {
    for manifest in [
        "character",
        "appearance",
        "job",
        "initial-skill",
        "throw",
        "town",
        "town-object",
        "town-area",
        "town-player",
        "game-ui",
        "dungeon",
    ] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    Ok(())
}

/// 测试角色选择副本、安装角色资料和读取等级属性时使用同一等级。
pub(super) fn setup_level(assets:&mut Assets,draw:u32,count:u16,(gate,dungeon_index):(i32,u16),weapon:u32,level:i8)
    -> Result<(DungeonScene, ActiveCharacter)> {
    mount_battle_assets(assets)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let world = WorldMap::load(&assets.pvf, gate)?;
    let mut entry = DungeonEntry::select(
        &assets.pvf,
        &world,
        level as _,
        SelectDungeon {
            dungeon_index,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let [x, y] = entry.script().mazes[0].boss_map[0];
    let info = DungeonInfo {
        dungeon_index,
        dungeon_difficulty: 0,
        maze_index: 0,
        boss_position: [x as u8, y as u8],
        seal_door_position: Default::default(),
    };
    let layout = maps.layout(entry.script(), info.clone())?;
    entry.notify(
        &assets.pvf,
        &maps,
        &Notification::DungeonInfo(info).frame()?,
    )?;
    let (position, ids) = layout.starts.first().context("missing start")?;
    let index = ids[0];
    let map = &maps.maps[&index].map;
    let monster = MapMonster {
        prefix: 0,
        list_index: 0,
        monster_unique_id: 10000,
        monster_index: map
            .dungeon
            .placement(0)
            .context("missing placement")?
            .index
            .try_into()?,
        monster_level: 60,
        monster_type: 0,
        is_box_monster: 0,
        box_index: 0,
    };
    let seed = (0..10000)
        .find(|&s| probability_draw(s, draw) < 200)
        .unwrap();
    let start = StartMap {
        position: *position,
        map_random_seed: seed,
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index: index,
            monsters: (0..count)
                .map(|i| MapMonster {
                    monster_unique_id: monster.monster_unique_id + i,
                    ..monster.clone()
                })
                .collect(),
            items: vec![],
            hell_enabled: 0,
        }),
    };
    entry.notify(&assets.pvf, &maps, &Notification::StartMap(start).frame()?)?;
    let character = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: level as _,
        pvp_grade: 0,
        appearance: vec![dnf_protocol::Appearance {
            slot: 9,
            item: weapon,
            attribute: 0,
            look: 0,
            enchant: 0,
        }],
    };
    let mut details = swordman_details(assets, 9, level)?;
    details.equipment[0].id = weapon;
    let mut active =
        ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &character, &details, 0)?;
    active.player.runtime.controlling = true;
    active.player.runtime.damage.clock = || 0;
    let scene = DungeonScene::load(assets, entry, &maps, &mut active, character, 0, 0)?;
    Ok((scene, active))
}

/// 使用同一套太刀装备与角色属性构造副本内的本机和对端鬼剑士。
pub(crate) fn swordman_details(
    assets: &Assets,
    actor_id: u16,
    level: i8,
) -> Result<CharacterDetails> {
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    Ok(CharacterDetails {
        actor_id,
        experience: 0,
        stats: CharacterStats::new(AttributeRecord::for_level(&doc, level, 0)?.wire(100))?,
        equipment: vec![EquippedItem {
            slot: 9,
            id: 27675,
            durability: 35,
            attribute: 0,
            look: 0,
            enchant: 0,
            additional: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }],
        skills: vec![],
        creature_level: 0,
        extensions: [0; 3],
    })
}

#[cfg(all(test, feature = "probe"))]
#[path = "entry_probe_test.rs"]
mod entry_probe;

#[cfg(test)]
include!("benchmark_room_test.rs");
