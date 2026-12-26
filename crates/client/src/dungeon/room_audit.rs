//! 只在离屏回归中展开真实迷宫、任务替换及各类门，不改变运行时的宽屏选择。
use super::pathgates;
use crate::{
    assets::Assets,
    canvas::Canvas,
    font::Font,
    town::{MapScene, TILE_WIDTH, VIEW_WIDTH, WORLD_Y_OFFSET, mobile},
};
use anyhow::{Context, Result, ensure};
use dnf_game::dungeon::{MapCatalog, PathGate, Room};
use dnf_protocol::dungeon::{DungeonInfo, MapCreateInfo, MapInfo, StartMap};
use dnf_pvf::{
    appearance::numbered_paths,
    town::{Layer, dungeon::DungeonScript},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

/// 截图保留原始 RGB，快速无损编码以便一次导出全部组合。
fn save(file: &Path, w: usize, h: usize, pixels: &[u32]) -> Result<()> {
    let mut e = png::Encoder::new(BufWriter::new(File::create(file)?), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Fast);
    let mut rgb = Vec::with_capacity(pixels.len() * 3);
    for &p in pixels {
        rgb.extend_from_slice(&p.to_be_bytes()[1..]);
    }
    e.write_header()?.write_image_data(&rgb)?;
    Ok(())
}

/// 录制真实客户端帧。不推进角色、怪物、掉落、网络或战斗时钟。
fn draw(
    world: &MapScene,
    assets: &mut Assets,
    font: &mut Font,
    c: &mut Canvas,
    elapsed: u64,
) -> Result<()> {
    let mut scene = world.scene(assets)?;
    c.begin_frame();
    scene.render_frame(assets, font, c)?;
    c.finish_frame();
    // 同一场景不推进时间再绘一遍，消除跨进程雪花等粒子随机位置差异。
    // 仅在明确指定原图首行的远景复核中启用，校验首行及以下的每个可见像素。
    if let Ok(top) = std::env::var("ROOM_CHECK_SKY_ABOVE")
        && let Some(terrain) = scene.terrain.take()
    {
        let join = (top.parse::<i32>()? - world.camera[1]).clamp(0, c.height as i32);
        let first = join as usize * c.width;
        let mut reference = Canvas::mobile()?;
        ensure!(reference.width == c.width);
        world.audit_without_upper(assets, &mut scene)?;
        reference.begin_frame();
        scene.render_frame(assets, font, &mut reference)?;
        reference.finish_frame();
        scene.terrain = Some(terrain);
        ensure!(
            reference.pixels[first..] == c.pixels[first..],
            "补图越过原远景首行 {} {:?} 行 {join}", world.map_path, world.camera
        );
    }
    if elapsed > 0 {
        scene.advance(elapsed);
        c.begin_frame();
        scene.render_frame(assets, font, c)?;
        c.finish_frame();
    }
    Ok(())
}

/// 同时检查门区中心和正式回程选点。只使用装入门、墙和普通物件后的通行表。
fn check_standing(
    room: &Room,
    objects: &[[i32; 4]],
    scene: &MapScene,
    sizes: &std::collections::BTreeSet<[i32; 2]>,
    doors: &mut [Value],
) -> Result<()> {
    use dnf_game::world::CollisionFootprint;
    let grid = &room.collision;
    // 只对照守门机关切换为状态 0 后移除自身阻挡的结果。原房间仍按初始状态选点。
    let mut cleared = grid.clone();
    for &[id, x, y, z] in objects {
        if !dnf_game::passive_object::breakable::gate_keeper(id.try_into()?) {
            continue;
        }
        let mut matches = cleared
            .passive_objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.footprint.position == [x, y, z]);
        if let Some((index, _)) = matches.next() {
            ensure!(
                matches.next().is_none(),
                "守门机关与其他碰撞物重叠，无法独立复核"
            );
            cleared.passive_objects.remove(index);
        }
    }
    for &size in sizes {
        let actor = |[x, y]: [i32; 2]| CollisionFootprint {
            position: [x, y, 0],
            width: size[0],
            depth: size[1],
            team: 0,
            bounded_by_map: true,
        };
        let mut region = None;
        let mut points = Vec::new();
        let mut split = false;
        for (g, entry) in room.gates.iter().zip(doors.iter_mut()) {
            if g.destination.is_none() {
                continue;
            }
            let [l, t, w, h] = g.area();
            let center = [l + w / 2, t + h / 2];
            let foot = actor(center);
            // 与 dungeon_maps_probe 中首房的角色编号样本相同，覆盖四人和最大编号。
            let mut returns = Vec::new();
            for id in [1, 2, 3, 4, u16::MAX] {
                let point = room.spawn_at(id, size, g.area())?;
                ensure!(
                    grid.can_place_character(&actor(point), 0, &[]),
                    "返回点被阻挡"
                );
                if region.is_none() {
                    region = grid.walkable_area(actor(point));
                }
                let connected = region.as_ref().is_some_and(|area| area.contains(point));
                points.push(point);
                split |= !connected;
                returns.push(json!({"uid":id, "point":point, "inside":g.contains(point), "connected":connected}));
            }
            let obstacles = grid
                .passive_objects
                .iter()
                .filter(|o| o.blocks_character(&foot, 0))
                .map(|o| o.footprint.bounds())
                .collect::<Vec<_>>();
            let standing = grid.can_place_character(&foot, 0, &[]);
            let after_keeper = cleared.can_place_character(&foot, 0, &[]);
            let connected = region.as_ref().is_some_and(|area| area.contains(center));
            let checks = entry["standing"]
                .as_array_mut()
                .context("缺少门区检查记录")?;
            checks.push(json!({"footprint":size, "tiles":grid.can_place(&foot),
                               "center":standing, "after_keeper":after_keeper,
                               "connected":connected, "objects":obstacles,
                               "returns":returns}));
        }
        if split {
            // 只移除实际参与房间更新的同类物件，保留所有固定障碍和本次返回点。
            // 这是几何复核，物件能否按触发条件消失由相应的行为测试另行检查。
            let mut groups = BTreeMap::<_, Vec<_>>::new();
            for o in scene.objects.iter().filter(|o| o.dynamic()) {
                if let Some(body) = &o.collision {
                    groups
                        .entry(o.id)
                        .or_default()
                        .push(body.footprint.bounds());
                }
            }
            let mut candidates = Vec::new();
            for (index, bodies) in groups {
                let mut trial = grid.clone();
                for rect in bodies {
                    if let Some(i) = trial
                        .passive_objects
                        .iter()
                        .position(|o| o.footprint.bounds() == rect)
                    {
                        trial.passive_objects.swap_remove(i);
                    }
                }
                if let Some(area) = trial.walkable_area(actor(points[0]))
                    && points.iter().all(|&p| area.contains(p))
                {
                    candidates.push(index);
                }
            }
            for entry in doors.iter_mut() {
                if let Some(test) = entry["standing"].as_array_mut().and_then(|a| a.last_mut()) {
                    test["reconnect_by_id"] = json!(candidates);
                }
            }
        }
    }
    Ok(())
}

/// 生成关门和开门的同机位截图，并移除当前门的绘制附件做差，其他物件原样保留。
fn render(
    out: &Path,
    key: &str,
    assets: &mut Assets,
    font: &mut Font,
    maps: &MapCatalog,
    reg: &dnf_game::dungeon::RegisteredMap,
    mut room: Option<Room>,
    sizes: &std::collections::BTreeSet<[i32; 2]>,
) -> Result<Value> {
    let elapsed: u64 = std::env::var("ROOM_DOOR_MS")
        .unwrap_or_else(|_| "0".into())
        .parse()?;
    let mut world = if let Some(r) = room.as_mut() {
        MapScene::load_dungeon(assets, maps, r)?
    } else {
        MapScene::load(assets, reg.path.clone(), reg.map.clone(), vec![], None)?
    };
    let gates: &[PathGate] = room.as_ref().map_or(&[], |r| &r.gates);
    world.enable_mobile_view(assets)?;
    let wide = world.mobile_wide;
    let span = world.tiles.len() as i32 * TILE_WIDTH;
    let depth = world.collision_map().extension_rows() as i32 * 120;
    let base = world.objects.len() - gates.len();
    let mut cameras: BTreeMap<[i32; 2], Vec<usize>> = BTreeMap::new();
    let max = (span - VIEW_WIDTH).max(0);
    let middle = [max / 2, depth / 2];
    for cam in [[0, 0], middle, [max, depth]] {
        cameras.entry(cam).or_default();
    }
    let mut exit_data = vec![];
    for (i, g) in gates.iter().enumerate() {
        let [l, t, w, h] = g.area();
        let center = [l + w / 2, t + h / 2];
        ensure!(g.contains(center), "通道矩形中心错误");
        world.camera = middle;
        world.follow_world(center);
        cameras
            .entry(world.camera)
            .or_default()
            .push(i);
        let obj = &world.objects[base + i];
        ensure!(
            obj.id == g.object as u32 && obj.position == [g.position[0], g.position[1], 0],
            "门与地面坐标不一致"
        );
        exit_data.push(json!({"gate":g,"standing":[],"area":g.area(),"camera":world.camera,"closed":obj.animations.iter().map(|a|&a.path).collect::<Vec<_>>() }));
    }
    let opened = if let Some(r) = room.as_mut() {
        let opened = pathgates(assets, r, true)?;
        if elapsed == 0 {
            check_standing(r, &reg.map.passive_objects, &world, sizes, &mut exit_data)?;
        }
        opened
    } else {
        vec![]
    };
    let gates: &[PathGate] = room.as_ref().map_or(&[], |r| &r.gates);
    let mut alternate = opened;
    for (row, o) in exit_data.iter_mut().zip(&alternate) {
        row["opened"] = json!(o.animations.iter().map(|a| &a.path).collect::<Vec<_>>());
    }
    if std::env::var_os("ROOM_COLLISION_ONLY").is_some() {
        return Ok(json!({"span":span, "wide":wide, "doors":exit_data}));
    }
    let mut views = vec![];
    for width in [640, 844, 854, 1067] {
        mobile::configure(width, 480);
        world.mobile_wide = width != 640 && wide;
        let mut c = if width == 640 {
            Canvas::new(640, 480)?
        } else {
            Canvas::mobile()?
        };
        for (number, (&cam, targets)) in cameras.iter().enumerate() {
            if elapsed != 0
                && (width != 1067 || !targets.iter().any(|&i| gates[i].destination.is_some()))
            {
                continue;
            }
            if width != 1067 && targets.is_empty() && cam != middle {
                continue;
            }
            world.camera = cam;
            let file = format!("{key}_{width}_{number}");
            let origin = world.screen_position([0; 3], Layer::Normal);
            let at = [origin[0] + mobile::inset(), origin[1]];
            let mut data = json!({"file":file,"width":width,"camera":cam,"origin":at,"targets":targets,"center":cam==middle});
            // 排除门和场景对象，单独比较连续背景与地表，避免把门框识别为拼接线。
            if elapsed == 0 && width == 1067 && span < 1067 && cam == middle {
                let objects = std::mem::take(&mut world.objects);
                draw(&world, assets, font, &mut c, elapsed)?;
                save(
                    &out.join(format!("{file}_terrain.png")),
                    c.width,
                    c.height,
                    &c.pixels,
                )?;
                world.objects = objects;
            }
            if width == 1067 {
                draw(&world, assets, font, &mut c, elapsed)?;
                save(
                    &out.join(format!("{file}_c.png")),
                    c.width,
                    c.height,
                    &c.pixels,
                )?;
            }
            for (a, b) in world.objects[base..].iter_mut().zip(&mut alternate) {
                std::mem::swap(&mut a.animations, &mut b.animations);
            }
            draw(&world, assets, font, &mut c, elapsed)?;
            save(
                &out.join(format!("{file}.png")),
                c.width,
                c.height,
                &c.pixels,
            )?;
            let mut rows = vec![];
            for &i in targets {
                let g = &gates[i];
                let [x, y] = g.position;
                let logical = world.screen_position([x, y, 0], Layer::Normal);
                ensure!(
                    world.ground_position(logical) == [x, y]
                        && logical[1] == y + WORLD_Y_OFFSET - cam[1],
                    "投影反算失败"
                );
                let [l, t, w, h] = g.area();
                let (cx, cy) = (l + w / 2 + at[0], t + h / 2 + at[1]);
                let hit = c
                    .pointer(cx as f64, cy as f64, c.width, c.height)
                    .map(|pt| world.ground_position(pt))
                    .is_some_and(|p| g.contains(p));
                let mut bounds = [width as i32, 480, -1, -1];
                let mut count = 0;
                {
                    let old = std::mem::take(&mut world.objects[base + i].animations);
                    let pixels = c.pixels.clone();
                    draw(&world, assets, font, &mut c, elapsed)?;
                    for (k, (&a, &b)) in pixels.iter().zip(&c.pixels).enumerate() {
                        if a == b {
                            continue;
                        }
                        let (u, v) = ((k % c.width) as i32, (k / c.width) as i32);
                        bounds = [
                            bounds[0].min(u),
                            bounds[1].min(v),
                            bounds[2].max(u),
                            bounds[3].max(v),
                        ];
                        count += 1;
                    }
                    world.objects[base + i].animations = old;
                    draw(&world, assets, font, &mut c, elapsed)?;
                }
                rows.push(
                    json!({"index":i,"center":[cx,cy],"hit":hit,"bounds":bounds,"pixels":count}),
                );
            }
            data["checks"] = json!(rows);
            if width != 640 && !wide && elapsed == 0 {
                // 只在诊断图上强制尝试首尾图块，原包和白名单不变。
                world.audit_edges(assets, false)?;
                let o = world.screen_position([0; 3], Layer::Normal);
                data["trial_origin"] = json!([o[0] + mobile::inset(), o[1]]);
                draw(&world, assets, font, &mut c, elapsed)?;
                save(
                    &out.join(format!("{file}_trial.png")),
                    c.width,
                    c.height,
                    &c.pixels,
                )?;
                if width == 1067 {
                    world.audit_edges(assets, true)?;
                    draw(&world, assets, font, &mut c, elapsed)?;
                    save(
                        &out.join(format!("{file}_reflect.png")),
                        c.width,
                        c.height,
                        &c.pixels,
                    )?;
                }
                world.audit_edges(assets, false)?;
                world.enable_mobile_view(assets)?;
            }
            for (a, b) in world.objects[base..].iter_mut().zip(&mut alternate) {
                std::mem::swap(&mut a.animations, &mut b.animations);
            }
            views.push(data);
        }
    }
    Ok(
        json!({"span":span,"depth":depth,"wide":wide,"views":views,"doors":exit_data,"static_extensions":world.mobile_edges}),
    )
}

/// 全部 DGN 按 MAP 编号分片；相同贴图、通道对象及开闭组合共用一组图，保留每一个迷宫位置。
#[test]
#[ignore = "由 tools/wide_audit/rooms.py 指定独立输出目录和分片"]
fn capture() -> Result<()> {
    let out = std::path::PathBuf::from(std::env::var_os("ROOM_DIR").context("ROOM_DIR")?);
    let part: u16 = std::env::var("ROOM_PART")?.parse()?;
    let jobs: u16 = std::env::var("ROOM_JOBS")?.parse()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    if let Some(path) = std::env::var_os("ROOM_PVF") {
        assets.pvf = dnf_pvf::Archive::open(path, &Default::default())?;
    }
    for name in std::fs::read_to_string(out.join("packs.txt"))?.lines() {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    if let Some(dir) = std::env::var_os("ROOM_SOURCE") {
        assets.audit_sources(Path::new(&dir))?;
    }
    let subset = if out.join("retry.txt").exists() {
        Some(
            std::fs::read_to_string(out.join("retry.txt"))?
                .lines()
                .map(str::parse::<u16>)
                .collect::<Result<std::collections::BTreeSet<_>, _>>()?,
        )
    } else {
        None
    };
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut sizes = std::collections::BTreeSet::new();
    for job in numbered_paths(&assets.pvf.read("character/character.lst")?)?.into_keys() {
        sizes.insert(
            dnf_pvf::character::Document::for_job(&assets.pvf, job.try_into()?)?
                .1
                .width,
        );
    }
    ensure!(!sizes.is_empty(), "未读取到职业足迹");
    let mut font = Font::new(assets.font()?)?;
    let mut log = File::create(out.join(format!("{part}.jsonl")))?;
    let img = out.join("img");
    let mut seen = BTreeMap::new();
    // 未登记的历史脚本只按原始路径装入，单独报告，不为它们分配游戏地图编号。
    if let Some(list) = std::env::var_os("ROOM_PATHS") {
        for (n, path) in std::fs::read_to_string(list)?.lines().enumerate() {
            if n % usize::from(jobs) != usize::from(part) {
                continue;
            }
            let key = format!("script-{n}");
            let mut row = json!({"kind":"script","key":key,"path":path});
            assets.begin_frame();
            let result = (|| -> Result<Value> {
                let map = dnf_pvf::town::Map::parse(&assets.pvf.read(path)?)?;
                row["dungeons"] = json!(map.dungeon.dungeons);
                row["positions"] = json!(map.dungeon.pathgate_pos);
                let reg = dnf_game::dungeon::RegisteredMap {path:path.into(), map};
                render(&img, &key, &mut assets, &mut font, &maps, &reg, None, &sizes)
            })();
            match result {
                Ok(value) => row["render"] = value,
                Err(e) => row["error"] = json!(format!("{e:#}")),
            }
            assets.finish_frame();
            writeln!(log, "{row}")?;
        }
        return Ok(());
    }
    // 无迷宫格的登记地图也单独绘制。没有 DGN 相邻关系时不虚构可通行的门。
    if std::env::var_os("ROOM_STANDALONE").is_some() {
        for (&map, reg) in &maps.maps {
            if map % jobs != part || subset.as_ref().is_some_and(|keys| !keys.contains(&map)) {
                continue;
            }
            let key = format!("map-{map}-standalone");
            let mut row = json!({"map":map,"kind":"standalone","key":key,"path":reg.path,
                "dungeons":reg.map.dungeon.dungeons,"positions":reg.map.dungeon.pathgate_pos});
            assets.begin_frame();
            match render(&img, &key, &mut assets, &mut font, &maps, &maps.maps[&map], None, &sizes) {
                Ok(result) => row["render"] = result,
                Err(e) => row["error"] = json!(format!("{e:#}")),
            }
            assets.finish_frame();
            writeln!(log, "{row}")?;
        }
        return Ok(());
    }
    for id in numbered_paths(&assets.pvf.read("dungeon/dungeon.lst")?)?.into_keys() {
        let d: u16 = id.try_into()?;
        let script = DungeonScript::load(&assets.pvf, id)?;
        let war = maps.war_map(d, &script)?;
        let mut standalone = script
            .tower_maps
            .iter()
            .map(|&[_, m]| (m, "tower"))
            .collect::<Vec<_>>();
        if let Some(w) = war {
            standalone.push((w.into(), "war"));
        }
        if !standalone.is_empty() {
            for (level, (index, kind)) in standalone.into_iter().enumerate() {
                let map = u16::try_from(index)?;
                if map % jobs != part || subset.as_ref().is_some_and(|keys| !keys.contains(&map)) {
                    continue;
                }
                let key = format!("{d}-{map}-{kind}");
                let mut row = json!({"d":d,"map":map,"kind":kind,"floor":level+1,"key":key,"path":maps.maps[&map].path});
                if !seen.contains_key(&key) {
                    assets.begin_frame();
                    match render(&img, &key, &mut assets, &mut font, &maps, &maps.maps[&map], None, &sizes) {
                        Ok(value) => row["render"] = value,
                        Err(e) => row["error"] = json!(format!("{e:#}")),
                    }
                    assets.finish_frame();
                    seen.insert(key, true);
                }
                writeln!(log, "{row}")?;
            }
            continue;
        }
        for (i, maze) in script.mazes.iter().enumerate() {
            for &boss in &maze.boss_map {
                let info = DungeonInfo {
                    dungeon_index: d,
                    dungeon_difficulty: 0,
                    maze_index: i.try_into()?,
                    boss_position: boss.map(|v| v.max(0) as u8),
                    seal_door_position: [0; 2],
                };
                // 使用和实际进图相同的建图结果，失败时保留原始诊断，不合成首领指定表。
                let mut layout = match maps.layout(&script, info) {
                    Ok(layout) => layout,
                    Err(e) => {
                        if part == 0 {
                            writeln!(
                                log,
                                "{}",
                                json!({"d":d,"maze":i,"boss":boss,"error":format!("{e:#}")})
                            )?;
                        }
                        continue;
                    }
                };
                for slot in 0..layout.rooms.len() {
                    let pos = layout.rooms[slot].position;
                    let mut cases = layout.rooms[slot]
                        .maps
                        .iter()
                        .map(|&m| (m, "normal", None))
                        .collect::<Vec<_>>();
                    cases.extend(
                        layout
                            .quest_rooms
                            .iter()
                            .filter(|q| q.position == pos)
                            .map(|q| (q.map, "quest", Some(q.quest))),
                    );
                    if let Some((p, m)) = script.seal(i)
                        && p == pos
                        && pos != layout.info.boss_position
                        && !layout.starts.iter().any(|v| v.0 == p)
                    {
                        // 只对本次测试布局替换封印格，不改变原始目录及正式迷宫。
                        layout.rooms[slot].maps.push(m);
                        cases.push((m, "seal", None));
                    }
                    for (map, kind, q) in cases {
                        if map % jobs != part
                            || subset.as_ref().is_some_and(|keys| !keys.contains(&map))
                        {
                            continue;
                        }
                        let mut row = json!({"d":d,"maze":i,"boss":boss,"pos":pos,"map":map,"kind":kind,"quest":q,
                            "exits":layout.rooms[slot].exits,"quest_maze":maze.quest_connection.is_some(),"path":maps.maps[&map].path});
                        let start = StartMap {
                            position: pos,
                            map_random_seed: 0,
                            dungeon_flags: 0,
                            info: MapInfo::Create(MapCreateInfo {
                                map_index: map,
                                monsters: vec![],
                                items: vec![],
                                hell_enabled: u8::from(kind == "seal"),
                            }),
                        };
                        let room = match layout.room(&assets.pvf, &maps, &script, start) {
                            Ok(r) => r,
                            Err(e) => {
                                row["error"] = json!(format!("{e:#}"));
                                writeln!(log, "{row}")?;
                                continue;
                            }
                        };
                        let mut key = format!("{d}-{map}");
                        for gate in &room.gates {
                            key.push_str(&format!(
                                "-{}{}{}",
                                gate.direction as u8,
                                if gate.destination.is_some() { "g" } else { "w" },
                                gate.object
                            ));
                        }
                        row["key"] = json!(key);
                        row["gates"] = json!(room.gates);
                        if !seen.contains_key(&key) {
                            assets.begin_frame();
                            match render(
                                &img,
                                &key,
                                &mut assets,
                                &mut font,
                                &maps,
                                &maps.maps[&map],
                                Some(room),
                                &sizes,
                            ) {
                                Ok(v) => row["render"] = v,
                                Err(e) => row["error"] = json!(format!("{e:#}")),
                            }
                            assets.finish_frame();
                            seen.insert(key, true);
                        }
                        writeln!(log, "{row}")?;
                    }
                }
            }
        }
    }
    eprintln!("分片 {part} 已输出 {} 种地图和通道组合", seen.len());
    Ok(())
}
