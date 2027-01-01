//! 以真实 CRE、EQU 和洛兰地图检查宠物输入、动画、生成与失效。
use super::*;
use crate::{audio::SceneAudio, canvas::Canvas, font::Font, game_ui::GameUi};
use dnf_protocol::creature::Record;
use std::path::Path;

/// 按本机的 USERINFO 穿戴表和通知 105 安装一只存活实例。
pub(in crate::dungeon) fn equipped(assets: &Assets, owner: u16, item: u32) -> Result<GameUi> {
    let mut ui = GameUi::default();
    ui.data.actor_id = Some(owner);
    let mut details = room_fixture_test::swordman_details(assets, owner, 50)?;
    let mut wear = details.equipment[0].clone();
    wear.slot = 19;
    wear.id = item;
    wear.additional = 1;
    details.equipment.push(wear);
    details.creature_level = 50;
    ui.data.details.push(details);
    ui.data.creatures.insert(
        1,
        Record {
            uid: 1,
            stomach: 100,
            experience: 0,
            level: 50,
            name: String::new(),
            no_charge: false,
        },
    );
    Ok(ui)
}

/// 逐项核对注册表及两个技能入口。被动、空动作不应进入主动键分派。
#[test]
fn creature_skill_registry() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let catalog = dnf_pvf::appearance::numbered_paths(&pvf.read("creature/creature.lst")?)?;
    assert_eq!(catalog.len(), 40);
    let mut counts = [0; 4];
    for &species in catalog.keys() {
        let skill = dnf_pvf::equipment::CreatureSkillInfo::load(&pvf, species)?.unwrap();
        let mut mask = 0;
        for tier in 0..2 {
            let active = !skill.passive[tier] && !skill.motions[3 + tier].is_empty();
            assert_eq!(
                supported(species, tier),
                active,
                "CRE {species} tier {tier}"
            );
            if active {
                mask |= 1 << tier;
            }
        }
        counts[mask] += 1;
    }
    assert_eq!(counts, [2, 12, 2, 24]);
    Ok(())
}

/// 原普通动作进入第 3 帧产生物件。检查首帧、释放帧及动作结束后的蓄力重置。
#[test]
fn creature_projectile_and_lifetime() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut audio = SceneAudio::default();
    for (item, shot, count) in [(63008, 60003, 2), (63009, 60004, 1), (63010, 60006, 1)] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let owner = active.actor_id;
        let mut ui = equipped(&assets, owner, item)?;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
        let t = room.creatures[&owner].info.recovery[0];
        // 使用账号第 8 项实际按键，经过设备门和指令历史再施放。
        let map = dnf_protocol::options::KeyMap::default();
        let mut bindings =
            dnf_game::character::input::CharacterInputBindings::configured(&map, true);
        room.devices.primary.set_key(i32::from(map.0[8]), true);
        let held = bindings.sample(&mut room.devices, &mut active.player.runtime, true);
        assert!(held.contains(&(LogicalKey::Creature as i32)));
        active.player.runtime.checker.update(t, &held)?;
        room.devices.primary.set_key(i32::from(map.0[8]), false);
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, t)?;
        assert!(room.creatures[&owner].casting());
        assert!(active.player.objects.instances.is_empty());
        let mut rendered = false;
        for now in (t + 16..t + 3000).step_by(16) {
            active
                .player
                .runtime
                .checker
                .update(now, &Default::default())?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)?;
            if !active.player.objects.instances.is_empty() && !rendered {
                let mut canvas = Canvas::desktop()?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut canvas,
                )?;
                if let Some(dir) = std::env::var_os("DNF_CREATURE_UI_SCREEN_DIR") {
                    canvas.save(&Path::new(&dir).join(format!("skill-{item}.png")))?;
                }
                rendered = true;
            }
            if !room.creatures[&owner].casting() {
                break;
            }
        }
        assert!(rendered, "missing shot {shot}");
        assert_eq!(
            active
                .player
                .objects
                .instances
                .iter()
                .filter(|o| o.definition.index == shot)
                .count(),
            count
        );
        assert!(room.creatures[&owner].charge_started > t);
        ui.data.creatures.get_mut(&1).unwrap().stomach = 0;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, t + 3000)?;
        assert!(!room.creatures.contains_key(&owner));
    }
    Ok(())
}

/// 验证真实变身模板的生成位置、等级和仅一次登记，死亡或无装备时不保留空壳。
#[test]
fn creature_summon_runs_once() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut audio = SceneAudio::default();
    for item in [63040, 63042, 63044, 63046, 63048, 63054, 63056] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let owner = active.actor_id;
        let mut ui = equipped(&assets, owner, item)?;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
        let t = room.creatures[&owner].info.recovery[0];
        let index = room.creatures[&owner].info.integers[0] as u32;
        active
            .player
            .runtime
            .checker
            .update(t, &[LogicalKey::Creature as i32].into())?;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, t)?;
        assert!(room.summons.0.is_empty());
        for now in [t + 500, t + 1000] {
            active
                .player
                .runtime
                .checker
                .update(now, &Default::default())?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)?;
            assert_eq!(room.summons.0.len(), 1, "creature EQU {item}");
            let summoned = &room.summons.0[0];
            assert_eq!(summoned.index, index);
            assert_eq!(summoned.level, 50);
            assert_eq!(summoned.position[2], 0);
        }
    }
    Ok(())
}

/// 使用原版物品、时钟和宠物键验证主人限定增益，确认额外动作只触发一次。
#[test]
fn creature_owner_effects() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut audio = SceneAudio::default();
    for (item, species, base) in [
        (63058, 35, stat::STRENGTH),
        (63060, 36, stat::INTELLIGENCE),
        (63062, 37, stat::STRENGTH),
        (63064, 38, stat::INTELLIGENCE),
        (63070, 41, stat::HP_MAX),
    ] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let owner = active.actor_id;
        let mut ui = equipped(&assets, owner, item)?;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
        let pet = &room.creatures[&owner];
        assert_eq!(pet.species, species);
        let t = pet.info.recovery[0];
        let before = active.effects.changes.len();
        let mut stages = Vec::new();
        for now in (t..=t + 5000).step_by(16) {
            let keys = if now == t {
                [LogicalKey::Creature as i32].into()
            } else {
                Default::default()
            };
            active.player.runtime.checker.update(now, &keys)?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)?;
            if let Some((stage, _)) = room.creatures[&owner].extra
                && stages.last() != Some(&stage)
            {
                stages.push(stage);
            }
        }
        let changes = &active.effects.changes[before..];
        assert_eq!(
            changes.len(),
            if matches!(species, 35 | 36) { 1 } else { 2 },
            "{item}"
        );
        assert_eq!(changes[0].0.kind, base);
        assert!(!changes[0].0.percent);
        match species {
            35 | 36 => {
                assert_eq!(changes[0].0.value, 30.);
                assert_eq!(stages, [0]);
                let end = changes[0].1;
                room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, end)?;
                assert_eq!(room.creatures[&owner].extra, Some((1, None)));
            }
            37 | 38 => {
                assert!(changes[1].0.percent);
                assert_eq!(
                    changes[1].0.kind,
                    if species == 37 {
                        stat::ATTACK_SPEED
                    } else {
                        stat::CAST_SPEED
                    }
                );
                assert_eq!(changes[1].1, t + 20000);
            }
            41 => {
                assert_eq!(changes[1].0.kind, stat::MP_MAX);
                assert_eq!(stages, [5, 6]);
                assert!(room.creatures[&owner].extra.is_none());
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

/// 将原怪物受击框置于宠物技能的路径上，检查按键、动作实际攻击框和怪物 HP，结束后再次按键仍需蓄积。
#[test]
fn creature_body_hit() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut audio = SceneAudio::default();
    for item in [63000, 63001, 63002, 63003, 63019] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let owner = active.actor_id;
        let mut ui = equipped(&assets, owner, item)?;
        let target = &mut room.combat.battle.monsters[0];
        ProcAnimation(&mut target.animation, 0)?;
        let hp = target.hp;
        let [x, y, _] = target.position();
        let r = &mut active.player.runtime;
        r.resources.facing = MovementDirection::Right;
        r.physics.axes[0].position = (x - 60) as f32;
        r.physics.axes[1].position = y as f32;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
        let t = room.creatures[&owner].info.recovery[0];
        for now in (t..=t + 1500).step_by(16) {
            let keys = if now == t {
                [LogicalKey::Creature as i32].into()
            } else {
                Default::default()
            };
            active.player.runtime.checker.update(now, &keys)?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)?;
            if now == t {
                assert!(room.creatures[&owner].rush.is_some(), "{item}");
            }
        }
        assert!(
            room.combat.battle.monsters[0].hp < hp,
            "no CRE contact for {item}"
        );
        assert!(!room.creatures[&owner].casting());
    }
    Ok(())
}

/// 18 的被动按每分钟恢复换算，19 的终结技给存活队员同时增加两种防御。
#[test]
fn creature_regeneration_and_defense() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut audio = SceneAudio::default();
    let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    let owner = active.actor_id;
    let mut ui = equipped(&assets, owner, 63011)?;
    room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
    let pet = &room.creatures[&owner];
    let regen = pet.passive_change(50).context("missing meditation")?;
    assert_eq!(regen.kind, stat::MP_REGEN);
    assert_eq!(regen.value, 15.);
    ui.data.details[0]
        .equipment
        .iter_mut()
        .find(|e| e.slot == 19)
        .unwrap()
        .id = 63012;
    room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 10)?;
    let pet = &room.creatures[&owner];
    assert!(pet.passive_change(50).is_none());
    let before = active.effects.changes.len();
    apply_party_skill(&mut active, &mut room.others, owner, pet, 1, 50, 10)?;
    let after = &active.effects.changes[before..];
    assert_eq!(after.len(), 2);
    for ((change, end), kind) in after
        .iter()
        .zip([stat::MAGICAL_DEFENSE, stat::PHYSICAL_DEFENSE])
    {
        assert_eq!((change.kind, change.value, *end), (kind, 2000., 20010));
    }
    Ok(())
}

/// 同一只玛巴斯在手机宽屏中展示原头像和蓄积进度。轻点跨过设备绑定后仍由战斗控制席施放。
#[test]
fn creature_mobile_skill() -> Result<()> {
    use crate::{
        touch_pad::{Mode, Pad},
        town::mobile,
        window::TouchPhase,
    };
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.touch_controls = true;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut audio = SceneAudio::default();
    for (w, h, tier) in [(16, 9, 0), (2868, 1320, 0), (20, 9, 1)] {
        let width = mobile::configure(w, h);
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let owner = active.actor_id;
        let mut ui = equipped(&assets, owner, 63009)?;
        let mut pad = Pad::default();
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
        let t = room.creatures[&owner].info.recovery[..=tier]
            .iter()
            .sum::<i32>();
        let mut previous = 0;
        for now in [t / 2, t] {
            for tick in (previous + 16..now).step_by(if tier == 0 { 16 } else { 200 }) {
                room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, tick)?;
            }
            previous = now;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)?;
            let key = room
                .creature_key(&active, &ui.data)
                .context("missing creature key")?;
            assert_eq!((key.species, key.ready), (16, tier == 1 || now == t));
            if now == t {
                assert_eq!(key.charge, Some((36, if tier == 1 { 64 } else { 40 })));
            }
            let name = if now == t {
                "小布丁"
            } else {
                assets.strings.getStr(0x26f)?
            };
            assets.title_overrides.set_profile(
                owner,
                dnf_protocol::player::PublicProfile {
                    creature_item: 63009,
                    creature_alive: true,
                    creature_name: name.to_owned(),
                    ..Default::default()
                },
            );
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            assert_eq!(
                scene.find(&format!("creature-name-{owner}")).is_ok(),
                now == t
            );
            scene.enable_wide_preview();
            scene.touch_controls = true;
            // 触控绘制点在底栏末尾。必须先构建完整 HUD，避免在地图下层画出不可见的按键。
            let status =
                crate::game_ui::PlayerStatus::from_player(owner, &active.player, &active.rules);
            ui.hud.update_gauges(now, status.gauges()?, None)?;
            ui.build(
                &mut scene,
                &mut assets,
                &mut font,
                &room.view.character,
                Some(&status),
            )?;
            pad.prepare(&scene, Some(Mode::Battle(0)), false, 0);
            let (order, geometry) = pad.ring_layout();
            pad.rings.sync(
                &mut active.player,
                ui.hud.extended_skill_slots,
                order,
                geometry,
            );
            pad.sync_creature(Some(key));
            let inspected = pad.inspect().unwrap();
            let circle = &inspected["creature"];
            let x = circle[0].as_i64().unwrap() as i32;
            let y = circle[1].as_i64().unwrap() as i32;
            let mut canvas = Canvas::mobile()?;
            assert_eq!(canvas.width, width as usize);
            canvas.begin_frame();
            scene.render(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            let baseline = canvas.pixels.clone();
            scene.touch_pad = pad.overlay()?;
            canvas.begin_frame();
            scene.render(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            let radius = circle[2].as_i64().unwrap() as i32 / 2;
            let changed = (y - radius..y + radius).any(|line| {
                let start = line as usize * canvas.width + (x + mobile::inset() - radius) as usize;
                let end = start + 2 * radius as usize;
                canvas.pixels[start..end] != baseline[start..end]
            });
            assert!(changed, "invisible creature button at {width}: {circle}");
            if let Some(dir) = std::env::var_os("DNF_CREATURE_UI_SCREEN_DIR") {
                canvas.save(&Path::new(&dir).join(format!("mobile-skill-{width}-{now}.png")))?;
            }
            // 普通段已经能施放时继续等待，第二个触点才测试终结技能。
            if tier == 1 && now < t {
                continue;
            }
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                assert!(pad.dispatch(&mut scene, &mut font, true, 1, phase, Some([x, y]))?);
            }
            let mut input = pad.sample();
            let bindings = &mut active.player.skill_environment.bindings;
            input.bind(&mut room.devices, bindings);
            let held = bindings.sample(&mut room.devices, &mut active.player.runtime, true);
            assert_eq!(held.contains(&(LogicalKey::Creature as i32)), now == t);
            active.player.runtime.checker.update(now + 1, &held)?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now + 1)?;
            assert_eq!(room.creatures[&owner].casting(), now == t);
            if now == t {
                assert_eq!(room.creatures[&owner].attack.tier, tier);
            }
        }
        ui.data.creatures.get_mut(&1).unwrap().stomach = 0;
        assert!(room.creature_key(&active, &ui.data).is_none());
    }
    mobile::configure_desktop();
    Ok(())
}

#[path = "pvp_test.rs"]
mod pvp_test;

/// 逐项从正式 EQU 选择状态 4 或 5。离屏覆盖起手、有效段、退态，进图使用的真实对象世界单独推进。
#[test]
fn creature_attack_render() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let mut audio = SceneAudio::default();
    let mut canvas = Canvas::desktop()?;
    for (item, species, tier, object) in [
        (63001, 2, 1, 0),
        (63002, 3, 1, 0),
        (63027, 4, 0, 60017),
        (63027, 4, 1, 60015),
        (63029, 5, 0, 60018),
        (63029, 5, 1, 0),
        (63030, 6, 1, 60019),
        (63004, 8, 0, 60013),
        (63004, 8, 1, 0),
        (63019, 9, 1, 60009),
        (63020, 10, 0, 0),
        (63020, 10, 1, 60012),
        (63021, 11, 1, 60011),
        (63032, 12, 0, 60021),
        (63033, 13, 0, 60022),
        (63033, 13, 1, 60023),
        (63034, 14, 0, 60025),
        (63034, 14, 1, 60027),
        (63011, 18, 1, 60014),
        (63036, 22, 0, 0),
        (63036, 22, 1, 60029),
        (63037, 23, 1, 60030),
        (63038, 24, 1, 60031),
    ] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let actor = active.actor_id;
        let mut ui = equipped(&assets, actor, item)?;
        active.player.runtime.resources.facing = if item % 2 == 0 {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, 0)?;
        let info = &room.creatures[&actor].info;
        let t = info.recovery[0] + if tier == 1 { info.recovery[1] } else { 0 };
        let mut fired = false;
        let mut completed = false;
        for now in (t..=t + 6000).step_by(20) {
            let keys = if now == t {
                [LogicalKey::Creature as i32].into()
            } else {
                Default::default()
            };
            active.player.runtime.checker.update(now, &keys)?;
            room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)
                .with_context(|| format!("CRE {species}/{tier} at {}", now - t))?;
            let pet = &room.creatures[&actor];
            if now == t {
                assert!(
                    pet.casting(),
                    "CRE {species}/{tier} MP {} at {t}",
                    active.player.usage.mp.value
                );
                assert_eq!((pet.species, pet.attack.tier), (species, tier));
            }
            let pos = active.player.runtime.position();
            let pulse = if object == 0 {
                now >= t + 200
            } else {
                active
                    .player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == object)
            };
            active.player.objects.advance(now, pos, true)?;
            active
                .player
                .particles
                .advance(&assets.pvf, &mut active.player.objects, now)?;
            if now == t || pulse && !fired || !pet.casting() {
                let phase = if now == t {
                    "start"
                } else if !pet.casting() {
                    "end"
                } else {
                    "active"
                };
                room.scene(&mut assets, &mut font, &active)?
                    .render(&mut assets, &mut font, &mut canvas)
                    .with_context(|| format!("render CRE {species}/{tier} {phase}"))?;
                if let Some(dir) = std::env::var_os("DNF_CREATURE_ATTACK_SCREEN_DIR") {
                    canvas
                        .save(&Path::new(&dir).join(format!("cre-{species}-{tier}-{phase}.png")))?;
                }
            }
            fired |= pulse;
            if !pet.casting() {
                completed = true;
                break;
            }
        }
        assert!(completed, "CRE {species}/{tier} did not end");
        assert!(fired, "CRE {species}/{tier} missing OBJ {object}");
    }
    Ok(())
}

#[path = "field_test.rs"]
mod field_test;
