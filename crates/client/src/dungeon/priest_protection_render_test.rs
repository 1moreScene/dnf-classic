//! 受体专用附层和粒子与角色、地图共用正式场景。检查桌面及手机的视口和局部重绘。
use super::*;
use dnf_game::{
    character::casting::Casting, jobs::player::PlayerCharacter, particle_scene::Visual,
};

/// 按照原状态十的两个阶段施放，客户端只通过角色渲染器读取附加，未在测试中另造贴图。
fn cast(player: &mut PlayerCharacter, id: i32) -> Result<()> {
    let s = &player.runtime.skills.skills[&id];
    let m = &mut player.skill_environment.modifier;
    let mut args = Casting::arguments(id, s.casting_time(m), s.static_data(1, Some(m)), 2).to_vec();
    args.extend([1000, 1000, s.static_data(0, Some(m)) / 2]);
    for arguments in [args, vec![1]] {
        player.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 5DD690 前后趟、5DEED0 天使、5DCBE0 护盾、5E0300 火花须在同尺寸像素缓冲中产生可见差异。
#[test]
fn priest_protection_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_common",
        "crusader-blessings",
        "elementalist",
        "nen-skill",
        "striker-skill",
        "passive-special",
        "priest-protection",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    for mobile in [false, true] {
        let canvas = || {
            if mobile {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        let (mut room, mut active) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.growth = 1;
        ch.level = 60;
        ch.appearance = dnf_protocol::default_appearance(ch.job)?;
        for id in 20..=23 {
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 4, [x as f32, y as f32, 0.], 0, 0, 60, 1)?;
            let owner = [0x111, active.actor_id];
            p.runtime.network_identity = Some(owner);
            p.runtime.controlling = true;
            p.runtime.resources.facing = if mobile {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
            p.install_skills(&assets.pvf, &[[id as u8, 1]])?;
            p.objects.install_scene(owner, false, [].into());
            room.view = ActorView::prepare(&mut assets, &mut p, ch.clone())?;
            cast(&mut p, id)?;
            active.player = p;
            let mut retained = canvas()?;
            assert_eq!(
                [retained.width, retained.height],
                [if mobile { 1067 } else { 854 }, 480]
            );
            let mut changed = false;
            let mut shield_frames = std::collections::BTreeSet::new();
            let duration = active.player.runtime.skills.skills[&id].level_data(0, 1, None);
            let [sx, _] = room.world.screen_position([x, y, 0], Layer::Normal);
            for now in [
                0,
                60,
                120,
                210,
                240,
                350,
                580,
                1210,
                1600,
                2020,
                2240,
                duration - 250,
                duration - 150,
                duration + 1,
                duration + 1100,
            ] {
                let p = &mut active.player;
                // 画布两侧各一次真实裁剪。地图视口坐标和手机留白分开换算。
                p.runtime.physics.axes[0].position = match now {
                    1600 => x - sx - retained.ime_origin_x() + 8,
                    2020 => x - sx - retained.ime_origin_x() + retained.width as i32 - 8,
                    _ => x,
                } as f32;
                p.update(now, &Default::default(), None)?;
                p.apply_local_notifications()?;
                // 地下城在动作处理后独立推进 PTL 与一次性 ANI，退出时同样需要看到粒子的回收。
                p.advance_particles(&assets.pvf)?;
                let c = &p.runtime.common_skills;
                let mut layers = Vec::new();
                for behind in [true, false] {
                    let start = c.blessing_visuals(behind).count();
                    for (n, v) in c.protection_visuals(behind).enumerate() {
                        assert!(!v.path.contains("revengeoflight/buff"));
                        layers.push(format!("blessing-{}-{behind}-{}", ch.slot, start + n));
                    }
                }
                for (i, v) in p.particles.particles.iter().enumerate() {
                    if matches!(&v.visual,Visual::Animation(path,_) if path.contains("revengeoflight/spark"))
                    {
                        // dungeon.rs 用角色网络号登记粒子，装扮附层才使用角色栏位。
                        layers.push(format!("action-test-particle-{}-{i}", active.actor_id));
                    }
                }
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                if id == 22 {
                    crate::dungeon::wide_effects_test::check_flip_frames(
                        &scene,
                        &mut assets,
                        "divinelight/appear.ani",
                        0..3,
                        &mut shield_frames,
                    )?;
                }
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                let mut full = canvas()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(
                    full.pixels == retained.pixels,
                    "局部重绘 {id} {mobile} {now}"
                );
                if let Some(dir) = std::env::var_os("DNF_PRIEST_PROTECTION_FRAMES") {
                    full.save(
                        &std::path::PathBuf::from(dir)
                            .join(format!("protection-{id}-{}-{now}.png", full.width)),
                    )?;
                }
                if now > duration + 1000 {
                    assert!(layers.is_empty(), "受体附层未退出 {id} {mobile}");
                }
                if !changed && !layers.is_empty() {
                    for layer in layers {
                        if let Ok(handle) = scene.find(&layer) {
                            scene.set_visible(handle, false)?;
                        }
                    }
                    let mut without = canvas()?;
                    scene.render(&mut assets, &mut font, &mut without)?;
                    changed = full.pixels != without.pixels;
                }
            }
            assert!(changed, "受体附层没有可见像素 {id} {mobile}");
            if id == 22 {
                assert!(
                    (0..=3).all(|n| shield_frames.contains(&n)),
                    "{shield_frames:?}"
                );
            }
        }
    }
    Ok(())
}
