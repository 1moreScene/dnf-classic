//! 怪物实例姓名由头顶文字和目标血条共用，等级由血条另行拼接。
use super::{Assets, Scene};
use crate::{font::Font, layout::styled_text};
use anyhow::Result;
use dnf_game::combat::{
    is_boss, is_champion, is_common_champion, is_super_champion, named_monster,
};
use dnf_game::dungeon::battle::Monster;
use dnf_pvf::ui::TextStyle;

/// 4BD48C 和 51053B 按实例类型修饰 +1DC 的 MOB 名称。
pub(super) fn display_name(assets: &Assets, m: &Monster) -> Result<String> {
    let display = m.display();
    let name = assets.script_text(&display.name)?;
    let kind = m.info.monster_type;
    if is_boss(kind) {
        return Ok(assets.strings.getStr(873)?.replacen("%s", &name, 1));
    }
    let Some(element) = display.element else {
        return Ok(name);
    };
    let prefix = if is_super_champion(kind) {
        assets.strings.getStr(1605)?
    } else {
        ""
    };
    let attribute = assets.strings.getStr(1600 + element as i32)?;
    Ok(format!("{prefix}{attribute}{name}"))
}

/// 同房同模板的本地化姓名可以复用。箱子、封印门和召唤物实际出场时才查表。
#[derive(Default)]
pub(super) struct OverheadNames {
    names: std::cell::RefCell<std::collections::BTreeMap<NameKey, String>>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct NameKey {
    index: u16,
    kind: u8,
    element: Option<usize>,
    ally_level: Option<u8>,
}

/// 503F81 先设置绿名，503FB5…5040BA 的领主、精英和同队分支随后覆盖它。
fn name_style(index: u16, kind: u8, ally: bool) -> Option<(u32, bool)> {
    if is_boss(kind) || is_super_champion(kind) {
        Some((0xfff000ff, false))
    } else if is_common_champion(kind) {
        Some((0xffff6bb3, false))
    } else if ally {
        Some((0xffffe700, true))
    } else {
        named_monster(index).then_some((0xff1eff96, false))
    }
}

/// 50413F…50418D 的复活项留空但仍占一行，异常状态抗性有独立词条。
fn property_string(code: u32) -> Option<i32> {
    match code {
        0x20013 => None,
        0x3001b => Some(4756),
        _ => Some(1573 + (code & 0xff) as i32),
    }
}

impl OverheadNames {
    /// 503F23…503F4C 按当前高度投影，51142A…51147A 的居中描边样式持续到最后一条属性。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        m: &Monster,
        [x, y]: [i32; 2],
        local_team: u16,
    ) -> Result<i32> {
        let head = y - m.hit_height();
        let index = m.info.monster_index;
        let kind = m.info.monster_type;
        let Some((color, with_level)) = name_style(index, kind, m.team() == local_team) else {
            return Ok(head);
        };
        let Some(dx) = m.overhead_offset() else {
            return Ok(head);
        };
        let key = NameKey {
            index,
            kind,
            element: m.display().element,
            ally_level: with_level.then_some(m.info.monster_level),
        };
        let mut names = self.names.borrow_mut();
        let name = match names.entry(key) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let mut name = display_name(assets, m)?;
                // 5040A1 的 D245EC 为 Lv.%d %s，仅同队分支带等级。
                if let Some(level) = e.key().ally_level {
                    name = format!("Lv.{level} {name}");
                }
                e.insert(name)
            }
        };
        if name.is_empty() {
            return Ok(head);
        }
        let [owner, uid] = m.identity();
        let control = format!("mob-{owner}-{uid}-name");
        let x = x + dx - 75;
        let y = head - 30;
        let style = TextStyle {
            string_id: 0,
            width: 180,
            alignment: 1,
            bold: false,
            outline: true,
            line_limit: 1,
            rgba: color.to_le_bytes(),
        };
        styled_text(scene, assets, font, &control, name, [x, y], style)?;
        if !is_champion(kind) {
            return Ok(y);
        }
        // 504118…5041B5 从姓名向上每行 15 像素，使用同一字体和不透明白色。
        let mut top = y;
        for (line, &code) in m.champion_properties().enumerate() {
            let Some(id) = property_string(code) else {
                continue;
            };
            let text = assets.strings.getStr(id)?.to_owned();
            top = y - 15 * (line as i32 + 1);
            styled_text(
                scene,
                assets,
                font,
                &format!("{control}-property-{line}"),
                &text,
                [x, top],
                TextStyle {
                    rgba: [255; 4],
                    ..style
                },
            )?;
        }
        Ok(top)
    }
}

#[cfg(test)]
mod tests {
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
}
