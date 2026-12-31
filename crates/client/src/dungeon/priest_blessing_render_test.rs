//! 775568 进入受体后的附层、当前第九槽、附色和淡出，复用地下城的真实绘制通路。
use super::*;
use crate::appearance::AppearanceMotion;
use dnf_game::{character::casting::Casting, jobs::player::PlayerCharacter};

/// 从收到的准备、出手两段状态触发。等待选人、输入和多端身份另由施放入口测试。
fn release(player: &mut PlayerCharacter, id: i32) -> Result<()> {
    let sk = &player.runtime.skills.skills[&id];
    let m = &mut player.skill_environment.modifier;
    let mut args =
        Casting::arguments(id, sk.casting_time(m), sk.static_data(1, Some(m)), 2).to_vec();
    if id != 52 {
        args.extend([1000, 1000, sk.static_data(0, Some(m)) / 2]);
    }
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

/// 实际回放两种宽屏尺寸，去掉同一帧单项覆盖或 ANI 后应有像素差。局部重绘须与全帧逐点相同。
#[test]
fn priest_blessing_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_common",
        "job",
        "throw",
        "character-action",
        "personalcast",
    ] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    for (facing, mobile) in [
        (MovementDirection::Right, false),
        (MovementDirection::Left, true),
    ] {
        assets.touch_controls = mobile;
        let canvas = || {
            if mobile {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        let mut retained = canvas()?;
        assert_eq!(
            [retained.width, retained.height],
            [if mobile { 1067 } else { 854 }, 480]
        );
        let (mut room, mut active) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.growth = 1;
        ch.level = 60;
        ch.appearance = dnf_protocol::default_appearance(ch.job)?;
        let mut p = PlayerCharacter::load_job(
            &assets.pvf,
            ch.job,
            [x as f32, y as f32, 0.],
            0,
            0,
            ch.level.try_into()?,
            ch.growth,
        )?;
        let owner = [0x111, active.actor_id];
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.runtime.resources.facing = facing;
        p.install_skills(&assets.pvf, &[[7, 1], [51, 1], [52, 1], [53, 1], [55, 1]])?;
        p.objects.install_scene(owner, false, [].into());
        room.view = ActorView::prepare(&mut assets, &mut p, ch.clone())?;
        active.player = p;
        let layers = AppearanceMotion::load_runtime_at(&mut assets, &ch, "[waiting motion]", None)?;
        assert!(!layers.weapon_layers.is_empty());
        let name = |n| format!("appearance-{}-{}-{n}", ch.slot, ch.name);
        // 先核对无武器颜色的技能，再独立观察 7 的起手、附层退场、武器持续和到期。
        let mut clock = 0;
        for (id, times) in [
            (53, &[0, 180, 1500][..]),
            (55, &[0, 80, 180, 1500]),
            (52, &[0, 80, 180, 1500]),
            (51, &[0, 100, 200, 1200, 19850, 20000]),
            (7, &[0, 125, 250, 375, 500, 1000, 1500, 120000]),
        ] {
            release(&mut active.player, id)?;
            let mut changed = false;
            let mut cyan = false;
            let mut blue = false;
            for &elapsed in times {
                let p = &mut active.player;
                let now = clock + elapsed;
                if elapsed > 0 {
                    p.update(now, &Default::default(), None)?;
                    p.apply_local_notifications()?;
                }
                let c = &p.runtime.common_skills;
                let rear = c.blessing_visuals(true).count();
                let front = c.blessing_visuals(false).count();
                if elapsed == 0 {
                    assert_eq!(
                        (rear, front),
                        match id {
                            51 => (1, 2),
                            52 => (1, 1),
                            55 => (0, 1),
                            7 => (0, 3),
                            _ => (0, 0),
                        }
                    );
                }
                if elapsed == *times.last().unwrap() {
                    assert_eq!((rear, front), (0, 0));
                }
                let overlay = c.blessing_overlay();
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                let body = scene.find(&name(layers.body_layer))?;
                assert_eq!(scene.state(body)?.animation_overlay, overlay);
                blue |= overlay.is_some();
                let mut ids = Vec::new();
                for (back, count) in [(true, rear), (false, front)] {
                    for n in 0..count {
                        let effect = scene.find(&format!("blessing-{}-{back}-{n}", ch.slot))?;
                        assert_eq!(effect.index() < body.index(), back);
                        if id == 51 && elapsed == 19850 {
                            let player = scene.players[effect.index()]
                                .as_ref()
                                .context("missing heal layer")?;
                            assert_eq!(player.drawing_frame(false).0.rgba[3], 127);
                        }
                        ids.push(effect);
                    }
                }
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                let mut full = canvas()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(retained.pixels == full.pixels, "{facing:?} {id} {elapsed}");
                if !ids.is_empty() && !changed {
                    for &i in &ids {
                        scene.set_visible(i, false)?;
                    }
                    let mut hidden = canvas()?;
                    scene.render(&mut assets, &mut font, &mut hidden)?;
                    changed = hidden.pixels != full.pixels;
                    for i in ids {
                        scene.set_visible(i, true)?;
                    }
                }
                let armed = id == 7 && elapsed < 120000;
                if elapsed >= 1500 || id == 7 {
                    for &n in &layers.weapon_layers {
                        let item = scene.find(&name(n))?;
                        let state = scene.state(item)?;
                        assert_eq!(state.animation_overlay.is_some(), armed, "{id} {elapsed}");
                        if overlay.is_some() {
                            assert_eq!(state.animation_overlay, overlay);
                            continue;
                        }
                        if let Some((mode, [r, g, b, a])) = state.animation_overlay {
                            assert_eq!((mode, r, g, b), (2, 0, 255, 255));
                            assert!((100..=220).contains(&a));
                            assert!(state.animation_overlay_monochrome);
                            scene.states[item.index()].animation_overlay = None;
                        }
                    }
                    if armed && elapsed == 1500 {
                        let mut clean = canvas()?;
                        scene.render(&mut assets, &mut font, &mut clean)?;
                        cyan = full.pixels != clean.pixels;
                        // 离手时只撤第九槽。隐藏动作不销毁附加，也不将武器色转移到躯干。
                        active.player.runtime.resources.motions.setCarryWeapon(false);
                        let hidden = room.scene(&mut assets, &mut font, &active)?;
                        for &n in &layers.weapon_layers {
                            assert!(!hidden.state(hidden.find(&name(n))?)?.visible);
                        }
                        assert_eq!(
                            hidden
                                .state(hidden.find(&name(layers.body_layer))?)?
                                .animation_overlay,
                            None
                        );
                        active.player.runtime.resources.motions.setCarryWeapon(true);
                        // 同一附加期间切换五种实际外观，最后换回原职业缺省装备。
                        let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
                        for (item, kind) in [
                            (35001, 0),
                            (35300, 1),
                            (35600, 2),
                            (35900, 3),
                            (36200, 4),
                            (0, 0),
                        ] {
                            let mut swapped = ch.clone();
                            if item != 0 {
                                let worn = swapped
                                    .appearance
                                    .iter_mut()
                                    .find(|w| w.slot == 9)
                                    .context("missing default weapon")?;
                                worn.item = item;
                                worn.look = item;
                            }
                            active.player.change_weapon(&assets.pvf, &doc, kind)?;
                            let worn = AppearanceMotion::load_runtime_at(
                                &mut assets,
                                &swapped,
                                "[waiting motion]",
                                None,
                            )?;
                            room.view =
                                ActorView::prepare(&mut assets, &mut active.player, swapped)?;
                            let mut replacement = room.scene(&mut assets, &mut font, &active)?;
                            let mut painted = canvas()?;
                            replacement.render(&mut assets, &mut font, &mut painted)?;
                            let [sx, sy] = room
                                .world
                                .screen_position(active.player.runtime.position(), Layer::Normal);
                            crate::dungeon::wide_effects_test::check_region(
                                &mut replacement,
                                &mut assets,
                                &mut font,
                                &painted,
                                [sx - 110, (sy - 180).clamp(0, 260), 220, 220],
                            )?;
                            assert!(!worn.weapon_layers.is_empty(), "{item}");
                            for &layer in &worn.weapon_layers {
                                let slot = replacement.find(&name(layer))?;
                                assert_eq!(
                                    replacement.state(slot)?.animation_overlay,
                                    Some((2, [0, 255, 255, 100])),
                                    "{item}"
                                );
                                replacement.states[slot.index()].animation_overlay = None;
                            }
                            let mut plain = canvas()?;
                            replacement.render(&mut assets, &mut font, &mut plain)?;
                            assert!(painted.pixels != plain.pixels, "{facing:?} {item}");
                        }
                    }
                }
            }
            assert_eq!(changed, id != 53, "{facing:?} {id}");
            assert_eq!((cyan, blue), (id == 7, id == 7), "{facing:?} {id}");
            clock += times.last().unwrap();
        }
    }
    Ok(())
}
