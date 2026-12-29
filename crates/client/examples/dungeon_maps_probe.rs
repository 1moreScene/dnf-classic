//! 离屏检验选图、普通房间和首领房间。没有生成任务记录，也不改写角色进度。
use anyhow::{Context, Result, ensure};
use dnf_client::{
    assets::Assets, audio::AudioProcessor, canvas::Canvas, font::Font, town::MapScene,
    worldmap::Selection,
};
use dnf_game::dungeon::{DungeonEntry, DungeonLayout, MapCatalog, Room};
use dnf_protocol::dungeon::{
    DungeonInfo, FinishLoading, MapCreateInfo, MapInfo, Notification, StartMap,
};
use dnf_pvf::{appearance::numbered_paths, character::Document};
use serde_json::json;
use std::{collections::BTreeSet, path::Path};

/// 仅用已通过候选检查的地图编号重放，不推断怪物、物品及随机分布。
fn create(position: [u8; 2], map_index: u16) -> StartMap {
    StartMap {
        position,
        map_random_seed: Default::default(),
        dungeon_flags: 0,
        info: MapInfo::Create(MapCreateInfo {
            map_index,
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        }),
    }
}

struct Probe {
    audio: AudioProcessor,
    font: Font,
    canvas: Canvas,
    sizes: BTreeSet<[i32; 2]>,
    maps: MapCatalog,
    assets: Assets,
}

impl Probe {
    /// 验证场景的首帧、足迹和声音，复用正式客户端安装通道的路径。
    fn draw(&mut self, room: &mut Room, first: bool) -> Result<()> {
        let mut scene = MapScene::load_dungeon(&mut self.assets, &self.maps, room)?;
        if first {
            for &size in &self.sizes {
                for uid in [1, 2, 3, 4, u16::MAX] {
                    let [x, y] = room.spawn(uid, size)?;
                    scene.follow([x.try_into()?, y.try_into()?]);
                }
            }
        }
        let mut view = scene.scene_with_objects(&mut self.assets, &[], |_, _, _| unreachable!())?;
        view.render(&mut self.assets, &mut self.font, &mut self.canvas)?;
        ensure!(
            self.canvas
                .pixels
                .iter()
                .any(|p| *p != self.canvas.pixels[0]),
            "empty room"
        );
        self.audio.set_scene(&scene.map.sounds, 0)
    }

    /// 此处只测试房间通知顺序。命令 40 的角色快照和服务端校验由正式频道测试覆盖。
    fn step(&self, entry: &mut DungeonEntry, start: StartMap) -> Result<()> {
        let notice = Notification::StartMap(start).frame()?;
        entry.notify(&self.assets.pvf, &self.maps, &notice)?;
        entry.finish_loading(
            &FinishLoading {
                values: Default::default(),
            }
            .body(),
        )?;
        entry.notify(
            &self.assets.pvf,
            &self.maps,
            &Notification::FinishLoading.frame()?,
        )
    }

    /// 沿本格出入口逐房创建，回溯时只发送八字节复用头。每个格子最多创建一次。
    fn visit(
        &self,
        entry: &mut DungeonEntry,
        layout: &DungeonLayout,
        seen: &mut BTreeSet<[u8; 2]>,
    ) -> Result<()> {
        let room = entry.room().context("missing current room")?;
        let origin = room.start.position;
        let original = room.map_index;
        seen.insert(origin);
        let cell = layout
            .rooms
            .iter()
            .find(|c| c.position == origin)
            .context("missing cell")?;
        for &pos in &cell.exits {
            if seen.contains(&pos) {
                continue;
            }
            let next = layout
                .rooms
                .iter()
                .find(|c| c.position == pos)
                .context("missing destination")?;
            self.step(
                entry,
                create(pos, *next.maps.first().context("missing MAP")?),
            )?;
            self.visit(entry, layout, seen)?;
            self.step(
                entry,
                StartMap {
                    position: origin,
                    map_random_seed: Default::default(),
                    dungeon_flags: 0,
                    info: MapInfo::Reuse,
                },
            )?;
            ensure!(
                entry.room().is_some_and(|r| r.map_index == original),
                "incorrect reused map"
            );
        }
        Ok(())
    }
}

/// 实例化投掷 OBJ，按战斗绘制使用的主体和 object_layers 分别同步时钟，逐帧离屏绘制。
fn draw_projectiles(mut assets: Assets) -> Result<()> {
    use dnf_client::scene::Scene;
    use dnf_game::passive_object::{ObjectDefinition, ObjectWorld};
    use dnf_pvf::ui::{Control, Document, Parameters};

    let (groups, ids): (Vec<String>, BTreeSet<u32>) =
        serde_json::from_reader(std::io::stdin().lock())?;
    for name in groups {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let mut result = std::collections::BTreeMap::new();
    for id in ids {
        let mut world = ObjectWorld::default();
        world.create(ObjectDefinition::load(&assets.pvf, id)?.into(), [0.; 3], true, 0)?;
        let obj = world.instances.first().context("missing projectile")?;
        let body = obj.animation.as_ref().context("missing projectile animation")?;
        let mut layers = Vec::new();
        for (path, clock) in std::iter::once((obj.animation_path(), body))
            .chain(obj.object_layers().iter().map(|a| (a.path.as_str(), &a.clock)))
        {
            let document = Document {
                encoding: "programmatic",
                controls: vec![Control::new(
                    "layer",
                    [320, 240],
                    Parameters::Animation { path: path.to_owned() },
                )?],
            };
            let mut scene = Scene::from_document(path, document, &mut assets)?;
            scene.enable_wide_preview();
            let layer = scene.find("layer")?;
            let mut clock = clock.clone();
            let frames = assets.animation(path)?;
            for (index, frame) in frames.frames.iter().enumerate() {
                if let Some((image, number)) = &frame.image {
                    assets.sprite(image, *number).with_context(|| format!("OBJ {id} {path} frame {index}"))?;
                }
                clock.seek_to_frame(index.try_into()?, 0)?;
                scene.sync_game_animation(layer, &clock, false, 1.)?;
                scene.render(&mut assets, &mut font, &mut canvas)?;
            }
            layers.push((path.to_owned(), frames.frames.len()));
        }
        result.insert(id, layers);
    }
    serde_json::to_writer(std::io::stdout(), &result)?;
    Ok(())
}

/// 按每种迷宫、首领、坐标和 MAP 组合检查通道及画面，同一 MAP 的通道可能随坐标变化。
fn main() -> Result<()> {
    let root = Path::new("dnf-client");
    let mut assets = Assets::open(root)?;
    if std::env::args().nth(1).as_deref() == Some("--projectiles") {
        return draw_projectiles(assets);
    }
    for name in [
        "town",
        "town-object",
        "town-area",
        "town-player",
        "game-ui",
        "dungeon",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut audio = AudioProcessor::open(root)?;
    let canvas = Canvas::desktop()?;
    let font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    // 覆盖不经普通选图的首房。按实际 MAP 切换音轨并解码，禁止通过静音设备绕过检查。
    if std::env::args().nth(1).as_deref() == Some("--audio") {
        let ids: BTreeSet<u16> = serde_json::from_reader(std::io::stdin().lock())?;
        let mut scenes = std::collections::BTreeMap::new();
        for id in ids {
            let map = maps.maps.get(&id).context("unknown MAP")?;
            audio.set_scene(&map.map.sounds, 0).with_context(|| map.path.clone())?;
            audio.mix(&mut [[0.; 2]; 1024]).with_context(|| map.path.clone())?;
            scenes.insert(id, &map.map.sounds);
        }
        serde_json::to_writer(std::io::stdout(), &scenes)?;
        return Ok(());
    }
    let mut sizes = BTreeSet::new();
    for job in numbered_paths(&assets.pvf.read("character/character.lst")?)?.into_keys() {
        sizes.insert(Document::for_job(&assets.pvf, job.try_into()?)?.1.width);
    }
    let mut probe = Probe {
        assets,
        maps,
        sizes,
        font,
        canvas,
        audio,
    };
    let mut records = Vec::new();
    // 指定 WDM 时同时回放无条件和任务开放的入口，可单独验证同一扇门里的完整候选。
    let mut args = std::env::args().skip(1).peekable();
    let only_world = if args.peek().is_some_and(|v| v == "--world") {
        args.next();
        Some(args.next().context("missing world id")?.parse::<u32>()?)
    } else {
        None
    };
    let quests = args
        .map(|arg| arg.parse::<i32>())
        .collect::<Result<BTreeSet<_>, _>>()?;
    for world in numbered_paths(&probe.assets.pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        if only_world.is_some_and(|id| id != world) {
            continue;
        }
        let mut selection =
            Selection::load(&probe.assets, world.try_into()?, u8::MAX, 0, |key| quests.contains(&key))?;
        for index in 0..selection.dungeons.len() {
            if only_world.is_none() && !quests.is_empty() && !selection.map.dungeons.iter().any(|&[d, key]| {
                d == selection.dungeons[index].id && quests.contains(&key)
            }) {
                continue;
            }
            selection.select(index);
            let Some(request) = selection.request() else {
                continue;
            };
            let dungeon_index = request.dungeon_index;
            let entry = DungeonEntry::select(
                &probe.assets.pvf,
                &selection.map,
                selection.level,
                request.clone(),
            )?;
            let script = entry.script();
            let (image, frame) = script.cutscene_image.as_ref().context("missing cutscene")?;
            probe.assets.sprite(image, *frame)?;
            for (n, maze) in script.mazes.iter().enumerate() {
                if maze.quest_connection.is_some() {
                    continue;
                }
                for &[x, y] in &maze.boss_map {
                    let info = DungeonInfo {
                        dungeon_index,
                        dungeon_difficulty: 0,
                        maze_index: n.try_into()?,
                        boss_position: [x.try_into()?, y.try_into()?],
                        seal_door_position: Default::default(),
                    };
                    let layout = probe.maps.layout(script, info.clone())?;
                    let mut replay = DungeonEntry::select(
                        &probe.assets.pvf,
                        &selection.map,
                        selection.level,
                        request.clone(),
                    )?;
                    replay.notify(
                        &probe.assets.pvf,
                        &probe.maps,
                        &Notification::DungeonInfo(info.clone()).frame()?,
                    )?;
                    let (pos, ids) = layout.starts.first().context("missing start")?;
                    probe.step(
                        &mut replay,
                        create(*pos, *ids.first().context("missing first MAP")?),
                    )?;
                    let mut seen = BTreeSet::new();
                    probe
                        .visit(&mut replay, &layout, &mut seen)
                        .with_context(|| {
                            format!("dungeon {dungeon_index} maze {n} boss {x},{y}")
                        })?;
                    ensure!(
                        seen.len() == layout.rooms.len() && seen.contains(&info.boss_position),
                        "unvisited room"
                    );
                    for row in &layout.rooms {
                        let extra = layout.quest_rooms.iter()
                            .filter(|q| !quests.is_empty() && q.position == row.position)
                            .map(|q| &q.map);
                        for &map_index in row.maps.iter().chain(extra) {
                            let first = layout
                                .starts
                                .iter()
                                .any(|(p, ids)| *p == row.position && ids.contains(&map_index));
                            let result = (|| -> Result<()> {
                                let start = create(row.position, map_index);
                                if first {
                                    let mut session = DungeonEntry::select(
                                        &probe.assets.pvf,
                                        &selection.map,
                                        selection.level,
                                        request.clone(),
                                    )?;
                                    for notice in [
                                        Notification::DungeonInfo(info.clone()),
                                        Notification::StartMap(start),
                                    ] {
                                        session.notify(
                                            &probe.assets.pvf,
                                            &probe.maps,
                                            &notice.frame()?,
                                        )?;
                                    }
                                    probe.draw(session.loading_room()?, true)
                                } else {
                                    let mut room = layout.room(
                                        &probe.assets.pvf,
                                        &probe.maps,
                                        script,
                                        start,
                                    )?;
                                    probe.draw(&mut room, false)
                                }
                            })();
                            records.push(json!({"dungeon":dungeon_index,"map":map_index,"maze":n,"boss":info.boss_position,
                                "position":row.position,"first":first,"error":result.err().map(|e|format!("{e:#}"))}));
                        }
                    }
                }
            }
        }
    }
    serde_json::to_writer(std::io::stdout(), &records)?;
    Ok(())
}
