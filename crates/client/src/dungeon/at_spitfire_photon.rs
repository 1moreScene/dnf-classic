//! 光子爆弹 53 使用洛兰、按键设备和实际 OBJ。按弹体高度和 ANI 时钟采样各阶段，逐像素对照保留画布。
use super::*;
use crate::{
    canvas::Canvas,
    font::Font,
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Ended, Moved, Started},
};
use std::path::Path;

/// 角色动作、粒子和副本物件的每一帧都由同一场景时钟推进。
fn play(
    assets: &mut Assets,
    font: &mut Font,
    mobile: bool,
    right: bool,
    output: Option<&Path>,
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
        (retained.width, retained.height),
        (if mobile { 1067 } else { 854 }, 480)
    );
    let (mut room, mut active) = at_spitfire_test::setup(assets, 53, right)?;
    let mut ui = room.scene(assets, font, &active)?;
    ui.touch_controls = true;
    ui.hud_right_reserve = if mobile { 42 } else { 0 };
    let mut pad = Pad::default();
    pad.enabled = true;
    pad.prepare(&ui, Some(Mode::Battle(5)), false, 5);
    let mut keys = BindingInputContext::default();
    let mut sent = false;
    let mut charged = false;
    let mut captured = std::collections::BTreeSet::new();
    let mut particles = 0;
    let mut short_press = false;
    let mut landed = false;
    let mut height = None;
    let mut ground = None;
    let mut fade = None;
    let s = &active.player.runtime.skills.skills[&53];
    let end =
        s.level_data(6, s.level, None) + s.static_data(1, None) + s.static_data(2, None) + 4000;
    for now in (0..=end).step_by(20) {
        let p = &mut active.player;
        if mobile {
            ui.elapsed_ms = now as u64;
            let (order, geometry) = pad.ring_layout();
            pad.rings.sync(p, true, order, geometry);
            pad.sync_context(&ui, p, true);
            let slot = pad.rings.groups()[0].slots[0].as_ref().unwrap();
            assert_eq!(slot.id, 53);
            let [x, y, d] = geometry[0];
            let point = Some([x, y - d / 3]);
            if now == 20 {
                at_spitfire_test::touch(&mut pad, 0, true);
            }
            if now == 60 {
                assert!(!p.skill_hold(53).unwrap().active);
                assert!(pad.event(3, Started, Some([x, y])));
                assert!(pad.event(3, Moved, point));
            }
            if charged && !sent {
                assert!(pad.event(3, Ended, point));
                sent = true;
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
        }
        let map = room.world.collision_map();
        p.update(now, &held, Some(map))?;
        p.apply_local_notifications()?;
        let hold = p.skill_hold(53).unwrap();
        charged |= hold.active && hold.progress == 1.;
        short_press |= hold.active;
        let battle = &mut room.combat.battle;
        battle.update(p, map, now, &[])?;
        p.advance_particles(&assets.pvf)?;
        battle.finish_solo_frame()?;
        particles = particles.max(p.particles.particles.len());
        let mut focus = p.runtime.position();
        let mut phase = if hold.active && charged {
            Some("full")
        } else if hold.active {
            Some("ready")
        } else {
            None
        };
        let area = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 22258);
        if let Some(o) = area {
            focus = o.position();
            if !o.attack_enabled {
                let z = *height.get_or_insert(focus[2]);
                phase = Some(if focus[2] <= z / 2 { "flight" } else { "bullet" });
            } else {
                landed = true;
                let path = o
                    .attached
                    .first()
                    .context("missing ATNapalmBomb area")?
                    .path
                    .to_ascii_lowercase();
                phase = if path.ends_with("areaappear1.ani") {
                    Some("appear")
                } else if path.ends_with("area1.ani") {
                    // 爆炸独立退场后采样纯持续区，避免闪光覆盖画面。
                    let age = now - *ground.get_or_insert(now);
                    let settled = age >= o.level / 2
                        && !p.objects.instances.iter().any(|item| item.definition.index == 22259);
                    Some(if settled { "sustain" } else { "area" })
                } else if path.ends_with("areadisappear1.ani") {
                    let age = now - *fade.get_or_insert(now);
                    let half = o.attached[0].clock.clip.duration_ms() / 2;
                    Some(if age >= half { "fade" } else { "disappear" })
                } else {
                    None
                };
            }
        } else if landed && p.particles.particles.is_empty() {
            phase = Some("end");
        }
        let Some(label) = phase.filter(|key| captured.insert(*key)) else {
            continue;
        };
        room.world.follow_world([focus[0], focus[1]]);
        let mut scene = room.scene(assets, font, &active)?;
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let mut full = canvas()?;
        scene.render(assets, font, &mut full)?;
        assert!(retained.pixels == full.pixels, "53 {label} t={now}");
        let [x, y] = room.world.screen_position(focus, Layer::Normal);
        let inset = full.ime_origin_x();
        let left = (x - 100).clamp(-inset, full.width as i32 - inset - 200);
        wide_effects_test::check_region(
            &mut scene,
            assets,
            font,
            &full,
            [left, (y - 150).clamp(0, 200), 200, 280],
        )?;
        if let Some(dir) = output {
            full.save(&dir.join(format!(
                "53-{}-{}-{label}-{now}.png",
                full.width,
                u8::from(right)
            )))?;
        }
        if label == "end" {
            break;
        }
    }
    assert_eq!(charged, mobile);
    assert!(short_press && particles > 0);
    for stage in ["ready", "bullet", "flight", "appear", "area", "sustain", "disappear", "fade", "end"] {
        assert!(captured.contains(stage), "{stage} {captured:?}");
    }
    active.player.leave_room_objects(end)?;
    active.player.place_in_scene(1234, end, [420, 340])?;
    assert!(active.player.objects.instances.is_empty());
    Ok(())
}

/// 键盘点按与手机长按分别检查左右朝向、蓄满、射击和三组区域动画。
#[test]
fn at_spitfire_photon_render() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for pack in [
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
        assets.mount(pack)?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os("DNF_AT_SPITFIRE_FRAMES").map(std::path::PathBuf::from);
    if let Some(path) = &dir {
        std::fs::create_dir_all(path)?;
    }
    for right in [true, false] {
        for mobile in [false, true] {
            play(&mut assets, &mut font, mobile, right, dir.as_deref())?;
        }
    }
    Ok(())
}
