//! 导出全部登记副本的选图结果与客户端实际使用的 OBJ 条件，供离线核对原版工厂。
use anyhow::Result;
use dnf_game::{
    dungeon::MapCatalog,
    passive_object::{ObjectAction, ObjectDefinition, ObjectWorld, breakable, visibility::ObjectScene},
};
use dnf_protocol::{dungeon::DungeonInfo, peer::MAP_OBJECT_NETWORK};
use dnf_pvf::{
    Archive, KeyMaterial,
    appearance::numbered_paths,
    passive_object::PassiveObjectDocument,
    quest::{Objective, QuestDefinition, QuestType},
    town::{Map, dungeon::DungeonScript},
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// 在独立实例表中检查定义加载、首帧受击框和实际耐久，不伪造未接入的回调。
fn probe(pvf: &Archive, id: u32) -> Result<serde_json::Value> {
    let def = ObjectDefinition::load(pvf, id)?;
    let mut world = ObjectWorld::default();
    world.create_stationary(
        def.into(),
        [0; 3],
        true,
        1,
        0,
        (MAP_OBJECT_NETWORK, Some(1)),
    )?;
    let [o] = world.instances.as_slice() else {
        anyhow::bail!("OBJ {id} 单次创建未得到唯一实例");
    };
    Ok(json!({"hp":o.hp, "boxes":o.damage_boxes().len(), "dead":o.dead}))
}

/// 从 dungeon.lst 枚举，包含特殊模式、任务迷宫、训练、塔和无法展开的声明。
fn main() -> Result<()> {
    let pvf = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let catalog = MapCatalog::load(&pvf)?;
    let mut quests = BTreeMap::<u32, Vec<_>>::new();
    for (quest, definition) in QuestDefinition::catalog(&pvf)? {
        if matches!(definition.kind, Some(QuestType::HuntEnemy))
            && let Objective::Hunt(targets) = Objective::read(&definition)?
        {
            let objective = Objective::Hunt(targets.clone());
            for (i, t) in targets
                .iter()
                .enumerate()
                .filter(|(_, t)| t.enemy_type == 3)
            {
                // 与手册和命令 35 共用条件。逐次交付至本行清零，其他行及越界输入不得改变。
                let dungeon = u16::try_from(t.dungeon)?;
                let difficulty = u8::try_from(t.difficulty.max(0))?;
                let bit = 0x10u8 << i;
                let mut remaining = objective.initial_progress();
                if difficulty > 0 {
                    anyhow::ensure!(
                        !objective
                            .building_triggers(remaining, dungeon, difficulty - 1, t.enemy)
                            .contains(&bit),
                        "任务 {quest} 难度门槛无效"
                    );
                }
                anyhow::ensure!(
                    objective.building_progress(remaining, dungeon ^ 1, difficulty, bit)
                        == remaining,
                    "任务 {quest} 错误副本仍计数"
                );
                for _ in 0..t.count {
                    anyhow::ensure!(
                        objective
                            .building_triggers(remaining, dungeon, difficulty, t.enemy)
                            .contains(&bit),
                        "任务 {quest} 未触发 OBJ {}",
                        t.enemy
                    );
                    let next = objective.building_progress(remaining, dungeon, difficulty, bit);
                    anyhow::ensure!(remaining - next == 1 << (9 * i), "任务 {quest} 计数错误");
                    remaining = next;
                }
                anyhow::ensure!(
                    !objective
                        .building_triggers(remaining, dungeon, difficulty, t.enemy)
                        .contains(&bit)
                        && objective.building_progress(remaining, dungeon, difficulty, bit)
                            == remaining,
                    "任务 {quest} 完成后重复计数"
                );
                quests
                    .entry(t.enemy)
                    .or_default()
                    .push((quest, t.dungeon, t.difficulty, t.count));
            }
        }
    }
    let mut dungeons = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for id in numbered_paths(&pvf.read("dungeon/dungeon.lst")?)?.into_keys() {
        let script = DungeonScript::load(&pvf, id)?;
        let mut rooms = BTreeSet::new();
        rooms.extend(catalog.war_map(id.try_into()?, &script)?);
        let mut errors = vec![];
        let mut layouts = 0;
        let mut specified = BTreeSet::new();
        let mut seals = BTreeSet::new();
        let mut destroy = BTreeSet::new();
        for (i, maze) in script.mazes.iter().enumerate() {
            for spec in maze
                .map_specification
                .iter()
                .chain(&maze.boss_map_specification)
            {
                specified.extend(spec.maps.iter().copied());
            }
            seals.extend(maze.seal_door_map_index);
            for (kind, parameters) in &maze.clear_condition {
                if kind == "[destroy object]" {
                    destroy.insert(*parameters);
                }
            }
            for &boss in &maze.boss_map {
                let info = DungeonInfo {
                    dungeon_index: id.try_into()?,
                    dungeon_difficulty: 0,
                    maze_index: i.try_into()?,
                    boss_position: boss.map(|x| x.max(0) as u8),
                    seal_door_position: [0; 2],
                };
                match catalog.layout(&script, info) {
                    Ok(layout) => {
                        layouts += 1;
                        rooms.extend(layout.rooms.into_iter().flat_map(|r| r.maps));
                        rooms.extend(layout.starts.into_iter().flat_map(|(_, maps)| maps));
                        rooms.extend(layout.quest_rooms.into_iter().map(|r| r.map));
                    }
                    Err(e) => errors.push(format!("{i} {boss:?} {e:#}")),
                }
            }
        }
        for [_, map] in &script.tower_maps {
            rooms.insert((*map).try_into()?);
        }
        let gates = script
            .pathgate_object
            .into_iter()
            .flatten()
            .filter(|i| *i >= 0)
            .collect::<BTreeSet<_>>();
        ids.extend(gates.iter().copied());
        dungeons.insert(id, json!({"rooms":rooms,"gates":gates,"layouts":layouts,"errors":errors,
            "specified":specified,"seals":seals,"destroy":destroy,
            "mazes":script.mazes.len(),"normal":script.normal_entry(),"tower":script.tower_maps.len()}));
    }
    let mut maps = BTreeMap::new();
    for (map, m) in &catalog.maps {
        let d = &m.map.dungeon;
        ids.extend(m.map.passive_objects.iter().map(|r| r[0]));
        ids.extend(d.special_passive_objects.iter().map(|r| r.index));
        maps.insert(
            map,
            json!({"path":m.path,"declared":d.dungeons,
            "regular":m.map.passive_objects,"special":d.special_passive_objects}),
        );
    }
    // 未登记的旧图只统计其独有引用，不能据此推断可进入的房间。
    let listed: BTreeSet<_> = catalog
        .maps
        .values()
        .map(|m| m.path.to_lowercase())
        .collect();
    let mut extra = BTreeSet::new();
    let mut failures = BTreeMap::new();
    let mut unlisted = 0;
    for entry in pvf.entries() {
        let path = entry.path.to_lowercase();
        if path.starts_with("map/") && path.ends_with(".map") && !listed.contains(&path) {
            unlisted += 1;
            match Map::parse(&pvf.read_entry(entry)?) {
                Ok(map) => {
                    extra.extend(map.passive_objects.iter().map(|r| r[0]));
                    extra.extend(map.dungeon.special_passive_objects.iter().map(|r| r.index));
                }
                Err(e) => {
                    failures.insert(path, format!("{e:#}"));
                }
            }
        }
    }
    extra.retain(|i| !ids.contains(i));
    let paths = numbered_paths(&pvf.read("passiveobject/passiveobject.lst")?)?;
    let mut objects = BTreeMap::new();
    for id in ids {
        let id = u32::try_from(id)?;
        let (path, doc) = PassiveObjectDocument::load_indexed(&pvf, id, &paths)?;
        let registered = breakable::breakable(id).is_some();
        let damageable = registered || doc.hp_max.is_some_and(|hp| hp > 0);
        let layers = doc.basic_action.as_deref().filter(|name| !name.is_empty())
            .map(|_| ObjectAction::map_layers(&pvf, &path, &doc)).transpose()?;
        let attack_trigger = layers.as_ref().is_some_and(|l| l.attack_trigger);
        // 与 map_objects::create 一致，保留只创建子物件、换动作或监听离场的 ACT。
        let dynamic = damageable || doc.trap || breakable::gate_keeper(id)
            || breakable::field_object(id) || dnf_game::passive_object::native_map_object(id)
            || layers.as_ref().is_some_and(|l| l.attack_trigger || l.external_behavior
                || l.custom_summon || l.character_creation || l.observes_removal);
        let initial = dynamic.then(|| probe(&pvf, id)).transpose()?;
        objects.insert(
            id,
            json!({"path":path,"admitted":ObjectScene::default().admits(&doc),
            "registered":registered,"damageable":damageable,"dynamic":dynamic,"initial":initial,
            "attack_trigger":attack_trigger,
            "hp_max":doc.hp_max,"hp_destroy":doc.hp_destroy,"int":doc.int_data,
            "must":doc.must_be_destroyed(),"motion":doc.basic_motion,"motions":doc.motions,
            "action":doc.basic_action,"actions":doc.actions,"trap":doc.trap}),
        );
    }
    serde_json::to_writer(
        std::io::stdout(),
        &json!({"dungeons":dungeons,"maps":maps,"objects":objects,"quests":quests,
        "unlisted":unlisted,"extra":extra,"failures":failures}),
    )?;
    Ok(())
}
