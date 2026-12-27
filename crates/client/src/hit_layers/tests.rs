//! 与原逐控件渲染对照，确保共享时钟不会改变透明度、图层遮挡和结束帧。
use super::*;
use crate::{actor_view::Impact, canvas::Canvas, font::Font};
use dnf_game::{
    attack::AttackInfo, character::movement::MovementDirection, collision::CollisionBox,
};
use dnf_pvf::{town::Map, ui::Document};
use std::time::Instant;

/// 单独画战斗层，消除地图和界面本身的像素干扰。
fn empty(assets: &mut Assets) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "impact",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    Ok(scene)
}

/// 由攻击资料和接触框生成一次命中，使用非整数中心检验截断。
pub(crate) fn effect(world: &MapScene, xy: [i32; 2], mask: u8, mirror: bool) -> HitEffect {
    let [x, y] = world.ground_position(xy);
    let attack = AttackInfo {
        hit_attack_type: 1,
        attack_direction: 0,
        blood: true,
        weapon_damage_apply: true,
        elemental_properties: (0..4).filter(|i| mask & (1 << i) != 0).collect(),
        ..Default::default()
    };
    let contact = CollisionBox::from_bounds([x - 2, 0, 0, 5, 3, 21]);
    let dir = if mirror {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    let hit = HitEffect::normal(&attack, contact, y, dir, None, true);
    assert_eq!(hit.position, [x, y, 10]);
    assert_eq!(hit.mirrored, mirror);
    assert_eq!(hit.element_mask, u16::from(mask) << 5);
    hit
}

/// 从真实 PVF 和 NPK 解析双方落空动画，火花随方向翻转，文字独立播放到末帧。
#[test]
fn stuck_hit_layers() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut layers = HitLayers::default();
    let contact = CollisionBox::from_bounds([98, 0, 0, 5, 3, 21]);
    let pair = [MovementDirection::Left, MovementDirection::Right]
        .map(|dir| HitEffect::stuck(contact, 160, dir));
    layers.advance(pair, &mut assets, 0)?;
    let b = &layers.batches[0];
    assert_eq!(b.placements.len(), 4);
    assert!(b.tracks.iter().all(|t| t.visual.is_some()));
    for (i, pair) in b.placements.chunks_exact(2).enumerate() {
        assert_eq!(pair[0].position, [100, 160, 10]);
        assert_eq!(pair[0].mirrored, i == 1);
        assert_eq!(pair[1].position, [100, 160, 40]);
        assert!(!pair[1].mirrored);
    }
    layers.advance([], &mut assets, 250)?;
    assert_eq!(layers.len(), 2);
    layers.advance([], &mut assets, 600)?;
    assert_eq!(layers.len(), 0);
    Ok(())
}

/// 全部多元素组合、单元素分区、同点叠加和过期回收。性能回归按实际实例数检查，不依赖机器频率。
#[test]
fn elemental_hit_layers() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-resources.json")?;
    assets.mount("job-resources.json")?;
    let path = "map/lorien/s3.map";
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let mut font = Font::new(assets.font()?)?;
    let layers = [
        vec!["fire_bg", "fire_normal"],
        vec!["water_bg", "water_glow", "water_normal"],
        vec!["dark_bg", "dark_glow", "dark_normal"],
        vec!["light_bg", "light_normal"],
    ];
    for mask in 0..16 {
        let e = effect(&world, [80, 160], mask, false);
        let expected: Vec<_> = layers
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .flat_map(|(_, v)| {
                v.iter()
                    .map(|name| format!("common/hiteffect/animation/elementalhiteffect/{name}.ani"))
            })
            .collect();
        assert_eq!(
            e.layers().take(e.layers().count() - 2).collect::<Vec<_>>(),
            expected
        );
    }
    let mut magic = AttackInfo {
        attack_type: 1,
        hit_attack_type: 0,
        ..Default::default()
    };
    for kind in [0, 3] {
        magic.hit_attack_type = kind;
        let e = HitEffect::normal(
            &magic,
            CollisionBox::from_bounds([0; 6]),
            0,
            MovementDirection::Left,
            None,
            true,
        );
        assert_eq!(e.element_mask, if kind == 3 { 0 } else { 0x200 });
    }
    let mut hits = HitLayers::default();
    hits.preload(&mut assets)?;
    let places = [
        [105, 130],
        [530, 130],
        [105, 350],
        [530, 350],
        [320, 240],
        [320, 240],
    ];
    let batch = places
        .into_iter()
        .zip([1, 2, 4, 8, 15, 15])
        .enumerate()
        .map(|(i, (p, m))| effect(&world, p, m, i % 2 == 1))
        .collect::<Vec<_>>();
    let mut reference = vec![];
    for hit in &batch {
        for path in hit.layers() {
            reference.push(Impact {
                path: path.into(),
                position: hit.position,
                mirrored: hit.mirrored,
                animation: CNRDAnimation::new(assets.game_animation(path)?, 0)?,
            });
        }
    }
    hits.advance(batch, &mut assets, 0)?;
    assert_eq!(hits.batches[0].tracks.len(), 12);
    for t in [0, 16, 40, 65, 95, 140, 210, 270, 400, 800, 2000] {
        hits.advance([], &mut assets, t)?;
        let mut scene = empty(&mut assets)?;
        hits.draw(&mut scene, &world);
        assert!(scene.states.is_empty());
        let mut actual = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut actual)?;
        let mut old = empty(&mut assets)?;
        for (i, r) in reference.iter_mut().enumerate() {
            if !r.animation.finished {
                r.animation.advance(t)?;
            }
            if !r.animation.finished {
                r.draw(&mut old, &mut assets, &world, format!("ref-{i}"))?;
            }
        }
        assert_eq!(old.states.len(), hits.len());
        let mut expected = Canvas::mobile()?;
        old.render(&mut assets, &mut font, &mut expected)?;
        assert!(actual.pixels == expected.pixels, "pixel mismatch at {t}");
        if t == 40 {
            for [x, y] in places {
                assert!(((y - 45)..(y + 25)).any(|row| {
                    let center = row as usize * actual.width + (x + actual.ime_origin_x()) as usize;
                    actual.pixels[center - 40..center + 40]
                        .iter()
                        .any(|p| *p != actual.pixels[0])
                }));
            }
        }
        if let Some(dir) = std::env::var_os("DNF_HIT_OUTPUT") {
            actual.save(&std::path::Path::new(&dir).join(format!("elements-{t}.png")))?;
        }
    }
    assert_eq!(hits.len(), 0);
    const TARGETS: usize = 40;
    const FPS: usize = 600;
    let crowd = |mask| (0..TARGETS as i32).map(move |i| (i, mask));
    let make = |(i, mask)| {
        effect(
            &world,
            [68 + 72 * (i % 8), 64 + 88 * (i / 8)],
            mask,
            i % 2 != 0,
        )
    };
    let start = Instant::now();
    hits.advance(crowd(15).map(make), &mut assets, 3000)?;
    let mut scene = empty(&mut assets)?;
    hits.draw(&mut scene, &world);
    let elapsed = start.elapsed();
    assert_eq!(hits.len(), TARGETS * 12);
    assert_eq!(hits.batches[0].tracks.len(), 12);
    assert_eq!(scene.hit_draws[0].frames.len(), 12);
    assert!(scene.states.is_empty());
    let mut frame = Canvas::mobile()?;
    scene.render(&mut assets, &mut font, &mut frame)?;
    eprintln!(
        "{TARGETS} targets, {} layers, 12 clocks, prepare {:?}, including draw {:?}",
        hits.len(),
        elapsed,
        start.elapsed()
    );
    // 同一构建逐层创建控件并绘制同一个密集画面，计时仅供观察，内容和状态数才是断言。
    let start = Instant::now();
    let mut old = empty(&mut assets)?;
    for hit in crowd(15).map(make) {
        for path in hit.layers() {
            let mut animation = CNRDAnimation::new(assets.game_animation(path)?, 3000)?;
            animation.advance(3000)?;
            let key = format!("ref-{}", old.states.len());
            Impact {
                path: path.into(),
                position: hit.position,
                mirrored: hit.mirrored,
                animation,
            }
            .draw(&mut old, &mut assets, &world, key)?;
        }
    }
    let prepared = start.elapsed();
    let mut expected = Canvas::mobile()?;
    old.render(&mut assets, &mut font, &mut expected)?;
    eprintln!(
        "{TARGETS} targets, individual controls prepare {prepared:?}, including draw {:?}",
        start.elapsed()
    );
    assert!(expected.pixels == frame.pixels);
    for (mask, name) in [(1, "fire"), (15, "all")] {
        let compare = std::env::var_os("DNF_HIT_COMPARE").is_some();
        let mut times = vec![];
        let mut group = HitLayers::default();
        let mut prepare = vec![];
        let mut render = vec![];
        let mut blend = vec![];
        let mut peak = vec![];
        let mut worst = (std::time::Duration::ZERO, 0);
        // 用整数毫秒时钟采样 600 Hz 的实际播放时间，统计到最后一层结束。
        for i in 0..=FPS * 2 {
            let t = (i * 1000 / FPS) as i32;
            let start = Instant::now();
            group.advance(
                crowd(mask).take(if i == 0 { TARGETS } else { 0 }).map(make),
                &mut assets,
                t,
            )?;
            if group.batches.is_empty() {
                break;
            }
            let mut scene = empty(&mut assets)?;
            group.draw(&mut scene, &world);
            let ready = Instant::now();
            frame.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut frame)?;
            let recorded = Instant::now();
            frame.finish_frame();
            let elapsed = start.elapsed();
            prepare.push(ready - start);
            render.push(recorded - ready);
            blend.push(elapsed - (recorded - start));
            times.push(elapsed);
            // 可选全周期逐帧校验，绕开命中缓存，原控件复用相同 ANI 时钟独立绘制。
            if compare {
                let mut original = empty(&mut assets)?;
                for batch in &group.batches {
                    for p in &batch.placements {
                        let track = &batch.tracks[p.track];
                        let key = format!("ref-{}", original.states.len());
                        Impact {
                            path: track.path.into(),
                            position: p.position,
                            mirrored: p.mirrored,
                            animation: track.clock.clone(),
                        }
                        .draw(&mut original, &mut assets, &world, key)?;
                    }
                }
                original.render_frame(&mut assets, &mut font, &mut expected)?;
                assert!(
                    expected.pixels == frame.pixels,
                    "crowd {name} mismatch at {t} ms"
                );
            }
            if t < 150 {
                peak.push(elapsed);
            }
            worst = worst.max((elapsed, t));
            if std::env::var_os("DNF_HIT_PROFILE").is_some() && (i < 5 || i % 12 == 0) {
                eprintln!(
                    "sample {name} t={t} active={} prepare={:?} queue={:?} draw={:?}",
                    group.len(),
                    prepare[i],
                    render[i],
                    blend[i]
                );
            }
        }
        assert!(group.batches.is_empty() && !times.is_empty());
        let budget = std::time::Duration::from_secs_f64(1. / FPS as f64);
        for (phase, values) in [("first150ms", &mut peak), ("lifetime", &mut times)] {
            values.sort();
            let n = values.len();
            eprintln!(
                "{TARGETS} targets {name} {phase} {n} frames, p50 {:?}, p95 {:?}, p99 {:?}, max {:?}, over budget {}",
                values[n / 2],
                values[(n * 95).div_ceil(100) - 1],
                values[(n * 99).div_ceil(100) - 1],
                values[n - 1],
                values.iter().filter(|&&v| v > budget).count()
            );
        }
        eprintln!("worst {worst:?}");
    }
    hits.advance([effect(&world, [320, 240], 1, true)], &mut assets, 3064)?;
    assert_eq!(hits.batches.len(), 2);
    hits.advance([], &mut assets, 6000)?;
    assert!(hits.batches.is_empty());
    Ok(())
}
