use super::*;
use crate::dungeon::combat::RoomCombat;
use dnf_game::dungeon::{MapCatalog, Room, battle::MonsterDifficulty};
use dnf_game::world::CNRDMap;
use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, MapMonster, StartMap};
use dnf_pvf::town::{Layer, dungeon::DungeonScript};
use std::path::Path;

/// MAP 1412 前三行分别为绿名、普通和精英。按两组原指令样本检查实际字形和三个行距。
#[test]
fn monster_overhead() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount("town-player-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    let map_index = 1412;
    let entry = &maps.maps[&map_index];
    let monsters = (0..3)
        .map(|i| {
            let row = entry.map.dungeon.placement(i).unwrap();
            MapMonster {
                prefix: 0,
                list_index: i,
                monster_unique_id: 10000 + u16::from(i),
                monster_index: row.index as u16,
                monster_level: 31,
                monster_type: u8::from(row.monster_type.kind == "[champion]"),
                is_box_monster: 0,
                box_index: 0,
            }
        })
        .collect();
    let mut room = Room {
        shadow_type: Default::default(),
        monster_difficulty: MonsterDifficulty::new(&DungeonScript::load(&assets.pvf, 1)?, 0)?,
        map_index,
        gates: vec![],
        start_area: None,
        collision: CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?,
        start: StartMap {
            position: [0; 2],
            map_random_seed: 42,
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                items: vec![],
                hell_enabled: 0,
                monsters,
            }),
        },
    };
    let mut world = crate::town::MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
    for (level, seed, expected) in [(31, 42, [4756, 1590, 1588]), (60, 95, [1591, 1588, 1590])]
    {
        room.start.map_random_seed = seed;
        let MapInfo::Create(data) = &mut room.start.info else {
            unreachable!()
        };
        data.monsters[2].monster_level = level;
        let mut combat = RoomCombat::load(&mut assets, &maps, &room, false, 0)?;
        for m in &combat.battle.monsters {
            combat.monster_balloons.entry(m.identity()).or_default().show("测试发言");
        }
        let actors = &combat.battle.monsters;
        let ys = actors.iter().map(|m| m.position()[1]).collect::<Vec<_>>();
        world.camera[0] = 150;
        let mut scene = world.scene_with_objects(&mut assets, &ys, |scene, assets, i| {
            combat.draw(scene, assets, &world, &mut font, i, 0, &[])
        })?;
        let mut canvas = crate::canvas::Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_MONSTER_HUD_OUTPUT") {
            let path = Path::new(&dir).join(format!("monster-overhead-{seed}.png"));
            if !path.exists() {
                canvas.save(&path)?;
            }
        }
        for (i, m) in actors.iter().enumerate() {
            let [owner, uid] = m.identity();
            let control = format!("mob-{owner}-{uid}-name");
            let names = scene.find_all(&control);
            assert_eq!(names.len(), usize::from(i != 1));
            let bubble = scene.state(scene.find(&format!("balloon:{owner}:{uid}:0:0"))?)?;
            let head = world.screen_position(m.position(), Layer::Normal)[1] - m.hit_height();
            let top = match i {
                0 => head - 30,
                2 => head - 30 - 15 * expected.len() as i32,
                _ => head,
            };
            assert_eq!(bubble.position[1], top - 3 - 15 - 13);
            if i == 1 {
                continue;
            }
            let [x, y] = world.screen_position(m.position(), Layer::Normal);
            let pos = [x - 75, y - m.hit_height() - 30];
            let name = scene.state(names[0])?;
            assert_eq!(name.position, pos);
            assert_eq!(
                name.text.as_deref(),
                Some(display_name(&assets, m)?.as_str())
            );
            let left = (pos[0] + canvas.ime_origin_x()) as usize;
            let color = if i == 0 { 0x96ff1e } else { 0xb36bff };
            assert!(
                canvas
                    .pixels
                    .chunks_exact(canvas.width)
                    .skip(pos[1] as usize)
                    .take(font.height as usize)
                    .any(|row| row[left..left + 180].contains(&color))
            );
            let ids: &[i32] = if i == 0 { &[] } else { &expected };
            assert_eq!(m.display().properties.len(), ids.len());
            for (line, &id) in ids.iter().enumerate() {
                let text =
                    scene.state(scene.find_all(&format!("{control}-property-{line}"))[0])?;
                assert_eq!(text.text.as_deref(), Some(assets.strings.getStr(id)?));
                assert_eq!(text.position, [pos[0], pos[1] - 15 * (line as i32 + 1)]);
            }
        }
    }
    // 另用同一模板、等级和类型的两行验证模板缓存不会把不同指定属性合并。
    let rows = &mut maps.maps.get_mut(&map_index).unwrap().map.dungeon.monsters;
    rows[1].monster_type.properties = vec!["[Etc-Neverfly]".into()];
    rows[3].monster_type.properties = vec!["[Speedup-Attack]".into()];
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.monsters[1].monster_type = 1;
    data.monsters.push(MapMonster {
        list_index: 3,
        monster_unique_id: 10003,
        ..data.monsters[1].clone()
    });
    let combat = RoomCombat::load(&mut assets, &maps, &room, false, 0)?;
    assert_eq!(combat.battle.monsters[1].display().properties, [0x10012]);
    assert_eq!(combat.battle.monsters[3].display().properties, [0x3000e]);
    Ok(())
}
