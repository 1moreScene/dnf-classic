//! 圣职者共享物理的实际触点、装备附层与定点物件走同一套地图排序和局部重绘。
use super::*;
use crate::{
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Ended, Moved, Started},
};
use dnf_game::{
    character::{StateRequest, state::CharacterState as Action},
    jobs::priest::PriestState,
};
use dnf_protocol::skill::QUICK_SLOTS;

/// 取原技能栏的实际中心与方向，按当前手机物理尺寸反投影后再提交触点。
fn cast(pad: &mut Pad, canvas: &Canvas, skill: i32) -> Result<()> {
    let (geometry, slot) = pad
        .rings
        .groups()
        .iter()
        .find_map(|group| {
            group
                .slots
                .iter()
                .position(|v| {
                    v.as_ref()
                        .is_some_and(|s| s.id == skill && s.reason.is_none())
                })
                .map(|slot| (group.geometry, slot))
        })
        .with_context(|| format!("slot unavailable {skill}"))?;
    let [x, y, size] = geometry;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][slot];
    let target = [x + size * dx / 3, y + size * dy / 3];
    let [w, h] = if canvas.width == 1043 {
        [2868, 1320]
    } else {
        [canvas.width, canvas.height]
    };
    for (phase, point) in [(Started, [x, y]), (Moved, target), (Ended, target)] {
        let u =
            (f64::from(point[0] + canvas.ime_origin_x()) + 0.5) * w as f64 / canvas.width as f64;
        let v = (f64::from(point[1]) + 0.5) * h as f64 / canvas.height as f64;
        let actual = canvas
            .pointer(u, v, w, h)
            .context("touch outside viewport")?;
        assert_eq!(point, actual);
        assert!(pad.event(4, phase, Some(actual)));
    }
    Ok(())
}

/// 移动端按住、松开及可用性取正式 Battle 快捷栏的采样链。
fn step(
    game: &mut ActionTest,
    pad: &mut Pad,
    keys: &mut BindingInputContext,
    now: i32,
) -> Result<()> {
    let p = &mut game.actor;
    let (order, geo) = pad.ring_layout();
    pad.rings.sync(p, true, order, geo);
    let mut input = pad.sample();
    input.bind(keys, &p.skill_environment.bindings);
    let held = p
        .skill_environment
        .bindings
        .sample(keys, &mut p.runtime, true);
    input.apply_context(p, keys.primary.window_active);
    p.runtime
        .set_stick(input.stick.filter(|_| !held.is_empty()));
    p.update(now, &held, Some(game.world.collision_map()))?;
    p.apply_local_notifications()?;
    pad.rings.sync(p, true, order, geo);
    Ok(())
}

/// 依据真实 ANI 帧变化比较缓存重绘与全量图，包括双轴翻转主体、两层 ETC 和最终退场。
fn compare(
    game: &mut ActionTest,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    pad: &mut Pad,
) -> Result<()> {
    let mut scene = game.map_scene(assets)?;
    assert!(scene.mobile_wide);
    if canvas.width == 1043 {
        pad.prepare(&scene, Some(Mode::Battle(4)), false, 4);
        pad.sync_context(&scene, &mut game.actor, true);
        scene.touch_pad = pad.overlay()?;
        assert!(scene.touch_pad.is_some());
    }
    canvas.begin_frame();
    scene.render_frame(assets, font, canvas)?;
    canvas.finish_frame();
    let mut full = if canvas.width == 854 {
        Canvas::desktop()?
    } else {
        Canvas::mobile()?
    };
    scene.render(assets, font, &mut full)?;
    assert!(
        canvas.pixels == full.pixels,
        "partial frame at {}",
        game.actor.runtime.resources.now_ms
    );
    Ok(())
}

/// 左右方向分别覆盖桌面和手机宽屏，四个地面技能沿用同一操作，勾拳须等前冲攻击真实帧门。
#[test]
fn priest_physical_touch_and_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    GameUi::mount(&mut assets)?;
    assets.mount("town-area-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for phone in [false, true] {
        for direction in [MovementDirection::Right, MovementDirection::Left] {
            let mut canvas = if phone {
                assert_eq!(crate::town::mobile::configure(2868, 1320), 1043);
                Canvas::mobile()?
            } else {
                Canvas::desktop()?
            };
            assert_eq!(
                [canvas.width, canvas.height],
                [if phone { 1043 } else { 854 }, 480]
            );
            let mut game = ActionTest::load(&mut assets, 4)?;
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
            let catalog = assets.equipment()?;
            let rules = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?;
            let default = rules.collect(&assets.pvf, &catalog, 4, &[])?;
            let [x, y] = game.world.entry.position;
            let mut p = PlayerCharacter::load_job(
                &assets.pvf,
                4,
                [f32::from(x), f32::from(y), 0.],
                default.weapon_index()?,
                0,
                60,
                0,
            )?;
            let skills = [1, 8, 11, 61, 63];
            p.install_skills(&assets.pvf, &skills.map(|s| [s, 1]))?;
            p.runtime.network_identity = Some([0x111, 11]);
            p.objects.install_scene([0x111, 11], false, [].into());
            p.runtime.resources.facing = direction;
            p.particles.set_effect_rate(if phone { 1 } else { 2 });
            let mut ch = game.appearance.character.clone();
            ch.level = 60;
            game.appearance = TestAppearance::prepare(&mut assets, &mut p, ch)?;
            p.update(0, &Default::default(), Some(game.world.collision_map()))?;
            p.apply_local_notifications()?;
            let slots = &mut p.runtime.skill_input.entries;
            for (n, id) in skills.into_iter().enumerate() {
                let source = slots
                    .iter()
                    .position(|s| *s == Some(i32::from(id)))
                    .context("missing priest skill")?;
                slots.swap(source, usize::from(QUICK_SLOTS[n]));
            }
            game.actor = p;
            let mut pad = Pad::default();
            let scene = game.map_scene(&mut assets)?;
            pad.prepare(&scene, Some(Mode::Battle(4)), false, 4);
            canvas.mask_mobile_edges(scene.mobile_wide);
            let mut keys = BindingInputContext::default();
            let mut now = 0;
            for (id, state) in [
                (1, PriestState::AntiairUpper),
                (8, PriestState::Smasher),
                (11, PriestState::QuakeArea),
                (61, PriestState::LuckyStraight),
                (63, PriestState::SecondUpper),
            ] {
                if id == 63 {
                    game.actor.receive_state(&StateRequest {
                        state: Action::DashAttack,
                        arguments: vec![],
                        priority: 1,
                        sent: true,
                    })?;
                    for _ in 0..100 {
                        now += 10;
                        step(&mut game, &mut pad, &mut keys, now)?;
                        if game.actor.runtime.skills.skills[&id].enabled_for_state {
                            break;
                        }
                    }
                }
                now += 10;
                step(&mut game, &mut pad, &mut keys, now)?;
                cast(&mut pad, &canvas, id)?;
                let mut active = false;
                let mut wave = false;
                let mut attached = false;
                let mut previous = None;
                for _ in 0..200 {
                    now += 10;
                    step(&mut game, &mut pad, &mut keys, now)?;
                    let r = &game.actor.runtime;
                    active |= r.action.state == Action::for_job(state);
                    attached |= game.actor.effects.animations.iter().any(|a| a.attached);
                    let obj = game
                        .actor
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.definition.index == 24001 && !o.dead);
                    wave |= obj.is_some();
                    let stamp = (
                        r.action.state,
                        r.resources.motions.motion_snapshot().map(|m| m.frame),
                        obj.and_then(|o| o.animation.as_ref()?.frame),
                    );
                    if previous != Some(stamp) {
                        compare(&mut game, &mut assets, &mut font, &mut canvas, &mut pad)?;
                        previous = Some(stamp);
                    }
                    if active && stamp.0 == Action::Standing && stamp.2.is_none() {
                        break;
                    }
                }
                assert!(active && attached, "missing action or attached layer {id}");
                assert_eq!(wave, id == 11);
                assert_eq!(game.actor.runtime.action.state, Action::Standing);
            }
        }
    }
    Ok(())
}

/// 触控虎袭按 76816C 的冲刺时钟判断增强窗口，第二指点普攻时保持纵向摇杆。遮罩应撤销首轮手势。
#[test]
fn priest_physical_touch_and_render_smasher() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    assert_eq!(crate::town::mobile::configure(2868, 1320), 1043);
    let mut canvas = Canvas::mobile()?;
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    GameUi::mount(&mut assets)?;
    assets.mount("town-area-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut game = ActionTest::load(&mut assets, 4)?;
    game.enable_hit_target(&mut assets, 0, true, 4)?;
    game.actor.runtime.resources.facing = MovementDirection::Right;
    game.hit.as_mut().unwrap().target.runtime.physics.axes[0].position =
        game.actor.runtime.physics.axes[0].position + 50.;
    let actor = &mut game.actor;
    let slots = &mut actor.runtime.skill_input.entries;
    let i = slots
        .iter()
        .position(|v| *v == Some(8))
        .context("虎袭初始栏")?;
    slots.swap(i, usize::from(QUICK_SLOTS[0]));
    let mut pad = Pad::default();
    let mut keys = BindingInputContext::default();
    let scene = game.map_scene(&mut assets)?;
    pad.prepare(&scene, Some(Mode::Battle(4)), false, 4);
    canvas.mask_mobile_edges(scene.mobile_wide);
    step(&mut game, &mut pad, &mut keys, 0)?;
    cast(&mut pad, &canvas, 8)?;
    pad.prepare(&scene, Some(Mode::Battle(4)), true, 4);
    step(&mut game, &mut pad, &mut keys, 10)?;
    assert_eq!(game.actor.runtime.action.state, Action::Standing);
    pad.prepare(&scene, Some(Mode::Battle(4)), false, 4);
    step(&mut game, &mut pad, &mut keys, 20)?;
    cast(&mut pad, &canvas, 8)?;
    let [x, y]: [i32; 2] = serde_json::from_value(pad.inspect().unwrap()["center"].clone())?;
    let fire: [i32; 2] = serde_json::from_value(pad.inspect().unwrap()["attack"].clone())?;
    let s = &game.actor.runtime.skills.skills[&8];
    let threshold = s.static_data(2, None) - s.static_data(7, None);
    let bonus = s.attack_percent(1, None) * (100 + s.static_data(8, None)) / 100 - 100;
    let speed = [s.static_data(0, None), s.static_data(1, None)];
    let mut start = None;
    let mut steered = false;
    let mut thrown = false;
    let mut held = false;
    let mut moving = false;
    for now in (30..=3300).step_by(10) {
        let r = &game.actor.runtime;
        if game.actor.smasher_dashing() {
            if start.is_none() {
                start = Some(r.position());
                assert!(pad.event(5, Started, Some([x, y])));
                assert!(pad.event(5, Moved, Some([x, y + 40])));
            }
            // S1 为零时摇杆仍传入方向，但不会改变纵深。横向位移由 S0 决定。
            let origin = start.unwrap();
            moving |= origin[0] != r.position()[0];
            steered |= r.resources.input_directions[1] == MovementDirection::Down;
            if speed[1] == 0 {
                assert_eq!(origin[1], r.position()[1]);
            }
            if now - r.resources.state_started_ms >= threshold {
                assert!(pad.event(6, Started, Some(fire)));
                assert!(pad.event(6, Ended, Some(fire)));
            }
        }
        step(&mut game, &mut pad, &mut keys, now)?;
        let hit = game.hit.as_mut().unwrap();
        hit.update(now, game.world.collision_map())?;
        hit.check_attack(&mut game.actor, game.world.collision_map())?;
        held |= hit.target.runtime.action.state == Action::Down;
        if !thrown
            && game
                .actor
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 24031)
        {
            assert_eq!(
                game.actor.runtime.resources.motions.attack.damage_bonus,
                bonus
            );
            assert_eq!(hit.target.runtime.action.state, Action::Damage);
            let throw = game
                .actor
                .objects
                .effects
                .iter()
                .find(|e| e.path.ends_with("smasher/smasher4.ani"))
                .context("缺少强化虎袭抛出动画")?;
            assert_eq!(throw.animation.flip_type, Some(2));
            assert_eq!(throw.attached.len(), 1);
            assert!(throw.attached[0].path.ends_with("smasher/smasher5.ani"));
            assert_eq!(throw.attached[0].layer, -1);
            assert_eq!(throw.attached[0].clock.flip_type, None);
            assert!(pad.event(5, Ended, Some([x, y + 40])));
            thrown = true;
            compare(&mut game, &mut assets, &mut font, &mut canvas, &mut pad)?;
        }
        if thrown
            && game.actor.runtime.action.state == Action::Standing
            && game.actor.objects.instances.is_empty()
        {
            break;
        }
    }
    assert!(
        held && moving == (speed[0] != 0) && steered && thrown,
        "held {held}, moving {moving}, steered {steered}, thrown {thrown}"
    );
    assert!(game.actor.objects.instances.is_empty());
    Ok(())
}
