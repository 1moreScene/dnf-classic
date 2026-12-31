//! 战斗法师的实际装备、独立动作、技能粒子和换装前后图层，使用正式洛兰房间与桌面宽屏。
use super::*;
use crate::appearance::AppearanceMotion;
use dnf_game::{
    character::{action_entry::ActionMotion, attribute_record::AttributeRecord},
    jobs::{mage::MageState, player::PlayerCharacter},
};
use dnf_protocol::player::CharacterStats;
use std::collections::BTreeSet;

/// 正式房间挂载的图包必须能解出 ANI 引用的所有独立帧，皮肤变化模板另由实际角色逐层展开。
#[test]
fn battle_mage_clip_assets() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let _ = room_fixture_test::setup(&mut assets, 0)?;
    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("battle-mage-resources.json"))?)?;
    let mut frames = BTreeSet::new();
    for path in metadata["scripts"]
        .as_object()
        .context("缺少战斗法师资源清单")?
        .keys()
        .filter(|p| p.ends_with(".ani"))
    {
        let clip = assets.animation(path)?;
        for (image, n) in clip.frames.iter().filter_map(|frame| frame.image.as_ref()) {
            if image.contains('%') {
                assert!(image.to_ascii_lowercase().ends_with("/mg_body%04d.img"));
                continue;
            }
            if frames.insert((image.to_ascii_lowercase(), *n)) {
                assets
                    .sprite(image, *n)
                    .with_context(|| format!("{path} → {image} 帧号 {n}"))?;
            }
        }
    }
    assert_eq!(frames.len(), 542);
    for index in [0, 1] {
        assert!(
            !assets
                .sprite("Interface/passive_sealing.img", index)?
                .pixels
                .is_empty()
        );
    }
    Ok(())
}

/// 与角色资料通知相同的 EQU、CHR、属性和技能装载入口。扫把只用于构造外观对照，未开放其穿戴资格。
fn prepare(
    assets: &mut Assets,
    room: &mut DungeonScene,
    facing: MovementDirection,
    item: u32,
    levels: &[[u8; 2]],
) -> Result<ActiveCharacter> {
    let mut ch = room.view.character.clone();
    ch.job = 3;
    ch.level = 60;
    ch.growth = if levels.iter().any(|v| v[0] == 83) {
        19
    } else {
        3
    };
    ch.appearance[0].item = item;
    let mut details = room_fixture_test::swordman_details(assets, 9, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
    details.stats =
        CharacterStats::new(AttributeRecord::for_level(&doc, 60, ch.grow_type())?.wire(100))?;
    details.equipment[0].id = item;
    details.skills = levels.to_vec();
    let mut active = ActiveCharacter::from_assets(assets, &ch, &details, false, 0)?;
    let player = &mut active.player;
    player.runtime.controlling = true;
    player.runtime.physics.locally_controlled = true;
    player.runtime.resources.facing = facing;
    player.particles.quality = 2;
    player
        .skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 50,
            ..Default::default()
        });
    let mut point = room.world.ground_position([320, 340]);
    point[0] = room.world.collision_map().columns() as i32 * 8;
    room.world.follow_world(point);
    player.place_in_room(room.entry.room().context("缺少战斗房间")?, 0, point)?;
    room.view = ActorView::prepare(assets, player, ch)?;
    Ok(active)
}

/// 复用同一张增量画布跨动作绘制，整帧另建；按环境变量可将关键帧输出到空目录。
pub(in crate::dungeon) fn frame(
    room: &DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    label: &str,
) -> Result<Canvas> {
    let mut scene = room.scene(assets, font, active)?;
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    let mut full = Canvas::desktop()?;
    scene.render(assets, font, &mut full)?;
    assert_eq!((full.width, full.height), (854, 480));
    let direction = active.player.runtime.resources.facing;
    let now = active.player.runtime.resources.now_ms;
    assert!(
        retained.pixels == full.pixels,
        "局部重绘残留 {direction:?} {label} {now}"
    );
    if let Some(out) = std::env::var_os("DNF_BATTLE_MAGE_FRAMES") {
        let dir = std::path::PathBuf::from(out);
        std::fs::create_dir_all(&dir)?;
        full.save(&dir.join(format!("{label}-{direction:?}-{now}.png")))?;
    }
    Ok(full)
}

/// 只撤下效果，不换动作、不移动武器和地图。两次绘制的差异须来自效果本身。
fn visible(
    room: &DungeonScene,
    active: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    full: &Canvas,
) -> Result<bool> {
    let layers = std::mem::take(&mut active.player.effects.animations);
    let objects = std::mem::take(&mut active.player.objects);
    let particles = std::mem::take(&mut active.player.particles);
    let mut plain = Canvas::desktop()?;
    room.scene(assets, font, active)?
        .render(assets, font, &mut plain)?;
    active.player.effects.animations = layers;
    active.player.objects = objects;
    active.player.particles = particles;
    Ok(full.pixels != plain.pixels)
}

/// 05h 接收入口按动作传原阶段参数，不直接指定任何贴图或当前帧。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}

/// 玩家按键由原快捷栏采样，本地状态请求与粒子按实际帧序消费。
fn tick(
    p: &mut PlayerCharacter,
    assets: &Assets,
    dev: &mut BindingInputContext,
    now: i32,
    pressed: bool,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    dev.primary.set_key(b.shortcuts[0], pressed);
    let held = b.sample(dev, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()?;
    p.advance_particles(&assets.pvf)
}

/// 同一时钟所选主体、所有装备层的攻击框必须合并到正式玩家碰撞消费者。
fn compare_boxes(
    assets: &mut Assets,
    room: &DungeonScene,
    actor: &ActiveCharacter,
    index: usize,
) -> Result<bool> {
    let m = &actor.player.runtime.resources.motions;
    let (key, clock) = m.getCurrentAnimation().context("缺少当前主体")?;
    assert_eq!((key.action, key.index), (ActionMotion::Extra, index));
    let Some(n) = clock.frame else {
        return Ok(false);
    };
    let visual = AppearanceMotion::load_runtime_at(
        assets,
        &room.view.character,
        "[etc motion]",
        Some(index),
    )?;
    assert!(!visual.weapon_layers.is_empty());
    let mut boxes = clock.clip.frames[n].attack_boxes.clone();
    for path in visual.additional_layers() {
        if let Some(layer) = assets.game_animation(path)?.frames.get(n) {
            boxes.extend_from_slice(&layer.attack_boxes);
        }
    }
    assert_eq!(m.current_attack_boxes(), boxes);
    Ok(!boxes.is_empty())
}

/// 龙花霸的三段不能掉回普通攻击。第二段由主体供框，另两段来自真实 EQU 装备层。
#[test]
fn battle_mage_weapon_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("../docs/pvf-script/evidence/battle-mage-weapon.json"),
    )?)?;
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, _) = room_fixture_test::setup(&mut assets, 0)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut poses = Vec::new();
        let mut retained = Canvas::desktop()?;
        for item in [33023, 33324, 33622, 33925, 34236] {
            let mut actor = prepare(
                &mut assets,
                &mut room,
                facing,
                item,
                &[[1, 1], [4, 5], [14, 5], [13, 5], [65, 1]],
            )?;
            let mut dev = BindingInputContext::default();
            let mut now = 0;
            for index in 0..3 {
                enter(&mut actor.player, CharacterState::NormalAttack, vec![index])?;
                let mut reached = false;
                for _ in 0..80 {
                    now += 10;
                    tick(&mut actor.player, &assets, &mut dev, now, false)?;
                    if actor.player.runtime.action.state != CharacterState::NormalAttack {
                        break;
                    }
                    if actor
                        .player
                        .runtime
                        .resources
                        .motions
                        .current_attack_boxes()
                        .is_empty()
                    {
                        continue;
                    }
                    reached = compare_boxes(&mut assets, &room, &actor, 9 + index as usize)?;
                    let full = frame(
                        &room,
                        &actor,
                        &mut assets,
                        &mut font,
                        &mut retained,
                        &format!("{item}-attack-{index}"),
                    )?;
                    if index == 0 {
                        assert!(
                            !poses.contains(&full.pixels),
                            "重复武器外观 {item} {facing:?}"
                        );
                        poses.push(full.pixels);
                    }
                    break;
                }
                assert!(reached, "缺少攻击框 {item} {index}");
                enter(&mut actor.player, CharacterState::Standing, vec![])?;
            }
            actor.player.runtime.skill_input.entries.fill(None);
            actor.player.runtime.skill_input.entries[0] = Some(13);
            let mut shown = false;
            for elapsed in (10..=1600).step_by(10) {
                tick(
                    &mut actor.player,
                    &assets,
                    &mut dev,
                    now + elapsed,
                    elapsed == 10,
                )?;
                let p = &actor.player;
                let swing = p
                    .effects
                    .animations
                    .iter()
                    .find(|v| v.attached && v.path.ends_with("/swing.ani"));
                if elapsed == 10 {
                    assert_eq!(
                        p.runtime.action.state.job::<MageState>(),
                        Some(MageState::Swing)
                    );
                } else if let Some(layer) = swing
                    && !shown
                {
                    assert!(layer.scale > 0.);
                    compare_boxes(&mut assets, &room, &actor, 3)?;
                    let full = frame(
                        &room,
                        &actor,
                        &mut assets,
                        &mut font,
                        &mut retained,
                        &format!("{item}-swing"),
                    )?;
                    shown = visible(&room, &mut actor, &mut assets, &mut font, &full)?;
                    continue;
                } else if elapsed != 1600 {
                    continue;
                }
                frame(
                    &room,
                    &actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &format!("{item}-swing"),
                )?;
            }
            assert!(shown, "碎霸刀光没有可见像素 {item} {facing:?}");
            assert_eq!(actor.player.runtime.action.state, CharacterState::Standing);
            assert!(!actor.player.effects.animations.iter().any(|v| v.attached));
            enter(
                &mut actor.player,
                CharacterState::for_job(MageState::PokeThrow),
                vec![0],
            )?;
            let layer = actor
                .player
                .effects
                .animations
                .iter()
                .find(|e| e.attached && e.path.ends_with("/pokethrow/try.ani"))
                .context("缺少圆舞棍试探图形")?;
            let right = report["measured"][item.to_string()]
                .as_i64()
                .context("缺少原指令右边距")?;
            assert_eq!(
                layer.offset,
                [i32::try_from(right)?, -41],
                "武器编号 {item} {facing:?}"
            );
            for elapsed in [1610, 1740, 1840, 2800] {
                tick(&mut actor.player, &assets, &mut dev, now + elapsed, false)?;
                frame(
                    &room,
                    &actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &format!("{item}-poke"),
                )?;
            }
        }
    }
    Ok(())
}

/// 空放、持续连刺、满蓄返身及长枪消失各用真实快捷栏。收招后检查独立尾效一并回收。
#[test]
fn battle_mage_skill_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, _) = room_fixture_test::setup(&mut assets, 0)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        for (skill, first, last, until) in [
            (65, 6, 6, 2000),
            (66, 12, 14, 6000),
            (68, 15, 16, 5200),
            (69, 17, 17, 8500),
        ] {
            let mut actor = prepare(&mut assets, &mut room, facing, 33023, &[[skill, 1]])?;
            actor.player.runtime.skill_input.entries.fill(None);
            actor.player.runtime.skill_input.entries[0] = Some(i32::from(skill));
            let mut dev = BindingInputContext::default();
            let mut retained = Canvas::desktop()?;
            let mut seen = BTreeSet::new();
            let mut shown = false;
            let mut full_charge = false;
            for now in (10..=until).step_by(10) {
                let pressed = now == 10 || (skill == 68 && now < 1750);
                let p = &mut actor.player;
                tick(p, &assets, &mut dev, now, pressed)?;
                let charging = skill == 68
                    && p.skill_hold(68)
                        .is_some_and(|h| h.active && h.progress >= 1.);
                let stage = p.runtime.resources.motions.getCurrentAnimation().and_then(|(k, _)| {
                    (k.action == ActionMotion::Extra && (first..=last).contains(&k.index))
                        .then_some(k.index)
                });
                let next = stage.is_some_and(|index| seen.insert(index));
                let fx = p.effects.animations.iter().any(|e| e.attached)
                    || !p.objects.effects.is_empty();
                let sample = now == until
                    || next
                    || (!full_charge && charging)
                    || (fx && !shown && now % 50 == 0)
                    || (stage.is_some() && now % 400 == 0);
                full_charge |= charging;
                if !sample {
                    continue;
                }
                let full = frame(
                    &room,
                    &actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &skill.to_string(),
                )?;
                if fx && !shown {
                    shown = visible(&room, &mut actor, &mut assets, &mut font, &full)?;
                }
            }
            assert_eq!(
                seen,
                (first..=last).collect(),
                "动作未进入 {skill} {facing:?}"
            );
            assert!(
                shown && (skill != 68 || full_charge),
                "技能没有完整发出 {skill} {facing:?}"
            );
            assert_eq!(
                actor.player.runtime.action.state,
                CharacterState::Standing,
                "未收招 {skill}"
            );
            assert!(
                !actor.player.effects.animations.iter().any(|e| e.attached),
                "残留附层 {skill}"
            );
            assert!(
                actor.player.objects.effects.is_empty(),
                "残留独立图形 {skill}"
            );
        }
    }
    Ok(())
}

/// 05h 观察方依次收到变身、派生和还原；以持矛角色检查独立主体、地面图形与还原后的原装束。
#[test]
fn battle_mage_teana_frames() -> Result<()> {
    use CharacterState::{DashAttack, JumpAttack, NormalAttack, Standing};
    use MageState::*;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, _) = room_fixture_test::setup(&mut assets, 0)?;
    let sd = dnf_pvf::sd::Document::parse(&assets.pvf.read("data/skill/mage.sd")?)?;
    let change = CharacterState::for_job(ChangeBellatrix);
    let back = CharacterState::for_job(ReturnBellatrix);
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut actor = prepare(
            &mut assets,
            &mut room,
            facing,
            33023,
            &[[1, 1], [5, 1], [83, 1], [84, 1]],
        )?;
        actor.player.runtime.controlling = false;
        actor.player.runtime.physics.locally_controlled = false;
        let mut retained = Canvas::desktop()?;
        let mut now = 0;
        let mut particles = false;
        let mut floor = false;
        let mut plain = String::new();
        for (label, state, args, independent, duration) in [
            ("before", Standing, vec![], false, 100),
            ("cast", change, vec![0], false, 800),
            ("lift", change, vec![1], false, 2310),
            ("change", change, vec![2], true, 700),
            ("stay", Standing, vec![], true, 400),
            ("attack1", NormalAttack, vec![0], true, 300),
            ("attack2", NormalAttack, vec![1], true, 300),
            ("attack3", NormalAttack, vec![2], true, 400),
            ("dashattack", DashAttack, vec![], true, 400),
            ("jumpattack", JumpAttack, vec![], true, 160),
            (
                "upper",
                CharacterState::for_job(BellatrixUpper),
                vec![],
                true,
                400,
            ),
            (
                "swing",
                CharacterState::for_job(BellatrixSwing),
                vec![],
                true,
                600,
            ),
            ("end", back, vec![0], true, sd.int("btx return time")?),
            ("back", back, vec![1], false, 600),
            ("after", Standing, vec![], false, 2200),
        ] {
            let p = &mut actor.player;
            enter(p, state, args)?;
            // 用 mg_body0000 和 supergirl 的原始首帧执行 4CBDCB 及 5AF5BB，得到身高和全宽。
            assert_eq!(
                (p.runtime.height, p.runtime.idle_half_width),
                if independent {
                    (134, Some(57))
                } else {
                    (84, Some(16))
                },
                "变身前后仍在使用旧待机主体 {label}"
            );
            let m = &p.runtime.resources.motions;
            let path = m.current_path().context("缺少变身动作")?;
            if label == "before" {
                plain = path.to_owned();
            }
            if label == "after" {
                assert_eq!(path, plain);
            }
            let key = m.getCurrentAnimation().context("变身动作没有时钟")?.0;
            let layers = m.independent_layers(key);
            assert_eq!(layers.is_some(), independent, "独立主体切换错误 {label}");
            if let Some(layers) = layers {
                let name = if label == "end" { "stay" } else { label };
                assert_eq!(
                    layers,
                    ["none", "dodge"].map(|suffix| format!(
                        "character/mage/animation/bellatrix/{name}{suffix}.ani"
                    ))
                );
                assert_eq!(path, layers[0]);
            }
            let start = now;
            while now < start + duration {
                now = (now + 20).min(start + duration);
                let p = &mut actor.player;
                p.update(now, &Default::default(), None)?;
                p.advance_particles(&assets.pvf)?;
                particles |= !p.particles.particles.is_empty();
                let elapsed = now - start;
                if elapsed != 20 && elapsed != duration && elapsed % 200 != 0 {
                    continue;
                }
                let ground = p
                    .effects
                    .animations
                    .iter()
                    .filter(|e| e.ground && e.attached && e.path.contains("/bellatrix/floor"))
                    .count();
                assert!(ground <= 1, "重复地面层 {label}");
                if label == "after" {
                    assert_eq!(ground, 0);
                }
                let canvas = frame(
                    &room,
                    &actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &format!("teana-{label}"),
                )?;
                if label == "stay" && ground == 1 && !floor {
                    floor = visible(&room, &mut actor, &mut assets, &mut font, &canvas)?;
                }
            }
        }
        assert!(particles && floor, "缺少变身粒子或光环 {facing:?}");
        assert!(
            !actor
                .player
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("/bellatrix/"))
        );
        assert!(actor.player.objects.effects.is_empty());
    }
    Ok(())
}

/// 原 15h 的两字节倍率按元素逐个送入观察席，05h 指向地图实际目标。销毁后继续推进粒子与局部重绘。
#[test]
fn battle_mage_chaser_frames() -> Result<()> {
    use dnf_protocol::peer::{
        ObjectDirection, SetStatePacket, StationaryObjectPacket, passive_network,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut room, _) = room_fixture_test::setup(&mut assets, 0)?;
        let mut actor = prepare(
            &mut assets,
            &mut room,
            facing,
            33324,
            &[[5, 1], [6, 1], [7, 1], [8, 1], [9, 1], [39, 1]],
        )?;
        let p = &mut actor.player;
        let owner = p.runtime.network_identity.context("未登记玩家")?;
        p.runtime.controlling = false;
        p.runtime.physics.locally_controlled = false;
        let battle = &mut room.combat.battle;
        battle.install_control(owner[1], None, 0);
        let enemy = battle.monsters[0]
            .object_candidate()
            .context("地图缺少可选怪物")?;
        let [n, u] = enemy.network.context("地图怪物缺少身份")?.map(i32::from);
        let [x, y, _] = enemy.position;
        let point = [
            x + if facing == MovementDirection::Right {
                -100
            } else {
                100
            },
            y,
        ];
        p.place_in_room(room.entry.room().context("地图未就绪")?, 0, point)?;
        room.world.follow_world(point);
        enter(p, CharacterState::Standing, vec![])?;
        battle.install_player_native_targets(&mut [p])?;
        let network_id = passive_network(0);
        let mut retained = Canvas::desktop()?;
        let mut now = 0;
        for (i, index) in [23002, 23003, 23004, 23005, 23006].into_iter().enumerate() {
            let object_id = 100 + i as u16;
            let identity = [network_id, object_id];
            let p = &mut actor.player;
            let packet = StationaryObjectPacket {
                owner: Some(owner),
                identity,
                index,
                parameter: if i == 1 { 10000 } else { 0 },
                direction: ObjectDirection::Right,
                position: p.runtime.position().map(|x| x as i16),
                data: if i == 2 { 150u16 } else { 100u16 }.to_le_bytes(),
            }
            .message();
            assert!(p.receive_mage_stationary_body(&packet.body, 0, now)?);
            assert!(!p.receive_mage_stationary_body(&packet.body, 0, now)?);
            let start = now;
            let mut visible_stages = BTreeSet::new();
            let mut particles = false;
            for elapsed in (20..=3400).step_by(20) {
                let p = &mut actor.player;
                let transition = match elapsed {
                    620 => Some((3, vec![n, u, 400])),
                    1020 => Some((4, vec![0, n, u])),
                    1800 => {
                        p.objects.receive_destroy(identity)?;
                        None
                    }
                    _ => None,
                };
                if let Some((state, arguments)) = transition {
                    p.objects.receive_object_state(
                        &SetStatePacket {
                            network_id,
                            object_id,
                            state,
                            arguments,
                        },
                        now,
                    )?;
                }
                now = start + elapsed;
                p.update(now, &Default::default(), None)?;
                p.advance_particles(&assets.pvf)?;
                particles |= elapsed > 1020 && !p.particles.particles.is_empty();
                if !matches!(
                    elapsed,
                    20 | 120
                        | 400
                        | 600
                        | 620
                        | 760
                        | 900
                        | 1000
                        | 1020
                        | 1080
                        | 1140
                        | 1280
                        | 1800
                        | 2200
                        | 3400
                ) {
                    continue;
                }
                let canvas = frame(
                    &room,
                    &actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &format!("chaser-{index}"),
                )?;
                let rank = match elapsed {
                    0..=600 => 0,
                    601..=1000 => 1,
                    _ => 2,
                };
                if elapsed < 1800 && visible(&room, &mut actor, &mut assets, &mut font, &canvas)? {
                    visible_stages.insert(rank);
                }
            }
            assert_eq!(
                visible_stages,
                BTreeSet::from([0, 1, 2]),
                "炫纹不可见 {index} {facing:?}"
            );
            assert!(particles, "炫纹未生成粒子 {index} {facing:?}");
            assert!(
                actor.player.objects.instances.is_empty(),
                "炫纹未销毁 {index}"
            );
        }
    }
    Ok(())
}

/// 在两次龙花霸末击的有效帧送入命中回调，然后用技能快捷键检查汇聚、下砸、爆炸与回收。
#[test]
fn battle_mage_press_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, _) = room_fixture_test::setup(&mut assets, 0)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut actor = prepare(
            &mut assets,
            &mut room,
            facing,
            33023,
            &[[1, 1], [5, 1], [10, 1]],
        )?;
        let target = room.combat.battle.monsters[0]
            .object_candidate()
            .and_then(|c| c.network)
            .context("缺少洛兰目标")?;
        let mut dev = BindingInputContext::default();
        let mut retained = Canvas::desktop()?;
        let mut now = 0;
        let p = &mut actor.player;
        for n in 1..=2 {
            enter(p, CharacterState::NormalAttack, vec![2])?;
            for _ in 0..80 {
                now += 10;
                tick(p, &assets, &mut dev, now, false)?;
                if !p
                    .runtime
                    .resources
                    .motions
                    .current_attack_boxes()
                    .is_empty()
                {
                    p.chaser_hit(target, false, n)?;
                    break;
                }
            }
            assert_eq!(p.objects.instances.len(), n as usize);
            enter(p, CharacterState::Standing, vec![])?;
        }
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[0] = Some(10);
        let mut stages = BTreeSet::new();
        let mut shown = false;
        for elapsed in (10..=4500).step_by(10) {
            let p = &mut actor.player;
            tick(p, &assets, &mut dev, now + elapsed, elapsed == 10)?;
            let mut sample = matches!(elapsed, 10 | 4500) || elapsed <= 2000 && elapsed % 200 == 0;
            for name in ["charge.ani", "smash.ani"] {
                if p.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.ends_with(name))
                {
                    sample |= stages.insert(name);
                }
            }
            if p.objects
                .instances
                .iter()
                .any(|o| o.definition.index == 23030)
            {
                sample |= stages.insert("23030");
            }
            if sample {
                let canvas = frame(
                    &room,
                    &actor,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    "press",
                )?;
                if !shown && stages.contains("23030") {
                    shown = visible(&room, &mut actor, &mut assets, &mut font, &canvas)?;
                }
            }
        }
        assert_eq!(stages, BTreeSet::from(["charge.ani", "smash.ani", "23030"]));
        assert!(shown);
        assert!(actor.player.objects.instances.is_empty());
        assert!(
            !actor
                .player
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("/chasersexplosion/"))
        );
    }
    Ok(())
}
