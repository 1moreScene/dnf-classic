//! 人偶玄关用实际摆放行及接收端状态验证攻击动画和投射物。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

/// 通过房主的 05 进入原槽零或回到站立，不直接更改动作或附层。
fn change(room: &mut DungeonScene, state: u8) -> Result<()> {
    let [network_id, object_id] = room.combat.battle.monsters[0].identity();
    assert!(room.combat.battle.receive_object(
        11,
        ObjectMessage::State(SetStatePacket {
            network_id,
            object_id,
            state,
            arguments: if state == 8 { vec![0] } else { vec![] },
        }),
        room.world.collision_map(),
    )?);
    Ok(())
}

/// 逐层关闭绘制，并核对局部更新、镜像、缩放及半幅裁剪。
fn compare(
    view: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    names: &[String],
    right: bool,
    visible: bool,
    x: i32,
) -> Result<()> {
    let mut full = Canvas::new(640, 480)?;
    view.render(assets, font, &mut full)?;
    canvas.begin_frame();
    view.render_frame(assets, font, canvas)?;
    canvas.finish_frame();
    assert!(canvas.pixels == full.pixels);
    assert!((1..640).contains(&x));
    let mut clipped = Canvas::new(640, 480)?;
    clipped.clip(Some([0, 0, x, 480]));
    view.render(assets, font, &mut clipped)?;
    for (a, b) in clipped
        .pixels
        .chunks_exact(640)
        .zip(full.pixels.chunks_exact(640))
    {
        assert!(a[..x as usize] == b[..x as usize]);
    }
    for name in names {
        let i = view.find(name)?.index();
        assert_eq!(view.mirrored_animations.contains(&i), !right);
        view.states[i].visible = false;
        let mut hidden = Canvas::new(640, 480)?;
        view.render(assets, font, &mut hidden)?;
        view.states[i].visible = true;
        assert_eq!(
            hidden.pixels != full.pixels,
            visible,
            "{name}, right={right}"
        );
        if visible {
            let player = view.players[i].as_mut().unwrap();
            let scale = player.visual_scale;
            player.visual_scale = scale * 0.75;
            let mut scaled = Canvas::new(640, 480)?;
            view.render(assets, font, &mut scaled)?;
            assert!(scaled.pixels != full.pixels && scaled.pixels != hidden.pixels);
            view.players[i].as_mut().unwrap().visual_scale = scale;
        }
    }
    Ok(())
}

/// 核对两层刀光的空帧、出刀、收刀、重入和打断，以及神枪手原投掷槽的可见子弹。
#[test]
fn character_statue_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for (map, index) in [(1803, 81), (1804, 84)] {
        for right in [true, false] {
            let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, map, 0, index)?;
            // 816CB0 的入场等待及 ETC 0 必须先走完，睡眠期间不接受 05 攻击。
            for now in (0..=5000).step_by(20) {
                expeller_test::step(&mut room, &mut active, &assets, now)?;
            }
            room.combat.battle.monsters[0].right = right;
            change(&mut room, 8)?;
            let mut canvas = Canvas::new(640, 480)?;
            let mut phases = vec![];
            let mut shot = None;
            let mut moved = false;
            for now in (5000..=10000).step_by(20) {
                expeller_test::step(&mut room, &mut active, &assets, now)?;
                let m = &room.combat.battle.monsters[0];
                let [net, id] = m.identity();
                let (phase, names, pos) = if index == 81 {
                    let Some(o) = m.objects.instances.first() else {
                        continue;
                    };
                    assert_eq!(o.definition.index, 30549);
                    assert_eq!(m.objects.instances.len(), 1);
                    let p = o.position();
                    if let Some((uid, x)) = shot {
                        assert_eq!(o.id, uid);
                        if p[0] != x {
                            assert_eq!(p[0] > x, right);
                            moved = true;
                            break;
                        }
                        continue;
                    }
                    assert_eq!(m.animation.frame, Some(3));
                    let [x, y, z] = m.position();
                    assert_eq!(p, [x + if right { 47 } else { -47 }, y, z + 120]);
                    shot = Some((o.id, p[0]));
                    (1, vec![format!("mob-{net}-{id}-object-{}", o.id)], p)
                } else {
                    assert_eq!(m.attached.len(), 2, "{now}");
                    assert!(m.objects.instances.is_empty());
                    let mut names = vec![];
                    for (n, (a, offset)) in m.attached.iter().enumerate() {
                        assert_eq!(*offset, [0; 2]);
                        assert_eq!(a.layer, [20, 30][n]);
                        assert_eq!(a.clock.speed_percent, m.animation.speed_percent);
                        assert!(a.path.ends_with(&format!("/hardattack{}.ani", n + 1)));
                        assert_eq!(a.clock.frame, m.attached[0].0.clock.frame);
                        names.push(format!("mob-sub-{net}-{id}-{n}"));
                    }
                    (m.attached[0].0.clock.frame.unwrap(), names, m.position())
                };
                if phases.last() == Some(&phase) {
                    continue;
                }
                phases.push(phase);
                let x = room.world.screen_position(pos, Layer::Normal)[0];
                let mut view = room.scene(&mut assets, &mut font, &active)?;
                compare(
                    &mut view,
                    &mut assets,
                    &mut font,
                    &mut canvas,
                    &names,
                    right,
                    phase != 0 && phase != 7,
                    x,
                )?;
                if phase == 7 {
                    break;
                }
            }
            if index == 84 {
                assert_eq!(phases, (0..8).collect::<Vec<_>>());
                change(&mut room, 8)?;
                let m = &room.combat.battle.monsters[0];
                assert_eq!(m.attached.len(), 2);
                assert!(m.attached.iter().all(|(a, _)| a.clock.frame == Some(0)));
                change(&mut room, 0)?;
                assert!(room.combat.battle.monsters[0].attached.is_empty());
            } else {
                assert_eq!(phases, [1]);
                assert!(moved);
            }
        }
    }
    Ok(())
}

/// 人偶玄关控偶师的两类起手与多格里操控，检查副本经 05 换招后画布与卸层。
#[test]
fn doll_master_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for right in [true, false] {
        let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, 1806, 2, 40)?;
        room.combat.battle.monsters[0].info.monster_type = 3;
        expeller_test::step(&mut room, &mut active, &assets, 0)?;
        let mut now = 0;
        for (state, mode) in [(17, 1), (17, 4), (8, 2)] {
            let m = &mut room.combat.battle.monsters[0];
            m.right = right;
            let [network_id, object_id] = m.identity();
            let pos = m.position();
            let x = room.world.screen_position(pos, Layer::Normal)[0];
            assert!(room.combat.battle.receive_object(
                11,
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments: vec![mode]
                }),
                room.world.collision_map()
            )?);
            if state == 8 {
                room.combat
                    .monster_balloons
                    .entry([network_id, object_id])
                    .or_default()
                    .show("测试发言");
            }
            let mut canvas = Canvas::new(640, 480)?;
            for _ in 0..5 {
                now += 40;
                expeller_test::step(&mut room, &mut active, &assets, now)?;
            }
            let m = &room.combat.battle.monsters[0];
            assert_eq!(m.attached.len(), if mode == 4 { 1 } else { 2 });
            let names = (0..m.attached.len())
                .map(|n| format!("mob-sub-{network_id}-{object_id}-{n}"))
                .collect::<Vec<_>>();
            let mut view = room.scene(&mut assets, &mut font, &active)?;
            compare(
                &mut view,
                &mut assets,
                &mut font,
                &mut canvas,
                &names,
                right,
                true,
                x,
            )?;
            if state == 8 {
                assert_eq!(m.dogri_layers().count(), 3);
                let name = view.find(&format!("mob-{network_id}-{object_id}-name"))?;
                let tail = view.find(&format!("balloon:{network_id}:{object_id}:2:0"))?;
                assert!(view.state(tail)?.position[1] < view.state(name)?.position[1]);
                let id = |n| format!("mob-dogri-{network_id}-{object_id}-{n}");
                for n in 0..3 {
                    view.find(&id(n))?;
                }
                let blue = m.dogri_layers().position(|layer| layer.4).unwrap();
                let i = view.find(&id(blue))?.index();
                assert_eq!(view.states[i].animation_color, Some([0, 0, 255, 255]));
                if let Some(dir) = std::env::var_os("DNF_MONSTER_HUD_OUTPUT") {
                    let path = std::path::Path::new(&dir).join(format!("dogri-{right}.png"));
                    if !path.exists() {
                        canvas.save(&path)?;
                    }
                }
                view.states[i].visible = false;
                let mut base = Canvas::new(640, 480)?;
                view.render(&mut assets, &mut font, &mut base)?;
                assert!(base.pixels != canvas.pixels);
                use dnf_game::character::active_status::ActiveStatus;
                assert!(
                    active
                        .player
                        .runtime
                        .has_active_status(ActiveStatus::Confuse)
                );
                for _ in 0..125 {
                    now += 40;
                    expeller_test::step(&mut room, &mut active, &assets, now)?;
                }
                let m = &room.combat.battle.monsters[0];
                assert_eq!(m.dogri_layers().count(), 2);
                assert!(
                    !active
                        .player
                        .runtime
                        .has_active_status(ActiveStatus::Confuse)
                );
                let mut clear = room.scene(&mut assets, &mut font, &active)?;
                assert!(clear.find(&id(2)).is_err());
                clear.render(&mut assets, &mut font, &mut base)?;
                if let Some(dir) = std::env::var_os("DNF_MONSTER_HUD_OUTPUT") {
                    let path = std::path::Path::new(&dir).join(format!("dogri-clear-{right}.png"));
                    if !path.exists() {
                        base.save(&path)?;
                    }
                }
            }
            change(&mut room, 0)?;
            let m = &room.combat.battle.monsters[0];
            assert!(m.attached.is_empty() && m.dogri_layers().next().is_none());
            let mut view = room.scene(&mut assets, &mut font, &active)?;
            compare(
                &mut view,
                &mut assets,
                &mut font,
                &mut canvas,
                &[],
                right,
                false,
                x,
            )?;
        }
    }
    Ok(())
}

/// 玩家自身没有光环时，原槽一也必须作用于四维的体力，不能改到装备物防。
#[test]
fn bloodhell_vitality() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, 6017, 6, 1043)?;
    room.combat.battle.install_control(active.actor_id, None, 0);
    room.update_auras(&mut active, &assets.pvf, 0)?;
    assert!(!active.player.has_auras());
    let a = &active.player.runtime.attributes;
    let raw = a.get("[physical defense]")?;
    let armor = a.equipment_defense[0].integer();
    expeller_test::approach(&mut room, &mut active);
    let m = &room.combat.battle.monsters[0];
    let [x, _, _] = m.position();
    let [network_id, object_id] = m.identity();
    assert!(room.combat.battle.receive_object(11, ObjectMessage::State(SetStatePacket {
        network_id, object_id, state: 8, arguments: vec![1],
    }), room.world.collision_map())?);
    room.combat.battle.install_control(active.actor_id, None, 0);
    for (now, dx, reduced) in [(20, 80, true), (100, 310, true), (120, 310, false),
                                (220, 80, true), (320, 80, false)] {
        if now == 320 {room.combat.battle.monsters[0].hp = 0;}
        active.player.runtime.physics.axes[0].position = (x - dx) as f32;
        expeller_test::step(&mut room, &mut active, &assets, now)?;
        room.update_auras(&mut active, &assets.pvf, now)?;
        let a = &active.player.runtime.attributes;
        let stat = a.get("[physical defense]")?;
        assert_eq!(stat.base, raw.base);
        let expected = raw.multiplier - if reduced {0.15} else {0.};
        assert!((stat.multiplier - expected).abs() <= f32::EPSILON, "{now} {stat:?}");
        assert_eq!(a.equipment_defense[0].integer(), armor);
    }
    Ok(())
}

/// 马塞尔实际施放，罩子三层与施法者使用各自的时钟。验证两个朝向和地面队列的先后。
#[test]
fn bloodhell_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for (map, row, right) in [(6017, 6, true), (6018, 5, false)] {
        let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, map, row, 1043)?;
        for now in (0..=5000).step_by(20) {
            expeller_test::step(&mut room, &mut active, &assets, now)?;
        }
        room.combat.battle.monsters[0].right = right;
        let [network_id, object_id] = room.combat.battle.monsters[0].identity();
        assert!(room.combat.battle.receive_object(11, ObjectMessage::State(SetStatePacket {
            network_id, object_id, state: 8, arguments: vec![5],
        }), room.world.collision_map())?);
        room.combat.battle.install_control(active.actor_id, None, 5000);
        let mut canvas = Canvas::new(640,480)?;
        let mut born = None;
        let mut phases = Vec::new();
        for now in (5000..=12000).step_by(20) {
            expeller_test::step(&mut room, &mut active, &assets, now)?;
            let m = &room.combat.battle.monsters[0];
            let Some(o) = m.objects.instances.iter().find(|o| o.definition.index == 30517) else {
                if let Some(start) = born {
                    assert_eq!(now - start, 5400);
                    phases.push(5400);
                    break;
                }
                continue;
            };
            let dt = now - *born.get_or_insert(now);
            if !matches!(dt, 120 | 640 | 5140) {continue;}
            phases.push(dt);
            let body = format!("mob-{network_id}-{object_id}-object-{}", o.id);
            let floor = format!("{body}-layer-0");
            let effect = format!("{body}-layer-1");
            let x = room.world.screen_position(o.position(), Layer::Normal)[0];
            let mut view = room.scene(&mut assets, &mut font, &active)?;
            let ground = view.find(&floor)?.index();
            let main = view.find(&body)?.index();
            let caster = view.find(&format!("mob-{network_id}-{object_id}-0"))?.index();
            assert!(ground < caster && ground < main);
            if dt == 640 {
                assert!(view.find(&effect)?.index() > main);
                compare(&mut view, &mut assets, &mut font, &mut canvas,
                    &[floor, body, effect], right, true, x)?;
            } else {
                compare(&mut view, &mut assets, &mut font, &mut canvas,
                    &[floor, body], right, true, x)?;
            }
        }
        assert_eq!(phases, [120, 640, 5140, 5400]);
    }
    Ok(())
}

/// 城主房的八盏灯、激光分段和新星附层按实际地图坐标进入客户端绘制器。
#[test]
fn palace_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for right in [true, false] {
        for slot in [1, 2] {
            let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, 2408, 4, 3000)?;
            let bulbs = room
                .world
                .objects
                .iter()
                .filter(|o| o.id == 1053)
                .collect::<Vec<_>>();
            assert_eq!(bulbs.len(), 8);
            assert!(bulbs.iter().all(|o| o.particles.len() == 1));
            for now in (0..=500).step_by(20) {
                expeller_test::step(&mut room, &mut active, &assets, now)?;
            }
            room.combat.battle.monsters[0].right = right;
            let [network_id, object_id] = room.combat.battle.monsters[0].identity();
            assert!(room.combat.battle.receive_object(
                11,
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state: 8,
                    arguments: vec![slot],
                }),
                room.world.collision_map()
            )?);
            room.combat
                .battle
                .install_control(active.actor_id, None, 500);
            let mut canvas = Canvas::new(640, 480)?;
            let mut phases = std::collections::BTreeSet::new();
            for now in (500..=3000).step_by(20) {
                expeller_test::step(&mut room, &mut active, &assets, now)?;
                let m = &room.combat.battle.monsters[0];
                let Some(f) = m.animation.frame else { continue };
                if !matches!((slot, f), (1, 0 | 2 | 5 | 6) | (2, 0 | 4)) || !phases.insert(f) {
                    continue;
                }
                let x = room.world.screen_position(m.position(), Layer::Normal)[0];
                let beam = m
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 46003);
                if slot == 1 && f == 5 {
                    assert!(beam);
                }
                if slot == 2 && f == 0 {
                    assert_eq!(m.attached.len(), 3);
                }
                let mut view = room.scene(&mut assets, &mut font, &active)?;
                compare(
                    &mut view,
                    &mut assets,
                    &mut font,
                    &mut canvas,
                    &[],
                    right,
                    false,
                    x,
                )?;
                if beam {
                    let objects = &mut room.combat.battle.monsters[0].objects.instances;
                    let i = objects
                        .iter()
                        .position(|o| o.definition.index == 46003)
                        .unwrap();
                    let laser = objects.remove(i);
                    let mut hidden = Canvas::new(640, 480)?;
                    room.scene(&mut assets, &mut font, &active)?.render(
                        &mut assets,
                        &mut font,
                        &mut hidden,
                    )?;
                    room.combat.battle.monsters[0]
                        .objects
                        .instances
                        .insert(i, laser);
                    assert!(
                        hidden.pixels != canvas.pixels,
                        "激光无像素，朝右 {right} 帧 {f}"
                    );
                }
                if f == if slot == 1 { 6 } else { 4 } {
                    break;
                }
            }
            assert_eq!(phases.len(), if slot == 1 { 4 } else { 2 });
        }
    }
    Ok(())
}

/// 角色和同席控制的雕像共用被动对象域。拒绝已占用的编号后仍可用新编号完成本次发射。
#[test]
fn palace_jol_identity() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;
    use dnf_protocol::{
        dungeon::Notification,
        peer::{StationaryObjectPacket, passive_network},
        player::PlayerData,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, 2412, 2, 82)?;
    let sender = room.combat.battle.host_actor();
    let data = PlayerData {
        details: vec![benchmark_room::swordman_details(&assets, sender, 50)?],
        ..Default::default()
    };
    let roles = [(sender, room.view.character.clone())].into();
    room.install_remote(&mut assets, sender, 0, &roles, &data, 0)?;
    room.await_finish()?;
    room.confirm(&assets, &maps, &Notification::FinishLoading.frame()?, 0)?;
    for now in (0..=5000).step_by(20) {
        expeller_test::step(&mut room, &mut active, &assets, now)?;
    }
    room.combat.battle.monsters[0].right = true;
    change(&mut room, 8)?;
    let m = &room.combat.battle.monsters[0];
    let [x, y, z] = m.position();
    let mut packet = StationaryObjectPacket::<10> {
        owner: Some(m.identity()),
        identity: [passive_network(0), 77],
        index: 23008,
        parameter: 0,
        position: [x + 68, y, z + 60].map(|v| v as i16),
        direction: true.into(),
        data: [2000u16, 1000, 10, 1267, 1118]
            .map(u16::to_le_bytes)
            .concat()
            .try_into()
            .unwrap(),
    };
    // 69B030 的后继物件可以放在另一角色的表中。不同席位的相同 UID 则互不冲突。
    let definition = std::sync::Arc::new(ObjectDefinition::load(&assets.pvf, 2500)?);
    for (seat, uid) in [(0, 77), (0, 78), (1, 79)] {
        let objects = if uid == 77 {
            &mut room.others[0].active.player.objects
        } else {
            &mut active.player.objects
        };
        objects.create_stationary(
            definition.clone(),
            [x, y, z],
            true,
            0,
            5000,
            (passive_network(seat), Some(uid)),
        )?;
    }
    for uid in [77, 78] {
        packet.identity[1] = uid;
        assert!(!room.receive(sender, packet.message(), &mut active, &assets.pvf)?);
        assert!(!room.combat.battle.has_object(packet.identity));
    }
    packet.identity[1] = 79;
    assert!(room.receive(sender, packet.message(), &mut active, &assets.pvf)?);
    assert!(room.combat.battle.has_object(packet.identity));
    assert!(!room.receive(sender, packet.message(), &mut active, &assets.pvf)?);
    Ok(())
}

/// 魔法师雕像的两个动作分别检查主体和火焰，爆炸使用独立的百分比倍率。
#[test]
fn palace_jol_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for right in [true, false] {
        let (mut room, mut active) = expeller_test::setup(&mut assets, &maps, 2412, 2, 82)?;
        for now in (0..=5000).step_by(20) {
            expeller_test::step(&mut room, &mut active, &assets, now)?;
        }
        room.combat.battle.monsters[0].right = right;
        change(&mut room, 8)?;
        room.combat
            .battle
            .install_control(active.actor_id, None, 5000);
        let mut canvas = Canvas::new(640, 480)?;
        let mut phases = std::collections::BTreeSet::new();
        for now in (5000..=8500).step_by(20) {
            expeller_test::step(&mut room, &mut active, &assets, now)?;
            let m = &room.combat.battle.monsters[0];
            let Some(o) = m.objects.instances.first() else {
                continue;
            };
            let phase = match o.definition.index {
                23008
                    if o.animation_path()
                        .to_ascii_lowercase()
                        .ends_with("launchjolmove.ani") =>
                {
                    1
                }
                23008 => 0,
                23016 => 2,
                n => panic!("意外的物件 {n}"),
            };
            if !phases.insert(phase) {
                continue;
            }
            let scale = if phase == 2 { 0.67 } else { 1.267 };
            let [net, id] = m.identity();
            let name = format!("mob-{net}-{id}-object-{}", o.id);
            let point = o.position();
            room.world.follow_world([point[0], point[1]]);
            let x = room.world.screen_position(point, Layer::Normal)[0];
            let mut view = room.scene(&mut assets, &mut font, &active)?;
            let mut names = vec![name.clone()];
            if phase != 2 {
                names.push(format!("{name}-layer-0"));
            }
            for key in &names {
                let i = view.find(key)?.index();
                let actual = view.players[i].as_ref().unwrap().visual_scale;
                assert!((actual - scale).abs() < 0.00001, "{key} {actual}");
            }
            compare(
                &mut view,
                &mut assets,
                &mut font,
                &mut canvas,
                &[],
                right,
                false,
                x,
            )?;
            if phase == 2 {
                break;
            }
        }
        assert_eq!(phases.len(), 3, "{phases:?}");
    }
    Ok(())
}
