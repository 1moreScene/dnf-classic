//! 按 TWN 与 DGN 登记表逐幅核对区域插图。只在离屏测试中直达特殊副本，不修改入场条件。
use super::{Assets, DungeonEntry, DungeonScene, Scene, benchmark_room, meteor_test};
use crate::{
    canvas::Canvas,
    font::Font,
    town::{TownScene, mobile},
    worldmap::Selection,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    dungeon::{SelectDungeon, TUTORIAL},
    town::AreaState,
};
use dnf_pvf::{
    appearance::numbered_paths,
    town::{Map, Town, dungeon::DungeonScript},
    ui::Document,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

// 17 张补画的共同透明区为 [324,740)，换算到旧画布 x = 24 + (324 - 214)。
const RIM: usize = 24;
const ORIGINAL: std::ops::Range<usize> = 134..550;
const WIDTHS: [u32; 4] = [640, 1067, 854, 844];

/// 基准画面使用旧画布。宽屏按正式窗口的原点平移和保留绘制回放。
fn surface(width: u32) -> Result<Canvas> {
    mobile::configure(width, 480);
    if width == 640 {
        Canvas::new(640, 480)
    } else {
        Canvas::mobile()
    }
}

/// 完整画幅与 640 原图逐行比对。单色竖条会暴露遮边、漏列或错误切片。
fn compare(original: &Canvas, wide: &Canvas, name: &str, largest: &mut Vec<u32>) -> Result<()> {
    let w = wide.width;
    let inset = (w - 640) / 2;
    // 先取得 20:9 的完整补画。缩窄时只能裁去外侧，不能重新拉伸或反转左右。
    let max_width = mobile::WIDTH as usize;
    if w == max_width {
        largest.clone_from(&wide.pixels);
    }
    let start = (max_width - 640) / 2 - inset;
    let rows = wide
        .pixels
        .chunks_exact(w)
        .zip(original.pixels.chunks_exact(640));
    for (y, (row, old)) in rows.enumerate() {
        ensure!(
            row[..RIM] == old[..RIM] && row[w - RIM..] == old[640 - RIM..],
            "{name} {w} 第 {y} 行左右画框或四角改变"
        );
        if (RIM..480 - RIM).contains(&y) {
            let at = y * max_width + start;
            ensure!(
                row[RIM..w - RIM] == largest[at + RIM..at + w - RIM],
                "{name} {w} 第 {y} 行补画在切换画幅后发生位移"
            );
            ensure!(
                row[inset + ORIGINAL.start..inset + ORIGINAL.end] == old[ORIGINAL],
                "{name} {w} 第 {y} 行原画或叠层改变"
            );
        }
    }
    for x in (RIM..inset + RIM).chain(inset + 640 - RIM..w - RIM) {
        let first = wide.pixels[RIM * w + x];
        ensure!(
            (RIM + 1..480 - RIM).any(|y| wide.pixels[y * w + x] != first),
            "{name} {w} 第 {x} 列画芯缺失"
        );
        for top in [0, 480 - RIM] {
            ensure!(
                (1..RIM).any(|dy| wide.pixels[(top + dy) * w + x] != wide.pixels[top * w + x]),
                "{name} {w} 第 {x} 列上下画框缺失"
            );
        }
    }
    Ok(())
}

/// 同一帧在完整画面上另合成一层黑色，校验两翼与原画使用同一遮罩及同一混合次序。
fn check_fade(pixels: &[u32], actual: &[u32], width: usize, alpha: u8) -> Result<()> {
    let mut expected = Canvas::new(width, 480)?;
    expected.pixels.copy_from_slice(pixels);
    expected.rect(0, 0, width as i32, 480, [0, 0, 0, alpha]);
    ensure!(
        expected.pixels == actual,
        "过场透明度 {alpha} 覆盖范围有误，宽 {width}"
    );
    Ok(())
}

/// 用正式的窗口录制流程重新绘制同一完整帧，逐像素检查两翼到实际 GPU 读回的坐标。
fn check_gpu(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    expected: &Canvas,
) -> Result<()> {
    if std::env::var_os("DNF_WIDE_GPU").is_none() || !matches!(expected.width, 854 | 1067) {
        return Ok(());
    }
    let mut canvas = Canvas::mobile()?;
    let mut read = canvas.map_readback()?;
    canvas.begin_frame();
    canvas.gpu_recording = true;
    scene.render_frame(assets, font, &mut canvas)?;
    read(&mut canvas)?;
    let width = expected.width;
    let start = (width - 640) / 2;
    for y in RIM..480 - RIM {
        for x in (RIM..start + RIM).chain(start + 640 - RIM..width - RIM) {
            let i = y * width + x;
            ensure!(
                expected.pixels[i] == canvas.pixels[i],
                "宽 {width} 补图在 ({x},{y}) 的 GPU 颜色与软件回放不一致"
            );
        }
    }
    Ok(())
}

/// 每轮使用独立子目录，避免重复测试覆盖旧报告。默认测试不写文件。
fn output() -> Result<Option<PathBuf>> {
    if std::env::var_os("DNF_AREA_REPORT").is_none() {
        return Ok(None);
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/area-wide/report")
        .join(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis()
                .to_string(),
        );
    std::fs::create_dir_all(&dir)?;
    eprintln!("区域过场截图 {}", dir.display());
    Ok(Some(dir))
}

/// 导出完整可见阶段，图片名保留入口和 PVF 的原始插图名。
fn save(dir: Option<&Path>, canvas: &Canvas, name: &str) -> Result<()> {
    if let Some(dir) = dir {
        canvas.save(&dir.join(format!("{name}-{}.png", canvas.width)))?;
    }
    Ok(())
}

/// 与 town_cutscene_probe 采用相同的实际 MAP 落点。每个 TWN 只需一处跨城入口。
fn towns(
    assets: &mut Assets,
    font: &mut Font,
    paths: &mut BTreeSet<String>,
    dir: Option<&Path>,
) -> Result<()> {
    let mut entries = Vec::new();
    for id in numbered_paths(&assets.pvf.read("town/town.lst")?)?.into_keys() {
        let town = id.try_into()?;
        let script = Town::load(&assets.pvf, town)?;
        let area = script.areas.first().context("城镇没有区域")?;
        let (_, map) = Map::load(&assets.pvf, area)?;
        let [x, y, w, h] = *map.virtual_movable_area.first().context("缺少城镇落点")?;
        entries.push((
            AreaState {
                actor_id: 1,
                town,
                area: area.id,
                position: [(x + w / 2).try_into()?, (y + h / 2).try_into()?],
                direction: 5,
            },
            script.cutscene_image,
        ));
    }
    for (target, image) in &entries {
        let from = &entries
            .iter()
            .find(|(e, _)| e.town != target.town)
            .context("缺少来源城镇")?
            .0;
        let mut town = TownScene::enter(assets, from.clone())?;
        town.change_area(assets, target.clone())?;
        let mut original = None;
        let mut largest = Vec::new();
        for width in WIDTHS {
            let mut canvas = surface(width)?;
            let mut scene = town.cutscene_scene(assets)?.context("跨城未显示过场")?;
            scene.render(assets, font, &mut canvas)?;
            let Some((path, frame)) = image else {
                ensure!(
                    scene.find("town-cutscene").is_err() && scene.find("town-loading").is_ok(),
                    "无插图城镇意外使用其他城镇底图"
                );
                continue;
            };
            assert_eq!(*frame, 0);
            let path = path.to_ascii_lowercase();
            paths.insert(path.clone());
            let name = format!("town-{}", path.rsplit('/').next().unwrap());
            check_gpu(&mut scene, assets, font, &canvas)?;
            save(dir, &canvas, &name)?;
            if let Some(base) = &original {
                compare(base, &canvas, &name, &mut largest)?;
            } else {
                original = Some(canvas);
            }
        }
        if image.is_some() {
            let mut canvas = surface(1067)?;
            let mut scene = town.cutscene_scene(assets)?.context("城镇过场提前结束")?;
            scene.render(assets, font, &mut canvas)?;
            let full = canvas.pixels.clone();
            assert!(!town.advance_cutscene(1950));
            town.update_cutscene(&mut scene)?;
            assert_eq!(scene.screen_fade, 127);
            scene.render(assets, font, &mut canvas)?;
            check_fade(&full, &canvas.pixels, canvas.width, 127)?;
        }
        assert!(town.advance_cutscene(2100));
        assert!(town.cutscene_scene(assets)?.is_none());
    }
    Ok(())
}

/// 洛兰使用真实选图层，教学使用空的全屏加载页。特殊入口只需登记其实际 DGN 插图。
fn dungeon_page(
    room: &DungeonScene,
    assets: &mut Assets,
    font: &mut Font,
    lorien: bool,
) -> Result<Scene> {
    let mut scene = Scene::from_document(
        if room.tutorial() {
            "character/tutorial-loading"
        } else {
            "worldmap"
        },
        Document {
            encoding: "utf-8-bom",
            controls: Vec::new(),
        },
        assets,
    )?;
    scene.fullscreen_cutscene = room.tutorial();
    scene.mobile_wide = !room.tutorial() && mobile::width() > 640;
    scene.elapsed_ms = 2000;
    if lorien {
        let mut page = Selection::load(assets, benchmark_room::LORIEN.0, 60, 0, |_| false)?;
        page.build(&mut scene, assets, font)?;
        page.update(&mut scene)?;
    }
    room.install_cutscene(&mut scene, assets)?;
    Ok(scene)
}

/// 复用正式的选择和加载页入口，验证确认前隐藏、淡入、停留、淡出和最后一个全黑帧。
fn dungeon_picture(
    room: &mut DungeonScene,
    assets: &mut Assets,
    font: &mut Font,
    lorien: bool,
    name: &str,
    dir: Option<&Path>,
) -> Result<()> {
    let mut original = None;
    let mut largest = Vec::new();
    for width in WIDTHS {
        let mut canvas = surface(width)?;
        let mut scene = dungeon_page(room, assets, font, lorien)?;
        let id = scene.find("dungeon-cutscene")?;
        let start = scene.elapsed_ms;
        room.confirmed_at = None;
        room.update_cutscene(&mut scene)?;
        assert!(!scene.states[id.index()].visible);
        scene.render(assets, font, &mut canvas)?;
        let before = canvas.pixels.clone();
        if room.tutorial() {
            ensure!(before.iter().all(|&p| p == 0), "教学加载首帧露出画框或灰边");
        }
        room.confirmed_at = Some(start);
        let mut snapshot = Vec::new();
        for (elapsed, fade) in [
            (150, 127),
            (300, 255),
            (450, 127),
            (600, 0),
            (2100, 0),
            (2250, 127),
            (2400, 255),
        ] {
            scene.elapsed_ms = start + elapsed;
            room.update_cutscene(&mut scene)?;
            assert_eq!(scene.states[id.index()].visible, elapsed >= 300);
            assert_eq!(room.cutscene_finished(scene.elapsed_ms), elapsed >= 2400);
            assert_eq!(scene.screen_fade, fade);
            scene.render(assets, font, &mut canvas)?;
            match elapsed {
                150 => check_fade(&before, &canvas.pixels, canvas.width, fade)?,
                300 | 2400 => ensure!(
                    canvas.pixels.iter().all(|&p| p == 0),
                    "{name} {width} 黑场漏光"
                ),
                450 => snapshot.clone_from(&canvas.pixels),
                600 => {
                    check_gpu(&mut scene, assets, font, &canvas)?;
                    check_fade(&canvas.pixels, &snapshot, canvas.width, 127)?;
                    save(dir, &canvas, name)?;
                    if let Some(base) = &original {
                        compare(base, &canvas, name, &mut largest)?;
                    } else {
                        let mut base = Canvas::new(640, 480)?;
                        base.pixels.copy_from_slice(&before);
                        let (path, frame) = room.entry.script().cutscene_image.as_ref().unwrap();
                        base.sprite(&assets.sprite(path, *frame)?, 0, 0);
                        ensure!(base.pixels == canvas.pixels, "{name} 原始插图改变");
                        original = Some(base);
                    }
                    snapshot.clone_from(&canvas.pixels);
                }
                2100 | 2250 => check_fade(&snapshot, &canvas.pixels, canvas.width, fade)?,
                _ => {}
            }
        }
    }
    Ok(())
}

/// 同一 IMG 的副本只绘制一次。教学和城镇有各自的上层组合，即使共用插图也分别复核。
#[test]
fn registered_area_pictures() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let (mut room, _) = meteor_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let output = output()?;
    let dir = output.as_deref();
    let mut paths = BTreeSet::new();
    let mut pictures = BTreeSet::new();
    for id in numbered_paths(&assets.pvf.read("dungeon/dungeon.lst")?)?.into_keys() {
        let (path, frame) = DungeonScript::load(&assets.pvf, id)?
            .cutscene_image
            .context("缺少 DGN 插图")?;
        assert_eq!(frame, 0);
        let path = path.to_ascii_lowercase();
        if !pictures.insert(path.clone()) {
            continue;
        }
        let dungeon_index = id.try_into()?;
        let lorien = dungeon_index == benchmark_room::LORIEN.1;
        if !lorien {
            room.entry = DungeonEntry::probe_special(
                &assets.pvf,
                60,
                SelectDungeon {
                    dungeon_index,
                    dungeon_difficulty: 0,
                    mode: 0,
                },
            )?;
        }
        let name = format!("dungeon-{}", path.rsplit('/').next().unwrap());
        dungeon_picture(&mut room, &mut assets, &mut font, lorien, &name, dir)?;
        paths.insert(path);
    }
    assert_eq!(pictures.len(), 11);
    room.entry = DungeonEntry::tutorial(&assets.pvf, 60)?;
    assert!(room.tutorial());
    dungeon_picture(
        &mut room,
        &mut assets,
        &mut font,
        false,
        &format!("tutorial-{}", TUTORIAL.dungeon_index),
        dir,
    )?;
    towns(&mut assets, &mut font, &mut paths, dir)?;
    assert_eq!(paths.len(), 17);
    Ok(())
}
