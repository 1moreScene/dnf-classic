//! 针对单进程串行绘制的离屏地图审计。所有状态均只供临时构建读取。
use super::*;
use crate::canvas::Canvas;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed},
};
static WIDTH: AtomicI32 = AtomicI32::new(640);
static COLOR: AtomicU32 = AtomicU32::new(0);
static TRIAL: AtomicBool = AtomicBool::new(false);

/// 图块选列与循环背景裁剪使用本次逻辑宽度。
pub fn width() -> i32 {
    WIDTH.load(Relaxed)
}
/// 两次绘制的清屏颜色。
pub fn color() -> u32 {
    COLOR.load(Relaxed)
}
/// 只在验证边缘重复列时开启。
pub fn trial() -> bool {
    TRIAL.load(Relaxed)
}

/// 仅当普通行和所有扩展行的左右边界均有原始重复实例时，才允许试铺。
fn repeats(world: &MapScene) -> bool {
    let n = world.tiles.len();
    let same = |row: &[Tile]| {
        row.len() == n && row[0].images == row[1].images && row[n - 2].images == row[n - 1].images
    };
    n >= 2 && same(&world.tiles) && world.extended_tiles.chunks(n).all(same)
}

/// 审计固定地图层，排除战斗时可消失的物件。每个时刻只与同一高度、同一时刻的原视口比较。
fn check(assets: &mut Assets, font: &mut Font, path: &str, out: &Path) -> Result<Value> {
    let mut map = Map::parse(&assets.pvf.read(path)?)?;
    // 与原绘制器共用 CNGravityChangeBack 识别，避免错误移除云层。
    if std::env::var_os("WIDE_ALL_OBJECTS").is_none() {
        map.passive_objects
            .retain(|r| crate::map_objects::BackgroundRepeat::gravity_change_back(r[0] as u32));
    }
    let mut world = MapScene::load(assets, path.to_owned(), map, vec![], None)?;
    let size = world.tiles.len() as i32 * TILE_WIDTH;
    ensure!(size >= 640, "base width {size} below 640");
    let ymax = world.collision_map.extension_rows() as i32 * 120;
    let stable = repeats(&world);
    let mut rows = vec![];
    let mut best = BTreeMap::new();
    let mut previews = BTreeMap::new();
    for y in [0, ymax / 2, ymax].into_iter().collect::<BTreeSet<_>>() {
        let mut base = vec![vec![false; size as usize * 480]; 3];
        for (w, test) in [
            (640, false),
            (854, false),
            (1067, false),
            (854, true),
            (1067, true),
        ] {
            if test && (!stable || size >= w) {
                continue;
            }
            WIDTH.store(w, Relaxed);
            TRIAL.store(test, Relaxed);
            let tag = if test { -w } else { w };
            let mut a = Canvas::new(w as usize, 480)?;
            let mut b = Canvas::new(w as usize, 480)?;
            let range = size - w;
            let mut positions = if range < 0 {
                BTreeSet::from([range.div_euclid(2)])
            } else {
                BTreeSet::from([0, range / 2, range])
            };
            if w == 640 {
                positions.extend((0..range).step_by(480));
            }
            for x in positions {
                world.camera = [x, y];
                let mut scene = world.scene(assets)?;
                let mut prev = 0;
                for (t, ms) in [0, 10500, 39999].into_iter().enumerate() {
                    scene.advance(ms - prev);
                    prev = ms;
                    COLOR.store(0x27232b, Relaxed);
                    scene.render_frame(assets, font, &mut a)?;
                    COLOR.store(0xffffff, Relaxed);
                    scene.render_frame(assets, font, &mut b)?;
                    let mut total = 0usize;
                    let mut fresh = 0;
                    let mut longest = 0;
                    let mut marked = vec![];
                    let mut bbox = [w, 480, -1, -1];
                    for (j, (line, other)) in a
                        .pixels
                        .chunks_exact(w as usize)
                        .zip(b.pixels.chunks_exact(w as usize))
                        .enumerate()
                    {
                        let mut run = 0;
                        for (i, (&p, &q)) in line.iter().zip(other).enumerate() {
                            let exposed = (p & 255).abs_diff(q & 255) >= 48
                                || ((p >> 8) & 255).abs_diff((q >> 8) & 255) >= 48
                                || ((p >> 16) & 255).abs_diff((q >> 16) & 255) >= 48;
                            if exposed {
                                total += 1;
                                let u = x + i as i32;
                                let k = j * (size as usize) + u.max(0) as usize;
                                if w == 640 {
                                    base[t][k] = true;
                                }
                                if w == 640 || u < 0 || u >= size || !base[t][k] {
                                    fresh += 1;
                                    run += 1;
                                    longest = longest.max(run);
                                    bbox = [
                                        bbox[0].min(i as i32),
                                        bbox[1].min(j as i32),
                                        bbox[2].max(i as i32),
                                        bbox[3].max(j as i32),
                                    ];
                                    if i % 3 == 0 && j % 3 == 0 {
                                        marked.push(j * w as usize + i);
                                    }
                                    continue;
                                }
                            }
                            run = 0;
                        }
                    }
                    rows.push(json!([tag, x, y, ms, total, fresh, longest, bbox]));
                    if best.get(&tag).is_none_or(|&v| fresh > v) {
                        best.insert(tag, fresh);
                        for k in marked {
                            a.pixels[k] = 0xff0088;
                        }
                        let mut thumb = Canvas::new((w / 2) as usize, 240)?;
                        for j in 0..240 {
                            for i in 0..thumb.width {
                                thumb.pixels[j * thumb.width + i] =
                                    a.pixels[2 * (j * w as usize + i)];
                            }
                        }
                        previews.insert(tag, thumb);
                    }
                }
            }
        }
    }
    for (tag, thumb) in previews {
        if tag == 1067 || size < 1067 || best.values().any(|&v| v > 0) {
            thumb.save(&out.with_extension(format!("{tag}.png")))?;
        }
    }
    let images = world
        .tiles
        .iter()
        .map(|tile| &tile.images)
        .collect::<Vec<_>>();
    Ok(json!({"width":size,"ymax":ymax,"repeat":stable,"images":images,"frames":rows}))
}

/// 每个工作进程独立持有资源缓存，一张地图的错误不影响其余地图。
pub fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let mut assets = Assets::open(Path::new(&args[1]))?;
    for bundle in fs::read_to_string(&args[2])?.lines() {
        assets.mount(&format!("{bundle}-resources.json"))?;
    }
    if let Some(root) = args.get(5) {
        assets.audit_sources(Path::new(root))?;
    }
    let mut font = Font::new(assets.font()?)?;
    for row in fs::read_to_string(&args[3])?.lines() {
        let (id, path) = row.split_once('\t').unwrap();
        assets.begin_frame();
        let out = Path::new(&args[4]).join(id);
        let result = check(&mut assets, &mut font, path, &out)
            .unwrap_or_else(|e| json!({"error":format!("{e:#}")}));
        assets.finish_frame();
        println!("{}", json!([path, result]));
    }
    Ok(())
}
