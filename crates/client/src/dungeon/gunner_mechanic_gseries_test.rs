//! 洛兰空房内通过触屏技能环运行 79 → 80 → 放电 → 81 → 79，逐阶段比较宽屏全量与局部重绘。
use super::*;
use crate::{canvas::Canvas, font::Font, touch_pad::Pad, window::TouchPhase};
use std::{path::Path, time::Instant};

/// 三个方向共用同一个起点。绑定表写入实际的按下与抬起事件。
fn touch(
    p: &mut dnf_game::jobs::player::PlayerCharacter,
    pad: &mut Pad,
    index: usize,
) -> Result<()> {
    let mut geometry = [[0; 3]; 15];
    geometry[0] = [598, 304, 96];
    pad.rings
        .sync(p, true, std::array::from_fn(|i| i as u8), geometry);
    assert!(pad.rings.event(11, TouchPhase::Started, Some([598, 304])));
    let end = [[598, 254], [648, 304], [598, 354]][index];
    assert!(pad.rings.event(11, TouchPhase::Ended, Some(end)));
    Ok(())
}

/// 空房补入可受击且不可抓取的对手快照，验证光束定位、裁剪和再次指令召回。
fn opponent(p: &mut dnf_game::jobs::player::PlayerCharacter, right: bool) -> Result<()> {
    use dnf_game::{
        action::{Candidate, Key, Kind},
        passive_object::HoldTarget,
    };
    let owner = p.runtime.network_identity.context("missing actor")?;
    let target = [owner[0], owner[1] ^ 1];
    let scene = [owner, target].map(|id| {
        let mut position = p.runtime.position();
        if id != owner {
            position[0] += if right { 100 } else { -100 };
        }
        Candidate {
            key: Key::Character(id),
            network: Some(id),
            kind: Kind::Character(2),
            team: Some(i32::from(id[1])),
            position,
            right,
            level: 60,
            hp: Some(500),
            max: Some(500),
            mp: Some(500),
            alive: true,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        }
    });
    p.objects.install_scene(owner, false, scene.into());
    p.objects.hold_targets = [HoldTarget {
        key: Key::Character(target),
        height: 120,
        hittable: true,
        grabbable: false,
        grabbable_without_flag: false,
    }]
    .into();
    Ok(())
}

/// 只统计实际战斗更新和增量绘制的耗时，复核全量绘制和保存帧单独进行。
#[test]
fn gunner_mechanic_gseries_touch_render() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in [
        "gunner-skill",
        "gunner-mechanic",
        "common-skill",
        "character-action",
        "dungeon-noirpera-apc",
        "dungeon-monster-actions",
        "dungeon-monster-objects",
        "dungeon-monsters",
        "dungeon-death-actions",
        "equipment-effect",
    ] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os("DNF_MECHANIC_GSERIES_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    for right in [false, true] {
        let (mut room, mut actor) = mechanic_awakening_test::setup(&mut assets, right)?;
        let p = &mut actor.player;
        p.install_skills(&assets.pvf, &[[79, 7], [80, 5], [81, 1]])?;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[..3].copy_from_slice(&[Some(79), Some(80), Some(81)]);
        let mut pad = Pad::default();
        let mut keys = BindingInputContext::default();
        let mut retained = Canvas::desktop()?;
        assert_eq!([retained.width, retained.height], [854, 480]);
        let mut shown = [false; 10];
        let mut peak = 0;
        let mut updates = 0;
        let mut update_us = 0;
        let mut draw_us = 0;
        for now in (0..=60000).step_by(20) {
            let p = &mut actor.player;
            if (11500..=13600).contains(&now) {
                opponent(p, right)?;
            }
            if now == 18500 {
                let before = p.usage.mp.value;
                let mp = p.shortcut_status(79, 0).mp;
                assert!(mp > 0);
                p.usage.mp.value = mp - 1;
                assert_eq!(p.shortcut_status(79, 0).reason, Some("mp"));
                touch(p, &mut pad, 0)?;
                assert_eq!(pad.sample().shortcuts, 0);
                p.usage.mp.value = before;
            }
            let start = Instant::now();
            let press = match now {
                20 | 18600 => Some(0),
                1500 | 3100 => Some(1),
                10200 | 11500 | 13100 => Some(2),
                _ => None,
            };
            if let Some(index) = press {
                let status = p.shortcut_status(79 + index as i32, index);
                assert!(
                    status.reason.is_none(),
                    "触屏状态 t={now} {:?}",
                    status.reason
                );
                if now == 18600 {
                    assert!(status.mp > 0);
                }
                if matches!(now, 3100 | 11500 | 13100) {
                    assert_eq!(status.mp, 0);
                }
                touch(p, &mut pad, index)?;
            }
            let mut input = pad.sample();
            assert_eq!(
                input.shortcuts,
                press.map_or(0, |i| 1 << i),
                "触屏绑定 t={now}"
            );
            input.bind(&mut keys, &p.skill_environment.bindings);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            let map = room.world.collision_map();
            p.update(now, &held, Some(map))?;
            p.apply_local_notifications()?;
            room.combat.battle.update(p, map, now, &[])?;
            p.advance_particles(&assets.pvf)?;
            update_us += start.elapsed().as_micros();
            updates += 1;
            let objects = &p.objects.instances;
            peak = peak.max(objects.len());
            let count = |id: u32| {
                objects
                    .iter()
                    .filter(|o| !o.dead && o.definition.index == id)
                    .count()
            };
            let phase = if now == 80 {
                0
            } else if count(22247) == 1 && now > 18600 {
                6
            } else if count(22247) == 1 && !shown[1] {
                1
            } else if count(22248) > 0 {
                2
            } else if count(22250) == 3
                && objects.iter().any(|o| {
                    o.animation_path()
                        .to_ascii_lowercase()
                        .ends_with("attacknormal.ani")
                })
            {
                4
            } else if count(22250) == 3 && now > 2600 {
                3
            } else if count(22252) == 6 && now == 12000 {
                assert_eq!(
                    objects
                        .iter()
                        .filter(|o| o
                            .attached
                            .iter()
                            .any(|a| matches!(o.g3_layer(&a.clock), Some((_, true, true)))))
                        .count(),
                    2
                );
                8
            } else if count(22252) == 6 && now == 13600 {
                assert!(
                    !objects
                        .iter()
                        .any(|o| o.attached.iter().any(|a| o.g3_layer(&a.clock).is_some()))
                );
                9
            } else if count(22252) == 6 && now > 11200 {
                5
            } else if shown[6] && objects.is_empty() {
                7
            } else {
                continue;
            };
            if std::mem::replace(&mut shown[phase], true) {
                continue;
            }
            if matches!(phase, 1..=6 | 8 | 9) {
                for o in objects.iter().filter(|o| {
                    !o.dead && matches!(o.definition.index, 22247 | 22248 | 22250 | 22252)
                }) {
                    assert_eq!(
                        o.motion.right,
                        o.definition.index == 22252 || right,
                        "对象方向 t={now} id={}",
                        o.definition.index
                    );
                }
            }
            let start = Instant::now();
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            draw_us += start.elapsed().as_micros();
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(
                retained.pixels == full.pixels,
                "局部重绘 t={now} right={right}"
            );
            wide_effects_test::check_region(
                &mut scene,
                &mut assets,
                &mut font,
                &full,
                [188, 120, 246, 260],
            )?;
            if let Some(dir) = &dir {
                full.save(&dir.join(format!("gseries-{right}-{phase}-{now}.png")))?;
            }
            if phase == 7 {
                break;
            }
        }
        eprintln!(
            "G-series right={right} updates={updates} update_us={update_us} samples={} render_us={draw_us} peak={peak}",
            shown.iter().filter(|v| **v).count()
        );
        assert_eq!(shown, [true; 10]);
    }
    Ok(())
}
