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
#[cfg(test)]
pub(super) const LORIEN: (i32, u16) = (1, 1);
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

/// 测试角色选择副本、安装角色资料和读取等级属性时使用同一等级。
pub(super) fn setup_level(assets:&mut Assets,draw:u32,count:u16,(gate,dungeon_index):(i32,u16),weapon:u32,level:i8)
    -> Result<(DungeonScene, ActiveCharacter)> {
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
pub(super) fn swordman_details(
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
#[path = "entry_probe.rs"]
mod entry_probe;

/// 以匀速离开的目标跨过寻路格边界。检查两轮主体、绘制器实际取得的 IMG 和脚底投影。
#[cfg(test)]
#[test]
fn monster_walk_render() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::dungeon::battle::State;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut active) = setup_monsters(&mut assets, 0, 1, LORIEN)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    let battle = &mut room.combat.battle;
    battle.install_control(active.actor_id, None, 0);
    let [x, y, _] = battle.monsters[0].position();
    room.world.follow_world([x, y]);
    // 固定战斗随机时钟，避免远距离概率出招改变本次轨迹。
    active.player.runtime.damage.clock = || 0;
    active.player.runtime.attack_enabled = false;
    let mut previous = None;
    // 504B74、501865 的敌方首次选敌门。房间时钟连续，行走动画从切换动作时起算。
    let start = (x / 16 + 1) * 16;
    active.player.runtime.physics.axes[0].position = start as f32;
    active.player.runtime.physics.axes[1].position = y as f32;
    for now in [0, 999] {
        battle.update(&mut active.player, room.world.collision_map(), now, &[])?;
        assert_eq!(battle.monsters[0].state, State::Waiting, "t={now}");
        assert_eq!(battle.monsters[0].position()[0], x);
    }
    // 第一段与怪物速度接近，短时同格。随后拉开距离，避免触发近身攻击。
    for i in 0..=240 {
        let elapsed = i * 1000 / 60;
        let now = 1000 + elapsed;
        let tx = start + elapsed * 43 / 1000 + (elapsed - 300).max(0) / 20;
        let r = &mut active.player.runtime;
        r.physics.axes[0].position = tx as f32;
        r.physics.axes[1].position = y as f32;
        for _ in 0..2 {
            room.combat.battle.update(&mut active.player, room.world.collision_map(), now, &[])?;
            let m = &room.combat.battle.monsters[0];
            let frame = (elapsed / 333 % 6) as usize;
            assert_eq!(m.state, State::Moving, "t={now} x={x} target={tx} pos={:?}", m.position());
            assert_eq!(m.animation.frame, Some(frame), "t={now}");
            assert_eq!(m.animation.frame_start_ms + m.animation.frame_elapsed_ms(), elapsed);
        }
        let mut view = room.scene(&mut assets, &mut font, &active)?;
        if let Some(last) = &previous {
            view.inherit_animations(last)?;
        }
        view.render(&mut assets, &mut font, &mut canvas)?;
        let m = &room.combat.battle.monsters[0];
        let [owner, id] = m.identity();
        let body = view.find(&format!("mob-{owner}-{id}-{}", m.body_layer()))?;
        let player = view.players[body.index()].as_ref().context("missing body")?;
        let frame = (elapsed / 333 % 6) as usize;
        assert_eq!(player.state.frame, frame);
        assert_eq!(player.visual().image.unwrap().1, 11 + frame as i32);
        assert_eq!(view.state(body)?.position, room.world.screen_position(m.position(), Layer::Normal));
        previous = Some(view);
    }
    Ok(())
}
