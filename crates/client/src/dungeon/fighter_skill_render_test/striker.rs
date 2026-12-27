//! 用洛兰宽屏场景、攻击框交集和正式命中回调检查铁山靠、碎骨、寸拳与镜头。
use super::*;
use dnf_game::{
    collision::intersect_animation_boxes,
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
};
use dnf_protocol::peer::HitPacket;

/// 从当前帧可达的实际相交位置创建一次 13h，双方的碰撞框均由 CHR 当前动作给出。
fn impact(
    p: &mut PlayerCharacter,
    pvf: &dnf_pvf::Archive,
    rules: &DamageRules,
    right: bool,
) -> Result<bool> {
    let boxes = p.runtime.resources.motions.current_attack_boxes();
    if boxes.is_empty() {
        return Ok(false);
    }
    let owner = p.runtime.network_identity.unwrap();
    let target = [owner[0], owner[1].wrapping_add(1)];
    let [x, y, z] = p.runtime.position();
    let mut t = PlayerCharacter::load_job(pvf, 1, [x as f32, y as f32, z as f32], 0, 0, 60, 0)?;
    t.runtime.network_identity = Some(target);
    t.runtime.controlling = true;
    t.runtime.physics.locally_controlled = true;
    t.update(0, &Default::default(), None)?;
    let hurt = &t
        .runtime
        .resources
        .motions
        .current_frame()
        .unwrap()
        .damage_boxes;
    let Some((tx, bounds)) = (1..=140).rev().find_map(|dx| {
        let tx = x + if right { dx } else { -dx };
        intersect_animation_boxes(&boxes, [x, y, z], right, hurt, [tx, y, z], !right)
            .map(|b| (tx, b))
    }) else {
        return Ok(false);
    };
    t.runtime.physics.axes[0].position = tx as f32;
    let [x, y, z] = bounds.origin;
    let [w, d, h] = bounds.size;
    let packet = HitPacket {
        attacker: owner,
        target,
        contact_x_bits: x.to_bits(),
        contact_remaining: [y, z, w, d, h].map(|v| v as i16),
        stuck: false,
        random_seed: 123,
    };
    let hp = t.runtime.hp.value;
    let packet = HitPacket::decode_body(&packet.encode_body())?;
    assert!(receive_initial_character_hit(&packet, p, &mut t, rules)?.received);
    assert!(t.runtime.hp.value < hp);
    Ok(true)
}

/// 每种画质和左右朝向走角色按键、真实命中、结束与回收，并对照场景全量和局部重绘。
#[test]
fn fighter_striker_body_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/striker/body-frames");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let mut rows = vec![];
    for quality in 0..=2 {
        for right in [false, true] {
            for skill in [1u8, 4, 19] {
                let mut retained = Canvas::desktop()?;
                let (room, mut a) = setup_job(&mut assets, skill, right, 2)?;
                a.player.particles.quality = quality;
                a.player
                    .skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: 73,
                        id: 3037,
                        additional: 5,
                        ..Default::default()
                    });
                let mut input = BindingInputContext::default();
                let mut hit = None;
                let mut visible = false;
                for now in (0..=2400).step_by(20) {
                    let p = &mut a.player;
                    let b = &mut p.skill_environment.bindings;
                    input.primary.set_key(b.shortcuts[0], now == 20);
                    let held = b.sample(&mut input, &mut p.runtime, true);
                    p.update(now, &held, Some(room.world.collision_map()))?;
                    p.apply_local_notifications()?;
                    p.advance_particles(&assets.pvf)?;
                    if hit.is_none() && impact(p, &assets.pvf, &rules, right)? {
                        hit = Some(now);
                        assert_eq!(p.objects.instances.len(), usize::from(skill == 19));
                    }
                    let phase = if now == 20 {
                        "start"
                    } else if hit == Some(now) {
                        "hit"
                    } else if hit == Some(now - 60) {
                        "active"
                    } else if now == 2400 {
                        "clean"
                    } else {
                        continue;
                    };
                    let objects = p.objects.instances.len();
                    let particles = p.particles.particles.len();
                    if phase == "clean" {
                        assert!(hit.is_some(), "未相交 {skill}");
                        assert_eq!(objects + particles + p.objects.effects.len(), 0);
                        assert!(!p.effects.animations.iter().any(|e| e.attached));
                    }
                    let file = format!("{skill}-{right}-{quality}-{phase}.png");
                    let pixels = super::strongest::render(
                        &room,
                        &mut a,
                        &mut assets,
                        &mut font,
                        &mut retained,
                        &out.join(&file),
                        false,
                    )?;
                    if phase == "clean" {
                        assert_eq!(pixels, 0, "{file}");
                    } else {
                        visible |= pixels > 0;
                    }
                    rows.push(serde_json::json!({"skill":skill,"right":right,"quality":quality,
                        "time":now,"phase":phase,"objects":objects,"particles":particles,"pixels":pixels,"file":file}));
                }
                assert!(visible, "{skill} {right} {quality}");
            }
        }
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}

/// 推近期间保持屏幕坐标与地面拾取的可逆性，取地图边缘检查裁剪和镜头恢复。
#[test]
fn fighter_striker_zoom_edges() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/striker/camera");
    std::fs::create_dir_all(&out)?;
    let mut retained = Canvas::desktop()?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut a) = setup_job(&mut assets, 1, true, 2)?;
    let [x, y, z] = a.player.runtime.position();
    room.world.follow_world([x, y]);
    let base = room.world.ground_position([320, 240]);
    let mut screens = Vec::new();
    for (start, center) in [
        (0, [x, y, 60]),
        (800, [0, 0, 60]),
        (1600, [x + 600, y + 400, 0]),
    ] {
        // 54A59D 在已有请求有效时只延长，下一处取样必须等前一段经过完整回程。
        a.player
            .effects
            .zoom(start, 1.5, 100, 600, center, [true; 3]);
        for now in [0, 50, 100, 750, 800] {
            room.world.follow_world([x, y]);
            if let Some(frame) = a.player.effects.zoom_frame(start + now) {
                assert_eq!(frame.center, center);
                room.world.apply_zoom(frame, [x, y, z]);
            }
            let pt = room
                .world
                .screen_position([x, y, 0], dnf_pvf::town::Layer::Normal);
            let at = room.world.camera_zoom.map_or(pt, |v| v.point(pt));
            let selected = room.world.ground_position(at);
            assert!(selected[0].abs_diff(x) <= 1 && selected[1].abs_diff(y) <= 1);
            let mut full = Canvas::desktop()?;
            let mut scene = room.scene(&mut assets, &mut font, &mut a)?;
            scene.render(&mut assets, &mut font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            ensure!(full.pixels == retained.pixels, "缩放局部重绘不符 {now}");
            if now == 100 {
                assert_eq!(room.world.camera_zoom.unwrap().scale, 1.5);
                assert!(!screens.contains(&full.pixels), "重复的镜头画面 {center:?}");
                screens.push(full.pixels.clone());
                let file = out.join(format!("{}.png", center[0]));
                if file.exists() {
                    std::fs::remove_file(&file)?;
                }
                full.save(&file)?;
            }
        }
        assert!(room.world.camera_zoom.is_none());
        assert_eq!(room.world.ground_position([320, 240]), base);
    }
    Ok(())
}
