//! 从 79 的实际快捷槽进入女机械 96；桌面和手机共用洛兰、正式渲染及对象和粒子生命周期。
use super::*;
#[path = "at_mechanic_test/air_test.rs"]
mod air;
use crate::{canvas::Canvas, font::Font, touch_pad::Pad, town::mobile, window::TouchPhase};
use dnf_game::character::{
    attribute_record::AttributeRecord, movement::MovementDirection, state::CharacterState,
};
use dnf_protocol::player::CharacterStats;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Instant,
};

/// 复用洛兰空房，固定原有粒子时钟以便每轮都能对比起手、锁定、攻击和退场。
fn setup(assets: &mut Assets, right: bool) -> Result<(DungeonScene, ActiveCharacter)> {
    assets.particle_random = dnf_game::particle_scene::ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    let (mut room, old) = benchmark_room::setup_monsters(assets, 0, 0, benchmark_room::LORIEN)?;
    let mut ch = room.view.character.clone();
    ch.job = 5;
    ch.growth = 0x13;
    ch.level = 60;
    ch.appearance = dnf_protocol::default_appearance(ch.job)?;
    let weapon = 31337;
    let gun = ch
        .appearance
        .iter_mut()
        .find(|v| v.slot == 9)
        .context("缺少女枪武器槽")?;
    gun.item = weapon;
    gun.look = weapon;
    let mut details = room_fixture_test::swordman_details(assets, old.actor_id, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
    details.stats =
        CharacterStats::new(AttributeRecord::for_level(&doc, 60, ch.grow_type())?.wire(100))?;
    details.skills = vec![[79, 5], [80, 5], [81, 7], [95, 1], [96, 1]];
    details.equipment[0].id = weapon;
    details.equipment[0].look = weapon;
    details.equipment[0].durability = 1;
    let mut actor = ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
    room.combat.battle.install_control(actor.actor_id, None, 0);
    let p = &mut actor.player;
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.runtime.damage.clock = || 0;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    let mut point = room.world.ground_position([320, 340]);
    point[0] = room.world.collision_map().columns() as i32 * 8;
    assert!(
        p.runtime
            .teleport(room.world.collision_map(), [point[0], point[1], 0])
    );
    room.world.follow_world(point);
    p.runtime.skill_input.entries.fill(None);
    p.runtime.skill_input.entries[0] = Some(79);
    p.runtime.skill_input.entries[1] = Some(96);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.particles.quality = 2;
    p.objects
        .install_scene([0x111, actor.actor_id], false, [].into());
    room.view = ActorView::prepare(assets, p, ch)?;
    Ok((room, actor))
}

/// 真实窗口按全屏像素反投影。iPhone 16 Pro Max 的记录为 2868×1320，安全区宽高为 2496×1260。
fn touch(
    p: &mut dnf_game::jobs::player::PlayerCharacter,
    pad: &mut Pad,
    canvas: &Canvas,
    index: usize,
) -> Result<()> {
    let [w, h] = [2868, 1320];
    let [safe_w, safe_h] = [2496, 1260];
    let x = w / 2 + safe_w / 2 - 280;
    let y = safe_h - 420;
    let point = |x: usize, y: usize| -> Result<[i32; 2]> {
        assert!(
            (w / 2 - safe_w / 2..w / 2 + safe_w / 2).contains(&x)
                && (h - safe_h..safe_h).contains(&y)
        );
        let p = canvas
            .pointer(x as f64, y as f64, w, h)
            .context("手机触点未落在游戏视口内")?;
        assert_eq!(
            p,
            [
                (x * canvas.width / w) as i32 - canvas.ime_origin_x(),
                (y * canvas.height / h) as i32
            ]
        );
        Ok(p)
    };
    let start = point(x, y)?;
    let end = if index == 0 {
        point(x, y - 150)?
    } else {
        point(x + 150, y)?
    };
    let mut geometry = [[0; 3]; 15];
    geometry[0] = [start[0], start[1], 96];
    pad.rings
        .sync(p, true, std::array::from_fn(|i| i as u8), geometry);
    assert!(pad.rings.event(11, TouchPhase::Started, Some(start)));
    assert!(pad.rings.event(11, TouchPhase::Ended, Some(end)));
    Ok(())
}

/// 对五组实际提交的动画各自隐藏重画，记录第一次改变可见像素的帧，避免只数场景里的对象。
fn measure(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    full: &Canvas,
    pixels: &mut BTreeMap<&'static str, [usize; 2]>,
    now: i32,
) -> Result<[usize; 5]> {
    let mut groups = [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (i, spec) in scene.specs.iter().enumerate() {
        let dnf_pvf::ui::Parameters::Animation { path } = spec else {
            continue;
        };
        if !scene.states[i].visible {
            continue;
        }
        let path = path.to_ascii_lowercase();
        if path.contains("/tempester/missilesmoke") {
            groups[0].push(i);
        } else if path.contains("/g0/laserexp") {
            groups[1].push(i);
        } else if path.contains("/g0/laser")
            && scene.document().controls[i]
                .name
                .starts_with("native-tail-")
        {
            groups[2].push(i);
        } else if path.ends_with("/g0/gatlingshell.ani") {
            groups[3].push(i);
        } else if path.ends_with("/g0/disappear.ani") {
            groups[4].push(i);
        }
    }
    for (name, indexes) in ["smoke", "impact", "beam", "shell", "departure"]
        .into_iter()
        .zip(&groups)
    {
        if indexes.is_empty() || pixels.contains_key(name) {
            continue;
        }
        for &id in indexes {
            scene.states[id].visible = false;
        }
        let mut hidden = if full.width == 854 {
            Canvas::desktop()?
        } else {
            Canvas::mobile()?
        };
        scene.render(assets, font, &mut hidden)?;
        let difference = full
            .pixels
            .iter()
            .zip(&hidden.pixels)
            .filter(|(a, b)| a != b)
            .count();
        for &id in indexes {
            scene.states[id].visible = true;
        }
        if difference > 0 {
            pixels.insert(name, [now as usize, difference]);
        }
    }
    Ok(groups.map(|v| v.len()))
}

/// 只在阶段变化和密集弹体期间回放。记录更新耗时与实际绘制耗时，避免将校验用的额外整帧计入。
fn replay(
    assets: &mut Assets,
    font: &mut Font,
    right: bool,
    phone: bool,
    dir: Option<&Path>,
) -> Result<()> {
    let canvas = || -> Result<Canvas> {
        if phone {
            assert_eq!(mobile::configure(2868, 1320), 1043);
            Canvas::mobile()
        } else {
            Canvas::desktop()
        }
    };
    let mut retained = canvas()?;
    retained.mask_mobile_edges(true);
    let width = if phone { 1043 } else { 854 };
    assert_eq!([retained.width, retained.height], [width, 480]);
    let (mut room, mut actor) = setup(assets, right)?;
    assert!(room.world.mobile_wide);
    let mut keys = BindingInputContext::default();
    let mut pad = Pad::default();
    let mut shown = BTreeSet::new();
    let mut frames = Vec::new();
    let mut pixels = BTreeMap::new();
    let mut trigger = None;
    let mut body = None;
    let mut last_sample = None;
    let mut peak = [0; 5];
    let mut elapsed = 0;
    let mut updates = 0;
    let mut draws = 0;
    let mut max_particles = 0;
    let prefix = format!("96-{width}-{}", if right { "right" } else { "left" });
    for now in (0..=25000).step_by(20) {
        let p = &mut actor.player;
        let start = Instant::now();
        let corona = p
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 22247 && !o.dead);
        if corona && trigger.is_none() && p.runtime.action.state == CharacterState::Standing {
            trigger = Some(now + 240);
        }
        let press = if now == 20 {
            Some(0)
        } else if trigger == Some(now) {
            Some(1)
        } else {
            None
        };
        if phone {
            if let Some(i) = press {
                touch(p, &mut pad, &retained, i)?;
            }
            let mut input = pad.sample();
            assert_eq!(input.shortcuts, press.map_or(0, |i| 1 << i));
            input.bind(&mut keys, &p.skill_environment.bindings);
        } else {
            for i in 0..2 {
                keys.primary
                    .set_key(p.skill_environment.bindings.shortcuts[i], press == Some(i));
            }
        }
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        let map = room.world.collision_map();
        p.update(now, &held, Some(map))?;
        p.apply_local_notifications()?;
        room.combat.battle.update(p, map, now, &[])?;
        p.advance_particles(&assets.pvf)?;
        elapsed += start.elapsed().as_micros();
        updates += 1;

        let objects = &p.objects.instances;
        let mother = objects
            .iter()
            .find(|o| o.definition.index == 22269 && !o.dead);
        if let Some(o) = mother {
            assert_eq!(o.motion.right, right);
            body.get_or_insert(now);
        }
        let missile = objects
            .iter()
            .any(|o| o.definition.index == 22271 && !o.dead);
        let laser = objects
            .iter()
            .any(|o| o.definition.index == 22272 && !o.dead);
        let explosion = objects
            .iter()
            .any(|o| o.definition.index == 22272 && o.animation.is_some() && !o.dead);
        let particles = p.particles.particles.len();
        let generators = p.particles.generator_count_with_objects(&p.objects);
        let counts = [
            objects.len(),
            objects.iter().map(|o| o.attached.len()).sum::<usize>(),
            particles,
            generators,
            p.objects.effects.len(),
        ];
        for (old, v) in peak.iter_mut().zip(counts) {
            *old = (*old).max(v);
        }
        let age = body.map_or(0, |t| now - t);
        let cursor = p
            .objects
            .effects
            .iter()
            .any(|e| e.path.ends_with("lockoncursor1.ani"));
        let flash = p.effects.zoom_frame(now).is_some_and(|z| z.scale > 1.);
        let leaving =
            mother.is_some_and(|o| o.attached.iter().any(|a| a.path.ends_with("disappear.ani")));
        let ended = body.is_some()
            && mother.is_none()
            && !missile
            && !laser
            && particles == 0
            && generators == 0;
        let mut sample = Vec::new();
        for (tag, condition) in [
            ("g1", corona && trigger.is_some()),
            (
                "cast",
                p.runtime.action.state == CharacterState::from_native(43),
            ),
            ("cursor", cursor),
            ("arrival", mother.is_some() && age >= 120),
            ("flash", flash),
            (
                "gun",
                mother.is_some_and(|o| o.animation.is_some()) && particles > 0,
            ),
            ("missile", missile),
            ("laser", laser && !explosion),
            ("impact", explosion),
            ("departure", leaving),
            ("end", ended),
        ] {
            if condition && shown.insert(tag) {
                sample.push(tag);
            }
        }
        if (missile || laser || leaving) && last_sample.is_none_or(|t| now - t >= 160) {
            last_sample = Some(now);
            sample.push("burst");
        }
        if sample.is_empty() {
            continue;
        }
        let [x, y, _] = p.camera_position();
        let zoom = p.effects.zoom_frame(now);
        room.world.follow_world([x, y]);
        if let Some(frame) = zoom {
            room.world.apply_zoom(frame, p.runtime.position());
        }
        let started = Instant::now();
        let mut scene = room.scene(assets, font, &actor)?;
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let draw_us = started.elapsed().as_micros();
        draws += draw_us;
        let mut full = canvas()?;
        scene.render(assets, font, &mut full)?;
        assert!(
            retained.pixels == full.pixels,
            "{prefix} t={now} 局部重绘不符"
        );
        if sample
            .iter()
            .any(|tag| matches!(*tag, "arrival" | "flash" | "impact" | "departure"))
        {
            wide_effects_test::check_region(&mut scene, assets, font, &full, [85, 28, 464, 395])?;
        }
        max_particles = max_particles.max(particles);
        let layers = measure(&mut scene, assets, font, &full, &mut pixels, now)?;
        let row = serde_json::json!({"now":now,"stages":sample,"counts":counts,"layers":layers,"draw_us":draw_us});
        if let Some(dir) = dir {
            full.save(&dir.join(format!("{prefix}-{now}.png")))?;
        }
        frames.push(row);
        if ended {
            break;
        }
    }
    let report = serde_json::json!({"case":prefix,"updates":updates,"elapsed_us":elapsed,"peak":peak,
        "frames":frames,"pixels":pixels,"draw_us":draws,"max_rendered_particles":max_particles});
    if let Some(dir) = dir {
        std::fs::write(
            dir.join(format!("{prefix}.json")),
            serde_json::to_vec_pretty(&report)?,
        )?;
    }
    eprintln!(
        "{prefix} 更新 {updates} 次，共 {elapsed} µs，绘制 {} 帧，共 {draws} µs，峰值 {peak:?}，已绘制粒子峰值 {max_particles}",
        frames.len()
    );
    assert_eq!(
        shown.len(),
        11,
        "{prefix} 阶段不全 {shown:?}，G-1 转 G-0 {trigger:?}，母机 {body:?}"
    );
    assert!(last_sample.is_some() && max_particles > 0);
    assert_eq!(pixels.len(), 5, "{prefix} 缺少画面贡献 {pixels:?}");
    Ok(())
}

/// 桌面两种朝向使用实际快捷键，手机两种朝向使用技能环。画布宽度在线程内恢复。
#[test]
fn at_mechanic_g0_wide_render() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for group in [
        "gunner-skill",
        "gunner-mechanic",
        "at_mechanic",
        "common-skill",
        "character-action",
        "dungeon-noirpera-apc",
        "dungeon-monster-actions",
        "dungeon-monster-objects",
        "dungeon-monsters",
        "dungeon-death-actions",
        "equipment-effect",
        "skill-cutscene",
        "grappler-storm",
    ] {
        assets.mount(&format!("{group}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os("DNF_AT_MECHANIC_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    for (phone, right) in [(false, true), (false, false), (true, true), (true, false)] {
        replay(&mut assets, &mut font, right, phone, dir.as_deref())?;
    }
    mobile::configure(16, 9);
    Ok(())
}
