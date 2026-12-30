//! 天启者使用原武器层，在实际地图和触控 HUD 中观察准备、光球、转暗、激光、终结和移除。
use super::*;
use crate::{
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Cancelled, Ended, Moved, Started},
};
use dnf_game::input::BindingInputContext;

/// 选取当前实际的技能环方向，先取消再释放。
fn drag(pad: &mut Pad, end: crate::window::TouchPhase) {
    let (g, d, s) = pad
        .rings
        .groups()
        .iter()
        .find_map(|g| {
            g.slots
                .iter()
                .enumerate()
                .find_map(|(d, s)| s.as_ref().filter(|s| s.id == 84).map(|s| (g, d, s)))
        })
        .expect("天启之珠必须出现在已学习的技能中");
    assert_eq!(s.reason, None);
    assert!(!s.charge);
    let [x, y, size] = g.geometry;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][d];
    let pos = [x + dx * size / 3, y + dy * size / 3];
    assert!(pad.event(7, Started, Some([x, y])));
    assert!(pad.event(7, Moved, Some(pos)));
    assert!(pad.event(7, end, Some(pos)));
}

/// 用同一套角色和物件时钟生成两侧朝向，核对八束光裁剪与局部重绘。
#[test]
fn priest_awakening_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_common",
        "priest_awakening",
        "crusader-attacks",
        "crusader-blessings",
        "elementalist",
        "gunner-launcher",
        "nen-skill",
        "dungeon-monster-objects",
    ] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    assets.options.game.0[dnf_protocol::options::GameSettings::SKILL_CUTSCENE] = 1;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    for (number, item) in [35000, 35001, 35300, 35600, 35900, 36200]
        .into_iter()
        .enumerate()
    {
        let phone = number % 2 != 0;
        assets.touch_controls = phone;
        let canvas = || {
            if phone {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        let mut retained = canvas()?;
        assert_eq!(
            [retained.width, retained.height],
            [if phone { 1067 } else { 854 }, 480]
        );
        let (mut room, original) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.level = 60;
        ch.growth = 0x11;
        ch.appearance = dnf_protocol::default_appearance(4)?;
        if number == 0 {
            ch.appearance.retain(|s| s.slot != 9);
        } else {
            ch.appearance.iter_mut().find(|s| s.slot == 9).unwrap().item = item;
        }
        let weapon = assets.equipment()?.0[&item]
            .parameters
            .as_ref()
            .unwrap()
            .sub_type
            .unwrap();
        let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
        let mut details = benchmark_room::swordman_details(&assets, original.actor_id, 60)?;
        let record = dnf_game::character::attribute_record::AttributeRecord::for_level(
            &doc,
            60,
            ch.grow_type(),
        )?;
        details.stats = dnf_protocol::player::CharacterStats::new(record.wire(100))?;
        details.skills = vec![[84, 1], [86, 1]];
        if number == 0 {
            details.equipment.clear();
        } else {
            details.equipment[0].id = item;
            details.equipment[0].look = item;
        }
        let mut active =
            ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
        assert_eq!(active.bonuses.weapon_sub_type(), weapon);
        let owner = [0x111, active.actor_id];
        let p = &mut active.player;
        p.place_in_scene(0, 0, [x, y])?;
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.runtime.resources.facing = if phone {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        p.particles.quality = number % 3;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[dnf_protocol::skill::QUICK_SLOTS[0] as usize] = Some(84);
        let evidence: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/pvf-script/evidence/priest-awakening.json"
        )))?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: evidence["items"][0].as_i64().unwrap() as _,
                additional: evidence["items"][1].as_i64().unwrap() as _,
                ..Default::default()
            });
        p.objects.install_scene(owner, false, [].into());
        room.view = ActorView::prepare(&mut assets, p, ch.clone())?;
        let mut ui = crate::game_ui::GameUi::default();
        // 按训练场的本地 SKILL_INFO 绑定真实桌面键帽，触屏仍沿用同一角色快捷栏。
        let mut info = dnf_protocol::skill::SkillInfo::default();
        info.skills.push([
            dnf_protocol::skill::QUICK_SLOTS[0],
            84,
            p.runtime.skills.skills[&84].level.try_into()?,
        ]);
        info.validate()?;
        ui.bind(dnf_protocol::player::PlayerData {
            details: vec![details],
            skill_info: Some(info),
            ..Default::default()
        });
        let mut pad = Pad::default();
        pad.enabled = phone;
        let mut keys = BindingInputContext::default();
        if phone {
            let scene = room.scene(&mut assets, &mut font, &active)?;
            pad.prepare(&scene, Some(Mode::Battle(4)), false, 4);
            super::monk_driver::advance(&mut pad, &mut keys, &mut active.player, 0)?;
            drag(&mut pad, Cancelled);
            super::monk_driver::advance(&mut pad, &mut keys, &mut active.player, 10)?;
            assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
            drag(&mut pad, Ended);
        } else {
            active.player.update(0, &Default::default(), None)?;
        }
        let mut last = 0;
        let mut since = 0;
        let mut seen = Vec::new();
        let mut laser_visible = false;
        let mut change_frames = std::collections::BTreeSet::new();
        for now in (20..24000).step_by(40) {
            let p = &mut active.player;
            if phone {
                super::monk_driver::advance(&mut pad, &mut keys, p, now)?;
            } else {
                let b = &mut p.skill_environment.bindings;
                keys.primary.set_key(b.shortcuts[0], now == 20);
                let held = b.sample(&mut keys, &mut p.runtime, true);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
            }
            let phase = p
                .objects
                .instances
                .first()
                .and_then(|o| o.received_state)
                .unwrap_or(if last >= 6 { 7 } else { 1 });
            room.update_auras(&mut active, &assets.pvf, now)?;
            room.advance_skill_cutscene(&mut assets, &mut active, now, false)?;
            if phase != last {
                since = now;
                last = phase;
                seen.push(phase);
            } else if !matches!(now - since, 120 | 480 | 4800)
                && !(phase == 4 && matches!(now - since, 80 | 240))
            {
                continue;
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            if phase == 4 {
                crate::dungeon::wide_effects_test::check_flip_frames(
                    &scene,
                    &mut assets,
                    "apocalypse/change1.ani",
                    2..4,
                    &mut change_frames,
                )?;
            }
            if phone {
                pad.reserve_status_space(&mut scene);
                scene.touch_pad = pad.overlay()?;
                assert!(scene.touch_pad.is_some());
                // 5B60B0、A42BD0 同一帧的能力合并下栏图标，250 毫秒退场后不应留下速度图标。
                if matches!(phase, 1 | 3 | 5) && now - since == 480 {
                    let mut icons = scene
                        .touch_statuses
                        .iter()
                        .map(|s| s.icon_frame())
                        .collect::<Vec<_>>();
                    icons.sort_unstable();
                    let mut expected = vec![1, 2, 3, 4];
                    if phase == 3 {
                        expected.extend([0x36, 0x37]);
                    }
                    assert_eq!(icons, expected, "{item} {phase} {now}");
                }
            }
            ui.hud.update_gauges(now, active.status().gauges()?, None)?;
            ui.build_with_dungeon(
                &mut scene,
                &mut assets,
                &mut font,
                &ch,
                Some(&active.status()),
                Some(&room),
                |_, _, _| Ok(()),
            )?;
            scene.update_skill_slots(&mut active.player)?;
            if now >= 500 {
                let left = active.player.runtime.skills.skills[&84].remaining_cool_time(now);
                assert!(left > 0);
                if phone {
                    let slot = pad
                        .rings
                        .groups()
                        .iter()
                        .flat_map(|g| g.slots.iter().flatten())
                        .find(|v| v.id == 84)
                        .unwrap();
                    assert_eq!(slot.remaining_ms, left);
                } else {
                    let id = scene.find(&format!(
                        "hud:skill:{}",
                        dnf_protocol::skill::QUICK_SLOTS[0]
                    ))?;
                    let slot = serde_json::to_value(&scene.skill_slots[&id.index()])?;
                    assert_eq!(slot["icon"]["id"], 84);
                    assert_eq!(slot["icon"]["remaining_ms"], left);
                }
            }
            if now == 500 {
                let cut = scene.find("skill-cutscene")?.index();
                if phone {
                    assert!(cut < scene.hud_layout.first);
                } else {
                    assert!(cut >= scene.hud_layout.end);
                }
            }
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = canvas()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(retained.pixels == full.pixels, "{item} {phase} {now}");
            if number < 2
                && let Some(dir) = std::env::var_os("DNF_PRIEST_AWAKENING_FRAMES")
            {
                full.save(
                    &std::path::PathBuf::from(dir)
                        .join(format!("awakening-{}-{phase}-{now:05}.png", full.width)),
                )?;
            }
            if phase == 5 && now - since >= 120 {
                let object = &active.player.objects.instances[0];
                for n in (0..24).step_by(3) {
                    let id =
                        scene.find(&format!("priest-apocalypse-{}-{}-{n}", ch.slot, object.id))?;
                    let end = scene.find(&format!(
                        "priest-apocalypse-{}-{}-{}",
                        ch.slot,
                        object.id,
                        n + 2
                    ))?;
                    assert!(end.0 < id.0, "落点应先于空中光束绘制");
                    assert_eq!(scene.visual_clips[&id.0][2], retained.width as i32);
                    scene.set_visible(id, false)?;
                }
                let mut off = canvas()?;
                scene.render(&mut assets, &mut font, &mut off)?;
                laser_visible |= full.pixels != off.pixels;
            }
            if phase == 7 {
                break;
            }
        }
        assert_eq!(seen, [1, 2, 3, 4, 5, 6, 7], "{item}");
        assert!(
            (0..=2).all(|n| change_frames.contains(&n)),
            "{change_frames:?}"
        );
        assert!(laser_visible, "{item}");
    }
    Ok(())
}
