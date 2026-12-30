//! 圣骑士攻击技能使用原角色、原武器层、正式技能环和地图绘制。持续按下的位置来自当前快捷槽。
use super::*;
use crate::{
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Cancelled, Ended, Moved, Started},
};
use dnf_game::{input::BindingInputContext, jobs::player::PlayerCharacter};

/// 由实际触控布局查找技能。非蓄力技能在松手时交付，矛在指针仍按住时交付。
fn select(pad: &mut Pad, id: i32) -> [i32; 2] {
    let (group, d, slot) = pad
        .rings
        .groups()
        .iter()
        .find_map(|group| {
            group
                .slots
                .iter()
                .enumerate()
                .find_map(|(d, s)| s.as_ref().filter(|s| s.id == id).map(|s| (group, d, s)))
        })
        .unwrap();
    assert_eq!(slot.reason, None);
    assert_eq!(slot.charge, id == 73);
    let [x, y, w] = group.geometry;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][d];
    let pos = [x + dx * w / 3, y + dy * w / 3];
    assert!(pad.event(7, Started, Some([x, y])));
    assert!(pad.event(7, Moved, Some(pos)));
    pos
}

/// 每个主动技能各检查左右两侧。保留画布逐像素比较起手、出手、物件换段和消失。
#[test]
fn priest_crusader_attack_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_common",
        "crusader-attacks",
        "crusader-blessings",
        "elementalist",
        "gunner-skill",
        "at_mechanic",
        "grappler",
        "grappler-storm",
        "striker-skill",
        "gunner-launcher",
        "nen-skill",
        "dungeon-monster-objects",
    ] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    for phone in [false, true] {
        assets.touch_controls = phone;
        let canvas = || {
            if phone {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        for (n, (id, item)) in [
            (27, 35000),
            (28, 35001),
            (43, 35300),
            (73, 35600),
            (74, 35900),
            (81, 36200),
        ]
        .into_iter()
        .enumerate()
        {
            let mut retained = canvas()?;
            assert_eq!(
                [retained.width, retained.height],
                [if phone { 1067 } else { 854 }, 480]
            );
            let (mut room, mut active) =
                benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
            let [x, y] = room.world.ground_position([420, 340]);
            room.world.follow_world([x, y]);
            let mut ch = room.view.character.clone();
            ch.job = 4;
            ch.level = 60;
            ch.growth = 1;
            ch.appearance = dnf_protocol::default_appearance(ch.job)?;
            if n == 0 {
                ch.appearance.retain(|s| s.slot != 9);
            } else {
                ch.appearance.iter_mut().find(|s| s.slot == 9).unwrap().item = item;
            }
            let kind = assets.equipment()?.0[&item]
                .parameters
                .as_ref()
                .unwrap()
                .sub_type
                .unwrap();
            let mut p = PlayerCharacter::load_job(
                &assets.pvf,
                4,
                [x as f32, y as f32, 0.],
                kind as usize,
                0,
                60,
                1,
            )?;
            let who = [0x111, active.actor_id];
            p.runtime.network_identity = Some(who);
            p.runtime.controlling = true;
            p.runtime.physics.locally_controlled = true;
            p.runtime.resources.facing = if phone {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
            p.particles.quality = n % 3;
            p.install_skills(&assets.pvf, &[[id as u8, 1]])?;
            p.runtime.skill_input.entries.fill(None);
            p.runtime.skill_input.entries[0] = Some(id);
            for (item, amount) in p.runtime.skills.skills[&id].consume_items(
                -1,
                p.runtime.skills.skills[&id].data.maximum_level,
                None,
            )? {
                p.skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: 73,
                        id: item as _,
                        additional: amount as _,
                        ..Default::default()
                    });
            }
            p.objects.install_scene(who, false, [].into());
            room.view = ActorView::prepare(&mut assets, &mut p, ch.clone())?;
            active.player = p;
            let mut pad = Pad::default();
            let mut keys = BindingInputContext::default();
            let mut release = None;
            if phone {
                let scene = room.scene(&mut assets, &mut font, &active)?;
                pad.prepare(&scene, Some(Mode::Battle(4)), false, 4);
                super::monk_driver::advance(&mut pad, &mut keys, &mut active.player, 0)?;
                let pos = select(&mut pad, id);
                assert!(pad.event(7, Cancelled, Some(pos)));
                super::monk_driver::advance(&mut pad, &mut keys, &mut active.player, 10)?;
                assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
                let pos = select(&mut pad, id);
                if id == 73 {
                    release = Some(pos);
                } else {
                    assert!(pad.event(7, Ended, Some(pos)));
                }
            } else {
                active.player.update(0, &Default::default(), None)?;
            }
            let mut last = None;
            let (mut since, mut changed, mut cast, mut object) = (0, false, false, false);
            for now in (20..16000).step_by(40) {
                let p = &mut active.player;
                if phone {
                    if now >= 1100
                        && let Some(pos) = release.take()
                    {
                        pad.event(7, Ended, Some(pos));
                    }
                    super::monk_driver::advance(&mut pad, &mut keys, p, now)?;
                } else {
                    let b = &mut p.skill_environment.bindings;
                    keys.primary.set_key(b.shortcuts[0], now == 20);
                    let held = b.sample(&mut keys, &mut p.runtime, true);
                    p.update(now, &held, None)?;
                    p.apply_local_notifications()?;
                }
                let phase = (
                    p.runtime.action.state,
                    p.objects
                        .instances
                        .first()
                        .map(|o| (o.id, o.received_state)),
                );
                cast |= phase.0 != CharacterState::Standing;
                object |= phase.1.is_some();
                let finished = cast && phase.0 == CharacterState::Standing && phase.1.is_none();
                if Some(phase) != last {
                    since = now;
                    last = Some(phase);
                } else if !matches!(now - since, 80 | 240 | 640) {
                    continue;
                }
                let attached = p
                    .effects
                    .animations
                    .iter()
                    .enumerate()
                    .filter_map(|(i, e)| e.attached.then_some(i))
                    .collect::<Vec<_>>();
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                if phone {
                    scene.touch_pad = pad.overlay()?;
                }
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                let mut full = canvas()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(
                    retained.pixels == full.pixels,
                    "skill {id}, phone {phone}, {phase:?} at {now}"
                );
                if !changed {
                    let mut labels = attached
                        .iter()
                        .map(|i| format!("action-test-effect-{}-{i}", ch.slot))
                        .collect::<Vec<_>>();
                    if let Some((uid, _)) = phase.1 {
                        for i in 0..64 {
                            labels.push(format!("action-test-object-{}-{uid}-{i}", ch.slot));
                            labels.push(format!("action-test-object-{}-{uid}-ground-{i}", ch.slot));
                        }
                    }
                    for label in labels {
                        if let Ok(layer) = scene.find(&label) {
                            scene.set_visible(layer, false)?;
                        }
                    }
                    let mut off = canvas()?;
                    scene.render(&mut assets, &mut font, &mut off)?;
                    changed = off.pixels != full.pixels;
                }
                if finished {
                    break;
                }
            }
            assert!(cast && changed, "skill {id}, item {item}, phone {phone}");
            assert_eq!(object, id != 43);
            assert!(active.player.objects.instances.is_empty());
        }
    }
    Ok(())
}
