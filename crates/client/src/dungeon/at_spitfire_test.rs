//! 战争女神实际副本在桌面与移动宽屏的施法、放电、爆炸和退场。
use super::*;
use crate::{canvas::Canvas, font::Font};
use crate::{
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Cancelled, Ended, Moved, Started},
};
use dnf_game::character::{
    attribute_record::AttributeRecord, movement::MovementDirection, state::CharacterState,
};
use dnf_protocol::player::CharacterStats;
use std::path::Path;

/// 使用正式入场和 EQU 属性安装，镜头及地图沿用洛兰的初始房间。
pub(super) fn setup(
    assets: &mut Assets,
    skill: u8,
    right: bool,
) -> Result<(DungeonScene, ActiveCharacter)> {
    setup_targets(assets, skill, right, 0)
}

/// 画面比较和混合命中回归共用同一角色与初始房间，后者登记实际受体。
pub(super) fn setup_targets(
    assets: &mut Assets,
    skill: u8,
    right: bool,
    count: u16,
) -> Result<(DungeonScene, ActiveCharacter)> {
    // 地图在入场时已推进首批粒子。与角色伤害时钟一起固定，防止每种武器的洛兰背景不同。
    assets.particle_random = dnf_game::particle_scene::ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    let (mut room, old) = benchmark_room::setup_monsters(assets, 0, count, benchmark_room::LORIEN)?;
    let mut ch = room.view.character.clone();
    let job = 5;
    let weapon = 31709;
    ch.job = job;
    ch.growth = 0x14;
    ch.level = 60;
    ch.appearance = dnf_protocol::default_appearance(job)?;
    let gun = ch
        .appearance
        .iter_mut()
        .find(|v| v.slot == 9)
        .context("missing gun")?;
    gun.item = weapon;
    gun.look = weapon;
    let mut details = room_fixture_test::swordman_details(assets, old.actor_id, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, job)?;
    details.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 4)?.wire(100))?;
    details.skills = vec![
        [57, 5],
        [98, 1],
        [99, 1],
        [78, 1],
        [48, 1],
        [90, 1],
        [53, 1],
        [76, 1],
    ];
    details.equipment[0].id = weapon;
    details.equipment[0].look = weapon;
    details.equipment[0].durability = 1;
    let mut active = ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
    room.combat.battle.install_control(active.actor_id, None, 0);
    // EMP 先按本次实际投掷距离给镜头留出空间。初始朝向相反时使用同一组镜像落点。
    let start = if skill == 98 {
        let range = active.player.runtime.skills.skills[&98].static_data(5, None);
        320 + if right { -range * 3 / 4 } else { range * 3 / 4 }
    } else {
        420
    };
    let [x, y] = room.world.ground_position([start, 340]);
    room.world.follow_world([x, y]);
    let p = &mut active.player;
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.runtime.damage.clock = || 0;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    assert!(p.runtime.teleport(room.world.collision_map(), [x, y, 0]));
    let entries = &mut p.runtime.skill_input.entries;
    let i = entries
        .iter()
        .position(|&id| id == Some(skill.into()))
        .context("missing shortcut")?;
    entries.swap(0, i);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 20,
            ..Default::default()
        });
    p.particles.quality = 2;
    p.objects
        .install_scene([0x111, active.actor_id], false, [].into());
    room.view = ActorView::prepare(assets, p, ch)?;
    Ok((room, active))
}

/// 通过当前布局、HUD 技能环与角色设备完成点击，不能用另一路径直接下发技能。
pub(super) fn touch(pad: &mut Pad, i: usize, cancel: bool) {
    let [x, y, d] = pad.ring_layout().1[0];
    let point = [
        [x, y - d / 3],
        [x + d / 3, y],
        [x, y + d / 3],
        [x - d / 3, y],
    ][i];
    assert!(pad.event(3, Started, Some([x, y])));
    assert!(pad.event(3, Moved, Some(point)));
    assert_eq!(pad.rings.groups()[0].selected, Some(i));
    assert!(pad.event(3, if cancel { Cancelled } else { Ended }, Some(point)));
}

/// 在手机逻辑画幅上按真实触控坐标操作，记录每阶段并复核保留绘制与裁剪。
fn replay(
    assets: &mut Assets,
    font: &mut Font,
    dir: Option<&Path>,
    right: bool,
    mobile: bool,
    skill: u8,
) -> Result<()> {
    let canvas = || {
        if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()
        } else {
            Canvas::desktop()
        }
    };
    assets.touch_controls = mobile;
    if mobile {
        assets.mount("skill-quickslot-resources.json")?;
        assets.mount("game-ui-resources.json")?;
    }
    let mut retained = canvas()?;
    assert_eq!(
        [retained.width, retained.height],
        [if mobile { 1067 } else { 854 }, 480]
    );
    let (mut room, mut actor) = setup(assets, skill, right)?;
    let mut keys = BindingInputContext::default();
    let mut pad = Pad::default();
    let mut ui = room.scene(assets, font, &actor)?;
    ui.touch_controls = true;
    ui.hud_right_reserve = if mobile { 42 } else { 0 };
    pad.enabled = true;
    pad.prepare(&ui, Some(Mode::Battle(5)), false, 5);
    let pos = pad.inspect().unwrap();
    let pair = |name: &str| [0, 1].map(|i| pos[name][i].as_i64().unwrap() as i32);
    let [x, y] = pair("center");
    let mut fired = std::collections::BTreeSet::new();
    let mut first = None;
    let mut last = None;
    let mut scope = None;
    let mut onset = None;
    let mut falling = false;
    let mut apex = 0;
    let mut frames = Vec::new();
    let mut active = false;
    let mut moved = false;
    let mut cooling = false;
    let mut repeat_ready = false;
    let mut repeat_wait = false;
    let mut attack = false;
    let mut ended = false;
    for now in (0..=22000).step_by(20) {
        room.dispatch_local(&mut actor, &assets.pvf)?;
        let p = &mut actor.player;
        p.skill_camera_origin(room.world.camera);
        if mobile {
            ui.elapsed_ms = now as u64;
            let (order, geometry) = pad.ring_layout();
            pad.rings.sync(p, true, order, geometry);
            pad.sync_context(&ui, p, true);
            let slot = pad.rings.groups()[0].slots[0]
                .as_ref()
                .context("missing wheel slot")?;
            assert_eq!(slot.id, skill as i32);
            cooling |= slot.remaining_ms > 0;
            // 起手技能仍在冷却，准星就绪时是免费接续，后坐阶段不能用快捷键超前开枪。
            if skill == 78
                && let Some(hud) = p.objects.instances.iter().find_map(|o| o.sniping_hud())
            {
                if !hud.appearing && slot.remaining_ms > 0 && slot.reason.is_none() {
                    repeat_ready = true;
                    assert_eq!(slot.mp, 0);
                    assert!(hud.gauge[1] >= hud.gauge[2]);
                }
                if hud.bullets[0] > 0 && hud.gauge[1] < hud.gauge[2] {
                    repeat_wait = true;
                    assert!(slot.reason.is_some());
                }
            }
            if now == 20 {
                touch(&mut pad, 0, true);
            }
            if now == 60 {
                assert!(!cooling && p.runtime.casting.is_none());
                touch(&mut pad, 0, false);
            }
            if skill == 78
                && let Some(t) = onset
            {
                let dt = now - t;
                if dt == 20 {
                    assert!(pad.event(1, Started, Some([x, y])));
                }
                if dt == 40 {
                    assert!(pad.event(1, Moved, Some([x + if right { 65 } else { -65 }, y])));
                }
                if dt == 740 {
                    assert!(pad.event(1, Cancelled, None));
                }
                if attack {
                    assert!(pad.event(2, Ended, None));
                    attack = false;
                }
                if dt % 300 == 100 && dt <= 7000 && p.runtime.casting.is_some() {
                    attack = pad.event(2, Started, Some(pair("attack")));
                    assert!(attack);
                }
            }
        } else {
            keys.primary
                .set_key(p.skill_environment.bindings.shortcuts[0], now == 60);
        }
        let mut input = pad.sample();
        if mobile {
            input.bind(&mut keys, &p.skill_environment.bindings);
        }
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        if mobile {
            input.apply_context(p, keys.primary.window_active);
            p.runtime
                .set_stick(input.stick.filter(|_| !held.is_empty()));
        }
        let map = room.world.collision_map();
        p.update(now, &held, Some(map))?;
        p.apply_local_notifications()?;
        let battle = &mut room.combat.battle;
        battle.update(p, map, now, &[])?;
        p.advance_particles(&assets.pvf)?;
        battle.finish_solo_frame()?;
        let mut packets = actor.drain_notifications();
        room.submit_frame(&mut actor, &mut packets)?;
        let p = &mut actor.player;
        apex = apex.max(p.particles.particles.len());
        let mut seen = Vec::new();
        let [px, py, _] = p.runtime.position();
        let mut focus = [px, py, 0];
        for o in &p.objects.instances {
            let i = o.definition.index;
            seen.push(i);
            if i == 22278 || i == 22281 {
                focus = o.position();
            }
            if i == 22245 && o.received_state == Some(3) {
                assert_eq!(p.runtime.resources.motions.object_damage_type(), Some(1));
                onset.get_or_insert(now);
                let origin = *scope.get_or_insert(o.position());
                moved |= o.position()[0] != origin[0];
            }
            if i == 22246 {
                fired.insert(o.id);
            }
            if matches!(i, 22278 | 22245 | 22253 | 22242) {
                first.get_or_insert(now);
            }
            if matches!(i, 22281 | 22246) {
                last.get_or_insert(now);
            }
        }
        active |= p.runtime.casting.is_some_and(|c| c.skill == skill as i32);
        let quiet = first.is_some()
            && seen.iter().all(|&i| i == 22279)
            && p.particles.particles.is_empty()
            && p.runtime.action.state == CharacterState::Standing;
        let done = quiet && last.is_some_and(|t| now - t > 1500);
        let descending = skill == 98 && !falling && (1..=180).contains(&focus[2]);
        falling |= descending;
        let [cx, cy, _] = p.camera_position();
        room.world.follow_world([cx, cy]);
        if let Some(zoom) = p.effects.zoom_frame(now) {
            room.world.apply_zoom(zoom, p.runtime.position());
        }
        if !done
            && !descending
            && now != 160
            && !first.is_some_and(|t| [60, 480, 1800].contains(&(now - t)))
            && !last.is_some_and(|t| [60, 240].contains(&(now - t)))
        {
            continue;
        }
        let mut scene = room.scene(assets, font, &actor)?;
        if skill == 78 {
            // 校验 22245 实际的控制席，确认 HUD、弹壳和火光都只画一次并随准星退出。
            let hud = actor
                .player
                .objects
                .instances
                .iter()
                .find_map(|o| o.sniping_hud());
            assert_eq!(
                scene.find("sniping-bar-0").is_ok(),
                hud.is_some(),
                "t={now}"
            );
            if let Some(hud) = hud {
                assert_eq!(scene.find("sniping-shell").is_ok(), hud.shell.is_some());
                assert_eq!(scene.find("sniping-flash").is_ok(), hud.flash.is_some());
                assert_eq!(scene.find("sniping-bullet-0").is_ok(), hud.bullets[1] > 0);
                // 67E9D2 的出现段右框另用 scope_frame，其余两侧用 40×40 单色图铺到视口。
                let view = scene.screen_view();
                for name in ["sniping-left", "sniping-right"] {
                    let Ok(id) = scene.find(name) else { continue };
                    let state = scene.state(id)?;
                    assert_eq!(state.alpha, hud.alpha);
                    if hud.appearing && name == "sniping-right" {
                        continue;
                    }
                    let [x, y] = state.position;
                    let (_, [w, h]) = state.image_transform.unwrap();
                    assert!(y <= 0 && y + (40. * h) as i32 >= retained.height as i32);
                    if name == "sniping-left" {
                        assert!(x <= view.left);
                    } else {
                        assert!(x + (40. * w) as i32 >= view.left + view.width);
                    }
                }
            }
        }
        let begin = std::time::Instant::now();
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let elapsed = begin.elapsed().as_micros();
        let mut full = canvas()?;
        scene.render(assets, font, &mut full)?;
        assert!(
            retained.pixels == full.pixels,
            "{skill} t={now} mobile={mobile}"
        );
        // 全黑瞄准遮罩可覆盖边缘，未遮罩的帧两边仍需显示地图。
        for (edge, mask) in [(0, "sniping-left"), (full.width - 1, "sniping-right")] {
            let first_pixel = full.pixels[edge];
            let solid = full
                .pixels
                .chunks_exact(full.width)
                .all(|row| row[edge] == first_pixel);
            if solid {
                assert_eq!(skill, 78, "t={now} edge={edge}");
                assert!(scene.find(mask).is_ok() && !done, "t={now} edge={edge}");
                assert_eq!(first_pixel & 0xffffff, 0, "t={now} edge={edge}");
            }
        }
        let [sx, sy] = room.world.screen_position(focus, Layer::Normal);
        let inset = full.ime_origin_x();
        let left = (sx - 100).clamp(-inset, full.width as i32 - inset - 200);
        wide_effects_test::check_region(
            &mut scene,
            assets,
            font,
            &full,
            [left, (sy - 150).clamp(0, 200), 200, 280],
        )?;
        let name = format!("{skill}-{}-{}-{now}", full.width, u8::from(right));
        if let Some(dir) = dir {
            full.save(&dir.join(format!("{name}.png")))?;
        }
        frames.push(serde_json::json!({"name":name,"objects":seen,"ms":now,"cpu_us":elapsed}));
        if done {
            ended = true;
            break;
        }
    }
    assert!(
        active && ended && (!mobile || cooling),
        "{skill} mobile={mobile} first={first:?} last={last:?} ended={ended} active={active} cooling={cooling}"
    );
    if skill == 78 {
        assert!(
            actor
                .player
                .runtime
                .resources
                .motions
                .object_damage_type()
                .is_none()
        );
        assert!(moved);
        assert!(repeat_ready && repeat_wait);
        let p = &mut actor.player;
        let count = p.runtime.skills.skills[&78].static_data(1, Some(&mut p.skill_environment));
        assert_eq!(fired.len(), count as usize);
    } else {
        assert!(apex > 0 && falling);
    }
    actor.player.leave_room_objects(23000)?;
    actor.player.place_in_scene(1234, 23000, [420, 340])?;
    assert!(actor.player.objects.instances.is_empty());
    if let Some(dir) = dir {
        std::fs::write(
            dir.join(format!(
                "{skill}-{}-{}.json",
                retained.width,
                u8::from(right)
            )),
            serde_json::to_vec_pretty(
                &serde_json::json!({"frames":frames,"peak_particles":apex,"shots":fired.len()}),
            )?,
        )?;
    }
    Ok(())
}

/// 同一套技能和镜头检验桌面及手机宽屏。
#[test]
fn at_spitfire_render() -> Result<()> {
    let output = "DNF_AT_SPITFIRE_FRAMES";
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in [
        "gunner-skill-resources.json",
        "gunner-spitfire-resources.json",
        "at_spitfire-resources.json",
        "common-skill-resources.json",
        "character-action-resources.json",
        "dungeon-noirpera-apc-resources.json",
        "dungeon-monster-actions-resources.json",
        "dungeon-monster-objects-resources.json",
        "dungeon-monsters-resources.json",
        "dungeon-death-actions-resources.json",
        "equipment-effect-resources.json",
    ] {
        assets.mount(manifest)?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os(output).map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }

    for right in [true, false] {
        for (mobile, skill) in [(false, 98), (true, 98), (true, 78)] {
            replay(&mut assets, &mut font, dir.as_deref(), right, mobile, skill)?;
        }
    }
    Ok(())
}
