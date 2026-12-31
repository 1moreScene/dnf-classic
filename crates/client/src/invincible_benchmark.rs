//! 两组相同的行走角色分别使用普通受击和无敌覆盖，测量外观组装与软件画布局部重绘。
use super::*;
use dnf_game::character::action_entry::ActionMotion;
use dnf_pvf::town::Layer;
use std::time::Instant;

/// 输出每帧耗时的分布，避免将本机速度写成通用验收门槛。
fn distribution(mut us: Vec<f64>) -> Value {
    us.sort_unstable_by(f64::total_cmp);
    json!({
        "median": us[us.len() / 2],
        "p95": us[(us.len() * 95).div_ceil(100) - 1],
        "max": us.last(),
    })
}

/// 两个画布各自保留上一帧。每帧交换测量顺序，预热一轮后采样三个完整的颜色周期。
#[test]
#[ignore = "需要角色资源，使用 Python 单独执行离屏性能测试"]
fn invincible_benchmark() -> Result<()> {
    const ACTORS: usize = 8;
    const WARMUP: usize = 20;
    const SAMPLES: usize = 60;
    const STEP_MS: i32 = 25;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let test = ActionTest::load(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let origin = test.world.screen_position([0; 3], Layer::Normal);
    let mut groups = [Vec::new(), Vec::new()];
    let mut canvases = [Canvas::mobile()?, Canvas::mobile()?];
    for (mode, group) in groups.iter_mut().enumerate() {
        for slot in 0..ACTORS {
            let x = 80 + (slot % 4) as i32 * 160 - origin[0];
            let y = 180 + (slot / 4) as i32 * 200 - origin[1];
            let (mut actor, view) = TestAppearance::load(
                &mut assets,
                (slot % 6) as u8,
                slot as u16,
                [x as f32, y as f32, 0.],
                0,
            )?;
            let r = &mut actor.runtime;
            r.resources.facing = if slot % 2 == 0 {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
            let motions = &mut r.resources.motions;
            let motion = motions
                .body_motion(ActionMotion::Moving, 0)
                .context("缺少移动动作")?;
            motions.setCurrentAnimation(Some(motion))?;
            motions.restart(0)?;
            motions.advance(0)?;
            if mode == 1 {
                motions.set_damage_type_override(Some(2), 0)?;
            }
            group.push((actor, view, x));
        }
    }
    let mut timings = [Vec::new(), Vec::new()];
    let mut controls = [0; 2];
    for frame in 0..WARMUP + SAMPLES {
        let now = frame as i32 * STEP_MS;
        for mode in [frame % 2, 1 - frame % 2] {
            // 固定两组姿态和移动轨迹。每帧改变位置，普通组也要经过实际的局部重绘。
            for (actor, _, x) in &mut groups[mode] {
                let r = &mut actor.runtime;
                r.physics.axes[0].position = (*x + (frame as i32 % 40 - 20).abs() - 10) as f32;
                r.resources.now_ms = now;
                r.resources.motions.advance(now)?;
                actor.advance_particles(&assets.pvf)?;
            }
            let start = Instant::now();
            let mut scene = Scene::from_document(
                "actors",
                dnf_pvf::ui::Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.enable_wide_preview();
            for (actor, view, _) in &groups[mode] {
                view.draw_in_map(&mut scene, &mut assets, &test.world, actor, false)?;
            }
            let built = Instant::now();
            let canvas = &mut canvases[mode];
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, canvas)?;
            canvas.finish_frame();
            let done = Instant::now();
            assert_eq!(scene.actor_effects.len(), mode * ACTORS);
            controls[mode] = scene.document().controls.len();
            if frame >= WARMUP {
                timings[mode].push([built - start, done - built, done - start]);
            }
        }
        assert_eq!(controls[0], controls[1]);
        assert!(controls[0] > ACTORS);
        assert!(
            canvases[0].pixels != canvases[1].pixels,
            "白边未绘制，时刻 {now}"
        );
    }
    let mut report = json!({
        "actors": ACTORS, "controls": controls[0], "size": [canvases[0].width, canvases[0].height],
        "warmup": WARMUP, "samples": SAMPLES, "step_ms": STEP_MS, "unit": "us",
    });
    for (mode, key) in ["normal", "invincible"].into_iter().enumerate() {
        for (i, stage) in ["scene", "render", "total"].into_iter().enumerate() {
            report[key][stage] = distribution(
                timings[mode]
                    .iter()
                    .map(|t| t[i].as_secs_f64() * 1e6)
                    .collect(),
            );
        }
    }
    println!("{report}");
    if let Some(path) = std::env::var_os("DNF_INVINCIBLE_REPORT") {
        fs::write(path, serde_json::to_vec_pretty(&report)?)?;
    }
    Ok(())
}
