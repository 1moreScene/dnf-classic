//! 54 卫星射线。两处触点共用移动端输入及场景渲染，验证实际准星和独立光柱。
use super::{gunner_launcher_laser_touch::draw, *};
use crate::{
    touch_pad::Pad,
    window::TouchPhase::{Ended, Moved, Started},
};
use dnf_protocol::skill::QUICK_SLOTS;

/// 滑动和松开第一处触点。这里读取技能环同步后的方向，避免依赖界面布局原点。
fn press(pad: &mut Pad) -> Result<()> {
    let ([x, y, size], dir) = pad
        .rings
        .groups()
        .iter()
        .find_map(|g| {
            g.slots.iter().enumerate().find_map(|(d, s)| {
                s.as_ref()
                    .filter(|s| s.id == 54 && s.reason.is_none())
                    .map(|_| (g.geometry, d))
            })
        })
        .context("技能环未找到可用的卫星射线")?;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][dir];
    let point = [x + dx * size / 3, y + dy * size / 3];
    assert!(pad.event(1, Started, Some([x, y])));
    assert!(pad.event(1, Moved, Some(point)));
    assert!(pad.event(1, Ended, Some(point)));
    Ok(())
}

/// 从触控层、技能环和方向键驱动，核实两种朝向的选点、五束共用的命中源、PTL 与消失。
#[test]
fn gunner_launcher_satellite_touch() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    for name in [
        "dungeon-noirpera-apc",
        "town-area",
        "game-ui",
        "skill-quickslot",
        "gunner-launcher",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    for (name, sign, face) in [
        ("right", 1, MovementDirection::Right),
        ("left", -1, MovementDirection::Left),
    ] {
        let mut game = ActionTest::load(&mut assets, 2)?;
        game.world = TownScene::enter(
            &mut assets,
            dnf_protocol::town::AreaState {
                actor_id: 1,
                town: 3,
                area: 6,
                position: [535, 302],
                direction: 5,
            },
        )?;
        let [x, y] = game.world.entry.position;
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 2, [x as f32, y as f32, 0.], 0, 0, 60, 2)?;
        p.install_skills(&assets.pvf, &[[39, 5], [45, 5], [54, 1], [65, 1]])?;
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries
            .iter()
            .position(|v| *v == Some(54))
            .context("缺少卫星射线快捷键")?;
        entries.swap(index, usize::from(QUICK_SLOTS[0]));
        p.runtime.network_identity = Some([0x111, 10000]);
        p.objects.install_scene([0x111, 10000], false, [].into());
        p.runtime.resources.facing = face;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
        let mut info = game.appearance.character.clone();
        info.growth = 0x12;
        info.level = 60;
        game.appearance = TestAppearance::prepare(&mut assets, &mut p, info)?;
        p.update(0, &Default::default(), Some(game.world.collision_map()))?;
        p.particles.quality = 2;
        game.actor = p;
        let mut pad = Pad::default();
        let mut canvas = Canvas::desktop()?;
        let mut dev = BindingInputContext::default();
        let mut replay = |game: &mut ActionTest, pad: &mut Pad, assets: &mut Assets, tag: &str| {
            draw(
                game,
                assets,
                &mut font,
                pad,
                &mut canvas,
                &format!("54-{name}-{tag}"),
            )
        };
        replay(&mut game, &mut pad, &mut assets, "ready")?;
        press(&mut pad)?;
        let center: [i32; 2] = serde_json::from_value(pad.inspect().unwrap()["center"].clone())?;
        let mut target = None;
        let mut warning = false;
        let mut impact = None;
        let mut sustained = false;
        let mut faded = false;
        let mut ended = false;
        for now in (10..=9000).step_by(10) {
            if now == 30 {
                assert!(pad.event(2, Started, Some(center)));
                assert!(pad.event(2, Moved, Some([center[0] + 32 * sign, center[1]])));
            }
            if now == 210 {
                assert!(pad.event(2, Ended, None));
            }
            let p = &mut game.actor;
            let (order, geo) = pad.ring_layout();
            pad.rings.sync(p, true, order, geo);
            pad.sample().bind(&mut dev, &p.skill_environment.bindings);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, Some(game.world.collision_map()))?;
            p.apply_local_notifications()?;
            p.advance_particles(&assets.pvf)?;
            pad.rings.sync(p, true, order, geo);
            if let Some([mx, my]) = p.runtime.cursor_position() {
                let mark = p
                    .runtime
                    .cursor_effects()
                    .next()
                    .context("卫星射线缺少准星")?;
                assert!(mark.path.ends_with("gunneraimpointmark.ani"));
                assert_eq!(mark.position, [mx, my, 0]);
                target = Some(mark.position);
            }
            if now == 180 {
                assert!((target.unwrap()[0] - i32::from(x)) * sign > 0);
                replay(&mut game, &mut pad, &mut assets, "cursor")?;
                continue;
            }
            let Some(o) = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 22211)
            else {
                if impact.is_some() {
                    ended = true;
                    replay(&mut game, &mut pad, &mut assets, "end")?;
                    break;
                }
                continue;
            };
            if !warning {
                assert_eq!(Some(o.position()), target);
                assert!(!o.attack_enabled);
                warning = true;
                replay(&mut game, &mut pad, &mut assets, "warning")?;
                continue;
            }
            if !o.attack_enabled {
                continue;
            }
            assert_eq!(o.scene_effects.len(), 5);
            assert_eq!(p.objects.instances.len(), 1);
            let Some(start) = impact else {
                impact = Some(now);
                assert!(!o.attack_boxes().is_empty());
                replay(&mut game, &mut pad, &mut assets, "crash")?;
                continue;
            };
            if !sustained
                && now - start >= 2000
                && p.particles.particles.iter().any(|p| p.overlay.is_some())
            {
                let beam = &o.scene_effects[0];
                assert_ne!(beam.position, o.scene_effects[1].position);
                assert!(
                    beam.attached
                        .iter()
                        .filter(|n| n.path.ends_with("satelasertile.ani"))
                        .count()
                        > 1
                );
                sustained = true;
                replay(&mut game, &mut pad, &mut assets, "orbit")?;
            } else if !faded && now - start >= 5700 {
                let beam = &o.scene_effects[0];
                let [sx, sy] = beam.animation.image_rate.unwrap();
                assert!(sx > 0. && sx < sy);
                assert!(
                    beam.attached
                        .iter()
                        .all(|n| n.path.ends_with("satelasertile.ani"))
                );
                faded = true;
                replay(&mut game, &mut pad, &mut assets, "fade")?;
            }
        }
        assert!(
            warning && sustained && faded && ended,
            "{name} {target:?} {warning} {sustained} {faded} {ended}"
        );
    }
    Ok(())
}
