//! 在洛兰的同一房间内对照格斗家、召唤物、原生 OBJ 与 PTL 的真实像素及回收。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::{
    character::movement::MovementDirection, input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use std::path::Path;
#[path = "fighter_skill_render_test/brawler_test.rs"]
mod brawler;
#[path = "fighter_skill_render_test/brawler_grab_test.rs"]
mod brawler_grab;
#[path = "fighter_skill_render_test/grappler_test.rs"]
mod grappler;
#[path = "fighter_skill_render_test/striker_test.rs"]
mod striker;
#[path = "fighter_skill_render_test/striker_combo_test.rs"]
mod striker_combo;
#[path = "fighter_skill_render_test/striker_status_test.rs"]
mod striker_status;
#[path = "fighter_skill_render_test/strongest_test.rs"]
mod strongest;
#[path = "fighter_skill_render_test/status_icons_test.rs"]
mod status_icons;

/// 格斗家技能共用同一个离屏资源入口，挂载与副本一致的角色和技能清单。
fn fighter_resources(root: &Path) -> Result<Assets> {
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    for name in [
        "fighter-skill-resources.json",
        "nen-skill-resources.json",
        "grappler-resources.json",
        "grappler-storm-resources.json",
        "brawler-skill-resources.json",
        "striker-skill-resources.json",
        "counted-gauge-resources.json",
        "common-skill-resources.json",
        "character-effects-resources.json",
        "dungeon-noirpera-apc-resources.json",
    ] {
        assets.mount(name)?;
    }
    Ok(assets)
}

/// 从实际角色构造器取得格斗家 CHR 和外观，保留测试地图、镜头和地表碰撞。
fn setup(assets: &mut Assets, skill: u8, right: bool) -> Result<(DungeonScene, ActiveCharacter)> {
    setup_job(assets, skill, right, 0)
}

/// 用同一个房间分别加载转职前和气功师的技能表，不共享上一轮的 OBJ 或粒子。
fn setup_job(
    assets: &mut Assets,
    skill: u8,
    right: bool,
    growth: u8,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut room, mut actor) = room_fixture_test::setup(assets, 0)?;
    room.combat.battle.monsters.clear();
    room.combat.battle.install_control(actor.actor_id, None, 0);
    let [x, y] = room.world.ground_position([320, 340]);
    room.world.follow_world([x, y]);
    let mut p =
        PlayerCharacter::load_job(&assets.pvf, 1, [x as f32, y as f32, 0.], 0, 0, 60, growth)?;
    p.runtime.network_identity = Some([0x111, actor.actor_id]);
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    if growth == 1 {
        p.install_skills(
            &assets.pvf,
            &[
                [8, 4],
                [12, 5],
                [15, 1],
                [16, 1],
                [30, 5],
                [31, 1],
                [36, 1],
                [40, 1],
                [42, 5],
                [67, 1],
                [69, 1],
                [78, 1],
                [79, 1],
                [90, 1],
            ],
        )?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 50,
                ..Default::default()
            });
        p.runtime.skill_input.entries.fill(None);
    } else {
        p.install_skills(&assets.pvf, &[[skill, 1]])?;
    }
    p.runtime.skill_input.entries[0] = Some(i32::from(skill));
    let mut ch = room.view.character.clone();
    ch.job = 1;
    ch.growth = growth;
    ch.level = 60;
    ch.appearance.clear();
    room.view = ActorView::prepare(assets, &mut p, ch)?;
    actor.player = p;
    Ok((room, actor))
}

/// 仅在同帧差分中隐藏技能层、投射物、沙粒及分身，不移走角色或改动其动作。
fn difference(
    room: &mut DungeonScene,
    actor: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    file: &Path,
) -> Result<usize> {
    let mut full = Canvas::mobile()?;
    let mut scene = room.scene(assets, font, actor)?;
    scene.render(assets, font, &mut full)?;
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    ensure!(
        full.pixels == retained.pixels,
        "Fighter retained frame mismatch: {}",
        file.display()
    );
    let monsters = std::mem::take(&mut room.combat.battle.monsters);
    let p = &mut actor.player;
    let objects = std::mem::take(&mut p.objects);
    let particles = std::mem::take(&mut p.particles);
    let layers = std::mem::take(&mut p.effects.animations);
    let common = std::mem::take(&mut p.runtime.common_skills);
    let mut base = Canvas::mobile()?;
    room.scene(assets, font, actor)?
        .render(assets, font, &mut base)?;
    let p = &mut actor.player;
    p.effects.animations = layers;
    p.runtime.common_skills = common;
    p.particles = particles;
    p.objects = objects;
    room.combat.battle.monsters = monsters;
    let pixels = full
        .pixels
        .iter()
        .zip(&base.pixels)
        .filter(|(a, b)| a != b)
        .count();
    if file.exists() {
        std::fs::remove_file(file)?;
    }
    full.save(file)?;
    Ok(pixels)
}

/// 两侧朝向通过实际快捷键、状态队列、动画、召唤工厂、对象场景和正式 Canvas 验证。
#[test]
fn fighter_skill_render_stages() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/fighter-skills/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = vec![];
    for right in [false, true] {
        for skill in [8u8, 12, 13, 86] {
            let (mut room, mut actor) = setup(&mut assets, skill, right)?;
            let mut retained = Canvas::mobile()?;
            let mut input = BindingInputContext::default();
            let mut summon_particles = dnf_game::particle_scene::ParticleScene::default();
            let end = if skill == 8 { 9200 } else { 2600 };
            let mut created = None;
            let mut active = false;
            let mut disappearing = false;
            for now in (0..=end).step_by(20) {
                let p = &mut actor.player;
                input
                    .primary
                    .set_key(p.skill_environment.bindings.shortcuts[0], now == 20);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut input, &mut p.runtime, true);
                let map = room.world.collision_map();
                p.update(now, &held, Some(map))?;
                p.apply_local_notifications()?;
                p.advance_particles(&assets.pvf)?;
                if skill == 8 {
                    let battle = &mut room.combat.battle;
                    battle.update(p, map, now, &[])?;
                    battle.resolve_monster_summons(
                        &assets.pvf,
                        map,
                        p,
                        &mut summon_particles,
                        now,
                    )?;
                }
                let count = p.objects.instances.len();
                let grains = p.particles.particles.len();
                let summons = room
                    .combat
                    .battle
                    .monsters
                    .iter()
                    .filter(|m| m.hp > 0)
                    .count();
                let visible = match skill {
                    8 => summons > 0,
                    13 => grains > 0,
                    _ => count > 0,
                };
                if visible {
                    created.get_or_insert(now);
                }
                let age = created.map_or(-1, |t| now - t);
                let phase = if now == 40 {
                    "start"
                } else if visible && !active && age >= 60 {
                    "active"
                } else if !disappearing
                    && (match skill {
                        8 => age >= 7000,
                        13 => age >= 0 && count == 0 && grains > 0,
                        _ => age >= 0 && count == 0,
                    })
                {
                    "end"
                } else if now == end {
                    "clean"
                } else {
                    continue;
                };
                let side = if right { "right" } else { "left" };
                let file = out.join(format!("{skill}-{side}-{phase}.png"));
                let pixels = difference(
                    &mut room,
                    &mut actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &file,
                )?;
                rows.push(
                    serde_json::json!({"skill":skill,"right":right,"phase":phase,"time":now,
                    "pixels":pixels,"objects":count,"particles":grains,"illusions":summons}),
                );
                if phase == "active" {
                    ensure!(pixels > 0, "invisible Fighter skill {skill} {side}");
                    active = true;
                }
                if phase == "end" {
                    disappearing = true;
                }
                if phase == "clean" {
                    ensure!(
                        count == 0 && grains == 0 && summons == 0 && pixels == 0,
                        "Fighter skill {skill} {side} left {count} objects, {grains} particles, {summons} summons and {pixels} pixels"
                    );
                }
            }
            ensure!(
                active && disappearing,
                "Fighter skill {skill} missing stage, right={right}, created={created:?}"
            );
        }
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}

/// 经快捷栏和动画时钟取样左右两向的起手、持续和消失，逐帧核对局部重绘和清房后的持有者。
#[test]
fn fighter_nen_render_stages() -> Result<()> {
    use dnf_game::character::state::CharacterState;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/nen-master/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = vec![];
    for right in [true, false] {
        for skill in [30u8, 31, 36, 69, 40, 42, 79, 12, 15, 16, 90, 67] {
            let (mut room, mut actor) = setup_job(&mut assets, skill, right, 1)?;
            actor.player.particles.quality = 2;
            let mut retained = Canvas::mobile()?;
            let mut input = BindingInputContext::default();
            let mut emitted = dnf_game::particle_scene::ParticleScene::default();
            let mut started = false;
            let mut visible = 0;
            let mut peak = [0usize; 3];
            let mut samples = 0;
            let mut previous = 0;
            let mut ready = false;
            let end = match skill {
                12 => 3800,
                90 => 8000,
                67 => 24000,
                40 if right => 33000,
                42 if right => 16000,
                69 => 9100,
                _ => 3200,
            };
            for now in (0..=end).step_by(20) {
                let p = &mut actor.player;
                let down = now == 20
                    || skill == 12 && (20..1800).contains(&now)
                    || skill == 67 && now == 3500;
                input
                    .primary
                    .set_key(p.skill_environment.bindings.shortcuts[0], down);
                if skill == 79 {
                    use dnf_game::character::input::LogicalKey;
                    let key = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
                    input.primary.set_key(key, now == 2200);
                }
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut input, &mut p.runtime, true);
                let map = room.world.collision_map();
                p.update(now, &held, Some(map))?;
                p.apply_local_notifications()?;
                p.advance_particles(&assets.pvf)?;
                if matches!(skill, 67 | 69) {
                    let battle = &mut room.combat.battle;
                    battle.update(p, map, now, &[])?;
                    battle.resolve_monster_summons(&assets.pvf, map, p, &mut emitted, now)?;
                }
                let state = p.runtime.action.state;
                started |= state != CharacterState::Standing;
                let summons = room
                    .combat
                    .battle
                    .monsters
                    .iter()
                    .filter(|m| m.hp > 0)
                    .count();
                let counts = [
                    p.objects.instances.len(),
                    p.particles.particles.len(),
                    summons,
                ];
                for i in 0..3 {
                    peak[i] = peak[i].max(counts[i]);
                }
                let count = counts.iter().sum::<usize>();
                let [cx, cy, _] = p.camera_position();
                room.world.follow_world([cx, cy]);
                let born = count > 0 && previous == 0;
                let gone = previous > 0 && count == 0;
                if gone {
                    ready = true;
                }
                previous = count;
                if matches!(now, 120 | 560 | 900 | 1280 | 1880 | 2260)
                    || now == end
                    || (born || gone) && samples < 10
                    || skill == 67 && matches!(now, 3300 | 3640 | 4180 | 19000)
                    || skill == 90 && matches!(now, 3600 | 5280 | 5600)
                    || skill == 79 && now == 2340
                {
                    let name = format!("{skill}-{}-{now}.png", u8::from(right));
                    let pixels = difference(
                        &mut room,
                        &mut actor,
                        &mut assets,
                        &mut font,
                        &mut retained,
                        &out.join(&name),
                    )?;
                    rows.push(serde_json::json!({"skill":skill,"right":right,"ms":now,"objects":counts,"pixels":pixels,"file":name}));
                    visible = visible.max(pixels);
                    samples += 1;
                }
            }
            eprintln!(
                "Nen skill={skill} right={right} peak={peak:?} changed={visible} retired={ready}"
            );
            ensure!(
                started && visible > 0,
                "no visible skill {skill}, right={right}"
            );
            if matches!(skill, 67 | 69) {
                ensure!(peak[2] > 0, "no summons {skill}");
            }
            if matches!(skill, 12 | 15 | 16 | 40 | 42 | 90) {
                ensure!(peak[0] > 0, "no OBJ {skill}");
            }
            // 一侧等待对象结束，另一侧保留罩和环绕，在其生效阶段切换房间。
            if matches!(skill, 12 | 15 | 16 | 67 | 69 | 90) || right && matches!(skill, 40 | 42) {
                ensure!(
                    ready && previous == 0,
                    "skill {skill} did not retire, right={right} count={previous}"
                );
            }
            let p = &mut actor.player;
            p.leave_room_objects(end + 20)?;
            p.place_in_room(
                room.entry.room().context("missing render room")?,
                end + 20,
                [320, 340],
            )?;
            ensure!(
                p.objects.instances.is_empty() && p.particles.particles.is_empty(),
                "retained object or particle {skill}"
            );
        }
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}

/// 按实际装备魔攻给千莲怒放充能，穿过螺旋念气场的命中、升档、二次按键与对象爆炸。
#[test]
fn fighter_nen_flower_blast_canvas() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/nen-master/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&assets.pvf)?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?;
    let weapon = dnf_protocol::player::EquippedItem {
        id: 29115,
        slot: 9,
        durability: 1,
        additional: 0,
        attribute: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let mut rows = vec![];
    for right in [true, false] {
        let (mut room, mut actor) = setup_job(&mut assets, 67, right, 1)?;
        let p = &mut actor.player;
        p.install_skills(&assets.pvf, &[[67, 1], [12, 5], [42, 5], [16, 16]])?;
        p.runtime.skill_input.entries[0] = Some(67);
        p.runtime.skill_input.entries[1] = Some(16);
        p.particles.quality = 2;
        let mut eq = rules.collect(&assets.pvf, &catalog, 1, std::slice::from_ref(&weapon))?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        eq.refresh_mastery(p)?;
        eq.install_attacks(&mut p.runtime.resources);
        let mut stats = p.runtime.attributes.clone();
        eq.apply(&mut stats)?;
        p.apply_growth_attributes(stats)?;
        p.on_attributes_changed(true, false)?;
        let mut retained = Canvas::mobile()?;
        let mut keys = BindingInputContext::default();
        let mut scene = dnf_game::particle_scene::ParticleScene::default();
        let mut blast = None;
        let mut petals = false;
        let mut field = false;
        let mut remaining = 50;
        for now in (0..=10400).step_by(20) {
            let p = &mut actor.player;
            for (i, down) in [matches!(now, 20 | 6200), now == 3200]
                .into_iter()
                .enumerate()
            {
                keys.primary
                    .set_key(p.skill_environment.bindings.shortcuts[i], down);
            }
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            let map = room.world.collision_map();
            p.update(now, &held, Some(map))?;
            p.apply_local_notifications()?;
            if let Some(items) = p.skill_environment.inventory.take_request() {
                let item = &items[0];
                remaining -= item.amount;
                p.skill_environment.inventory.refresh(false);
                p.skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: item.slot,
                        id: item.id,
                        additional: remaining,
                        ..Default::default()
                    });
            }
            p.advance_particles(&assets.pvf)?;
            let b = &mut room.combat.battle;
            b.update(p, map, now, &[])?;
            b.resolve_monster_summons(&assets.pvf, map, p, &mut scene, now)?;
            field |= p
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 21006);
            if blast.is_none()
                && p.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 21021)
            {
                blast = Some(now);
            }
            petals |= blast.is_some() && !p.particles.particles.is_empty();
            let age = blast.map(|born| now - born);
            if matches!(now, 2500 | 3800 | 4480 | 5400 | 6220 | 6340 | 7100 | 10400)
                || matches!(age, Some(0 | 120 | 300 | 500 | 820))
            {
                let counts = [
                    p.objects.instances.len(),
                    p.particles.particles.len(),
                    b.monsters.iter().filter(|m| m.hp > 0).count(),
                ];
                let name = format!("charged-{}-{now}.png", u8::from(right));
                let pixels = difference(
                    &mut room,
                    &mut actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &out.join(&name),
                )?;
                if now == 10400 {
                    ensure!(pixels == 0, "residual NenFlower pixels: {pixels}");
                }
                rows.push(serde_json::json!({"skill":67,"right":right,"ms":now,"objects":counts,"pixels":pixels,"file":name,"blast_age":age}));
            }
        }
        ensure!(
            field && remaining == 44 && blast.is_some() && petals,
            "missing charged blast right={right} field={field} stock={remaining} blast={blast:?} petals={petals}"
        );
        ensure!(
            room.combat.battle.monsters.is_empty()
                && actor.player.objects.instances.is_empty()
                && actor.player.particles.particles.is_empty(),
            "charged blast still present"
        );
    }
    std::fs::write(out.join("charged.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
