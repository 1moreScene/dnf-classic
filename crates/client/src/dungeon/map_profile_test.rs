//! 独立离屏基准。预热周期逐帧校验，按测试模式在尾帧或逐帧等待显卡。
use super::*;
use crate::canvas::gpu::ProfileDevice;
use sha2::{Digest, Sha256};
use std::time::Instant;

/// 在同一房间执行固定镜头、往返横移和四属性命中三种负载。
#[test]
#[ignore = "由 tools/benchmark_map_layers.py 运行"]
fn map_layers() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    let dungeon = room_fixture_test::ASTRAY_THIEF;
    let (mut room, active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, dungeon)?;
    let width = room.world.tiles.len() as i32 * crate::town::TILE_WIDTH;
    let view = room.world.screen_view();
    ensure!(width > view.width, "地图宽度不足 {width}");
    let mut canvas = Canvas::mobile()?;
    if std::env::var_os("DNF_DRAW_PROFILE").is_some() {
        for (i, tile) in room.world.tiles.iter().enumerate() {
            for (path, index) in &tile.images {
                if !path.is_empty() {
                    let sprite = assets.sprite(path, *index)?;
                    eprintln!(
                        "column={i} {path} {index} {}x{} trim={:?} opaque={}",
                        sprite.width,
                        sprite.height,
                        sprite.trim,
                        sprite.opaque()
                    );
                }
            }
        }
    }
    let mut gpu = (std::env::var("DNF_RENDERER")? != "software")
        .then(|| ProfileDevice::new(&canvas))
        .transpose()?;
    let mut results = serde_json::Map::new();
    for case in ["idle", "pan", "battle"] {
        let mut snapshots = if case == "battle" {
            crowd(&mut assets, &mut font, dungeon, false)?
        } else {
            VecDeque::from([room.scene(&mut assets, &mut font, &active)?])
        };
        let period = if case == "battle" {
            snapshots.len()
        } else {
            128
        };
        let mut hashes = vec![];
        let mut samples = vec![];
        let mut cold = [0usize; 3];
        let mut start = None;
        for i in 0..period * 5 {
            let warm = i < period;
            let t0 = Instant::now();
            if i == period {
                start = Some(t0);
            }
            if case == "pan" {
                let x = (i % period) as i32;
                room.world.camera[0] = -view.left + x.min(period as i32 - x) * (width - view.width).min(320) / 64;
                snapshots[0] = room.scene(&mut assets, &mut font, &active)?;
            }
            let t1 = Instant::now();
            canvas.begin_frame();
            canvas.gpu_recording = gpu.is_some();
            assets.begin_frame();
            let slot = i % snapshots.len();
            snapshots[slot].render_frame(&mut assets, &mut font, &mut canvas)?;
            let t2 = Instant::now();
            let bytes = if let Some(device) = &mut gpu {
                device.draw(&mut canvas)?
            } else {
                canvas.finish_frame();
                [0; 3]
            };
            assets.finish_frame();
            let t3 = Instant::now();
            if warm {
                if let Some(device) = &mut gpu {
                    device.readback(&mut canvas)?;
                }
                hashes.push(format!(
                    "{:x}",
                    Sha256::digest(bytemuck::cast_slice(&canvas.pixels))
                ));
                for j in 0..3 {
                    cold[j] += bytes[j];
                }
            } else {
                samples.push([
                    (t1 - t0).as_nanos() as usize,
                    (t2 - t1).as_nanos() as usize,
                    (t3 - t2).as_nanos() as usize,
                    canvas.frame_damage[0],
                    canvas.frame_damage[1],
                    bytes[0],
                    bytes[1],
                    bytes[2],
                ]);
            }
        }
        if let Some(device) = &mut gpu {
            device.readback(&mut canvas)?;
        }
        let elapsed = start.unwrap().elapsed().as_nanos();
        let last = format!("{:x}", Sha256::digest(bytemuck::cast_slice(&canvas.pixels)));
        ensure!(
            hashes.last() == Some(&last),
            "{case} 计时尾帧和预热周期不一致"
        );
        results.insert(
            case.into(),
            serde_json::json!({"samples": samples, "warm_upload": cold,
            "hashes": hashes, "elapsed_ns": elapsed, "width": width, "map": room.world.map_path}),
        );
    }
    canvas.finish_profile()?;
    std::fs::write(
        std::env::var("DNF_MAP_PROFILE")?,
        serde_json::to_vec(&results)?,
    )?;
    Ok(())
}

/// Python 每次请求一个完整战斗周期，两个独立进程交替运行，排除反复载入素材的干扰。
#[test]
#[ignore = "由 tools/benchmark_combat.py 运行"]
fn battle_cycles() -> Result<()> {
    use std::io::{BufRead, Write};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    let mut frames = crowd(&mut assets, &mut font, room_fixture_test::ASTRAY_THIEF, false)?;
    let mut canvas = Canvas::mobile()?;
    let mut gpu = (std::env::var("DNF_RENDERER")? != "software")
        .then(|| ProfileDevice::new(&canvas))
        .transpose()?;
    let mut output = std::io::stdout().lock();
    writeln!(output, "READY {}", frames.len())?;
    output.flush()?;
    for request in std::io::stdin().lock().lines() {
        let mode = request?;
        ensure!(
            matches!(mode.as_str(), "verify" | "queue" | "sync"),
            "未知采样方式"
        );
        let mut hashes = Vec::new();
        let mut samples = Vec::with_capacity(frames.len());
        let start = Instant::now();
        for scene in &mut frames {
            let t0 = Instant::now();
            canvas.begin_frame();
            canvas.gpu_recording = gpu.is_some();
            assets.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            let t1 = Instant::now();
            let uploads = if let Some(device) = &mut gpu {
                device.draw(&mut canvas)?
            } else {
                canvas.finish_frame();
                [0; 3]
            };
            assets.finish_frame();
            let t2 = Instant::now();
            if mode == "sync"
                && let Some(device) = &mut gpu
            {
                device.complete()?;
            }
            if mode == "verify" {
                if let Some(device) = &mut gpu {
                    device.readback(&mut canvas)?;
                }
                hashes.push(format!(
                    "{:x}",
                    Sha256::digest(bytemuck::cast_slice(&canvas.pixels))
                ));
            }
            samples.push([
                (t1 - t0).as_nanos() as u64,
                (t2 - t1).as_nanos() as u64,
                t2.elapsed().as_nanos() as u64,
                canvas.frame_damage[0] as u64,
                canvas.frame_damage[1] as u64,
                canvas.frame_damage[2] as u64,
                uploads[0] as u64,
                uploads[1] as u64,
                uploads[2] as u64,
            ]);
        }
        if mode == "queue"
            && let Some(device) = &mut gpu
        {
            device.complete()?;
        }
        let elapsed = start.elapsed().as_nanos();
        if mode != "verify"
            && let Some(device) = &mut gpu
        {
            device.readback(&mut canvas)?;
        }
        let last = format!("{:x}", Sha256::digest(bytemuck::cast_slice(&canvas.pixels)));
        writeln!(
            output,
            "DATA {}",
            serde_json::json!({"samples":samples, "elapsed_ns":elapsed,
            "hashes":hashes,"last":last})
        )?;
        output.flush()?;
    }
    canvas.finish_profile()?;
    Ok(())
}
