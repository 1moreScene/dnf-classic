use super::*;
use crate::{assets::Assets, canvas::Canvas, font::Font};
use anyhow::{Result, ensure};
use dnf_pvf::town::{Layer, Map};
use std::path::Path;

/// 物理像素、负坐标、左右裁剪和 UI 中心都走窗口使用的实际代码。
#[test]
fn viewport_and_clip() -> Result<()> {
    configure(20, 9);
    let mut c = Canvas::mobile()?;
    for [w, h] in [[2400, 1080], [2800, 1260], [1600, 720]] {
        assert_eq!(c.viewport(w, h), Some([0, 0, w, h]));
        assert_eq!(
            c.pointer(w as f64 / 2., h as f64 / 2., w, h),
            Some([320, 240])
        );
        assert_eq!(c.pointer(0., 0., w, h), None);
    }
    c.begin_frame();
    c.clear(0);
    c.clip(Some([-213, 0, 10, 12]));
    c.rect(-230, 0, 1200, 480, [255, 0, 0, 255]);
    c.clip(None);
    c.rect(853, 0, 1, 1, [0, 255, 0, 255]);
    c.mask_mobile_edges(true);
    c.finish_frame();
    assert_eq!(c.pixels[0], 0xff0000);
    assert_eq!(c.pixels[10], 0);
    assert_eq!(c.pixels[1066], 0x00ff00);
    assert_eq!(c.pointer(0., 0., 2400, 1080), Some([-213, 0]));
    assert_eq!(c.pointer(2399., 1079., 2400, 1080), Some([853, 479]));
    assert_eq!(c.pointer(0., 0., 1920, 1080), None);
    assert_eq!(
        Canvas::desktop()?.viewport(2400, 1080),
        Some([239, 0, 1921, 1080])
    );
    Ok(())
}

/// 使用实际入口页面、私人房间和桥面，验证桌面、iPhone 16 Pro Max 和最宽画幅的右缘按钮。
#[test]
fn mobile_pages() -> Result<()> {
    use crate::characters::{CharacterFlow, Page};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "town",
        "town-area",
        "town-object",
        "game-ui",
        "ui",
        "account",
        "channel",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let mut flow = CharacterFlow::new(&mut assets, &mut font, None)?;
    flow.state.channel = Some(dnf_protocol::channel::ChannelInfo {
        name: "洛兰".into(),
        number: 1,
        group: 0,
    });
    let dir = std::env::var_os("DNF_WIDE_CASES").map(std::path::PathBuf::from);
    for (w, h, expected) in [(1200, 675, 854), (2868, 1320, 1043), (2400, 1080, 1067)] {
        assert_eq!(configure(w, h), expected);
        let (w, h) = (w as usize, h as usize);
        let mut c = Canvas::mobile()?;
        assert_eq!(c.viewport(w, h), Some([0, 0, w, h]));
        for page in [
            Page::Login,
            Page::Register,
            Page::Select,
            Page::Create,
            Page::Channel,
        ] {
            assets.begin_frame();
            flow.state.page = page;
            let mut scene = flow.rebuild(&mut assets, &mut font)?;
            assert!(scene.mobile_wide);
            c.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut c)?;
            c.finish_frame();
            for x in [0, c.width - 1] {
                let edge = c.pixels.chunks_exact(c.width).map(|row| row[x]);
                assert!(edge.clone().any(|p| p != c.pixels[x]), "画面侧边未覆盖");
            }
            if let Some(dir) = &dir {
                c.save(&dir.join(format!("{page:?}-{expected}.png")))?;
            }
            assets.finish_frame();
        }
        for name in [
            "gate_hendon",
            "d_hendon",
            "hendon2north",
            "sky_westcoast",
            "sky_westcoast2",
            "hendon_ura",
            "d_stormpass",
            "d_stormpass2",
        ] {
            assets.begin_frame();
            let area = if name.starts_with("d_stormpass") {
                "stormpass"
            } else {
                "hendonmyre"
            };
            let path = format!("map/{area}/{name}.map");
            let map = Map::parse(&assets.pvf.read(&path)?)?;
            let mut world = MapScene::load(&mut assets, path, map, vec![], None)?;
            world.enable_mobile_town(&mut assets)?;
            assert!(world.mobile_wide);
            let mut scene = world.scene(&mut assets)?;
            flow.test_mobile_title(&mut scene, &mut assets, &mut font)?;
            c.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut c)?;
            c.finish_frame();
            for x in [0, c.width - 1] {
                let edge = c.pixels.chunks_exact(c.width).map(|row| row[x]);
                assert!(edge.clone().any(|p| p != c.pixels[x]), "画面侧边未覆盖");
            }
            if let Some(dir) = &dir {
                c.save(&dir.join(format!("{name}-{expected}.png")))?;
            }
            let id = scene.find("claim:open")?;
            let [x, y] = scene.state(id)?.position;
            let shift = expected - VIEW_WIDTH - inset();
            assert_eq!(
                scene.state(scene.find("channel-orb")?)?.position[0],
                600 + shift
            );
            let point = c.pointer(
                (x + inset() + 8) as f64 * w as f64 / expected as f64,
                (y + 8) as f64 * h as f64 / HEIGHT as f64,
                w,
                h,
            );
            scene.pointer_move(Some([x + 8 - shift, y + 8]), &mut font)?;
            assert_ne!(scene.hit(), Some((id.index(), 0)));
            // 上一处悬停仍在旧位置，首个触摸事件必须直接命中移动后的控件。
            use crate::window::TouchPhase;
            let mut finger = None;
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                assert!(crate::touch_pad::pointer(&mut finger, &mut scene, &mut font, 1, phase, point)?);
                assert_eq!(scene.hit(), Some((id.index(), 0)));
            }
            let report = scene.render(&mut assets, &mut font, &mut c)?;
            assert!(scene.pointer.is_none());
            assert!(report.cursor.is_none_or(|cursor| !cursor.visible));
            assets.finish_frame();
        }
    }
    Ok(())
}

/// 复用真实副本入口核对两种地图和战斗评分。
#[test]
fn dungeon_hud() -> Result<()> {
    crate::dungeon::minimap::mobile_hud()
}

/// 后画图片的透明留白跨过半行文字时，物理字形与未叠图时逐像素相同。
#[test]
fn text_transparent_overlap() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    configure(1988, 1130);
    let mut c = Canvas::mobile()?;
    let mut pixels = vec![[0; 4]; 64 * 36];
    pixels[32 * 64..].fill([200, 125, 70, 255]);
    let sprite = crate::assets::Sprite {
        width: 64,
        height: 36,
        trim: [0; 2],
        canvas: [64, 36],
        pixels: std::sync::Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut render = |overlap| -> Result<_> {
        c.begin_frame();
        c.begin_text(1988, 1130);
        c.clear(0x986337);
        font.draw(
            &mut c,
            "Lv.60 剑圣    修理商德利拉",
            12,
            10,
            dnf_pvf::ui::TextStyle {
                string_id: 0,
                width: 300,
                alignment: 0,
                bold: false,
                outline: true,
                line_limit: 1,
                rgba: [255; 4],
            },
        )?;
        if overlap {
            c.sprite(&sprite, 45, 0);
        }
        c.finish_text();
        c.finish_frame();
        if overlap && let Some(folder) = std::env::var_os("DNF_WIDE_CASES") {
            c.save_physical(&Path::new(&folder).join("text-overlap.png"))?;
        }
        Ok(c.text_pixels().to_vec())
    };
    let clean = render(false)?;
    assert!(clean.iter().any(|&p| p != 0));
    assert!(clean == render(true)?, "透明留白导致一部分字形退出物理文字层");
    Ok(())
}

/// 对比同一文字连续提交、移动、窗口覆盖、再显示和改变视口时的合成结果。
#[test]
fn text_cache() -> Result<()> {
    configure(20, 9);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut c = Canvas::mobile()?;
    let mut render = |x, covered, w, h| -> Result<_> {
        c.begin_frame();
        c.begin_text(w, h);
        c.clear(0);
        font.draw(
            &mut c,
            "洛兰",
            x,
            20,
            dnf_pvf::ui::TextStyle {
                string_id: 0,
                width: 100,
                alignment: 0,
                bold: false,
                outline: true,
                line_limit: 1,
                rgba: [255; 4],
            },
        )?;
        if covered {
            c.rect(0, 0, 200, 100, [1, 2, 3, 255]);
        }
        c.finish_text();
        c.finish_frame();
        Ok((c.text_revision(), c.text_pixels().to_vec()))
    };
    let a = render(12, false, 2400, 1080)?;
    assert!(a.1.iter().any(|&v| v != 0));
    assert_eq!(a, render(12, false, 2400, 1080)?);
    assert_ne!(a.1, render(14, false, 2400, 1080)?.1);
    assert!(render(12, true, 2400, 1080)?.1.iter().all(|&v| v == 0));
    assert_eq!(a.1, render(12, false, 2400, 1080)?.1);
    assert_ne!(a.1, render(12, false, 2800, 1260)?.1);
    Ok(())
}

/// 遍历原版城镇登记表，包括共用地图的不同区域，检查两种端点宽度。
#[test]
fn town_areas() -> Result<()> {
    use dnf_pvf::town::Town;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "town",
        "town-area",
        "town-object",
        "town-player",
        "ui",
        "game-ui",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let ids = dnf_pvf::appearance::numbered_paths(&assets.pvf.read("town/town.lst")?)?;
    let mut font = Font::new(assets.font()?)?;
    let mut count = 0;
    let dir = std::env::var_os("DNF_WIDE_CASES").map(std::path::PathBuf::from);
    for &id in ids.keys() {
        let town = Town::load(&assets.pvf, id.try_into()?)?;
        for area in &town.areas {
            assets.begin_frame();
            let (path, map) = Map::load(&assets.pvf, area)?;
            let mut world = MapScene::load(&mut assets, path.clone(), map, vec![], None)?;
            world.enable_mobile_town(&mut assets)?;
            ensure!(world.mobile_wide, "城镇未启用宽屏 {path}");
            {
                for (w, h) in [(16, 9), (2560, 1456), (2400, 1080)] {
                    let width = configure(w, h);
                    let mut c = Canvas::mobile()?;
                    let mut scene = world.scene(&mut assets)?;
                    c.begin_frame();
                    scene.render_frame(&mut assets, &mut font, &mut c)?;
                    c.finish_frame();
                    if let Some(folder) = &dir {
                        let name = Path::new(&path).file_stem().unwrap().to_string_lossy();
                        c.save(&folder.join(format!("town-{name}-{width}.png")))?;
                    }
                    for x in 0..c.width {
                        ensure!(
                            !c.pixels
                                .chunks_exact(c.width)
                                .take(HEIGHT as usize / 2)
                                .all(|row| row[x] == 0x27232b),
                            "城镇背景缺列 {path} x={x}"
                        );
                        ensure!(
                            c.pixels
                                .chunks_exact(c.width)
                                .any(|row| row[x] != c.pixels[x]),
                            "未绘制城镇边界 {path} {x}"
                        );
                    }
                }
            }
            count += 1;
            assets.finish_frame();
        }
    }
    eprintln!("mobile town areas {count}");
    Ok(())
}

/// 两幅宽屏使用相同的世界投影，逐行核对补列前后原地图范围内的全部像素。
#[test]
fn map_pixels() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let dir = std::env::var_os("DNF_WIDE_CASES").map(std::path::PathBuf::from);
    let packs = if let Some(folder) = &dir {
        std::fs::read_to_string(folder.join("packs.txt"))?
    } else {
        "town\ntown-area\ntown-object\ndungeon\ndungeon-maps\ndungeon-entry\ndungeon-breakable\ndungeon-mechanism".into()
    };
    for name in packs.lines() {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    configure(20, 9);
    let mut plain = Canvas::mobile()?;
    let mut wide = Canvas::mobile()?;
    let gpu = std::env::var_os("DNF_WIDE_GPU").is_some();
    let mut wide_read = gpu.then(|| wide.map_readback()).transpose()?;
    let mut base_read = gpu.then(|| plain.map_readback()).transpose()?;
    let cases = if let Some(folder) = &dir {
        std::fs::read_to_string(folder.join("cases.txt"))?
    } else {
        "1\tmap/mirkwooddeep/409.map\n1\tmap/draconiantower/(2,0)d1601.map\n1\tmap/sunderland/s601.map".to_owned()
    };
    let mut counts = [0usize; 3];
    for line in cases.lines() {
        let (allowed, path) = line.split_once('\t').unwrap();
        assets.begin_frame();
        let map = Map::parse(&assets.pvf.read(path)?)?;
        let mut world = MapScene::load(&mut assets, path.to_owned(), map, vec![], None)?;
        let width = world.tiles.len() as i32 * TILE_WIDTH;
        let focus = matches!(
            path,
            "map/mirkwooddeep/409.map"
                | "map/draconiantower/(2,0)d1601.map"
                | "map/sunderland/s601.map"
                | "map/genteastgate/06normal(2,2).map"
                | "map/outergent/06normal1(1,0).map"
                | "map/outergent/02easy1(1,2).map"
                | "map/outergent/03easy1(3,2).map"
                | "map/outergent/10hard(0,1).map"
        );
        let mut views = vec![(0, 0)];
        if focus {
            views.extend([
                ((width - VIEW_WIDTH) / 2, 10500),
                (width - VIEW_WIDTH, 39999),
            ]);
        }
        for (x, ms) in views {
            world.camera = [x, 0];
            let logical = world.logical_position([330, 220, 0], Layer::Normal);
            world.enable_mobile_view(&mut assets)?;
            assert_eq!(
                world.logical_position([330, 220, 0], Layer::Normal),
                logical
            );
            ensure!(world.mobile_wide == (allowed == "1"), "宽屏选择 {path}");
            if width >= WIDTH {
                ensure!(world.mobile_edges.is_empty(), "原图足宽时不应再补列 {path}");
            }
            let enabled = world.mobile_wide;
            let cam = if enabled { world.mobile_camera_x() } else { x };
            for point in [[0, 0], [width / 2, 233], [width - 1, 300]] {
                let pos = world.screen_position([point[0], point[1], 0], Layer::Normal);
                assert_eq!(world.ground_position(pos), point);
            }
            // 保留同一宽屏相机和背景滚动，仅移除补列、边缘减光。
            let mut original = world.scene(&mut assets)?;
            original.mobile_edges.clear();
            world.install_reference_backing(&mut original);
            original.advance(ms);
            plain.begin_frame();
            if gpu {
                plain.gpu_recording = true;
            }
            if std::env::var_os("DNF_WIDE_TRACE").is_some() {
                eprintln!("{} {path} {ms}", plain.width);
            }
            original.render_frame(&mut assets, &mut font, &mut plain)?;
            if let Some(draw) = &mut base_read {
                draw(&mut plain)?;
            } else {
                plain.finish_frame();
            }
            let mut scene = world.scene(&mut assets)?;
            scene.advance(ms);
            wide.begin_frame();
            if gpu {
                wide.gpu_recording = true;
            }
            if std::env::var_os("DNF_WIDE_TRACE").is_some() {
                eprintln!("wide {path} {ms}");
            }
            scene.render_frame(&mut assets, &mut font, &mut wide)?;
            if let Some(draw) = &mut wide_read {
                draw(&mut wide)?;
            } else {
                wide.finish_frame();
            }
            assert_eq!(world.camera, [x, 0]);
            let (start, end) = if enabled {
                (0, (width - cam).min(WIDTH) as usize)
            } else {
                (inset() as usize, (inset() + VIEW_WIDTH) as usize)
            };
            // 以墙面原锚点为界。第一列实际起于世界 x=1 时，补列还覆盖 x=0 的背景缝。
            let mut skip = if enabled { (-cam).max(0) as usize } else { 0 };
            if enabled && cam < 0 {
                for (&i, offsets) in &world.mobile_edges {
                    if offsets.contains(&-TILE_WIDTH) {
                        let a = &world.map_visuals[i];
                        let clip = assets.animation(&a.path)?;
                        let f = &clip.frames[0];
                        let (p, k) = f.image.as_ref().unwrap();
                        let left =
                            a.position[0] + f.position[0] + assets.sprite(p, *k)?.trim[0];
                        if !(-TILE_WIDTH..=1).contains(&left){continue;}
                        skip = skip.max((left - cam).max(0) as usize);
                    }
                }
            }
            for (y, (row, old)) in wide
                .pixels
                .chunks_exact(WIDTH as usize)
                .zip(plain.pixels.chunks_exact(plain.width))
                .enumerate()
            {
                if let Some(i) = row[start + skip..end]
                    .iter()
                    .zip(&old[start + skip..end])
                    .position(|(a, b)| a != b)
                {
                    anyhow::bail!("像素差异 {path} x={} y={y} cam={cam} ms={ms}", i + skip);
                }
                if !enabled {
                    assert!(
                        row[..start]
                            .iter()
                            .chain(&row[end..])
                            .all(|p| *p == 0x101010)
                    );
                }
            }
            if focus && let Some(folder) = &dir {
                let name = Path::new(path).file_stem().unwrap().to_string_lossy();
                wide.save(&folder.join(format!("{name}-{ms}.png")))?;
            }
            if ms == 0 {
                counts[if !enabled {
                    0
                } else if width < WIDTH {
                    1
                } else {
                    2
                }] += 1;
            }
        }
        assets.finish_frame();
    }
    eprintln!("mobile maps {counts:?}");
    Ok(())
}
