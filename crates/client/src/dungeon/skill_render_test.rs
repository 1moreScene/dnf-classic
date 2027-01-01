//! 在地下城实际地图上检查角色技能生成对象的遮挡顺序。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::{StateRequest, movement::MovementDirection, state::CharacterState};

#[path = "stand_alone_wave_render_test.rs"]
mod stand_alone_wave;
#[path = "monk_driver_render_test.rs"]
mod monk_driver;
#[path = "monk_apparition_render_test.rs"]
pub(super) mod monk_apparition;
#[path = "monk_awakening_render_test.rs"]
mod monk_awakening;
#[path = "asura_runtime_render_test.rs"]
mod asura_runtime;
#[path = "wave_eye_render_test.rs"]
mod wave_eye;

#[path = "soulbringer_render_test.rs"]
mod soulbringer;
#[path = "ghost_action_render_test.rs"]
mod ghost_actions;
#[path = "priest_awakening_render_test.rs"]
mod priest_awakening;
#[path = "priest_blessing_render_test.rs"]
mod priest_blessing;
#[path = "priest_crusader_render_test.rs"]
mod priest_crusader;
#[path = "priest_crusader_attack_render_test.rs"]
mod priest_crusader_attacks;
#[path = "priest_protection_render_test.rs"]
mod priest_protection;

/// 在跃翔临期时重挂，比较首次与续加的实际头顶像素，并让同一块画布连续局部重绘。
#[test]
fn buff_icon_refresh() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut retained = Canvas::desktop()?;
        assert_eq!([retained.width, retained.height], [854, 480]);
        let (room, mut actor) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        actor.player.install_skills(&assets.pvf, &[[175, 1]])?;
        actor.player.runtime.resources.facing = facing;
        let mut start = Vec::new();
        for now in [
            0, 190, 200, 400, 999, 1000, 8800, 9100, 9200, 9600, 10200, 18000, 19200,
        ] {
            let p = &mut actor.player;
            p.update(now, &Default::default(), None)?;
            if matches!(now, 0 | 9200) {
                for (state, arguments) in [
                    (CharacterState::Buff, vec![175]),
                    (CharacterState::Standing, vec![]),
                ] {
                    p.receive_state(&StateRequest {
                        state,
                        arguments,
                        priority: 1,
                        sent: true,
                    })?;
                }
            }
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            let mut layers = Vec::new();
            for (i, state) in scene.states.iter_mut().enumerate() {
                state.visible &= scene.document.controls[i].name.starts_with("common-skill-");
                if state.visible {
                    layers.push(scene.players[i].as_ref().unwrap().visual());
                }
            }
            let (count, alpha) = match now {
                0 | 190 | 200 | 9200 => (3, 255),
                400 | 999 | 9600 => (2, 255),
                8800 | 18000 => (2, 50),
                9100 => (2, 128),
                _ => (0, 0),
            };
            assert_eq!(layers.len(), count, "{facing:?} {now}");
            if count > 0 {
                let effects = if matches!(now, 0 | 190 | 9200) {
                    [5, 5]
                } else {
                    [0, 2]
                };
                assert_eq!(
                    [layers[0].effect, layers[1].effect],
                    effects,
                    "{facing:?} {now}"
                );
            }
            for layer in layers.iter().take(2) {
                assert_eq!(layer.rgba[3], alpha, "{facing:?} {now}");
            }
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(full.pixels == retained.pixels, "局部重绘 {facing:?} {now}");
            if matches!(now, 0 | 400) {
                assert!(full.pixels.iter().any(|&v| v != full.pixels[0]));
                start.push(full.pixels.clone());
            } else if matches!(now, 9200 | 9600) {
                assert!(
                    full.pixels == start[usize::from(now == 9600)],
                    "续加 {facing:?} {now}"
                );
            }
        }
    }
    Ok(())
}

/// 76140F → 77BF70 收回意念驱动时仅第九槽附层改写 alpha，原身体、衣着和图形效果不变。
#[test]
fn status_icon_priest_weapon_return() -> Result<()> {
    use crate::appearance::AppearanceMotion;
    use dnf_game::{input::BindingInputContext, jobs::player::PlayerCharacter};

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in ["equipment-apc", "career", "character-effects", "common-skill"] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = benchmark_room::setup_monsters(
            &mut assets, 0, 0, benchmark_room::LORIEN,
        )?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.growth = 2;
        ch.level = 60;
        ch.appearance = dnf_protocol::default_appearance(ch.job)?;
        let mut p = PlayerCharacter::load_job(
            &assets.pvf, ch.job, [x as f32, y as f32, 0.], 0, 0, ch.level.try_into()?, ch.growth,
        )?;
        let owner = [0x111, active.actor_id];
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.runtime.resources.facing = facing;
        p.install_skills(&assets.pvf, &[[13, 1]])?;
        p.runtime.skill_input.entries[0] = Some(13);
        p.objects.install_scene(owner, false, [].into());
        room.view = ActorView::prepare(&mut assets, &mut p, ch.clone())?;
        active.player = p;
        let layers = AppearanceMotion::load_runtime_at(&mut assets, &ch, "[waiting motion]", None)?;
        assert!(!layers.weapon_layers.is_empty());
        let name = |n| format!("appearance-{}-{}-{n}", ch.slot, ch.name);
        let mut keys = BindingInputContext::default();
        let step = |p: &mut PlayerCharacter, keys: &mut BindingInputContext, now, down| -> Result<()> {
            let bindings = &mut p.skill_environment.bindings;
            keys.primary.set_key(bindings.shortcuts[0], down);
            let held = bindings.sample(keys, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()
        };
        // 第一次按键把武器交给 24002。第二次按住到第三帧，走实际收回及回站立路径。
        for now in (0..=1200).step_by(10) {
            step(&mut active.player, &mut keys, now, now == 20)?;
        }
        assert!(!active.player.runtime.resources.motions.isCarryWeapon());
        let hidden = room.scene(&mut assets, &mut font, &active)?;
        for &n in &layers.weapon_layers {
            assert!(!hidden.state(hidden.find(&name(n))?)?.visible);
        }
        let mut start = None;
        for now in (12000..=12900).step_by(10) {
            step(&mut active.player, &mut keys, now, true)?;
            if active.player.runtime.resources.motions.isCarryWeapon() {
                start = Some(now);
                break;
            }
        }
        let start = start.context("意念驱动未收回武器")?;
        let mut retained = Canvas::desktop()?;
        assert_eq!([retained.width, retained.height], [854, 480]);
        for (elapsed, alpha) in [(0, Some(0)), (250, Some(127)), (499, Some(254)), (500, None)] {
            if elapsed != 0 {
                step(&mut active.player, &mut keys, start + elapsed, false)?;
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut weapon = Vec::new();
            for n in 0..layers.layers.len() {
                let id = scene.find(&name(n))?;
                let state = scene.state(id)?;
                if layers.weapon_layers.contains(&n) {
                    assert!(state.visible);
                    assert_eq!(state.animation_alpha, alpha, "{facing:?} {elapsed} {n}");
                    assert!(state.animation_overlay.is_none());
                    assert_eq!(scene.mirrored_animations.contains(&id.index()), facing == MovementDirection::Left);
                    weapon.push(id);
                } else {
                    assert_eq!(state.animation_alpha, None, "{facing:?} {elapsed} {n}");
                }
            }
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(retained.pixels == full.pixels, "{facing:?} {elapsed}");
            // 在同一帧只移除武器附层的透明度覆盖，比较可见像素，避免把动作切换计为淡入。
            for id in weapon {
                scene.states[id.index()].animation_alpha = None;
            }
            let mut normal = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut normal)?;
            assert_eq!(full.pixels != normal.pixels, alpha.is_some(), "{facing:?} {elapsed}");
        }
    }
    Ok(())
}

/// 逐阵与四阵同时存在时分别记录场景提交和增量绘制时间，并跨帧检查遮挡、裁剪和消失。
#[test]
fn ghost_field_performance() -> Result<()> {
    use std::time::Instant;
    use dnf_game::jobs::player::PlayerCharacter;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let skills = [[25, 1], [36, 1], [41, 1], [75, 1]];
    for mask in [0, 1, 2, 4, 8, 15] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([300, 340]);
        let mut p = PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some([0x111, active.actor_id]);
        p.install_skills(&assets.pvf, &skills)?;
        let mut ch = room.view.character.clone();
        ch.growth = 18;
        ch.level = 60;
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        for (i, [skill, _]) in skills.into_iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            let (cast, delay) = [(300, 500), (500, 600), (400, 550), (500, 600)][i];
            for arguments in [vec![0, 0, skill.into(), cast, delay, 0, 4, 0], vec![1]] {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
        }
        assert_eq!(p.objects.instances.len(), (mask as u32).count_ones() as usize);
        active.player = p;
        let mut retained = Canvas::mobile()?;
        let mut times = [Vec::new(), Vec::new(), Vec::new()];
        let mut comparison = [Vec::new(), Vec::new()];
        for frame in 0..200 {
            let actor = &mut active.player;
            let start = Instant::now();
            actor.update(frame * 16, &Default::default(), None)?;
            actor.apply_local_notifications()?;
            let ready = Instant::now();
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let built = Instant::now();
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            let compare_start = Instant::now();
            let costs = retained.check_tile_comparisons();
            let compared = compare_start.elapsed();
            retained.finish_frame();
            if frame >= 20 {
                for (values, ns) in comparison.iter_mut().zip(costs) {
                    values.push(ns);
                }
                times[2].push((built.elapsed() - compared).as_micros());
                times[1].push((built - ready).as_micros());
                times[0].push((ready - start).as_micros());
            }
            if matches!(frame, 1 | 41 | 65 | 110 | 199) {
                let mut full = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(full.pixels == retained.pixels, "mask={mask} frame={frame}");
            }
        }
        let us = times.map(|mut t| {
            t.sort_unstable();
            [t[t.len()/2], t[t.len()*95/100]]
        });
        let ns = comparison.map(|mut t| {
            t.sort_unstable();
            t[t.len()/2]
        });
        eprintln!("mask={mask} compare direct/reused ns {ns:?}");
        eprintln!("mask={mask} update/scene/paint [median,p95] us {us:?}");
    }
    Ok(())
}

#[path = "ghost_step_render_test.rs"]
mod ghost_step;
#[path = "dark_moon_render_test.rs"]
mod dark_moon;
#[path = "elementalist_render_test.rs"]
mod elementalist;
#[path = "witch_render_test.rs"]
mod witch;
#[path = "witch_broom_render_test.rs"]
mod witch_broom;
#[path = "mage_storm_render_test.rs"]
mod mage_storm;
#[path = "mage_awakening_render_test.rs"]
mod mage_awakening;
#[path = "mage_dark_render_test.rs"]
mod mage_dark;
#[path = "mage_render_test.rs"]
mod mage;
#[path = "battle_mage_render_test.rs"]
pub(super) mod battle_mage;
#[path = "summoner_render_test.rs"]
mod summoner;
#[path = "epidemic_rasa_render_test.rs"]
mod epidemic_rasa;
#[path = "wave_area_render_test.rs"]
mod wave_area;

/// 卡赞、萨亚和普戾蒙的阵圈始终在角色脚下，鬼神两层随脚底 Y 改变遮挡顺序。
#[test]
fn swordman_render_ghost_fields() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for (skill, cast, delay, facing) in [
        (25, 300, 500, MovementDirection::Right),
        (36, 500, 600, MovementDirection::Right),
        (36, 500, 600, MovementDirection::Left),
        (41, 400, 550, MovementDirection::Left),
    ] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let actor = &mut active.player;
        actor.install_skills(&assets.pvf, &[[skill, 1]])?;
        actor.runtime.resources.facing = facing;
        let [x, y] = room.world.ground_position([320, 340]);
        assert!(
            actor
                .runtime
                .teleport(room.world.collision_map(), [x, y, 0])
        );
        for arguments in [vec![0, 0, skill.into(), cast, delay, 0, 4, 0], vec![1]] {
            actor.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        let field = actor
            .objects
            .instances
            .first()
            .context("missing ghost field")?;
        let prefix = format!(
            "action-test-object-{}-{}-",
            room.view.character.slot, field.id
        );
        let [x, y, _] = field.position();
        let duration = actor.runtime.skills.skills[&i32::from(skill)].level_data(1, 1, None);
        room.world.follow_world([x, y]);
        let mut retained = Canvas::mobile()?;
        // 两份出现动画仅在第 8、9 帧同时有图。跨过帧边界，覆盖合成及失效。
        for (now, dy, ground) in [
            (400, -8, 2),
            (660, 8, 2),
            (680, -8, 2),
            (700, 8, 2),
            (740, 8, 2),
            (1200, -8, 1),
            (8000, 8, 1),
            (duration - 200, -8, 1),
            (duration + 1, 8, 0),
        ] {
            let actor = &mut active.player;
            actor.runtime.physics.axes[0].position = x as f32;
            actor.runtime.physics.axes[1].position = (y + dy) as f32;
            if skill == 36 && now > duration {
                actor.update(duration, &Default::default(), None)?;
                actor.apply_local_notifications()?;
            }
            actor.update(now, &Default::default(), None)?;
            actor.apply_local_notifications()?;
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let body = scene.local_body.context("missing character")?.0.index();
            let mut counts = [0, 0];
            for (i, c) in scene.document().controls.iter().enumerate() {
                let Some(name) = c.name.strip_prefix(&prefix) else {
                    continue;
                };
                if name.starts_with("ground-") {
                    assert!(i < body);
                    assert_eq!(scene.states[i].animation_alpha, None);
                    counts[0] += 1;
                } else {
                    assert_eq!(i < body, dy > 0, "skill {skill} at {now}");
                    let alpha = match now {
                        0..1040 => 180 * now / 1040,
                        _ if now >= duration - 320 => 180 * (duration - now) / 320,
                        _ => 180,
                    };
                    assert_eq!(scene.states[i].animation_alpha, Some(alpha as u8));
                    counts[1] += 1;
                }
            }
            assert_eq!(
                counts,
                [ground, if ground == 0 { 0 } else { 2 }],
                "skill {skill} at {now}"
            );
            let mut full = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(full.pixels == retained.pixels, "skill {skill} at {now}");
            if now == 660 {
                // 录制后的附层锚点已从地图逻辑坐标移到宽屏画布坐标。
                let [sx, sy] = room.world.screen_position([x, y, 0], Layer::Normal);
                retained.check_additive_layers([sx + retained.ime_origin_x(), sy]);
            }
            if let Some(dir) = std::env::var_os("DNF_SWORDMAN_FRAMES") {
                full.save(&std::path::PathBuf::from(dir).join(format!("ghost-{skill}-{now}.png")))?;
            }
        }
    }
    Ok(())
}

/// 两侧边缘分别裁剪冰柱和爆炎，在主层、附层及粒子消失后比较局部重绘。
#[test]
fn swordman_render_asura_waves() -> Result<()> {
    use dnf_game::jobs::player::PlayerCharacter;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for skill in [21, 22] {
        for facing in [MovementDirection::Left, MovementDirection::Right] {
            let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            let [x, y] = room.world.ground_position([420, 340]);
            active.player =
                PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 4)?;
            let actor = &mut active.player;
            actor.install_skills(&assets.pvf, &[[skill, 1]])?;
            room.view = ActorView::prepare(&mut assets, actor, room.view.character.clone())?;
            actor.runtime.resources.facing = facing;
            assert!(
                actor
                    .runtime
                    .teleport(room.world.collision_map(), [x, y, 0])
            );
            actor.receive_state(&StateRequest {
                state: CharacterState::JobSpecific(24),
                arguments: vec![skill.into()],
                priority: 1,
                sent: true,
            })?;
            let mut canvas = Canvas::mobile()?;
            let mut seen = std::collections::BTreeSet::new();
            for now in (10..=2200).step_by(10) {
                let actor = &mut active.player;
                actor.update(now, &Default::default(), None)?;
                actor.apply_local_notifications()?;
                actor.advance_particles(&assets.pvf)?;
                if ![100, 260, 320, 430, 520, 620, 790, 920, 1040, 1230, 1500, 2200].contains(&now) {
                    continue;
                }
                for o in &actor.objects.instances {
                    assert_eq!(o.motion.right, facing == MovementDirection::Right);
                    seen.insert(o.definition.index);
                }
                let sign = if facing == MovementDirection::Right {
                    1
                } else {
                    -1
                };
                room.world
                    .follow_world([x + if now >= 790 { sign * 200 } else { 0 }, y]);
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                let mut full = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                canvas.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut canvas)?;
                canvas.finish_frame();
                assert!(full.pixels == canvas.pixels, "{skill} {facing:?} {now}");
            }
            let expected = if skill == 21 {
                20002..=20006
            } else {
                20024..=20025
            };
            assert_eq!(seen, expected.collect());
            assert!(active.player.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 模拟银光落刃着地，主体、尘土和闪光必须一起进入底层，且仍有可见像素。
#[test]
fn swordman_render_ashen_fork() -> Result<()> {
    use crate::audio::{AudioProcessor, Command, SceneAudio};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let actor = &mut active.player;
        actor.install_skills(&assets.pvf, &[[16, 1]])?;
        actor.runtime.resources.facing = facing;
        let [x, y] = room.world.ground_position([320, 340]);
        assert!(
            actor
                .runtime
                .teleport(room.world.collision_map(), [x, y, 400])
        );
        actor.receive_state(&StateRequest {
            state: CharacterState::JobSpecific(25),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        for now in (20..=1200).step_by(20) {
            actor.update(now, &Default::default(), None)?;
            actor.apply_local_notifications()?;
            if actor
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 20016)
            {
                break;
            }
        }
        let wave = actor
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20016)
            .context("missing landing wave")?;
        assert_eq!(wave.motion.right, facing == MovementDirection::Right);
        let prefix = format!(
            "action-test-object-{}-{}-",
            room.view.character.slot, wave.id
        );
        let [x, y, _] = wave.position();
        // 空挥也应在冲击波创建帧经场景声道发声。单独混音，避免武器声音掩盖漏播。
        actor.advance_particles(&assets.pvf)?;
        let mut audio = SceneAudio::default();
        audio.listener = x;
        audio.actor(0, actor);
        let mut mixer = AudioProcessor::open(&root)?;
        mixer.set_scene(&[], x)?;
        let mut waves = audio.drain().into_iter().filter(|command| {
            matches!(command, Command::Play { tag, x: Some(at), .. }
                if tag == "SAJAHU_SPREAD" && *at == x)
        });
        mixer.apply(waves.next().context("missing landing sound")?)?;
        assert!(waves.next().is_none());
        let mut samples = vec![[0.; 2]; crate::audio::RATE as usize];
        mixer.mix(&mut samples)?;
        assert!(samples.iter().flatten().any(|v| v.abs() > 0.001));
        room.world.follow_world([x, y]);
        let landed = actor.runtime.resources.now_ms;
        let mut retained = Canvas::mobile()?;
        for elapsed in [0, 80, 1000] {
            if elapsed > 0 {
                active
                    .player
                    .update(landed + elapsed, &Default::default(), None)?;
                active.player.apply_local_notifications()?;
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut canvas = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            // 连续保留三帧，核对冲击波扩展和消失时局部重绘与完整画面相同。
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(canvas.pixels == retained.pixels, "{facing:?} +{elapsed} ms");
            if let Some(dir) = std::env::var_os("DNF_SWORDMAN_FRAMES") {
                canvas.save(
                    &std::path::PathBuf::from(dir).join(format!("ashen-{facing:?}-{elapsed}.png")),
                )?;
            }
            let layers: Vec<_> = scene
                .document()
                .controls
                .iter()
                .enumerate()
                .filter(|(_, c)| c.name.starts_with(&prefix))
                .map(|(i, _)| i)
                .collect();
            if elapsed == 1000 {
                assert!(layers.is_empty());
                continue;
            }
            assert_eq!(layers.len(), 3);
            let bottom = scene.map_layer_end[Layer::Closeback.draw_order() as usize]
                ..scene.map_layer_end[Layer::Bottom.draw_order() as usize];
            let body = scene.local_body.context("missing character")?.0.index();
            assert!(bottom.end <= body);
            for i in layers {
                assert!(
                    bottom.contains(&i),
                    "wave {i}, bottom {bottom:?}, body {body}"
                );
                scene.set_visible(scene.id(i)?, false)?;
            }
            let mut without_wave = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut without_wave)?;
            assert!(canvas.pixels != without_wave.pixels);
        }
    }
    Ok(())
}

/// 用真实地图检查魔狱血刹起手、蓄血剑和终结时的双向绘制，比较局部刷新与整帧。
#[test]
fn berserker_render_hellbenter() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([320, 340]);
        room.world.follow_world([x, y]);
        let actor = &mut active.player;
        actor.install_skills(&assets.pvf, &[[85, 1]])?;
        // 测试房间先创建空技能角色，补学后按正式进图顺序重建已登记的装备动作。
        room.view = ActorView::prepare(&mut assets, actor, room.view.character.clone())?;
        actor.runtime.resources.facing = facing;
        assert!(
            actor
                .runtime
                .teleport(room.world.collision_map(), [x, y, 0])
        );
        for arguments in [vec![0, 0, 85, 600, 800, 1, 3, 3], vec![1]] {
            actor.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        let mut retained = Canvas::mobile()?;
        let mut seen = [false; 3];
        let mut ground_seen = false;
        let mut audio = crate::audio::SceneAudio::default();
        let mut starts = Vec::new();
        for now in [
            20, 99, 100, 120, 220, 400, 600, 1000, 1800, 1900, 2200, 2300, 2400, 2500, 2600, 2700,
            2800, 2900, 3000, 3200, 6000,
        ] {
            let actor = &mut active.player;
            if now == 1900 {
                actor.runtime.network_identity = Some([0x111, 23]);
                actor.runtime.controlling = true;
                actor.receive_state(&StateRequest {
                    state: CharacterState::JobSpecific(46),
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?;
            }
            actor.update(now, &Default::default(), None)?;
            actor.apply_local_notifications()?;
            audio.actor(1, actor);
            for cmd in audio.drain() {
                if let crate::audio::Command::Play { tag, group, .. } = cmd
                    && tag == "B_START"
                {
                    assert_eq!(group, crate::audio::Group::Object(1, -1));
                    starts.push(now);
                }
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut canvas = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(retained.pixels == canvas.pixels, "{facing:?} {now}");
            let layers: Vec<_> = scene
                .document()
                .controls
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.name.starts_with("stationary-").then_some(i))
                .collect();
            let body = scene.local_body.context("missing character")?.0.index();
            // 20052 地裂的三个附层必须在角色前提交，烟尘和血柱仍走物件主体的排序。
            for o in active
                .player
                .objects
                .instances
                .iter()
                .filter(|o| !o.dead && o.definition.index == 20052)
            {
                let prefix = format!("action-test-object-{}-{}-", room.view.character.slot, o.id);
                let mut ground = 0;
                let mut normal = 0;
                for (i, control) in scene.document().controls.iter().enumerate() {
                    if let Some(name) = control.name.strip_prefix(&prefix) {
                        if name.starts_with("ground-") {
                            assert!(i < body, "{facing:?} {now}");
                            ground += 1;
                        } else {
                            normal += 1;
                        }
                    }
                }
                assert_eq!(ground, o.attached.iter().filter(|a| a.ground).count());
                if ground == 3 {
                    assert_eq!(normal, 2);
                    ground_seen = true;
                }
            }
            for (n, (effect, _)) in active.player.effects.flying.iter().enumerate() {
                let id = n + active.player.effects.stationary.len();
                let name = format!("stationary-{}-{id}", room.view.character.slot);
                let index = *layers
                    .iter()
                    .find(|&&i| scene.document().controls[i].name == name)
                    .context("missing attached effect")?;
                let mirror = scene.mirrored_animations.contains(&index);
                if effect.path.contains("hellbenter/buffmark") {
                    assert!(index > body);
                    assert!(!mirror, "buffmark {facing:?} {now}");
                    assert_eq!(effect.position[0], x);
                    seen[0] = true;
                } else if effect.path.contains("hellbenter/cast") {
                    assert_eq!(scene.players[index].as_ref().unwrap().visual().flip, 3);
                    seen[1] = true;
                } else if effect.path.contains("hellbenter/sword") {
                    assert!(index < body);
                    assert_eq!(mirror, facing == MovementDirection::Left);
                    assert_eq!(effect.position[0] - x, if mirror { 60 } else { -60 });
                    seen[2] = true;
                }
            }
            if matches!(now, 120 | 220 | 400 | 1800 | 2500 | 2800 | 3200)
                && let Some(dir) = std::env::var_os("DNF_HELL_FRAMES")
            {
                canvas.save(
                    &std::path::PathBuf::from(dir).join(format!("cast-{now}-{facing:?}.png")),
                )?;
            }
            if now >= 1900 {
                assert!(layers.is_empty(), "{facing:?} {now}");
            } else if matches!(now, 120 | 1800) {
                assert!(!layers.is_empty(), "{facing:?} {now}");
                for index in layers {
                    scene.set_visible(scene.id(index)?, false)?;
                }
                let mut without = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut without)?;
                assert!(canvas.pixels != without.pixels, "{facing:?} {now}");
            }
        }
        assert_eq!(seen, [true; 3]);
        assert_eq!(starts, [100], "{facing:?}");
        assert!(ground_seen, "{facing:?}");
    }
    Ok(())
}

/// 用地下城正式图层比较旋风、后半圈、岩浆与持续着色的可见像素和局部刷新。
#[test]
fn berserker_render_blood() -> Result<()> {
    use dnf_game::{input::BindingInputContext, jobs::player::PlayerCharacter};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([320, 340]);
        room.world.follow_world([x, y]);
        let mut actor =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
        actor.runtime.network_identity = Some([0x111, 23]);
        actor.install_skills(
            &assets.pvf,
            &[[63, 1], [65, 1], [24, 1], [76, 1], [79, 1], [81, 1]],
        )?;
        actor.runtime.resources.facing = facing;
        room.view = ActorView::prepare(&mut assets, &mut actor, room.view.character.clone())?;
        active.player = actor;
        let mut now = 0;
        let mut device = BindingInputContext::default();
        let mut retained = Canvas::mobile()?;
        for (skill, duration) in [(65, 1800), (76, 2000), (24, 2700), (79, 4800), (81, 5000)] {
            let p = &mut active.player;
            assert!(p.runtime.teleport(room.world.collision_map(), [x, y, 0]));
            p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 5,
                    ..Default::default()
                });
            let entries = &mut p.runtime.skill_input.entries;
            let slot = entries
                .iter()
                .position(|s| *s == Some(skill))
                .context("missing shortcut")?;
            entries.swap(0, slot);
            let mut seen = false;
            for tick in (0..duration).step_by(20) {
                now += 20;
                let p = &mut active.player;
                let bindings = &mut p.skill_environment.bindings;
                device.primary.set_key(
                    bindings.shortcuts[0],
                    tick == 0 || skill == 79 && tick < 2200,
                );
                let held = bindings.sample(&mut device, &mut p.runtime, true);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
                p.skill_environment.inventory.take_request();
                p.advance_particles(&assets.pvf)?;
                if tick % 100 != 0 {
                    continue;
                }
                let x = p.runtime.position()[0];
                room.world.follow_world([x, y]);
                let capture = !seen
                    && match skill {
                        65 => p.objects.effects.iter().any(|f| {
                            f.path.contains("hopsmashsubback")
                                && f.animation.frame.is_some_and(|n| n >= 3)
                        }),
                        76 => tick >= 1500 && p.effects.body_overlay.is_some(),
                        24 => tick == 900,
                        79 => tick >= 1700 && !p.effects.repeated.is_empty(),
                        81 => {
                            p.objects
                                .effects
                                .iter()
                                .filter(|f| f.path.contains("bloodexp"))
                                .count()
                                >= 15
                        }
                        _ => false,
                    };
                if capture && skill == 79 {
                    assert!(p.effects.body.armor.is_none());
                }
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                let mut full = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                assert!(full.pixels == retained.pixels, "{skill} {facing:?} {tick}");
                if !capture {
                    continue;
                }
                if let Some(dir) = std::env::var_os("DNF_BLOOD_FRAMES") {
                    full.save(
                        &std::path::PathBuf::from(dir).join(format!("{skill}-{facing:?}.png")),
                    )?;
                }
                let mut hidden = Canvas::mobile()?;
                if skill == 76 {
                    for state in &mut scene.states {
                        state.animation_overlay = None;
                    }
                } else {
                    let prefix = match skill {
                        79 => "actor-repeat-",
                        24 => "action-test-object-",
                        _ => "independent-",
                    };
                    let ids: Vec<_> = scene
                        .document()
                        .controls
                        .iter()
                        .enumerate()
                        .filter_map(|(n, c)| {
                            (c.name.starts_with(prefix)
                                && (skill != 24 || c.name.contains("-ground-")))
                            .then_some(n)
                        })
                        .collect();
                    if skill == 24 {
                        let body = scene.local_body.context("missing character")?.0.index();
                        assert!(ids.len() >= 3);
                        assert!(ids.iter().all(|&n| n < body));
                    }
                    assert!(!ids.is_empty(), "{skill} {facing:?}");
                    for n in ids {
                        scene.set_visible(scene.id(n)?, false)?;
                    }
                }
                scene.render(&mut assets, &mut font, &mut hidden)?;
                assert!(
                    full.pixels != hidden.pixels,
                    "invisible {skill} {facing:?} {tick}"
                );
                if skill == 24 {
                    // 分别关掉人物与血圈。脚底以下有剑身遮住弧线的像素，开关血圈不应改写剑身。
                    let feet = room
                        .world
                        .screen_position(active.player.runtime.position(), Layer::Normal)[1];
                    let mut ground = Vec::new();
                    for n in 0..scene.document().controls.len() {
                        let name = &scene.document().controls[n].name;
                        if name.contains("-ground-") && name.starts_with("action-test-object-") {
                            ground.push(n);
                        } else if name.starts_with("appearance-") {
                            scene.set_visible(scene.id(n)?, false)?;
                        }
                    }
                    let mut empty = Canvas::mobile()?;
                    scene.render(&mut assets, &mut font, &mut empty)?;
                    for n in ground {
                        scene.set_visible(scene.id(n)?, true)?;
                    }
                    let mut ring = Canvas::mobile()?;
                    scene.render(&mut assets, &mut font, &mut ring)?;
                    assert!(
                        (0..full.pixels.len()).any(|i| {
                            (i / full.width) as i32 > feet
                                && ring.pixels[i] != empty.pixels[i]
                                && hidden.pixels[i] != empty.pixels[i]
                                && full.pixels[i] == hidden.pixels[i]
                                && full.pixels[i] != ring.pixels[i]
                        }),
                        "missing sword overlap {facing:?}"
                    );
                }
                seen = true;
            }
            assert!(seen, "{skill} {facing:?}");
        }
    }
    Ok(())
}

/// 按连续帧推进真实房间的血柱生成、循环、爆炸和粒子回收，同时消费角色音频。
#[test]
fn berserker_column_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    let [x, y] = room.world.ground_position([220, 340]);
    room.world.follow_world([x + 260, y]);
    let actor = &mut active.player;
    actor.install_skills(&assets.pvf, &[[85, 1]])?;
    room.view = ActorView::prepare(&mut assets, actor, room.view.character.clone())?;
    actor.runtime.resources.facing = MovementDirection::Right;
    actor.runtime.network_identity = Some([0x111, 23]);
    actor.runtime.controlling = true;
    actor.particles.quality = 2;
    assert!(
        actor
            .runtime
            .teleport(room.world.collision_map(), [x, y, 0])
    );
    for arguments in [vec![0, 0, 85, 600, 800, 1, 3, 3], vec![1]] {
        actor.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    let mut canvas = Canvas::mobile()?;
    let mut audio = crate::audio::SceneAudio::default();
    let mut loop_group = None;
    let mut stopped = false;
    let mut peak = 0;
    let trace = std::env::var_os("DNF_HELL_TIMINGS").is_some();
    for now in (20..=8500).step_by(20) {
        let actor = &mut active.player;
        if now == 1000 {
            actor.receive_state(&StateRequest {
                state: CharacterState::JobSpecific(46),
                arguments: vec![],
                priority: 1,
                sent: true,
            })?;
        }
        let start = std::time::Instant::now();
        actor.update(now, &Default::default(), None)?;
        actor.apply_local_notifications()?;
        actor.advance_particles(&assets.pvf)?;
        let count = actor.particles.particles.len();
        peak = peak.max(count);
        audio.actor(1, actor);
        for cmd in audio.drain() {
            use crate::audio::{Command, Group};
            match cmd {
                Command::Play { tag, group, .. } if tag == "B_FIRE_COLUMN_LOOP" => {
                    assert!(matches!(group, Group::Passive(1, _, 10000)));
                    assert!(loop_group.replace(group).is_none());
                }
                Command::Stop(g) if Some(g) == loop_group => {
                    assert!(!stopped);
                    assert!(actor.effects.flashes.iter().any(|f| f.spans == [70, 0, 70]));
                    stopped = true;
                }
                _ => {}
            }
        }
        let tick = start.elapsed().as_micros();
        let mut scene = room.scene(&mut assets, &mut font, &active)?;
        let build = start.elapsed().as_micros() - tick;
        canvas.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut canvas)?;
        canvas.finish_frame();
        let render = start.elapsed().as_micros() - build - tick;
        if trace {
            eprintln!("frame {now} {count} {tick} {build} {render}");
        }
        if !trace
            && matches!(now, 6160 | 6360 | 6640 | 6900)
            && let Some(dir) = std::env::var_os("DNF_HELL_FRAMES")
        {
            canvas.save(&std::path::PathBuf::from(dir).join(format!("column-{now}.png")))?;
        }
        if !trace && stopped && count == peak && count > 0 && now % 100 == 0 {
            let mut direct = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut direct)?;
            assert!(canvas.pixels == direct.pixels, "explosion pixels {now}");
        }
    }
    if trace {
        canvas.finish_profile()?;
    }
    assert!(peak > 0 && stopped);
    assert!(active.player.particles.particles.is_empty());
    Ok(())
}

/// 左右两向用实际场景逐帧比较局部重绘和全帧，再卸下刀光检查它确实改变可见像素。
#[test]
fn swordman_render_jump_chain() -> Result<()> {
    use dnf_game::jobs::player::PlayerCharacter;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    let [x, y] = room.world.ground_position([320, 340]);
    for kind in [0, 1, 2, 3, 5] {
        for facing in [MovementDirection::Right, MovementDirection::Left] {
            let mut p = PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 120.], kind, 0, 60, 1)?;
            p.install_skills(&assets.pvf, &[[17, 1], [27, 1], [13, 7]])?;
            p.runtime.resources.facing = facing;
            let mut ch = room.view.character.clone();
            ch.level = 60;
            ch.growth = 0x11;
            room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
            active.player = p;
            let mut retained = Canvas::mobile()?;
            for (state, arguments) in [
                (CharacterState::JumpAttack, vec![]),
                (CharacterState::JumpAttack, vec![17, 0]),
                (CharacterState::Standing, vec![]),
            ] {
                let actor = &mut active.player;
                let chain = !arguments.is_empty();
                actor.receive_state(&StateRequest { state, arguments, priority: 1, sent: true })?;
                if chain {
                    actor.runtime.resources.motions.seek_frame(2, 0)?;
                }
                actor.update(0, &Default::default(), None)?;
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                let mut full = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(full.pixels == retained.pixels, "redraw {kind} {facing:?}");
                if chain {
                    for e in &mut active.player.effects.animations {
                        if e.path.contains("jumpchainattack") && e.path.contains("_effect") {
                            e.attached = false;
                        }
                    }
                    let mut base = Canvas::mobile()?;
                    room.scene(&mut assets, &mut font, &active)?.render(&mut assets, &mut font, &mut base)?;
                    assert!(base.pixels != full.pixels, "missing blade light {kind} {facing:?}");
                }
            }
        }
    }
    Ok(())
}
