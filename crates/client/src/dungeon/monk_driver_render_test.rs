//! 13 意念驱动。物件接收角色的第九槽，裸槽使用空槽默认件。技能环和摇杆共用正常设备输入。
use super::*;
use crate::{
    appearance::AppearanceMotion,
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Cancelled, Ended, Moved, Started},
};
use dnf_game::jobs::priest::PriestState;
use dnf_game::{input::BindingInputContext, jobs::player::PlayerCharacter};

/// 取得技能 13 当前方向槽，按住、取消和短按都经 Pad 的手指归属判定。
fn drag(pad: &mut Pad, finish: Option<crate::window::TouchPhase>) {
    let (group, d, slot) = pad
        .rings
        .groups()
        .iter()
        .find_map(|g| {
            g.slots
                .iter()
                .enumerate()
                .find_map(|(d, s)| s.as_ref().filter(|s| s.id == 13).map(|s| (g, d, s)))
        })
        .unwrap();
    assert_eq!(slot.reason, None);
    assert!(slot.charge);
    let [x, y, size] = group.geometry;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][d];
    let at = [x + dx * size / 3, y + dy * size / 3];
    assert!(pad.event(3, Started, Some([x, y])));
    assert!(pad.event(3, Moved, Some(at)));
    if let Some(end) = finish {
        assert!(pad.event(3, end, Some(at)));
    }
}

/// 由同一份按下沿和持有位驱动角色，在指令检查后才消费本次动作通知。
pub(super) fn advance(
    pad: &mut Pad,
    keys: &mut BindingInputContext,
    p: &mut PlayerCharacter,
    now: i32,
) -> Result<()> {
    let (order, geometry) = pad.ring_layout();
    pad.rings.sync(p, true, order, geometry);
    let mut input = pad.sample();
    input.bind(keys, &p.skill_environment.bindings);
    let held = p
        .skill_environment
        .bindings
        .sample(keys, &mut p.runtime, true);
    input.apply_context(p, keys.primary.window_active);
    p.runtime
        .set_stick(input.stick.filter(|_| !held.is_empty()));
    p.update(now, &held, None)?;
    p.apply_local_notifications()?;
    pad.rings.sync(p, true, order, geometry);
    Ok(())
}

/// 独立房间测试没有城镇 HUD 的生成步骤。按战斗界面的顺序在地图之后绘制底栏和技能环。
pub(super) fn overlay(
    phone: bool,
    room: &DungeonScene,
    active: &ActiveCharacter,
    pad: &mut Pad,
    scene: &mut crate::scene::Scene,
    assets: &mut Assets,
    font: &mut Font,
) -> Result<()> {
    if phone {
        scene.mobile_wide = true;
        scene.hud_layout.first = scene.states.len();
        pad.enabled = true;
        pad.reserve_status_space(scene);
        let status = active.status();
        let mut ui = crate::game_ui::GameUi::default();
        ui.hud.update_gauges(
            active.player.runtime.resources.now_ms,
            status.gauges()?,
            None,
        )?;
        // 实际界面入口还负责状态图标的避让、角色头像和底栏。不能只画图标容器。
        ui.build(scene, assets, font, &room.view.character, Some(&status))?;
        scene.touch_pad = pad.overlay()?;
        assert!(scene.touch_pad.is_some());
    }
    Ok(())
}

/// 从本地 EQU 的默认件和五种学徒武器分别进入 27。两种宽屏均走原装备、场地、拳击与回收绘制。
#[test]
fn monk_driver_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_monk",
    ] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    for (number, id, phone) in [35000, 35001, 35300, 35600, 35900, 36200]
        .into_iter()
        .enumerate()
        .flat_map(|(n, id)| [(n, id, false), (n, id, true)])
    {
        assets.touch_controls = phone;
        let make_canvas = || {
            if phone {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        let mut retained = make_canvas()?;
        assert_eq!(
            [retained.width, retained.height],
            [if phone { 1067 } else { 854 }, 480]
        );
        let (mut room, original_actor) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        // 桌面让首次插地的锚点居中，手机保留偏置及摇杆、技能轮遮挡的场景。
        let point = if phone {
            [420, 340]
        } else {
            [crate::town::VIEW_WIDTH / 2 - 37, 310]
        };
        let [x, y] = room.world.ground_position(point);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.growth = 2;
        ch.level = 60;
        ch.appearance = dnf_protocol::default_appearance(4)?;
        if number == 0 {
            ch.appearance.retain(|item| item.slot != 9);
        } else {
            ch.appearance
                .iter_mut()
                .find(|item| item.slot == 9)
                .unwrap()
                .item = id;
        }
        let kind = assets.equipment()?.0[&id]
            .parameters
            .as_ref()
            .unwrap()
            .sub_type
            .unwrap();
        assert_eq!(kind, (number as i32 - 1).max(0));
        let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
        let mut details = benchmark_room::swordman_details(&assets, original_actor.actor_id, 60)?;
        let attributes = dnf_game::character::attribute_record::AttributeRecord::for_level(
            &doc,
            60,
            ch.grow_type(),
        )?;
        details.stats = dnf_protocol::player::CharacterStats::new(attributes.wire(100))?;
        let mut replacement = details.equipment[0].clone();
        replacement.id = [35001, 35300, 35600, 35900, 36200, 35001][number];
        if number == 0 {
            details.equipment.clear();
        } else {
            details.equipment[0].id = id;
        }
        details.skills = vec![[13, 1], [15, 10], [17, 1], [75, 1]];
        // 本人面板从进场前就含常驻附加，取同一份未学习资料单独求基础值。
        let mut expected =
            ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?
                .player
                .runtime
                .attributes
                .get("[move speed]")?;
        details.skills.push([14, 10]);
        let mut active =
            ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
        assert_eq!(active.bonuses.weapon_sub_type(), kind);
        let mastery = &active.player.runtime.skills.skills[&14];
        let speed = mastery.level_data(
            0,
            mastery.level,
            Some(&mut active.player.skill_environment.modifier),
        );
        let increment = speed as f32 * 0.001;
        expected.multiplier += increment;
        assert_eq!(
            active.player.runtime.resources.attributes.movement_speed,
            expected.integer().max(1)
        );
        active.enter_equipment(0, 0)?;
        assert_eq!(
            active.player.runtime.resources.attributes.movement_speed,
            expected.integer().max(1)
        );
        let identity = [0x111, active.actor_id];
        let p = &mut active.player;
        p.place_in_scene(0, 0, [x, y])?;
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        let facing = if phone {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        p.runtime.resources.facing = facing;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[dnf_protocol::skill::QUICK_SLOTS[0] as usize] = Some(13);
        p.objects.install_scene(identity, false, [].into());
        // 在测试槽加入一条易辨识的施放时修正，换装重装 23 槽后不应追改 +3490。
        p.skill_environment.modifier.slots[9]
            .equipment
            .push(dnf_game::skill::SkillModification {
                job: 4,
                skill: 13,
                index: 0,
                operation: 0,
                amount: 17,
                source: dnf_game::skill::SkillDataSource::StaticData,
                mode: 14,
            });
        let initial_speed = p.runtime.skills.skills[&13].static_data(0, None) as f32 + 17.;
        room.view = ActorView::prepare(&mut assets, p, ch.clone())?;
        let planted =
            AppearanceMotion::load_runtime_at(&mut assets, &ch, "[etc motion]", Some(12))?;
        assert!(!planted.weapon_layers.is_empty());
        let mut pad = Pad::default();
        let mut keys = BindingInputContext::default();
        let scene = room.scene(&mut assets, &mut font, &active)?;
        assert!(scene.spectra.is_empty());
        pad.prepare(&scene, Some(Mode::Battle(4)), false, 4);
        advance(&mut pad, &mut keys, &mut active.player, 0)?;
        drag(&mut pad, Some(Cancelled));
        advance(&mut pad, &mut keys, &mut active.player, 10)?;
        assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
        let center: [i32; 2] = serde_json::from_value(pad.inspect().unwrap()["center"].clone())?;
        assert!(pad.event(2, Started, Some(center)));
        drag(&mut pad, Some(Ended));
        for now in (20..=1200).step_by(10) {
            if now == 50 {
                assert!(pad.event(2, Ended, None));
            }
            advance(&mut pad, &mut keys, &mut active.player, now)?;
            if now == 900 {
                // 首次进入的图标从零透明度开始，给状态栏一次实际入场绘制。
                room.update_auras(&mut active, &assets.pvf, now)?;
                let _ = room.scene(&mut assets, &mut font, &active)?;
            }
        }
        assert!(!active.player.runtime.resources.motions.isCarryWeapon(), "{id}");
        let icons = [0x01, 0x01, 0x37, 0x36, 0x6e];
        let has_speed = |p: &PlayerCharacter| {
            p.runtime
                .common_skills
                .changes()
                .any(|v| v.kind == 10 && v.value == initial_speed)
        };
        assert!(has_speed(&active.player));
        // 用和队友 USERINFO 一样的穿戴、外观刷新入口。场地继续握有原武器，而不是新层。
        details.equipment = vec![replacement];
        crate::characters::apply_equipment(&mut ch, &details)?;
        active.install_details(&assets.pvf, &ch, &details, true)?;
        room.view
            .refresh_appearance(&mut assets, &mut active.player, &ch)?;
        assert_eq!(active.player.getWeaponSubType(), (number % 5) as i32);
        assert!(!active.player.runtime.resources.motions.isCarryWeapon() && has_speed(&active.player));
        let old = active
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 24002)
            .unwrap();
        for &i in &planted.weapon_layers {
            assert!(old.attached.iter().any(|a| a.path == planted.layers[i]));
        }
        let waiting =
            AppearanceMotion::load_runtime_at(&mut assets, &ch, "[waiting motion]", None)?;
        let driver = AppearanceMotion::load_runtime_at(&mut assets, &ch, "[etc motion]", Some(12))?;
        assert!(!driver.weapon_layers.is_empty());
        let hand = waiting
            .spectra
            .iter()
            .find(|s| s.slot == 0x17)
            .context("缺少蓝拳转职层")?;
        assert_eq!((hand.color, hand.life), ([0, 0, 255, 255], 200));
        assert!(
            crate::actor_view::Spectrum::new(&waiting, 0, [x, y, 0], Some(active.actor_id))
                .is_none()
        );
        room.view.advance_career(&mut active.player, 1200)?;
        let mut draw = |active: &mut ActiveCharacter, pad: &mut Pad| -> Result<()> {
            let now = active.player.runtime.resources.now_ms;
            room.update_auras(active, &assets.pvf, now)?;
            let mut scene = room.scene(&mut assets, &mut font, active)?;
            overlay(
                phone,
                &room,
                active,
                pad,
                &mut scene,
                &mut assets,
                &mut font,
            )?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = make_canvas()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(
                retained.pixels == full.pixels,
                "{id} @{}",
                active.player.runtime.resources.now_ms
            );
            let combination = active.player.runtime.action.state
                == CharacterState::for_job(PriestState::HeavenlyCombination);
            if combination {
                let (n, _) = active
                    .player
                    .effects
                    .animations
                    .iter()
                    .enumerate()
                    .find(|(_, fx)| {
                        fx.attached && fx.path.ends_with("heavenlycombination/effect3.ani")
                    })
                    .context("神圣组合拳第三层未挂接")?;
                let i = scene
                    .find(&format!("action-test-effect-{}-{n}", ch.slot))?
                    .index();
                assert_eq!(scene.players[i].as_ref().unwrap().visual().flip, 3);
                assert_eq!(
                    scene.mirrored_animations.contains(&i),
                    facing == MovementDirection::Left
                );
                scene.states[i].visible = false;
                let mut hidden = make_canvas()?;
                scene.render(&mut assets, &mut font, &mut hidden)?;
                assert!(full.pixels != hidden.pixels, "神圣组合拳拳端未产生像素");
                scene.states[i].visible = true;
            }
            // 重插时新阵起手和旧阵淡出同屏，检查裁剪回放及旧阵的透明度乘法。
            if number == 0 && (now == 1200 || (12000..13000).contains(&now)) {
                let width = full.width as i32;
                crate::dungeon::wide_effects_test::check_region(
                    &mut scene,
                    &mut assets,
                    &mut font,
                    &full,
                    [width / 4 - full.ime_origin_x(), 120, width / 2, 300],
                )?;
                for old in active
                    .player
                    .objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 24002 && o.received_state == Some(4))
                {
                    let prefix = format!("action-test-object-{}-{}-ground-", ch.slot, old.id);
                    let (i, path) = scene
                        .document()
                        .controls
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.name.starts_with(&prefix))
                        .find_map(|(i, c)| {
                            c.strings
                                .first()
                                .filter(|p| p.ends_with("willdriver/floor4.ani"))
                                .map(|p| (i, p))
                        })
                        .context("退场时光环过早卸下")?;
                    let ring = old.attached.iter().find(|a| a.path == *path).unwrap();
                    let remove = old
                        .attached
                        .iter()
                        .find(|a| a.path.ends_with("willdriver/remove.ani"))
                        .unwrap();
                    let elapsed = remove.clock.frame_start_ms + remove.clock.frame_elapsed_ms();
                    assert_eq!(remove.clock.alpha_rate, None);
                    if elapsed > 0 {
                        assert!(ring.clock.alpha_rate.is_some_and(|a| a < 255));
                    }
                    assert_eq!(scene.states[i].animation_alpha, None);
                }
            }
            // 6B40DA 取各武器末帧。仅隐藏当前物件的武器层，排除阵图、手持层和旧物件的像素。
            if matches!(now, 1200 | 13000) {
                let expected = icons[if now == 1200 {
                    kind as usize
                } else {
                    number % 5
                }];
                let layer = scene.find("hud:status:0:1")?;
                let dnf_pvf::ui::Parameters::Image(image) = scene.parameters(layer)? else {
                    anyhow::bail!("缺少武器光环图标")
                };
                assert_eq!(image.sprite.frame, expected, "{id} @ {now}");
                if phone {
                    let [x, y] = scene.states[layer.index()].position;
                    let [w, h] = assets.sprite(&image.sprite.path, expected)?.canvas;
                    assert!(scene.touch_clear_of_controls([x, y, w, h]));
                    assert!(scene.find(&format!("hud:status-select:{expected}")).is_ok());
                }
                scene.states[layer.index()].visible = false;
                let mut hidden = make_canvas()?;
                scene.render(&mut assets, &mut font, &mut hidden)?;
                assert!(
                    hidden.pixels != full.pixels,
                    "{id} @ {now} 状态图标未在画布中出现"
                );
                scene.states[layer.index()].visible = true;
            }
            if now == 25500 {
                assert!(scene.find("hud:status:0:1").is_err());
                assert!(scene.find("hud:status:0:moving").is_err());
                assert!(scene.spectra.is_empty(), "{id}");
            }
            if let Some(field) = active
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 24002 && o.received_state != Some(4))
            {
                let source = if now < 12000 { &planted } else { &driver };
                let prefix = format!("action-test-object-{}-{}-", ch.slot, field.id);
                // 单独移除两条持续光环，逐象限检查实际着色。武器、中心光点、旧阵均留在对照帧里。
                if matches!(now, 1200 | 13000) {
                    let ground = format!("{prefix}ground-");
                    let mut rings = vec![];
                    for (i, c) in scene.document().controls.iter().enumerate() {
                        if c.name.starts_with(&ground)
                            && c.strings.first().is_some_and(|p| {
                                p.ends_with("willdriver/floor4.ani")
                                    || p.ends_with("willdriver/floor5.ani")
                            })
                        {
                            let player = scene.players[i].as_ref().unwrap();
                            assert_eq!(player.visual().flip, 3);
                            assert_eq!(player.visual_scale, (field.level / 2) as f32 * 0.0025);
                            rings.push(i);
                        }
                    }
                    assert_eq!(rings.len(), 2, "{id} @ {now}");
                    let [cx, cy] = scene.states[rings[0]].position;
                    let cx = cx + full.ime_origin_x();
                    for &i in &rings {
                        scene.states[i].visible = false;
                    }
                    let mut hidden = make_canvas()?;
                    scene.render(&mut assets, &mut font, &mut hidden)?;
                    let mut quadrants = [0; 4];
                    for (n, (a, b)) in full.pixels.iter().zip(&hidden.pixels).enumerate() {
                        if a != b {
                            let right = (n % full.width) as i32 >= cx;
                            let below = (n / full.width) as i32 >= cy;
                            quadrants[usize::from(right) + 2 * usize::from(below)] += 1;
                        }
                    }
                    assert!(
                        quadrants.iter().all(|&n| n > 0),
                        "{id} @ {now} {quadrants:?}"
                    );
                    for i in rings {
                        scene.states[i].visible = true;
                    }
                }
                let mut weapon = Vec::new();
                for (i, c) in scene.document().controls.iter().enumerate() {
                    if c.name.starts_with(&prefix)
                        && source
                            .weapon_layers
                            .iter()
                            .any(|&k| c.strings.first() == Some(&source.layers[k]))
                    {
                        weapon.push(i);
                    }
                }
                assert_eq!(weapon.len(), source.weapon_layers.len(), "{id} @ {now}");
                let path = &source.layers[source.weapon_layers[0]];
                let visible = field.driver_visual(path, now).unwrap().2 != Some(0);
                let mut hidden = make_canvas()?;
                for &i in &weapon {
                    assert!(scene.states[i].visible);
                    scene.states[i].visible = false;
                }
                scene.render(&mut assets, &mut font, &mut hidden)?;
                assert_eq!(
                    hidden.pixels != full.pixels,
                    visible,
                    "{id} @ {now} 插地武器像素"
                );
                for i in weapon {
                    scene.states[i].visible = true;
                }
            }
            if let Some(root) = std::env::var_os("DNF_MONK_DRIVER_FRAMES") {
                let dir = std::path::PathBuf::from(root);
                std::fs::create_dir_all(&dir)?;
                let now = active.player.runtime.resources.now_ms;
                let file = if combination {
                    format!("combination-{}.png", retained.width)
                } else {
                    format!("driver-{id}-{}-{now}.png", retained.width)
                };
                retained.save(&dir.join(file))?;
            }
            if !active.player.runtime.resources.motions.isCarryWeapon() {
                let trail = scene
                    .spectra
                    .values()
                    .next()
                    .context("蓝拳离手后未提交拳部残影")?;
                if active.player.runtime.action.state == CharacterState::NormalAttack {
                    let mut sample = make_canvas()?;
                    let clear = sample.pixels.clone();
                    trail.draw(&scene, &mut assets, &mut sample)?;
                    assert!(clear != sample.pixels, "{id} 旧转职层未产生像素");
                }
            }
            if active.player.runtime.action.state == CharacterState::Standing {
                for n in &waiting.weapon_layers {
                    let name = format!("appearance-{}-{}-{n}", ch.slot, ch.name);
                    assert_eq!(
                        scene.state(scene.find(&name)?)?.visible,
                        active.player.runtime.resources.motions.isCarryWeapon()
                    );
                }
            }
            if let Some((index, _)) = active
                .player
                .effects
                .animations
                .iter()
                .enumerate()
                .find(|(_, v)| v.attached && v.path.contains("battleauramastery"))
            {
                let layer = scene.find(&format!("action-test-effect-{}-{index}", ch.slot))?;
                assert_eq!(
                    scene.mirrored_animations.contains(&layer.index()),
                    facing == MovementDirection::Left
                );
                scene.states[layer.index()].visible = false;
                let mut hidden = make_canvas()?;
                scene.render(&mut assets, &mut font, &mut hidden)?;
                assert!(hidden.pixels != full.pixels, "{id} 战环附层无像素差");
            }
            Ok(())
        };
        draw(&mut active, &mut pad)?;
        let attack = serde_json::from_value(pad.inspect().unwrap()["attack"].clone())?;
        assert!(pad.event(4, Started, Some(attack)));
        assert!(pad.event(4, Ended, Some(attack)));
        advance(&mut pad, &mut keys, &mut active.player, 1210)?;
        assert_eq!(
            active.player.runtime.action.state,
            CharacterState::NormalAttack
        );
        draw(&mut active, &mut pad)?;
        for t in [1300, 1800, 12000] {
            advance(&mut pad, &mut keys, &mut active.player, t)?;
        }
        let original = active
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 24002 && o.received_state != Some(4))
            .context("缺少首次落地物件")?
            .id;
        drag(&mut pad, Some(Ended));
        let mut start = None;
        for now in (12010..=13000).step_by(5) {
            advance(&mut pad, &mut keys, &mut active.player, now)?;
            if let Some(o) = active.player.objects.instances.iter().find(|o| {
                o.id != original && o.definition.index == 24002 && o.received_state != Some(4)
            }) {
                let age = now - *start.get_or_insert(now);
                if matches!(age, 0 | 35 | 70) {
                    if age == 70 {
                        for name in ["hit.ani", "start2.ani", "floor3.ani"] {
                            let path = format!("willdriver/{name}");
                            let layer =
                                o.attached.iter().find(|a| a.path.ends_with(&path)).unwrap();
                            assert!(layer.ground);
                            assert_eq!(layer.clock.flip_type, Some(3));
                        }
                    }
                    for &i in &driver.weapon_layers {
                        let path = &driver.layers[i];
                        assert!(o.attached.iter().any(|a| a.path == *path));
                        let (_, _, alpha, dy) = o.driver_visual(path, now).unwrap();
                        assert_eq!(
                            (alpha, dy),
                            match age {
                                0 => (Some(0), -100),
                                35 => (Some(127), -50),
                                _ => (None, 0),
                            }
                        );
                    }
                    draw(&mut active, &mut pad)?;
                }
            }
        }
        assert!(start.is_some());
        draw(&mut active, &mut pad)?;
        assert!(has_speed(&active.player));
        if number == 0 {
            // Effect3 有很长的起手空帧。由实际角色时钟进入首个有图帧后再检查两个朝向。
            active.player.receive_state(&StateRequest {
                state: CharacterState::for_job(PriestState::HeavenlyCombination),
                arguments: vec![],
                priority: 1,
                sent: true,
            })?;
            let mut shown = false;
            for now in (13010..16000).step_by(10) {
                advance(&mut pad, &mut keys, &mut active.player, now)?;
                if active.player.effects.animations.iter().any(|fx| {
                    fx.attached
                        && fx.path.ends_with("heavenlycombination/effect3.ani")
                        && fx.animation.frame == Some(1)
                }) {
                    draw(&mut active, &mut pad)?;
                    shown = true;
                    break;
                }
            }
            assert!(shown);
        }
        advance(&mut pad, &mut keys, &mut active.player, 24000)?;
        drag(&mut pad, None);
        for now in (24010..=25200).step_by(10) {
            advance(&mut pad, &mut keys, &mut active.player, now)?;
        }
        assert!(active.player.runtime.resources.motions.isCarryWeapon());
        assert!(!has_speed(&active.player));
        assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
        draw(&mut active, &mut pad)?;
        advance(&mut pad, &mut keys, &mut active.player, 25500)?;
        draw(&mut active, &mut pad)?;
        assert_eq!(
            room.combat
                .battle
                .aura_status_changes(Some(identity), 25200)
                .count(),
            0
        );
    }
    Ok(())
}
