//! 使用实际 MAP 的最上层雾气，逐像素检查相机移动和 ANI 插值后的平铺。
use super::*;
use crate::canvas::{Canvas, SpriteStyle};
use std::path::Path;

/// 复用城镇、普通地图和决斗场已挂载的资源。
fn map_assets() -> Result<Assets> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for bundle in [
        "town",
        "town-object",
        "town-area",
        "dungeon",
        "dungeon-maps",
        "dungeon-breakable",
        "dungeon-mechanism",
        "dungeon-pvp",
        "dungeon-pvp-objects",
    ] {
        assets.mount(&format!("{bundle}-resources.json"))?;
    }
    Ok(assets)
}

/// 对照图先关闭雾层，再用同一时刻的原图按完整周期覆盖整幅地图。
#[test]
fn scrolling_background_pixels() -> Result<()> {
    let mut assets = map_assets()?;
    let mut font = Font::new(assets.font()?)?;
    let mut actual = Canvas::new(640, 480)?;
    let mut expected = Canvas::new(640, 480)?;
    for (area, name) in [
        ("sunderland", "pvpmap_swamp"),
        ("sunderland", "s601"),
        ("sunderland", "pvpmap_swamp2"),
        ("astraythief", "e6202"),
        ("ricuceiling", "(2,1)ricu"),
    ] {
        let path = format!("map/{area}/{name}.map");
        let map = Map::parse(&assets.pvf.read(&path)?)?;
        let (index, fog) = map
            .background_animations
            .iter()
            .enumerate()
            .find(|(_, bg)| bg.layer == Layer::Close && !bg.below)
            .context("missing upper fog")?;
        let ani = resolve(&path, &fog.path)?;
        let clip = assets.animation(&ani)?;
        let (image, number) = clip.frames[0].image.as_ref().unwrap();
        let sprite = assets.sprite(image, *number)?;
        assert_eq!(sprite.canvas[0], VIEW_WIDTH);
        let mut world = MapScene::load(&mut assets, path, map, vec![], None)?;
        let mut scene = world.scene(&mut assets)?;
        let mut previous = 0;
        for (ms, camera) in [
            (0, 0),
            (10_500, 0),
            (10_500, 517),
            (20_000, 517),
            (39_999, 0),
            (40_000, 0),
            (45_000, 704),
        ] {
            if world.camera[0] != camera {
                world.camera[0] = camera;
                let mut next = world.scene(&mut assets)?;
                next.inherit_animations(&scene)?;
                scene = next;
            }
            scene.advance(ms - previous);
            previous = ms;
            actual.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut actual)?;
            actual.finish_frame();
            if let Some(dir) = std::env::var_os("DNF_BACKGROUND_DIR") {
                actual.save(&Path::new(&dir).join(format!("{name}-{ms}-{camera}.png")))?;
            }
            let id = scene.find(&format!("map-background-{index}"))?;
            scene.set_visible(id, false)?;
            scene.render(&mut assets, &mut font, &mut expected)?;
            scene.set_visible(id, true)?;
            // 四种雾层每 40 秒向左走完一个画布，近景滚动率由 MAP 声明。
            let mut reference = crate::animation::Player::new(clip.clone());
            reference.advance(ms);
            let frame = reference.visual();
            let shift =
                (camera * world.map.scroll[2] / 100 - frame.position[0]).rem_euclid(VIEW_WIDTH);
            for x in [-shift, VIEW_WIDTH - shift] {
                expected.sprite_styled(
                    &sprite,
                    [x, frame.position[1]],
                    SpriteStyle {
                        rgba: frame.rgba,
                        ..Default::default()
                    },
                );
            }
            if let Some(i) = actual
                .pixels
                .iter()
                .zip(&expected.pixels)
                .position(|(a, b)| a != b)
            {
                anyhow::bail!(
                    "{name} t={ms} camera={camera} mismatch at {},{}",
                    i % 640,
                    i / 640
                );
            }
        }
    }
    Ok(())
}

/// 同组相邻云层的位置来自实际 MAP。对照图取相同 ANI、相同首尾坐标的完整声明。
#[test]
fn cloud_strip_pixels() -> Result<()> {
    let mut assets = map_assets()?;
    let mut font = Font::new(assets.font()?)?;
    let mut actual = Canvas::new(640, 480)?;
    let mut expected = Canvas::new(640, 480)?;
    let mut mismatches = Vec::new();
    for (file, reference, cloud, camera) in [
        (
            "golemtower/(2,1)2008",
            "golemtower/(4,1)2015",
            "scloud.ani",
            0,
        ),
        ("sepa/n2012", "sepa/b2201", "dcloud.ani", 704),
        ("sepa/hell_sepalow", "sepa/b2201", "dcloud.ani", 704),
        ("sepa/n2211", "sepa/b2201", "dcloud.ani", 1152),
    ] {
        let path = format!("map/{file}.map");
        let mut map = Map::parse(&assets.pvf.read(&path)?)?;
        // 未登记的旧地图没有随项目打包前景物件，只比较原远景、中景和云层。
        if file.starts_with("sepa/") {
            map.animations
                .retain(|a| a.path.to_lowercase().ends_with("cloud.ani"));
            map.tiles.clear();
            map.extended_tiles.clear();
            map.passive_objects.clear();
        }
        let other = Map::parse(&assets.pvf.read(&format!("map/{reference}.map"))?)?;
        let mut corrected = map.clone();
        let positions = |map: &Map| {
            let mut row: Vec<_> = map
                .animations
                .iter()
                .enumerate()
                .filter(|(_, a)| a.path.to_lowercase().ends_with(cloud))
                .map(|(i, a)| (a.position, i))
                .collect();
            row.sort();
            row
        };
        let row = positions(&map);
        let template = positions(&other);
        assert_eq!(row.len(), template.len());
        assert_ne!(
            row.iter().map(|v| v.0).collect::<Vec<_>>(),
            template.iter().map(|v| v.0).collect::<Vec<_>>()
        );
        for ((_, index), (position, _)) in row.into_iter().zip(template) {
            corrected.animations[index].position = position;
        }
        let mut world = MapScene::load(&mut assets, path.clone(), map, vec![], None)?;
        let mut control = MapScene::load(&mut assets, path, corrected, vec![], None)?;
        world.camera[0] = camera;
        control.camera[0] = camera;
        let mut scene = world.scene(&mut assets)?;
        let mut baseline = control.scene(&mut assets)?;
        for delta in [0, 13_000, 13_000, 26_643, 1, 1_356] {
            scene.advance(delta);
            baseline.advance(delta);
            actual.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut actual)?;
            actual.finish_frame();
            baseline.render(&mut assets, &mut font, &mut expected)?;
            let ms = scene.elapsed_ms();
            if let Some(dir) = std::env::var_os("DNF_CLOUD_DIR") {
                let name = file.replace('/', "-");
                actual.save(&Path::new(&dir).join(format!("{name}-{ms}.png")))?;
                expected.save(&Path::new(&dir).join(format!("{name}-{ms}-ref.png")))?;
            }
            let diff = actual
                .pixels
                .iter()
                .zip(&expected.pixels)
                .filter(|(a, b)| a != b)
                .count();
            if diff != 0 {
                mismatches.push((file, ms, diff));
            }
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");
    Ok(())
}

/// Python 从本机来源包选取每份背景用到的 IMG，连同 MAP 分层清单一起传入。
#[test]
#[ignore = "由 tests/test_map_background.py 提供原始背景资源和声明"]
fn all_background_layers() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let manifest = std::env::var("DNF_BACKGROUND_MANIFEST")?;
    let mut assets = Assets::open(&root)?;
    assets.mount(&manifest)?;
    let mut font = Font::new(assets.font()?)?;
    let mut actual = Canvas::new(640, 480)?;
    let mut expected = Canvas::new(640, 480)?;
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(&manifest))?)?;
    let cases: Vec<(String, String, String, bool, i32)> =
        serde_json::from_value(data["layers"].clone())?;
    let mut samples = 0;
    for (owner, path, layer, below, rate) in cases {
        let mut map = Map::parse(&assets.pvf.read(&owner)?).with_context(|| owner.clone())?;
        let layer = Layer::parse(&layer)?;
        map.background_animations.retain(|bg| {
            bg.layer == layer
                && bg.below == below
                && resolve(&owner, &bg.path).as_ref().ok() == Some(&path)
        });
        assert!(!map.background_animations.is_empty(), "{owner}: {path}");
        map.background_animations.truncate(1);
        map.animations.clear();
        map.tiles.clear();
        map.extended_tiles.clear();
        map.passive_objects.clear();
        let mut world = MapScene::load(&mut assets, owner, map, vec![], None)?;
        let clip = assets.animation(&path)?;
        let (image, number) = clip.frames[0].image.as_ref().unwrap();
        let sprite = assets.sprite(image, *number)?;
        let width = sprite.canvas[0];
        let duration: u64 = clip.frames.iter().map(|f| f.delay).sum();
        let crossing = width * 100 / rate.max(1);
        let mut scene = world.scene(&mut assets)?;
        let mut previous = 0;
        // 每层都检查原点和滚动跨列，动态层另取插值、循环前后。
        let mut times = vec![(0, 0), (0, crossing - 1), (0, crossing + 1)];
        if clip.frames.len() > 1 {
            times.extend([
                (clip.frames[0].delay / 2, 0),
                (duration - 1, crossing / 2),
                (duration, crossing / 2),
                (duration + 1, 0),
            ]);
        }
        for (ms, camera) in times {
            if camera != world.camera[0] {
                world.camera[0] = camera;
                let mut next = world.scene(&mut assets)?;
                next.inherit_animations(&scene)?;
                scene = next;
            }
            scene.advance(ms - previous);
            previous = ms;
            actual.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut actual)?;
            actual.finish_frame();
            let mut player = crate::animation::Player::new(clip.clone());
            player.advance(ms);
            let frame = player.visual();
            assert_eq!(frame.image, clip.frames[0].image);
            // 从循环内首个可见像素反推各列起点，独立于控件数及逐列裁剪逻辑。
            let offset = (frame.position[0] as f32 * frame.scale[0]) as i32;
            let shift = (camera * rate / 100 - offset).rem_euclid(width);
            expected.clear(0x27232b);
            for left in (-shift..VIEW_WIDTH).step_by(width as usize) {
                expected.sprite_anchored(
                    &sprite,
                    [left - offset, 0],
                    frame.position,
                    SpriteStyle {
                        rgba: frame.rgba,
                        scale: frame.scale,
                        effect: frame.effect,
                        effect_rgb: frame.effect_rgb,
                        ..Default::default()
                    },
                );
            }
            ensure!(
                actual.pixels == expected.pixels,
                "{path} camera={camera} ms={ms}"
            );
            samples += 1;
        }
    }
    println!("background frames: {samples}");
    Ok(())
}

/// 镜头到扩展图块底部时，底部露出的山体应与同一张原图的对应像素一致。
#[test]
fn extended_background_pixels() -> Result<()> {
    let mut assets = map_assets()?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    let mut expected = Canvas::new(640, 480)?;
    let path = "map/charnakridge/5610.map";
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let clip = assets.animation("map/charnakridge/animation/far00.ani")?;
    let (image, n) = clip.frames[0].image.as_ref().unwrap();
    let sprite = assets.sprite(image, *n)?;
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let y = world.collision_map.extension_rows() as i32 * 120;
    for x in [0, 100, 704] {
        world.camera = [x, y];
        let mut scene = world.scene(&mut assets)?;
        canvas.begin_frame();
        scene.render(&mut assets, &mut font, &mut canvas)?;
        canvas.finish_frame();
        if let Some(dir) = std::env::var_os("DNF_CLOUD_DIR") {
            canvas.save(&Path::new(&dir).join(format!("ridge-{x}-{y}.png")))?;
        }
        // 从中间声明的锚点回推首列，以实际远景比例移动。
        let origin = world.screen_position([721, 779, 0], Layer::Distantback);
        expected.clear(0x27232b);
        for left in [origin[0] - sprite.canvas[0], origin[0]] {
            expected.sprite(&sprite, left, origin[1]);
        }
        let bottom = (480 - 120) * 640;
        ensure!(
            canvas.pixels[bottom..] == expected.pixels[bottom..],
            "ridge camera={x}"
        );
    }
    Ok(())
}

/// 对照原逐列遍历，在列边界、首尾和扩展行检查控件顺序及原图位置。
#[test]
fn visible_tile_columns() -> Result<()> {
    let mut assets = map_assets()?;
    let path = "map/charnakridge/5610.map";
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let width = world.tiles.len() as i32 * TILE_WIDTH;
    assert!(world.collision_map.extension_rows() > 0);
    for x in [-1, 0, 32, 33, 223, 224, 225, width - VIEW_WIDTH, width] {
        world.camera = [x, 73];
        let scene = world.scene(&mut assets)?;
        let mut expected = Vec::new();
        for (column, tile) in world.tiles.iter().enumerate() {
            let left = column as i32 * TILE_WIDTH - x;
            if left + TILE_WIDTH <= 0 || left >= VIEW_WIDTH {
                continue;
            }
            let mut append = |tile: &Tile, top: i32, name: String| {
                for (i, (path, frame)) in tile.images.iter().enumerate() {
                    if !path.is_empty() {
                        expected.push((format!("{name}-{i}"), [left, top - 73], path.clone(), *frame));
                    }
                }
            };
            append(tile, 0, format!("map-tile-{column}"));
            for row in 0..world.collision_map.extension_rows() {
                append(
                    &world.extended_tiles[row * world.tiles.len() + column],
                    WORLD_Y_OFFSET + world.collision_map.base_rows() as i32 * 12 + row as i32 * 120,
                    format!("map-extended-{row}-{column}"),
                );
            }
        }
        let actual = scene.tile_controls.clone().map(|i| {
            let Parameters::Image(image) = &scene.specs[i] else { unreachable!() };
            (scene.document().controls[i].name.clone(), scene.states[i].position,
                image.sprite.path.clone(), image.sprite.frame)
        }).collect::<Vec<_>>();
        assert_eq!(expected, actual, "camera={x}");
    }
    Ok(())
}
