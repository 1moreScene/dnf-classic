//! 对归档中的 PTL 分别执行严格读取、播放读取、声明取样和图形装载，供 Python 原指令校验。
use anyhow::{Result, ensure};
use dnf_game::{
    particle::{Emitter, ParticleMotion, Spawn},
    particle_quality::{EffectFrame, EffectMonitor},
    particle_scene::{GraphicSource, ParticleRandom, ParticleScene, Visual},
    passive_object::ObjectWorld,
    random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom, next_time_random},
};
use dnf_pvf::{Archive, KeyMaterial, particle::ParticleDocument};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// 运行三种变化类型，分别一次跳到目标时间和分帧推进。
fn movement() -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for change in ["keep changing", "keep last value", "ping pong"] {
        let text = format!(
            r#"[x axis] [move type] `[straight line]` [move variable 1] 340 60
[y axis] [move type] `[sin]` [move variable 1] 100 180 [move variable 2] 310 550
[z axis] [move type] `[cos]` [move variable 1] 100 40 [move variable 2] 600 370
[changing term] 500 [changing type] `[{change}]` [rotation angle] 37 15 -27
[life time] 3000 [gravity] 25 [transparent value] 90 10"#
        );
        let d = ParticleDocument::parse_for_playback(text.as_bytes())?;
        ensure!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        for right in [true, false] {
            let original = ParticleMotion::new(
                Spawn {
                    position: [20., 200., 400.],
                    rotation: d.rotation.map(|v| v as f32),
                    at: 0,
                    object: 0,
                    variation: Default::default(),
                },
                right,
            );
            let mut m = original.clone();
            for age in [0, 17, 357, 500, 749, 1000, 1317, 2333] {
                let mut jump = original.clone();
                ensure!(
                    m.advance(&d, age)? && jump.advance(&d, age)? && m.position == jump.position
                );
                rows.push(json!([change, right, age, m.position, m.alpha]));
            }
        }
    }
    Ok(rows)
}

/// 记录按质量缩放后的数量、批内年龄、修正坐标、对象下标和完成位。
fn emission() -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    let d = ParticleDocument::parse_for_playback(
        br#"[creation frequency] 20
[maximum create time] 501 [display effect rate] 50 75 100 [create pos correct] 1
[how to create object] `[in order]` [object] `a.ani` -1 `b.ani` -1 [/object]"#,
    )?;
    for quality in 0..3 {
        let mut clock = Emitter::new(0);
        for at in [0, 25, 200, 500] {
            let batch = clock.advance(&d, at, [at as f32, 30., 100.], true, quality, || 0)?;
            rows.push(json!([
                quality,
                at,
                clock.complete(),
                batch
                    .iter()
                    .map(|p| (p.at, p.position[0], p.object))
                    .collect::<Vec<_>>()
            ]));
        }
    }
    Ok(rows)
}

/// 用高帧率、连续低帧率、长帧与选项切换驱动同一个监视器。
fn quality() -> Vec<Value> {
    let mut monitor = EffectMonitor::new(0);
    let mut rows = Vec::new();
    for now in (0..=21000)
        .step_by(20)
        .chain((21100..=24100).step_by(100))
        .chain([24999, 25000, 25001, 30002, 31000, 31001, 35003])
    {
        let option = if now == 31000 { 1 } else { 3 };
        monitor.update(option, || now, || now);
        let frame = monitor.frame(option);
        rows.push(json!([now, option, frame.score.to_bits(), frame.grade]));
    }
    rows
}

/// 定时器、两种角度取样和批末对象选择共用连续变化的时钟。
fn sampled() -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    let mut rng = SeededRandom {
        seed: INITIAL_GLOBAL_RANDOM_SEED,
    };
    let mut time = 0xfffffff0u32;
    for circle in [false, true, false, true] {
        let mut draw = || {
            next_time_random(None, &mut rng, &mut || {
                time = time.wrapping_add(3);
                time
            })
        };
        let mut clock = Emitter::scene(0, draw());
        let mut d = ParticleDocument::parse_for_playback(
            br#"[x axis] [move type] `[straight line]` [move variable 1] 340 60
[y axis] [move type] `[sin]` [move variable 1] 100 180 [move variable 2] 310 550
[z axis] [move type] `[cos]` [move variable 1] 100 40 [move variable 2] 600 370
[changing term] 500 [changing type] `[keep last value]` [rotation angle] 37 15 -27
[life time] 3000 [gravity] 25 [transparent value] 90 10
[creation frequency] -1 [object] `a` -1 `b` -1 `c` -1 [/object]"#,
        )?;
        d.max_count = 3;
        d.area = [11, 50, 21];
        d.angle = [100, 37];
        if circle {
            d.range_type = "[circle]".into();
        }
        d.random_range = 30;
        let spawns = clock.advance(&d, 0, [20., 200., 400.], true, 2, draw)?;
        let mut batch = Vec::new();
        for spawn in spawns {
            let mut m = ParticleMotion::new(spawn, true);
            m.advance(&d, 357)?;
            batch.push(json!([
                spawn.position,
                spawn.rotation,
                spawn.object,
                m.position,
                m.alpha
            ]));
        }
        rows.push(json!([circle, time, rng.seed, batch]));
    }
    Ok(rows)
}

/// 令 93B3A0 的倍率和单批档位上限共同决定最终数量。
fn bursts() -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for (grade, score, low, count, x, local) in [
        (2, 0., 10, 100, 0, false),
        (2, 0.5, 10, 100, 0, false),
        (2, 1., 10, 100, 0, false),
        (2, 0., 70, 100, 0, false),
        (1, 0., 50, 100, 0, true),
        (2, 0.5, 50, 100, -128, false),
        (2, 0.8, 30, 100, 950, false),
        (2, 1., 50, 100, 1200, false),
        (1, 0., 50, 3, 0, false),
        (1, 0., 50, 4, 0, false),
        (1, 0., 50, 8, 0, false),
        (3, 0.5, 10, 100, 0, false),
        (0, 0.5, 100, 100, 0, false),
    ] {
        let mut d = ParticleDocument::parse_for_playback(
            br#"[creation frequency] -1 [life time] 1000 [object] `a` -1 [/object]"#,
        )?;
        d.max_count = count;
        d.effect_rate = Some([low, 80, 100]);
        let frame = EffectFrame {
            grade,
            score,
            local_owner: local,
            origins: Some([[0, 120]; 4]),
            ..Default::default()
        };
        let mut clock = Emitter::scene(0, 0);
        let n = clock
            .advance_frame(&d, 0, [x as f32, 0., 0.], true, frame, || 0)?
            .len();
        rows.push(json!([grade, score.to_bits(), low, count, x, local, n]));
    }
    Ok(rows)
}

/// 让评分在定时器到期前后变化，验证倍率复用以及不会在长帧中重复刷新。
fn refresh() -> Result<Vec<Value>> {
    let mut rng = SeededRandom {
        seed: INITIAL_GLOBAL_RANDOM_SEED,
    };
    let mut clock = Emitter::scene(0, next_time_random(None, &mut rng, &mut || 77));
    let doc = ParticleDocument::parse_for_playback(
        br#"[creation frequency] 20
[life time] 3000 [display effect rate] 50 75 100 [object] `a` -1 [/object]"#,
    )?;
    let mut rows = Vec::new();
    for (now, score) in [
        (0, 0.),
        (500, 1.),
        (1151, 1.),
        (1152, 1.),
        (1652, 0.),
        (2304, 0.),
        (2804, 1.),
        (4804, 1.),
        (5304, 0.),
    ] {
        let frame = EffectFrame {
            grade: 2,
            score,
            ..Default::default()
        };
        let batch = clock.advance_frame(&doc, now, [0.; 3], true, frame, || 0)?;
        rows.push(json!([now, score.to_bits(), batch.len()]));
    }
    Ok(rows)
}

/// 用相同毫秒的多次抽取校验跨场景共享状态和缺失动画的槽位。
fn mixed(a: &Archive) -> Result<Value> {
    let random = ParticleRandom {
        clock: || 77,
        ..Default::default()
    };
    let mut scenes = [ParticleScene::default(), ParticleScene::default()];
    for scene in &mut scenes {
        scene.configure(
            EffectFrame {
                grade: 2,
                ..Default::default()
            },
            &random,
        );
        scene.emit_map(a, "monster/act8/plover/particle/destroy.ptl", [0, 0, 2000])?;
    }
    let mut objects = Vec::new();
    for scene in &mut scenes {
        scene.advance(a, &mut ObjectWorld::default(), 0)?;
        for p in &scene.particles {
            let index = p.motion.spawn.object;
            ensure!(matches!(p.visual, Visual::Empty) == (index == 0));
            objects.push(index);
        }
        // 声明寿命 1500，随机范围 40 对应正负 200 千分比。
        scene.advance(a, &mut ObjectWorld::default(), 1800)?;
        ensure!(scene.particles.is_empty());
    }
    Ok(json!([objects, random.state.borrow().seed]))
}

/// 逐文件验证标签覆盖和真实资源可达性，无法装入的文件保留路径和原因。
fn main() -> Result<()> {
    let a = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let mut tags = BTreeSet::new();
    let (mut files, mut graphics, mut objects, mut empty, mut strict) = (0, 0, 0, 0, 0);
    let mut errors = Vec::new();
    let mut missing = std::collections::BTreeMap::new();
    for entry in a.entries().iter().filter(|e| e.path.ends_with(".ptl")) {
        files += 1;
        let raw = a.read_entry(entry)?;
        let d = ParticleDocument::parse_for_playback(&raw)?;
        strict += usize::from(!ParticleDocument::parse(&raw)?.diagnostics.is_empty());
        tags.extend(d.declarations.iter().map(|v| v.tag.clone()));
        if !d.diagnostics.is_empty() {
            errors.push(json!([entry.path, d.diagnostics]));
        }
        if d.declarations.is_empty() {
            empty += 1;
        }
        if !d.objects.is_empty() {
            if d.kind == "[animation]" {
                graphics += 1;
                let source = GraphicSource::load(&a, &entry.path)?;
                let paths = source
                    .missing_animations()
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>();
                if !paths.is_empty() {
                    missing.insert(entry.path.clone(), paths);
                }
            } else {
                objects += 1;
            }
            let mut emitter = Emitter::new(0);
            for now in [0, 83] {
                for spawn in emitter.advance(&d, now, [0., 0., 100.], true, 2, || 12345)? {
                    let mut p = ParticleMotion::new(spawn, true);
                    p.advance(&d, now + 31)?;
                    ensure!(p.position.iter().all(|v| v.is_finite()), "{}", entry.path);
                }
            }
        }
    }
    let mut scene = ParticleScene::default();
    scene.set_effect_rate(2);
    scene.emit_map(
        &a,
        "passiveobject/common/particle/firemissileparticlelight.ptl",
        [100, 120, 300],
    )?;
    let mut counts = Vec::new();
    for now in [0, 50, 100] {
        scene.advance(&a, &mut ObjectWorld::default(), now)?;
        counts.push(scene.particles.len());
    }
    println!(
        "{}",
        json!({"files":files,"tags":tags.len(),"strict":strict,"empty":empty,"graphics":graphics,"passive":objects,
        "errors":errors,"missing":missing,"mixed":mixed(&a)?,"refresh":refresh()?,"quality":quality(),"sampled":sampled()?,"bursts":bursts()?,"motion":movement()?,"emission":emission()?,"map":counts})
    );
    Ok(())
}
