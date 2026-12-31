//! 城镇地图只占用界面命中。地图、任务、角色和队伍分别由 MM、QST、城镇场景提供。
use dnf_game::jobs::constants::job;
use super::super::{GameUi, mail};
use crate::{
    assets::Assets,
    font::Font,
    help::HelpAnchor,
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
    town::TownScene,
};
use anyhow::{Context, Result};
use dnf_pvf::{
    quest::Objective,
    town::{
        WorldMap,
        dungeon::DungeonScript,
        minimap::{Area, MiniMap, Npc},
    },
    ui::{Control, Parameters, parameters::Button},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

// MM 的 [skill] 先列职业号，随后两个类别分别对应 6290 通用技能和 6291 偷学技能。
const COMMON_SKILLS: i32 = 6;
const STEAL_SKILLS: i32 = 7;
const TOP: i32 = 26;
const ICON: &str = "interface/minimap_minimap_npc_icon.img";
const PLAYER: &str = "character/common/animation/minimap_effect_dodge.ani";
const TARGET: &str = "character/common/animation/minimap_quest_effect.ani";

#[derive(Clone, Debug, Default)]
pub(crate) struct TownMap {
    search: String,
    draft: String,
    role: Option<usize>,
    quest: Option<usize>,
    expanded: [bool; 2],
}

#[derive(Debug)]
pub(super) struct Region {
    data: MiniMap,
    worlds: BTreeMap<i32, (String, Vec<i32>)>,
    names: BTreeMap<i32, (String, String)>,
    map_worlds: BTreeMap<u32, BTreeSet<i32>>,
}

impl Region {
    /// 首次开图建立静态索引，移动时不再解包 WDM、DGN、CHR 或重新拼接商店说明。
    fn load(assets: &Assets, name: &str, clear_maps: &BTreeSet<u32>) -> Result<Self> {
        let data = MiniMap::parse(&assets.pvf.read(&format!("region/minimap/{name}.mm"))?)?;
        let mut worlds = BTreeMap::new();
        let mut map_worlds = BTreeMap::<u32, BTreeSet<i32>>::new();
        for (&id, &([low, high], _)) in &data.worlds {
            let world = WorldMap::load(&assets.pvf, id)?;
            let mut help = level_range(assets, low, high)?;
            let dungeons: Vec<_> = world.dungeons.into_iter().map(|row| row[0]).collect();
            // AB15C0、AB0F20 在等级下方留一个空行，按 WDM 的原顺序逐行追加 DGN 名称。
            help.push('\n');
            for &dungeon in &dungeons {
                let script = DungeonScript::load(&assets.pvf, dungeon.try_into()?)?;
                if let Some(name) = &script.name {
                    help.push('\n');
                    help.push_str(&assets.script_text(name)?);
                }
                // 555D1F 对清图目标先反查房间所属地下城，同一房间可能出现在多张迷宫中。
                if !clear_maps.is_empty() {
                    for maze in &script.mazes {
                        for &map in maze
                            .map_specification
                            .iter()
                            .chain(&maze.boss_map_specification)
                            .flat_map(|spec| &spec.maps)
                        {
                            if clear_maps.contains(&(map as u32)) {
                                map_worlds.entry(map as u32).or_default().insert(id);
                            }
                        }
                    }
                }
            }
            worlds.insert(id, (help, dungeons));
        }
        let mut names = BTreeMap::new();
        for (&index, npc) in &data.npcs {
            let name = assets.script_text(&npc.name)?;
            let help = npc_help(assets, npc, &name)?;
            names.insert(index, (name, help));
        }
        Ok(Self {
            data,
            worlds,
            names,
            map_worlds,
        })
    }

    /// AB2D90、556960、555BC0 读取全部未完成且允许搜索的在途槽，与手动追踪列表相互独立。
    fn targets(&self, ui: &GameUi) -> (BTreeSet<i32>, BTreeSet<i32>) {
        let mut npcs = BTreeSet::new();
        let mut worlds = BTreeSet::new();
        let mut dungeons = BTreeSet::new();
        for (&id, &remaining) in &ui.quest.active {
            let Some(q) = ui.quest.table.get(&id) else {
                continue;
            };
            if remaining == 0 || q.definition.searching_information == Some(false) {
                continue;
            }
            match &q.objective {
                Objective::Meet(id) => {
                    npcs.insert(*id as i32);
                }
                Objective::Hunt(rows) => dungeons.extend(rows.iter().map(|r| r.dungeon)),
                Objective::ConditionUnderClear { dungeon, .. } => {
                    dungeons.insert(*dungeon);
                }
                Objective::ClearMap { map, .. } => {
                    // 指定任务房间不一定出现在 DGN 的普通候选表里。
                    if let Some([dungeon, -1, target, _]) = q.definition.appear_map
                        && u32::try_from(target) == Ok(*map)
                    {
                        dungeons.insert(dungeon);
                    }
                    worlds.extend(self.map_worlds.get(map).into_iter().flatten().copied())
                }
                _ => {}
            }
            dungeons.extend(q.definition.clear_items.iter().map(|r| r[0]));
            dungeons.extend(q.definition.enemy_items.iter().map(|r| r[2]));
            dungeons.extend(q.definition.monster_items.iter().map(|r| r[1]));
        }
        for (&id, (_, entries)) in &self.worlds {
            if entries.iter().any(|d| dungeons.contains(d)) {
                worlds.insert(id);
            }
        }
        (npcs, worlds)
    }
}

/// AB38E0 对坐标作整点截断。NPC 可以位于可行走矩形外，不能把它们钳制在道路边线上。
fn project(area: &Area, [x, y]: [i32; 2]) -> [i32; 2] {
    let [l, t, r, b] = area.project;
    let [x0, y0, x1, y1] = area.real;
    let axis = |p: i32, a: i32, b: i32, c: i32, d: i32| {
        if a == b {
            return c;
        }
        (c as f64 + (p as f64 - a as f64) * (d as f64 - c as f64) / (b as f64 - a as f64)) as i32
    };
    [axis(x, x0, x1, l, r), TOP + axis(y, y0, y1, t, b)]
}

/// AB03E0、AB06F0 将第二层推进 200ms。场景重建由同名 ANI 继承原有进度。
fn effect(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    path: &str,
    pos: [i32; 2],
    offset: u64,
) -> Result<()> {
    let id = scene.add_control(
        Control::new(key, pos, Parameters::Animation { path: path.into() })?,
        assets,
    )?;
    if offset != 0 {
        let player = scene.players[id.index()]
            .as_mut()
            .context("missing map animation")?;
        player.advance(offset);
        scene.states[id.index()].animation = Some(player.state.clone());
    }
    Ok(())
}

/// AAFAD0 按同一个锚点提交两条独立时间轴，缩放、插值、加色和循环均由原 ANI 决定。
fn rings(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    path: &str,
    pos: [i32; 2],
) -> Result<()> {
    for delay in [0, 200] {
        effect(scene, assets, &format!("{key}:{delay}"), path, pos, delay)?;
    }
    Ok(())
}

impl GameUi {
    /// 地图实例不保存角色位置或队伍成员，过门后重新按当前场景选择区域。
    pub(crate) fn toggle_town_map(&mut self, assets: &Assets) -> Result<()> {
        if self.navigation.map.take().is_some() {
            return Ok(());
        }
        if self.navigation.regions.is_empty() {
            let clear_maps = self
                .quest
                .table
                .values()
                .filter_map(|q| match q.objective {
                    Objective::ClearMap { map, .. } => Some(map),
                    _ => None,
                })
                .collect();
            self.navigation.regions = ["arad", "heaven", "warfare"]
                .iter()
                .map(|name| Region::load(assets, name, &clear_maps).map(Arc::new))
                .collect::<Result<_>>()?;
        }
        self.navigation.map = Some(TownMap::default());
        Ok(())
    }

    /// 在 HUD 和普通窗口上方绘制，确认框、组队请求和选图仍然具有更高层级。
    pub(crate) fn draw_town_map(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        town: &TownScene,
    ) -> Result<()> {
        let Some(map) = &self.navigation.map else {
            return Ok(());
        };
        let location = (town.entry.town.into(), town.entry.area.into());
        let region = self
            .navigation
            .regions
            .iter()
            .find(|r| r.data.areas.keys().any(|k| k.0 == location.0))
            .unwrap_or(&self.navigation.regions[0]);
        let [(path, layer), (bg, background)] = region
            .data
            .image
            .as_ref()
            .context("missing region images")?;
        scene.begin_modal();
        layout::image(scene, assets, "town-map:bg", bg, *background, [0, 0])?;
        layout::image(scene, assets, "town-map:map", path, *layer, [0, TOP])?;
        let (npc_targets, world_targets) = region.targets(self);
        for (&id, (_, [x, y])) in &region.data.worlds {
            let pos = [*x, *y + TOP];
            if world_targets.contains(&id) {
                rings(
                    scene,
                    assets,
                    &format!("town-map:target:world:{id}"),
                    TARGET,
                    pos,
                )?;
            }
            let marker = layout::image(
                scene,
                assets,
                &format!("town-map:world:{id}"),
                path,
                1,
                [pos[0] - 23, pos[1] - 23],
            )?;
            let sprite = assets.sprite(path, 1)?;
            scene.register_help_text(
                marker,
                [
                    sprite.trim[0],
                    sprite.trim[1],
                    sprite.width as i32,
                    sprite.height as i32,
                ],
                [23, 0],
                region.worlds[&id].0.clone(),
            )?;
        }
        let actor = self
            .data
            .current
            .as_ref()
            .context("missing map character")?;
        let quests = if map.role.is_some() && map.quest.is_none() {
            BTreeMap::new()
        } else {
            self.map_quests(map.quest, assets)?
        };
        for (&(town_id, index), area) in &region.data.areas {
            for (i, &[npc, x, y]) in area.npcs.iter().enumerate() {
                let Some((name, help)) = region.names.get(&npc) else {
                    continue;
                };
                let mut pos = project(area, [x, y]);
                // AB3B33 在投影后对重叠的 29 号头像横向校正。
                if npc == 29 {
                    pos[0] -= 5;
                }
                let key = format!("{town_id}:{index}:{i}");
                if npc_targets.contains(&npc) {
                    rings(
                        scene,
                        assets,
                        &format!("town-map:target:npc:{key}"),
                        TARGET,
                        [pos[0], pos[1] - 7],
                    )?;
                }
                let found = map.role.is_some_and(|row| {
                    matches_role(&region.data.npcs[&npc], row, actor.job, actor.level)
                }) || (!map.search.is_empty() && name.contains(&map.search));
                let kind = if found || (map.role.is_none() && map.search.is_empty()) {
                    "npc"
                } else {
                    "portrait"
                };
                let id = layout::image(
                    scene,
                    assets,
                    &format!("town-map:{kind}:{key}"),
                    ICON,
                    npc,
                    [pos[0] - 7, pos[1] - 15],
                )?;
                scene.register_help_text(id, [0, 0, 15, 15], [7, -1], help.clone())?;
                if found {
                    for layer in ["normal", "dodge"] {
                        effect(
                            scene,
                            assets,
                            &format!("town-map:found:{key}:{layer}"),
                            &format!("npc/animation/minimap_effect_{layer}.ani"),
                            [pos[0] - 7, pos[1] - 15],
                            0,
                        )?;
                    }
                }
                if let Some((frame, lines)) = quests.get(&(npc as u32)) {
                    self.map_quest_mark(scene, assets, &key, pos, *frame, lines)?;
                }
            }
        }
        if let Some(area) = region.data.areas.get(&location) {
            // 使用当前视野对象，离队、换区、断线后不保留旧成员的视野副本。
            if let Some(party) = town.party {
                for actor in party.actors() {
                    let Some(peer) = town.players.get(&actor) else {
                        continue;
                    };
                    let [x, y] = project(area, peer.player.position());
                    let id = layout::image(
                        scene,
                        assets,
                        &format!("town-map:member:{actor}"),
                        path,
                        5,
                        [x - 12, y - 20],
                    )?;
                    scene.register_help_text(
                        id,
                        [9, 9, 6, 12],
                        [12, 8],
                        peer.character.name.clone(),
                    )?;
                }
            }
            let [x, y] = project(area, town.player.position());
            layout::image(scene, assets, "town-map:player", path, 4, [x - 12, y - 20])?;
            rings(scene, assets, "town-map:location", PLAYER, [x, y - 5])?;
        }
        map.toolbar(scene, assets, font, path)
    }
}

// AAD3F8、AAD56C 的两张跳转表分别选择名称和说明；无说明的行不复用上一项。
const ROLES: [(i32, i32); 19] = [
    (6240, 6260),
    (6241, 6261),
    (6242, 6262),
    (6243, 6263),
    (6244, 6264),
    (6245, 6265),
    (6246, 6266),
    (6247, 6267),
    (6248, 6268),
    (6249, 6269),
    (6250, 6270),
    (6251, 6271),
    (6252, 6272),
    (6253, 6273),
    (6254, 6274),
    (19037, 0),
    (19053, 0),
    (42045, 42046),
    (21300, 21301),
];
const QUESTS: [(i32, i32); 4] = [(7630, 7640), (7631, 7641), (7632, 7642), (7634, 7644)];
const SERVICES: [(&str, i32); 9] = [
    ("[upgrade item]", 6295),
    ("[disjoint item]", 6296),
    ("[guild]", 6294),
    ("[recover stamina]", 6292),
    ("[product item]", 6297),
    ("[power war]", 19037),
    ("[move town]", 19053),
    ("[convert avatar]", 42045),
    ("[amplify item]", 21300),
];

/// AAF200、AAF390 对前三类商店检查等级上限加四，只有武器商人还检查职业。
fn matches_role(npc: &Npc, row: usize, job: u8, level: u8) -> bool {
    match row {
        0..=6 => npc.shops.iter().any(|(kind, [lo, hi], jobs)| {
            *kind == row as i32
                && (row > 2 || (*lo..=hi + 4).contains(&i32::from(level)))
                && (row != 0 || jobs.contains(&i32::from(job)))
        }),
        7 => npc.skills.contains(&COMMON_SKILLS),
        8 => npc.skills.contains(&i32::from(job)),
        9 => npc.skills.contains(&STEAL_SKILLS),
        _ => npc.roles.iter().any(|role| role == SERVICES[row - 10].0),
    }
}

/// 从 6288 取等级格式，区间分隔对应 EC0C00。
fn level_range(assets: &Assets, lo: i32, hi: i32) -> Result<String> {
    let template = assets.strings.getStr(6288)?;
    Ok(format!(
        "{} ~ {}",
        template.replace("%d", &lo.to_string()),
        template.replace("%d", &hi.to_string())
    ))
}

/// AB18xx..AB24xx 按 MM 的商店、技能、服务构造头像提示，职业名称取 CHR 基础职业。
fn npc_help(assets: &Assets, npc: &Npc, name: &str) -> Result<String> {
    let mut lines = vec![name.to_owned()];
    for (kind, [lo, hi], jobs) in &npc.shops {
        let label = *[6281, 6282, 6283, 6284, 6303, 6285, 6286]
            .get(*kind as usize)
            .context("unknown minimap shop")?;
        let mut row = assets.strings.getStr(6287)?.to_owned() + " : ";
        if *hi > 0 {
            row.push_str(&level_range(assets, *lo, *hi)?);
            row.push(' ');
        }
        if *kind == 0 {
            if jobs.len() > 1 {
                row.push_str(assets.strings.getStr(6280)?);
                row.push(' ');
            } else {
                for &job in jobs {
                    row.push_str(&assets.growth_title(job.try_into()?, 0, 0)?);
                    row.push(' ');
                }
            }
        }
        row.push_str(assets.strings.getStr(label)?);
        lines.push(row);
    }
    for &skill in &npc.skills {
        // AB1DC6..AB1DEF 同时声明两种神枪手时只写一次职业名称。
        if skill == job::AT_GUNNER && npc.skills.contains(&job::GUNNER) {
            continue;
        }
        match skill {
            job::SWORDMAN..=job::AT_GUNNER => lines
                .push(assets.growth_title(skill as u8, 0, 0)? + " " + assets.strings.getStr(6289)?),
            COMMON_SKILLS | STEAL_SKILLS => lines.push(assets.strings.getStr(6290 + skill - COMMON_SKILLS)?.to_owned()),
            _ => {}
        }
    }
    for &(role, label) in SERVICES.iter().chain(&[
        ("[sera shop]", 6293),
        ("[mouse register]", 6301),
        ("[security card make]", 7522),
    ]) {
        if npc.roles.iter().any(|s| s == role) {
            lines.push(assets.strings.getStr(label)?.to_owned());
        }
    }
    Ok(lines.join("\n"))
}

impl GameUi {
    /// 任务查询按委托人分组，完成时改取交付人，与 NPC 头顶共用资格和服务端进度。
    fn map_quests(
        &self,
        filter: Option<usize>,
        assets: &Assets,
    ) -> Result<BTreeMap<u32, (i32, String)>> {
        use super::super::quest::overhead::Mark;
        use dnf_pvf::quest::Grade;
        let mut groups = BTreeMap::new();
        let level = self
            .data
            .current
            .as_ref()
            .context("missing map character")?
            .level;
        let mut add = |npc: u32, q: &dnf_pvf::quest::Quest, mark: Mark| -> Result<()> {
            let (frame, lines) = groups.entry(npc).or_insert((mark.frame(), String::new()));
            if matches!(mark, Mark::Complete(_) | Mark::Epic(_) | Mark::NewEpic(_)) {
                *frame = mark.frame();
            }
            if !lines.is_empty() {
                lines.push('\n');
            }
            // AB0D18、AB0DB7 的类别跳转表与 EC0BE8 的等级格式。
            let category = match (q.definition.grade, q.definition.job_change) {
                (Some(Grade::Daily), _) => 40000,
                (Some(Grade::NormalyRepeat | Grade::CommonUnique), _)
                    if q.definition.event == Some(true) =>
                {
                    6566
                }
                (Some(Grade::NormalyRepeat | Grade::Epic | Grade::Achievement), Some(10)) => 6565,
                (Some(Grade::NormalyRepeat), _) => 6561,
                (Some(Grade::Epic), Some(1)) => 6567,
                (Some(Grade::Epic), Some(2)) => 6563,
                (Some(Grade::Epic | Grade::Achievement), _) => 6562,
                _ => 6560,
            };
            lines.push_str(&format!(
                "{}(Lv.{}) : {}",
                assets.strings.getStr(category)?,
                q.levels[0],
                assets.script_text(&q.name)?
            ));
            Ok(())
        };
        if filter != Some(2) {
            for (q, new) in self.town_map_offers() {
                let id = &q.id;
                // 55577D..555782 达到最低等级加八时退出候选。
                if (filter == Some(1) && !new)
                    || (filter.unwrap_or_default() == 0 && level.saturating_sub(q.levels[0]) >= 8)
                {
                    continue;
                }
                let mark = match (q.definition.grade, new) {
                    (Some(Grade::Epic), true) => Mark::NewEpic(*id),
                    (Some(Grade::Epic), false) => Mark::Epic(*id),
                    (Some(Grade::Daily), _) => Mark::Daily(*id),
                    _ if q.definition.event == Some(true) => Mark::Event(*id),
                    (_, true) => Mark::NewCommon,
                    _ => Mark::List,
                };
                add(q.npc, q, mark)?;
            }
        }
        if filter != Some(1) {
            for &id in self.quest.active.keys() {
                if let Some(q) = self.quest.table.get(&id)
                    && self.quest_ready(q)
                {
                    add(q.complete, q, Mark::Complete(id))?;
                }
            }
        }
        Ok(groups)
    }

    /// AB0070 按原 NPCQuest 图的四成绘制任务提示，不在地图里直接接取或交付。
    fn map_quest_mark(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        key: &str,
        [x, y]: [i32; 2],
        frame: i32,
        lines: &str,
    ) -> Result<()> {
        let path = "common/etc/npcquest.img";
        let [w, h] = assets
            .sprite(path, frame)?
            .canvas
            .map(|v| (v as f32 * 0.4) as i32);
        let pos = [x - w / 2, y - 15 - h];
        if frame == 8 {
            let light = layout::additive_image(
                scene,
                assets,
                &format!("town-map:quest-light:{key}"),
                path,
                frame,
                pos,
            )?;
            scene.set_image_scale(light, [0; 2], [0.4; 2])?;
            scene.alpha_cycles.push((light, 400, [255, 130]));
        }
        let face = layout::image(
            scene,
            assets,
            &format!("town-map:quest-mark:{key}"),
            path,
            frame + 1,
            pos,
        )?;
        scene.set_image_scale(face, [0; 2], [0.4; 2])?;
        scene.register_help_text(face, [0, 0, w, h], [w / 2, 0], lines.to_owned())
    }

    /// 单次派发可能同时包含文本更新和提交，按事件原顺序处理，提交后释放输入焦点。
    pub(crate) fn town_map_events(
        &mut self,
        scene: &mut Scene,
        events: &[UiEvent],
    ) -> Result<bool> {
        let Some(map) = self.navigation.map.as_mut() else {
            return Ok(false);
        };
        let mut changed = false;
        for event in events {
            match (event.name.as_str(), &event.kind) {
                ("town-map:close", EventKind::Clicked) => {
                    self.navigation.map = None;
                    return Ok(true);
                }
                ("town-map:search", EventKind::TextChanged(s)) => {
                    map.draft.clone_from(s);
                    continue;
                }
                ("town-map:search", EventKind::Submitted(_))
                | ("town-map:find", EventKind::Clicked) => {
                    if let EventKind::Submitted(s) = &event.kind {
                        map.draft.clone_from(s);
                    }
                    map.search = map.draft.trim().to_owned();
                    map.expanded = [false; 2];
                    map.role = None;
                    map.quest = None;
                    scene.focus(None)?;
                }
                ("town-map:dismiss", EventKind::Clicked) => {
                    map.expanded = [false; 2];
                    scene.focus(None)?;
                }
                (name, EventKind::Clicked) => {
                    for (i, group) in ["role", "quest"].iter().enumerate() {
                        let base = format!("town-map:{group}");
                        if name == base || name == format!("{base}:arrow") {
                            map.expanded[i] = !map.expanded[i];
                        } else if let Some(row) = name.strip_prefix(&format!("{base}:row:"))
                            && let Ok(row) = row.parse::<usize>()
                        {
                            let selected = if i == 0 {
                                &mut map.role
                            } else {
                                &mut map.quest
                            };
                            *selected = Some(row);
                            map.expanded[i] = false;
                            map.search.clear();
                        } else {
                            continue;
                        }
                        scene.focus(None)?;
                        changed = true;
                    }
                    continue;
                }
                _ => continue,
            }
            changed = true;
        }
        Ok(changed)
    }
}

/// 使用公共按钮的普通、悬停、按下、禁用四态，文字本身不接管命中。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frames: [i32; 4],
    pos: [i32; 2],
) -> Result<ControlId> {
    scene.add_control(
        Control::new(
            name,
            pos,
            Parameters::Button(Button {
                path: path.into(),
                frames,
            }),
        )?,
        assets,
    )
}

impl TownMap {
    /// AADE30、AAD7F0 的两列独立展开。行号、文字、点击区域和帮助使用同一个循环。
    fn toolbar(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        path: &str,
    ) -> Result<()> {
        let dismiss = button(
            scene,
            assets,
            "town-map:dismiss",
            layout::COMMON,
            [-1; 4],
            [0, 0],
        )?;
        scene.set_size(dismiss, [640, 480])?;
        mail::editor(
            scene,
            assets,
            font,
            "town-map:search",
            &self.draft,
            [108, 12, 115],
            20,
        )?;
        let search = scene.find("town-map:search")?.index();
        if let Some(editor) = scene.states[search].editor.as_mut() {
            editor.placeholder = Some(assets.strings.getStr(21410)?.to_owned());
        }
        layout::numbered_button(scene, assets, font, "town-map:find", 6600, [229, 5], 12)?;
        button(
            scene,
            assets,
            "town-map:close",
            layout::COMMON,
            [42, 43, 44, 45],
            [621, 13],
        )?;
        for (column, (group, x, title, items, selected)) in [
            ("role", 319, 6304, &ROLES[..], self.role),
            ("quest", 478, 7660, &QUESTS[..], self.quest),
        ]
        .into_iter()
        .enumerate()
        {
            let base = format!("town-map:{group}");
            button(scene, assets, &base, path, [8; 4], [x, 8])?;
            button(
                scene,
                assets,
                &format!("{base}:arrow"),
                layout::COMMON,
                [59, 60, 61, 62],
                [x + 106, 9],
            )?;
            let label = assets
                .strings
                .getStr(selected.map_or(title, |row| items[row].0))?
                .to_owned();
            layout::text(
                scene,
                assets,
                font,
                &format!("{base}:text"),
                &label,
                [x + 4, 12, 102, 14],
                [255; 4],
            )?;
            if !self.expanded[column] {
                continue;
            }
            for (row, &(label, help)) in items.iter().enumerate() {
                let name = format!("{base}:row:{row}");
                let y = 26 + 18 * row as i32;
                let id = button(scene, assets, &name, path, [9, 16, 16, 9], [x, y])?;
                let text = assets.strings.getStr(label)?.to_owned();
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("{name}:text"),
                    &text,
                    [x + 4, y + 4, 120, 14],
                    [255; 4],
                )?;
                if help != 0 {
                    let hint = assets.strings.getStr(help)?;
                    let height = crate::help::PopupText::measure(font, hint, false)?.size()[1];
                    scene.register_help_at(
                        id,
                        [0, 0, 124, 18],
                        HelpAnchor::AboveRight([0, height]),
                        hint.to_owned(),
                    )?;
                }
            }
        }
        Ok(())
    }
}
