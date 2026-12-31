//! 真实房间的装备异常、第一受击图和两遍状态绘制。
use super::*;
use crate::{actor_view::status::Projection, canvas::Canvas, font::Font};
use dnf_game::{
    age_type::AgeType,
    character::active_status::{ActiveStatus::*, ActiveStatusSource},
};

/// 从 523DDB 实际选用的 IMG 独立复算三张冰层，轮换左右朝向后检查画面像素和前后关系。
#[test]
fn monster_status_projection() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut dungeon, mut active) = super::super::room_fixture_test::setup(&mut assets, 0)?;
    let source = ActiveStatusSource::character(&active.player.runtime)?;
    let m = &mut dungeon.combat.battle.monsters[0];
    let damage = assets.animation(m.first_damage_body().context("缺少第一受击动作")?)?;
    let frame = &damage.frames[0];
    let (path, index) = frame.image.as_ref().unwrap();
    let sprite = assets.sprite(path, *index)?;
    let expected = [sprite.width, sprite.height].map(|v| v as f64);
    let rate = [1_f32 / 130., 1_f32 / 140.];
    let expected = std::array::from_fn(|i| {
        (expected[i] * f64::from(frame.scale[i] * m.motion_scale()) * f64::from(rate[i])) as f32
    });
    let [owner, uid] = m.identity();
    for kind in [Hold, Freeze] {
        let slot = kind.parameters(&active.player.runtime.resources.statuses.table, 60, 0x211);
        m.equipment_status(&assets.pvf, active.actor_id, slot, source, 0, 3)?
            .with_context(|| format!("房间控制端未安装 {kind:?}"))?;
    }
    dungeon.advance_battle(&mut active, 1, &mut assets)?;
    let [x, y, _] = dungeon.combat.battle.monsters[0].position();
    dungeon.world.follow_world([x, y]);
    for right in [false, true] {
        dungeon.combat.battle.monsters[0].right = right;
        let states = dungeon.combat.battle.monsters[0].statuses.as_ref().unwrap();
        let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
        let first = scene.find(&format!("mob-{owner}-{uid}-0"))?.index();
        let mut ice = vec![];
        let mut holds = 0;
        for (n, layer) in states.layers().enumerate() {
            let id = scene
                .find(&format!("mob-status-{owner}-{uid}-{n}"))?
                .index();
            let frozen = layer.owner == Some(Freeze);
            assert_eq!(id < first, layer.back);
            assert_eq!(scene.mirrored_animations.contains(&id), frozen && !right);
            if frozen {
                assert_eq!(
                    scene.players[id].as_ref().unwrap().scaled_visual().scale,
                    expected
                );
                ice.push(id);
            } else if layer.owner == Some(Hold) {
                assert_eq!(ice.len(), 3);
                holds += 1;
            }
        }
        assert_eq!((ice.len(), holds), (3, 3));
        let mut baseline = Canvas::desktop()?;
        let mut removed = Canvas::desktop()?;
        scene.render_frame(&mut assets, &mut font, &mut baseline)?;
        for id in ice {
            scene.states[id].visible = false;
        }
        scene.render_frame(&mut assets, &mut font, &mut removed)?;
        assert!(
            baseline.pixels != removed.pixels,
            "冰层未在宽屏画面产生任何像素"
        );
    }
    // 额外用同一批实际 ANI 与 Python 捕获的原 AD9230 参数逐条比对。
    let Some(input) = std::env::var_os("DNF_STATUS_PROJECTION") else {
        return Ok(());
    };
    let m = &mut dungeon.combat.battle.monsters[0];
    for kind in [
        Slow,
        Stun,
        Blind,
        Lightning,
        Stone,
        Burn,
        Bleeding,
        Haste,
        Confuse,
        ArmorBreak,
        WeaponBreak,
    ] {
        let slot = kind.parameters(&active.player.runtime.resources.statuses.table, 60, 0x211);
        m.equipment_status(&assets.pvf, active.actor_id, slot, source, 1, 3)?
            .with_context(|| format!("缺少 {kind:?}"))?;
    }
    let pos = m.position();
    let states = m.statuses.as_mut().unwrap();
    states.advance_visuals(&assets.pvf, &mut active.player.particles, pos, m.right, 1)?;
    let cases: Vec<(i32, bool, bool, i32, Vec<[i32; 3]>)> =
        serde_json::from_slice(&std::fs::read(input)?)?;
    let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
    let states = dungeon.combat.battle.monsters[0].statuses.as_ref().unwrap();
    let mut attached = vec![];
    let mut ordinary = false;
    for (n, layer) in states.layers().enumerate().filter(|(_, layer)| !layer.back) {
        if !matches!(layer.owner, Some(ArmorBreak | WeaponBreak)) {
            ordinary = true;
            continue;
        }
        assert!(!ordinary);
        let id = scene
            .find(&format!("mob-status-{owner}-{uid}-{n}"))?
            .index();
        let y = dungeon.world.screen_position(pos, Layer::Normal)[1];
        assert_eq!(
            scene.states[id].position[1],
            y - dungeon.combat.battle.monsters[0].hit_height() - 35
        );
        attached.push((
            layer.owner.unwrap(),
            layer.path.ends_with("lineardodge.ani"),
        ));
    }
    assert_eq!(
        attached,
        [
            (ArmorBreak, false),
            (WeaponBreak, false),
            (ArmorBreak, true),
            (WeaponBreak, true),
        ]
    );
    for (case, (kind, front, left, age, expected)) in cases.into_iter().enumerate() {
        assets.age_type = if age == 2 {
            AgeType::Teen
        } else {
            AgeType::Adult
        };
        let projection = Projection {
            screen: [420, 277],
            height: 93,
            z: 37,
            mirrored: left,
            damage: false,
            alpha: 255,
        };
        let start = scene.states.len();
        for (i, layer) in states.layers().enumerate() {
            if layer.owner.map(|v| v as i32) == Some(kind) && layer.back != front {
                projection.draw(
                    &mut scene,
                    &mut assets,
                    format!("status-test-{case}-{i}"),
                    layer,
                    None,
                )?;
            }
        }
        let actual: Vec<_> = (start..scene.states.len())
            .map(|i| {
                let [x, y] = scene.states[i].position;
                [x, y, i32::from(scene.mirrored_animations.contains(&i))]
            })
            .collect();
        assert_eq!(
            actual, expected,
            "槽 {kind} 前层 {front} 左 {left} 分级 {age}"
        );
    }
    Ok(())
}

/// 月光酒馆的领主哥布林与光剑剑魂。固定暴击、命中及感电概率，保留冲刺、判交和浮空。
#[test]
fn delayed_contact_training() -> Result<()> {
    use crate::dungeon::benchmark_room;
    use crate::game_ui::{GameUi, training::Training};
    use dnf_game::{
        character::{StateRequest, active_status::StatusAttack, state::CharacterState},
        jobs::swordman::state::SwordmanState,
    };
    use dnf_pvf::town::Layer;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let mut canvas = Canvas::desktop()?;
    let mut font = Font::new(assets.font()?)?;
    let (base, _) =
        benchmark_room::setup_level(&mut assets, 0, 0, benchmark_room::LORIEN, 27675, 60)?;
    let mut character = base.view.character.clone();
    character.growth = 1;
    character.appearance[0].item = 28205;
    let mut details = benchmark_room::swordman_details(&assets, 9, 60)?;
    details.equipment[0].id = character.appearance[0].item;
    details.skills = vec![[27, 1], [4, 10], [72, 1]];
    let mut actor =
        ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &character, &details, 0)?;
    actor.player.runtime.controlling = true;
    actor.player.runtime.damage.clock = || 0;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut settings = Training::load(&mut assets, &maps, character.level)?;
    settings.rank = 2;
    settings.health = 4;
    settings.reaction = 1;
    settings.accuracy = true;
    settings.critical = true;
    let mut room = DungeonScene::load_training(
        &mut assets,
        &maps,
        &mut actor,
        character,
        settings.map_id(),
        0,
    )?;
    room.summon_target(&assets, &actor, &mut settings, 1, 0)?;
    let [x, y, _] = room.combat.battle.monsters[0].position();
    room.world.follow_world([x, y]);
    let state = CharacterState::for_job(SwordmanState::RapidMoveSlash);
    for arguments in [vec![0, 1], vec![1, 4]] {
        actor.player.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    let attack = &mut actor.player.runtime.resources.motions.attack;
    attack
        .active_status
        .iter_mut()
        .find(|s| s.status == Lightning as i32)
        .unwrap()
        .probability = 100.;
    let mut times = Vec::new();
    for now in (0..=700).step_by(10) {
        actor
            .player
            .update(now, &Default::default(), Some(room.world.collision_map()))?;
        actor.player.apply_local_notifications()?;
        let target = &room.combat.battle.monsters[0];
        let [tx, _, tz] = target.position();
        let height = target.hit_height();
        let body = assets.animation(&target.layers()[target.body_layer()])?;
        let edges = body.frames[target.animation.frame.unwrap_or(0)]
            .bounds(&mut assets, target.motion_scale())?;
        let (left, right) = if target.right {
            (edges.left, edges.right)
        } else {
            (edges.right, edges.left)
        };
        room.advance_battle(&mut actor, now, &mut assets)?;
        let m = &room.combat.battle.monsters[0];
        let position = m.position();
        let lightning = m.statuses.as_ref().and_then(|s| {
            s.attacks.iter().find_map(|a| {
                if let StatusAttack::Lightning {
                    position, contact, ..
                } = a
                {
                    Some((position.map(i32::from), contact.map(i32::from)))
                } else {
                    None
                }
            })
        });
        room.monster_status_hits(&mut actor, &assets.pvf)?;
        room.impacts.advance(&mut assets, now)?;
        if let Some((point, sub)) = lightning {
            times.push(now);
            if times.len() > 1 {
                let player = actor.player.runtime.position();
                assert!(
                    (tx - left..=tx + right).contains(&point[0]),
                    "{point:?} 目标 {tx} 主体 {edges:?}"
                );
                assert!(
                    tz > 0 && (tz..=tz + height).contains(&point[2]),
                    "受体 Z {tz} 身高 {height} 接触 {point:?}"
                );
                assert!(
                    player[0] > tx + right && point[0] == tx + right,
                    "未穿过目标 {player:?}"
                );
                let mut scene = room.scene(&mut assets, &mut font, &actor)?;
                // 首击与首轮感电分别占用 0、1。两次新暴击各自以对应接触框为中心。
                let mut labels = vec![];
                for (i, [x, _, z]) in [(2, point), (3, [sub[0], sub[1], sub[2]])] {
                    let center = room
                        .world
                        .screen_position([x, position[1], z], Layer::Normal);
                    let id = scene.find(&format!("critical-{i}"))?;
                    let critical = scene.state(id)?.position;
                    assert!(
                        (-10..10).contains(&(critical[0] - center[0])),
                        "{critical:?} {center:?}"
                    );
                    assert!(
                        (60..80).contains(&(center[1] - critical[1])),
                        "{critical:?} {center:?}"
                    );
                    let digit = scene.state(scene.find(&format!("hit-{i}-0"))?)?.position;
                    assert_eq!(digit[1], critical[1] + 20);
                    labels.push(id.index());
                }
                scene.render_frame(&mut assets, &mut font, &mut canvas)?;
                if let Some(dir) = std::env::var_os("DNF_DAMAGE_OUTPUT") {
                    eprintln!(
                        "追击 {now}ms 角色 {player:?} 目标 {position:?} 主体横界 {:?} 接触 {point:?} 感电 {sub:?}",
                        [tx - left, tx + right]
                    );
                    canvas.save(&std::path::Path::new(&dir).join(format!("rapid-{now}.png")))?;
                }
                for id in labels {
                    scene.states[id].visible = false;
                }
                let mut removed = Canvas::desktop()?;
                scene.render_frame(&mut assets, &mut font, &mut removed)?;
                assert!(canvas.pixels != removed.pixels, "暴击附层未产生像素");
            }
        } else if matches!(now, 300 | 400 | 700) {
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            if now == 700 {
                assert!(scene.find("hit-0-0").is_err() && scene.find("critical-0").is_err());
            }
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            if let Some(dir) = std::env::var_os("DNF_DAMAGE_OUTPUT") {
                canvas.save(&std::path::Path::new(&dir).join(format!("rapid-{now}.png")))?;
            }
        }
    }
    assert_eq!(times, [0, 200]);
    Ok(())
}

/// 用真实穿戴的十字斩刀和普攻框触发 4C1A56，核对双层顺序、左右朝向、投影和回收。
#[test]
fn equipment_completion_weakness_projection() -> Result<()> {
    use dnf_game::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::equipment::Catalog;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut dungeon, mut active) = super::super::room_fixture_test::setup(&mut assets, 1)?;
    let gear = EquipmentRules::load(&assets.pvf)?.collect(
        &assets.pvf, &Catalog::load_runtime(&assets.pvf)?, 0,
        &[EquippedItem {
            slot: 9, id: 27713, additional: 0, attribute: 0, durability: 1, look: 0,
            enchant: 0, enhance_type: 0, enhance_value: 0, avatar_sockets: vec![],
        }],
    )?;
    gear.install_attacks(&mut active.player.runtime.resources);
    let m = &dungeon.combat.battle.monsters[0];
    let [x, y, _] = m.position();
    let height = m.hit_height();
    let [owner, uid] = m.identity();
    dungeon.world.follow_world([x, y]);
    super::super::room_fixture_test::place_attack(&assets, &mut active, [x, y])?;
    let r = &mut active.player.runtime.resources;
    assert_eq!(r.motions.attack.weakness, [3., 30.]);
    r.statuses.room_seed = 0;
    dungeon.combat.battle.update(&mut active.player, dungeon.world.collision_map(), 0, &[])?;
    let mut pixels = [0; 2];
    // 两份 ANI 的第 4 帧持续 1000 毫秒，首尾另有五帧各 90 毫秒。
    for now in [0, 100, 200, 350, 1310, 1410, 1500] {
        let m = &mut dungeon.combat.battle.monsters[0];
        let pos = m.position();
        let states = m.statuses.as_mut().context("命中未登记弱点动画")?;
        states.advance_visuals(&assets.pvf, &mut active.player.particles, pos, m.right, now)?;
        let layers: Vec<_> = states.layers().enumerate()
            .filter(|(_, l)| l.path.contains("/weakness")).collect();
        if now == 1500 {
            assert!(layers.is_empty(), "结束时仍有 {} 层", layers.len());
            break;
        }
        assert_eq!(layers.len(), 2, "{now}");
        assert!(layers[0].1.path.ends_with("/weakness_dodge.ani"));
        assert!(layers[1].1.path.ends_with("/weakness.ani"));
        for (_, layer) in &layers {
            assert_eq!(layer.animation.image_position_offset, [0, -height]);
        }
        let indices = [layers[0].0, layers[1].0];
        for right in [false, true] {
            dungeon.combat.battle.monsters[0].right = right;
            let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
            let ids = indices.map(|n| scene.find(&format!("mob-status-{owner}-{uid}-{n}")).unwrap().index());
            assert!(ids[0] < ids[1]);
            let mut all = Canvas::desktop()?;
            scene.render_frame(&mut assets, &mut font, &mut all)?;
            for (i, id) in ids.into_iter().enumerate() {
                assert!(!scene.mirrored_animations.contains(&id));
                scene.states[id].visible = false;
                let mut removed = Canvas::desktop()?;
                scene.render_frame(&mut assets, &mut font, &mut removed)?;
                pixels[i] += all.pixels.iter().zip(&removed.pixels).filter(|(a, b)| a != b).count();
                scene.states[id].visible = true;
            }
        }
    }
    eprintln!("弱点两层分别移除后的宽屏像素差 {pixels:?}");
    assert!(pixels.into_iter().all(|n| n > 0));
    Ok(())
}
