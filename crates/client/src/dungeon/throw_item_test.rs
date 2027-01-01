//! 用真实物品回复和库兰的数字键分别投掷，验证 OBJ、地面附层与 PTL 在副本中的可见像素。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::{
    ai_character::{Controller, Scripts},
    character::movement::MovementDirection,
    dungeon::battle::Apc,
};

/// 暂缓下一次随机思考，只选择本次待测的原 KEY，物品、投掷动作和资源均来自 AIC 与 STK。
pub(super) fn kuran(assets: &Assets, active: &ActiveCharacter, point: [i32; 2]) -> Result<Apc> {
    let pvf = &assets.pvf;
    let values = dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts = std::sync::Arc::new(Scripts::load(
        pvf,
        &values,
        "aicharacter/swordman/15kuran/15kuran.aic",
        0,
    )?);
    let info = dnf_protocol::dungeon::MapMonster {
        prefix: 0,
        list_index: 1,
        monster_unique_id: 30000,
        monster_index: 606,
        monster_level: scripts.character.profile.identity.level,
        monster_type: 5,
        is_box_monster: 0,
        box_index: 0,
    };
    let mut actor = Apc::from_scripts(
        pvf,
        &active.catalog,
        &active.equipment_rules,
        scripts.clone(),
        info,
        [point[0], point[1], 0],
        100,
        0,
    )?;
    actor.ai = Controller::new(scripts, i32::MAX);
    actor.player.runtime.resources.facing = MovementDirection::Left;
    Ok(actor)
}

/// 分别撤掉每个待测动画或同类粒子，和同一时刻的完整场景比较。局部重绘跨阶段复用同一画布。
fn frame(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    label: &str,
    layers: &[&str],
) -> Result<Canvas> {
    let mut full = Canvas::desktop()?;
    scene.render(assets, font, &mut full)?;
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    assert!(retained.pixels == full.pixels, "{label} 局部重绘");
    if let Some(out) = std::env::var_os("DNF_THROW_FRAMES") {
        std::fs::create_dir_all(&out)?;
        let path = std::path::PathBuf::from(out).join(format!("{label}.png"));
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        full.save(&tmp)?;
        std::fs::rename(tmp, path)?;
    }
    for (n, path) in layers.iter().enumerate() {
        let mut visible = vec![];
        for (i, control) in scene.document.controls.iter().enumerate() {
            if scene.states[i].visible && control.strings.first().is_some_and(|s| s.contains(*path))
            {
                if path.starts_with("/earthquake") || *path == "/redoil.ani" {
                    assert!(control.name.contains("-ground-"), "{label} {path}");
                } else if path.starts_with("/redoilflask") {
                    assert!(!control.name.contains("-ground-"), "{label} {path}");
                }
                visible.push(i);
            }
        }
        assert!(!visible.is_empty(), "{label} 未提交 {path}");
        if *path == "/redoil.ani" {
            let [first, second] = visible[..] else {
                anyhow::bail!("{label} 地面两遍应各提交一次油迹，实际为 {visible:?}");
            };
            assert_eq!(scene.states[first].position, scene.states[second].position);
            let a = scene.players[first].as_ref().context("缺油迹首遍动画")?;
            let b = scene.players[second].as_ref().context("缺油迹次遍动画")?;
            assert_eq!(a.state.frame, b.state.frame);
            assert_eq!(a.visual().rgba, b.visual().rgba);
            assert_eq!(a.visual().scale, b.visual().scale);
            // 6B82A0 不区分地面遍的阶段。第八帧插值时，撤掉第二遍会改变半透明区域的颜色。
            if label.ends_with("-fade") {
                assert_eq!(a.state.frame, 7);
                assert!((1..255).contains(&a.visual().rgba[3]));
                scene.states[second].visible = false;
                let mut once = Canvas::desktop()?;
                scene.render(assets, font, &mut once)?;
                assert!(once.pixels != full.pixels, "{label} 次遍没有影响淡出");
                scene.states[second].visible = true;
            }
        }
        if n == 0 {
            let x = scene.states[visible[0]].position[0];
            let inset = full.ime_origin_x();
            wide_effects_test::check_region(
                scene,
                assets,
                font,
                &full,
                [-inset, 0, x + inset, full.height as i32],
            )?;
        }
        for &i in &visible {
            scene.states[i].visible = false;
        }
        let mut without = Canvas::desktop()?;
        scene.render(assets, font, &mut without)?;
        assert!(without.pixels != full.pixels, "{label} {path} 不可见");
        for i in visible {
            scene.states[i].visible = true;
        }
    }
    Ok(full)
}

/// 同一片油迹前后各取一个站位。分离站在油迹上的角色和油迹，验证鞋面实际覆盖的像素。
fn oil_feet(
    room: &mut DungeonScene,
    active: &mut ActiveCharacter,
    apc: bool,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    label: &str,
) -> Result<()> {
    let (actor, ch) = if apc {
        (
            &room.combat.battle.apcs[0].player,
            &room.combat.apc_views[0].character,
        )
    } else {
        (&active.player, &room.view.character)
    };
    let prefix = format!("appearance-{}-{}-", ch.slot, ch.name);
    let [x, y, _] = std::iter::once(&active.player)
        .chain(room.combat.battle.apcs.iter().map(|a| &a.player))
        .flat_map(|p| &p.objects.instances)
        .find(|o| !o.dead && o.definition.index == 50750)
        .context("缺少落地油迹")?
        .position();
    let original = [
        actor.runtime.physics.axes[0].position,
        actor.runtime.physics.axes[1].position,
    ];
    let place = |room: &mut DungeonScene, active: &mut ActiveCharacter, [x, y]: [f32; 2]| {
        let actor = if apc {
            &mut room.combat.battle.apcs[0].player
        } else {
            &mut active.player
        };
        actor.runtime.physics.axes[0].position = x;
        actor.runtime.physics.axes[1].position = y;
    };
    for (side, dy) in [("back", -6), ("front", 6)] {
        place(room, active, [x as f32, (y + dy) as f32]);
        let label = format!("{label}-feet-{side}");
        let mut scene = room.scene(assets, font, active)?;
        let full = frame(&mut scene, assets, font, retained, &label, &[])?;
        let mut body = Vec::new();
        let mut oils = Vec::new();
        for (i, control) in scene.document.controls.iter().enumerate() {
            if !scene.states[i].visible {
                continue;
            }
            if control.name.starts_with(&prefix) {
                body.push(i);
            }
            if control
                .strings
                .first()
                .is_some_and(|s| s.ends_with("/redoil.ani"))
            {
                oils.push(i);
            }
        }
        let [_, _] = oils[..] else {
            anyhow::bail!("{label} 油迹层数量不符 {oils:?}")
        };
        let first = *body.first().context("没有角色外观")?;
        let [cx, cy] = scene.states[first].position;
        for &oil in &oils {
            assert_eq!(cy - scene.states[oil].position[1], dy, "{label}");
            assert!(
                scene.document.controls[oil].name.contains("-ground-"),
                "{label}"
            );
            assert!(oil < first, "{label} 油迹晚于角色绘制");
        }
        wide_effects_test::check_region(
            &mut scene,
            assets,
            font,
            &full,
            [cx - 32, cy - 10, 64, 16],
        )?;

        for &i in &oils {
            scene.states[i].visible = false;
        }
        let mut feet = Canvas::desktop()?;
        scene.render(assets, font, &mut feet)?;
        for i in body {
            scene.states[i].visible = false;
        }
        let mut bare = Canvas::desktop()?;
        scene.render(assets, font, &mut bare)?;
        for i in oils {
            scene.states[i].visible = true;
        }
        let mut spill = Canvas::desktop()?;
        scene.render(assets, font, &mut spill)?;

        // 半透明边缘会掺入底色。只统计油迹和鞋面均改变了背景且最终保留原鞋色的交叠像素。
        let mut shoes = 0;
        let mut oil_visible = 0;
        for row in cy - 10..cy + 6 {
            for column in cx - 32..cx + 32 {
                let i = row as usize * full.width + (column + full.ime_origin_x()) as usize;
                if spill.pixels[i] == bare.pixels[i] || feet.pixels[i] == spill.pixels[i] {
                    continue;
                }
                if feet.pixels[i] != bare.pixels[i] && full.pixels[i] == feet.pixels[i] {
                    shoes += 1;
                }
                if feet.pixels[i] == bare.pixels[i] && full.pixels[i] == spill.pixels[i] {
                    oil_visible += 1;
                }
            }
        }
        assert!(
            shoes > 0 && oil_visible > 0,
            "{label} 鞋面={shoes} 油迹={oil_visible}"
        );
    }
    place(room, active, original);
    Ok(())
}

/// 对照和联动使用同一房间和镜头。角色相向站立，留出飞行距离。
fn setup(assets: &mut Assets, apc: bool) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut room, mut active) =
        benchmark_room::setup_monsters(assets, 0, 0, benchmark_room::LORIEN)?;
    let [x, y] = room.world.ground_position([140, 330]);
    active.player.runtime.physics.axes[0].position = x as f32;
    active.player.runtime.physics.axes[1].position = y as f32;
    active.player.runtime.resources.facing = MovementDirection::Right;
    if apc {
        let at = room.world.ground_position([500, 330]);
        room.combat.battle.apcs.push(kuran(assets, &active, at)?);
        room.combat.battle.install_control(active.actor_id, None, 0);
        room.combat.prepare_apc_views(assets)?;
    }
    Ok((room, active))
}

/// 两次投掷相隔到前一次爆炸完全消失。油迹单独铺开、停留至自然消失，不靠点燃产生可见图像。
#[test]
fn throw_item_layers() -> Result<()> {
    crate::town::mobile::configure_desktop();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    for apc in [false, true] {
        let (mut room, mut active) = setup(&mut assets, apc)?;
        let mut retained = Canvas::desktop()?;
        assert_eq!((retained.width, retained.height), (854, 480));
        let mut times = Default::default();
        let mut now = 0;
        for (item, key, parent, child) in [(6012, 10, 50100, 50200), (6005, 11, 50700, 50750)] {
            if apc {
                room.combat.battle.apcs[0]
                    .ai
                    .select(key, now)
                    .context("库兰缺少投掷键")?;
            } else {
                room.used_stackable(&mut active, &assets.pvf, item, now, &mut times)?;
            }
            let start = now;
            let mut seen = std::collections::BTreeSet::new();
            let mut fade_at = None;
            while now - start < 25_000 {
                let step = if now - start < 3000 { 20 } else { 500 };
                now = fade_at
                    .filter(|&t| now < t && t < now + step)
                    .unwrap_or(now + step);
                active.player.update(now, &Default::default(), None)?;
                let actor = if apc {
                    let battle = &mut room.combat.battle;
                    let map = room.world.collision_map();
                    battle.update(&mut active.player, map, now, &[])?;
                    battle.create_apc_objects(&assets.pvf, map, &mut active.player, &[], now)?;
                    &mut battle.apcs[0].player
                } else {
                    &mut active.player
                };
                actor.advance_particles(&assets.pvf)?;
                let current = actor.objects.instances.iter().find(|o| {
                    !o.dead && (o.definition.index == parent || o.definition.index == child)
                });
                let (phase, layers): (&str, &[&str]) = if let Some(o) = current {
                    assert_eq!(o.motion.right, !apc, "投掷方向 {item} {now}");
                    let age = now - o.motion.spawn.at;
                    match o.definition.index {
                        50100 if o.animation_path().ends_with("/bombland.ani") => {
                            ("land", &["/bombland.ani"])
                        }
                        50100 if age >= 100 => ("fly", &["/bombfly.ani"]),
                        50200 if age >= 40 => (
                            "explode",
                            &[
                                "/earthquake.ani",
                                "/earthquakering.ani",
                                "/flybombflash.ani",
                                "/firehit",
                            ],
                        ),
                        50700 if age >= 100 => ("fly", &["/redoilflask.ani"]),
                        50750 if age >= 700 => {
                            let [oil] = o.object_layers() else {
                                anyhow::bail!("一次投掷只持有一个 RedOil 动画时钟");
                            };
                            let begin = oil.clock.GetFrameStartTime(7);
                            let half = (oil.clock.GetFrameStartTime(8) - begin) / 2;
                            let target = o.motion.spawn.at + begin + half;
                            fade_at = Some(target);
                            if now == target {
                                assert_eq!(oil.clock.frame, Some(7));
                                assert_eq!(oil.clock.frame_elapsed_ms(), half);
                                ("fade", &["/redoil.ani"])
                            } else {
                                ("oil", &["/redoil.ani"])
                            }
                        }
                        50750 if age >= 60 => ("break", &["/redoil.ani", "/redoilflaskpiece"]),
                        _ => continue,
                    }
                } else if seen.len() == 3 + usize::from(item == 6005) {
                    ("end", &[])
                } else {
                    continue;
                };
                if !seen.insert(phase) {
                    continue;
                }
                let label = format!("{}-{item}-{phase}", if apc { "606" } else { "player" });
                frame(
                    &mut room.scene(&mut assets, &mut font, &active)?,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &label,
                    layers,
                )?;
                if phase == "oil" {
                    oil_feet(
                        &mut room,
                        &mut active,
                        apc,
                        &mut assets,
                        &mut font,
                        &mut retained,
                        &label,
                    )?;
                }
                if phase == "end" {
                    break;
                }
            }
            assert!(seen.contains("end"), "库兰={apc} {item} {seen:?}");
        }
    }
    Ok(())
}

/// 先投 4.key 再投 3.key，按实际判交推进油迹，检查爆弹与油迹产生的粒子各自贡献画面。
#[test]
fn throw_item_combo() -> Result<()> {
    crate::town::mobile::configure_desktop();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) = setup(&mut assets, true)?;
    let mut retained = Canvas::desktop()?;
    assert_eq!((retained.width, retained.height), (854, 480));
    let mut armed = false;
    let mut ignited = None;
    for now in (0..=5000).step_by(20) {
        let battle = &mut room.combat.battle;
        if now == 0 || now == 1200 {
            battle.apcs[0]
                .ai
                .select(if now == 0 { 11 } else { 10 }, now)
                .context("库兰缺少投掷键")?;
        }
        active.player.update(now, &Default::default(), None)?;
        let map = room.world.collision_map();
        battle.update(&mut active.player, map, now, &[])?;
        battle.create_apc_objects(&assets.pvf, map, &mut active.player, &[], now)?;
        let actor = &mut battle.apcs[0].player;
        actor.advance_particles(&assets.pvf)?;
        let has = |id| {
            actor
                .objects
                .instances
                .iter()
                .any(|o| !o.dead && o.definition.index == id)
        };
        let (label, layers): (&str, &[&str]) = if !armed && has(50750) && has(50100) {
            armed = true;
            ("combo-armed", &["/redoil.ani", "/bombfly.ani"])
        } else if ignited.is_none()
            && actor
                .objects
                .instances
                .iter()
                .any(|o| o.target_controlled_field())
        {
            assert!(armed && !has(50750) && has(50200));
            let count = actor
                .objects
                .instances
                .iter()
                .filter(|o| o.target_controlled_field())
                .count();
            assert!((2..=4).contains(&count));
            ignited = Some((now, has(40002), has(40003) || has(40006)));
            continue;
        } else if let Some((start, ..)) = ignited
            && now - start == 40
        {
            assert!(has(50200));
            (
                "combo",
                &["/earthquake.ani", "/earthquakering.ani", "/firehit"],
            )
        } else if let Some((start, blast, floor)) = ignited
            && now - start >= 260
        {
            assert!(has(50200));
            // 6B81A4 在三种后继中逐个抽取。按本次实际出现的种类逐层验像素。
            match (blast, floor) {
                (true, true) => (
                    "combo-fire",
                    &[
                        "/earthquake.ani",
                        "/fireexplosionparticle",
                        "/firemissileparticlefloor",
                    ],
                ),
                (true, false) => ("combo-fire", &["/earthquake.ani", "/fireexplosionparticle"]),
                (false, true) => (
                    "combo-fire",
                    &["/earthquake.ani", "/firemissileparticlefloor"],
                ),
                _ => anyhow::bail!("未识别点燃后的地火和爆炸对象"),
            }
        } else {
            continue;
        };
        frame(
            &mut room.scene(&mut assets, &mut font, &active)?,
            &mut assets,
            &mut font,
            &mut retained,
            label,
            layers,
        )?;
        if label == "combo-fire" {
            return Ok(());
        }
    }
    anyhow::bail!("未观察到库兰爆弹引燃油迹，投弹={armed} 点燃={ignited:?}")
}

/// 原 012f.map 登记 606。由库兰用第四个道具，玩家从油迹的两侧经过，检查跨角色的地面绘制顺序。
#[test]
fn throw_item_tower_oil() -> Result<()> {
    crate::town::mobile::configure_desktop();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) = tower_actor_test::tower_room(&mut assets, 12)?;
    let battle = &mut room.combat.battle;
    battle.install_control(active.actor_id, None, 0);
    let ku = &mut battle.apcs[0];
    assert_eq!(ku.info.monster_index, 606);
    ku.ai = Controller::new(ku.ai.scripts.clone(), i32::MAX);
    ku.player.runtime.resources.facing = MovementDirection::Left;
    ku.ai.select(11, 0).context("库兰缺少燃烧瓶按键")?;
    for now in (0..=4000).step_by(20) {
        active.player.update(now, &Default::default(), None)?;
        let map = room.world.collision_map();
        battle.update(&mut active.player, map, now, &[])?;
        battle.create_apc_objects(&assets.pvf, map, &mut active.player, &[], now)?;
        let actor = &mut battle.apcs[0].player;
        actor.advance_particles(&assets.pvf)?;
        if let Some(oil) = actor
            .objects
            .instances
            .iter()
            .find(|o| !o.dead && o.definition.index == 50750 && now - o.motion.spawn.at >= 700)
        {
            let [x, y, _] = oil.position();
            room.world.follow_world([x, y]);
            return oil_feet(
                &mut room,
                &mut active,
                false,
                &mut assets,
                &mut font,
                &mut Canvas::desktop()?,
                "tower-12-kuran",
            );
        }
    }
    anyhow::bail!("死亡之塔第十二层没有生成库兰的油迹")
}
