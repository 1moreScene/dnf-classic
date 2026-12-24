//! 暗黑城的真实 MAP、怪物状态通知、公共动画与最终像素；不通过用户电脑操作验收。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::{
    dungeon::{MapCreateInfo, MapInfo, MapMonster},
    party::Party,
    peer::{HitPacket, ObjectMessage, SetStatePacket},
};

/// 骑士和熔岩穴首领分别经过正式装配、唤醒、原派生状态、左右朝向和离屏绘制，保存可检查的最终图像。
#[test]
fn underfoot_knights_scene() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/underfoot/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    for (map, index, commands) in [
        (4801, 50065, &[(29, vec![]), (30, vec![])][..]),
        (4802, 50066, &[(27, vec![0])][..]),
        (4803, 50067, &[][..]),
        (4804, 50064, &[(24, vec![]), (24, vec![])][..]),
        (4805, 50068, &[(8, vec![2])][..]),
        (4806, 711, &[][..]),
        (6615, 1081, &[(8, vec![6])][..]),
        (7011, 1098, &[(8, vec![0])][..]),
        (5013, 760, &[(8, vec![2])][..]),
        (5013, 761, &[(8, vec![1])][..]),
        (5013, 762, &[(8, vec![1])][..]),
        (5004, 50033, &[(8, vec![1])][..]),
        (5005, 50034, &[(8, vec![1])][..]),
    ] {
        let (mut scene, mut active) = meteor_test::setup_monsters(&mut assets, 0, 1, (11, 33))?;
        let actor = active.actor_id;
        let room = scene.entry.loading_room()?;
        room.map_index = map;
        room.start.info = MapInfo::Create(MapCreateInfo {
            map_index: map,
            monsters: vec![MapMonster {
                prefix: 0,
                list_index: match index {
                    1081 => 4,
                    1098 => 5,
                    761 => 1,
                    762 | 50034 => 2,
                    50033 => 3,
                    _ => 0,
                },
                monster_unique_id: 10000,
                monster_index: index,
                monster_level: 50,
                monster_type: if matches!(index, 711 | 760..=762 | 1081) {
                    3
                } else {
                    0
                },
                is_box_monster: 0,
                box_index: 0,
            }],
            items: vec![],
            hell_enabled: 0,
        });
        let source = &maps.maps[&map];
        room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &source.path, &source.map)?;
        scene.world = MapScene::load_dungeon(&mut assets, &maps, room)?;
        scene.combat = combat::RoomCombat::load(&mut assets, &maps, room, false, 0)?;
        let party = Party {
            id: 1,
            members: [Some(11), Some(actor), None, None],
            title: 0,
            capacity: 4,
            leader: 0,
        };
        scene.combat.battle.install_control(actor, Some(party), 0);
        let id = scene.combat.battle.monsters[0].identity();
        assert_eq!(scene.combat.battle.monsters[0].master(), Some(11));
        active.player.runtime.hit_enabled = false;
        active.player.runtime.attack_enabled = false;
        for now in (0..=8000).step_by(100) {
            active.player.runtime.resources.now_ms = now;
            scene.combat.battle.update(
                &mut active.player,
                scene.world.collision_map(),
                now,
                &[],
            )?;
        }
        for (state, args) in commands {
            assert!(scene.combat.battle.receive_object(
                11,
                ObjectMessage::State(SetStatePacket {
                    network_id: id[0],
                    object_id: id[1],
                    state: *state,
                    arguments: args.clone()
                }),
                scene.world.collision_map()
            )?);
        }
        if index == 711 {
            let m = &mut scene.combat.battle.monsters[0];
            m.hp = m.max_hp() / 10;
        }
        if index == 50064 {
            active.player.runtime.attack_enabled = true;
            active.player.runtime.resources.motions.attack.attack_enemy = true;
            for n in 0..5 {
                active
                    .player
                    .runtime
                    .resources
                    .motions
                    .hit_history
                    .reset_for_attack();
                let p = HitPacket {
                    attacker: active.player.runtime.network_identity.unwrap(),
                    target: id,
                    contact_x_bits: 300_f32.to_bits(),
                    contact_remaining: [190, 30, 10, 10, 10],
                    random_seed: n,
                    stuck: true,
                };
                assert!(scene.combat.battle.receive_hit(&mut active.player, p)?);
            }
            assert_eq!(active.player.fire_bomb.as_ref().unwrap().count(), 5);
        }
        let mut samples = vec![(false, 8100), (true, 8300)];
        if index == 50066 {
            samples.extend([(false, 8500), (true, 8700)]);
        }
        for (face, now) in samples {
            let blue = now >= 8500;
            if blue && !face {
                assert!(scene.combat.battle.receive_object(
                    11,
                    ObjectMessage::State(SetStatePacket {
                        network_id: id[0],
                        object_id: id[1],
                        state: 28,
                        arguments: vec![0],
                    }),
                    scene.world.collision_map(),
                )?);
            }
            active.player.runtime.resources.now_ms = now;
            scene.combat.battle.update(
                &mut active.player,
                scene.world.collision_map(),
                now,
                &[],
            )?;
            let m = &mut scene.combat.battle.monsters[0];
            m.right = face;
            let [x, y, _] = m.position();
            scene.world.follow_world([x, y]);
            let [owner, uid] = m.identity();
            let scale = m.motion_scale();
            let mut view = scene.scene(&mut assets, &mut font, &active)?;
            let control = view.find(&format!(
                "mob-{owner}-{uid}-{}",
                scene.combat.battle.monsters[0].body_layer()
            ))?;
            assert!(
                (view.players[control.index()].as_ref().unwrap().visual_scale - scale).abs()
                    < 0.001
            );
            view.render(&mut assets, &mut font, &mut canvas)?;
            let file = out.join(format!(
                "{index}{}-{}.png",
                if blue { "-blue" } else { "" },
                if face { "right" } else { "left" }
            ));
            if file.exists() {
                std::fs::remove_file(&file)?;
            }
            canvas.save(&file)?;
            let m = &scene.combat.battle.monsters[0];
            if index == 50065 {
                let traces = m.knight_traces();
                assert!(!traces.is_empty());
                for (trace, (_, alpha)) in traces.into_iter().enumerate() {
                    for n in 0..m.layers().len() {
                        let i = view.find(&format!("mob-trace-{uid}-{trace}-{n}"))?.index();
                        assert_eq!(view.states[i].alpha, alpha);
                        assert_eq!(view.mirrored_animations.contains(&i), !face);
                    }
                }
            }
            if index == 50066 || m.knight_overlay().is_some() {
                let ([dx, dy], rgba) = m.knight_overlay().context("missing knight overlay")?;
                if index == 50066 {
                    assert_eq!(rgba[2] > rgba[0], blue);
                }
                // 逐一比对正常层和叠画层的实际帧，再将装备叠画去掉，检查最终像素确实随之改变。
                for n in 0..m.layers().len() {
                    let normal = view.find(&format!("mob-{owner}-{uid}-{n}"))?.index();
                    let overlay = view.find(&format!("mob-tint-{uid}-{n}"))?;
                    let i = overlay.index();
                    let [x, y] = view.states[normal].position;
                    assert_eq!(view.states[i].position, [x + dx, y + dy]);
                    assert_eq!(view.states[i].visible, view.states[normal].visible);
                    assert_eq!(view.states[i].animation_color, Some(rgba));
                    assert_eq!(view.mirrored_animations.contains(&i), !face);
                    let base = view.players[normal].as_ref().unwrap();
                    let tinted = view.players[i].as_ref().unwrap();
                    assert_eq!(tinted.visual_scale, scale);
                    assert_eq!(tinted.state.frame, base.state.frame);
                    assert_eq!(tinted.visual().image, base.visual().image);
                    if n != m.body_layer() {
                        view.set_alpha(overlay, 0)?;
                    }
                }
                let mut torso = Canvas::new(640, 480)?;
                view.render(&mut assets, &mut font, &mut torso)?;
                assert!(torso.pixels != canvas.pixels, "MOB {index} face {face} blue {blue}");
            }
        }
    }
    Ok(())
}

/// 用独立目录导出的 MAP 普通行和特殊行核对场景交接、网络行号、静态通行表与下一帧。
#[test]
fn underfoot_room_objects() -> Result<()> {
    use dnf_game::dungeon::path_gates;
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let Some(path) = std::env::var_os("UNDERFOOT_ROOMS") else {
        return Ok(());
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let rows = std::fs::read_to_string(path)?;
    let mut total = 0;
    for dungeon in [33, 34, 36, 37] {
        let (mut scene, active) =
            benchmark_room::setup_level(&mut assets, 0, 1, (11, dungeon), 27675, 60)?;
        for line in rows.lines() {
            let fields = line
                .split_whitespace()
                .map(str::parse::<u16>)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            if fields[0] != dungeon {
                continue;
            }
            let map = fields[1];
            let source = &maps.maps[&map];
            let d = &source.map.dungeon;
            let gates = scene.entry.script().pathgate_object;
            let boss = scene
                .entry
                .layout()
                .unwrap()
                .info
                .boss_position
                .map(i32::from);
            let room = scene.entry.loading_room()?;
            room.gates = if let (Some(objects), Some(pos), Some(greed)) = (
                gates,
                d.pathgate_pos,
                d.greed.first().and_then(|r| r.first()),
            ) {
                path_gates(
                    objects,
                    pos,
                    *greed,
                    room.start.position.map(i32::from),
                    boss,
                )
            } else {
                vec![]
            };
            room.map_index = map;
            room.start.info = MapInfo::Create(MapCreateInfo {
                map_index: map,
                monsters: vec![],
                items: vec![],
                hell_enabled: 0,
            });
            room.collision =
                dnf_game::world::CNRDMap::load(&assets.pvf, &source.path, &source.map)?;
            scene.world = MapScene::load_dungeon(&mut assets, &maps, room)
                .with_context(|| format!("load {map}"))?;
            scene.bind_map_contents(&active)?;
            let world = &mut scene.world;
            let mut expected = world
                .objects
                .iter()
                .filter(|o| o.dynamic())
                .map(|o| (o.map_row.unwrap(), o.id))
                .collect::<Vec<_>>();
            expected.sort();
            let mut ids = expected.iter().map(|r| r.1).collect::<Vec<_>>();
            ids.sort();
            assert_eq!(
                ids,
                fields[2..]
                    .iter()
                    .copied()
                    .map(u32::from)
                    .collect::<Vec<_>>(),
                "MAP {map}"
            );
            let fixed = world
                .objects
                .iter()
                .filter(|o| !o.dynamic() && o.collision.is_some())
                .count();
            world
                .advance_traps(&assets.pvf, 0, [].into(), false, None)
                .with_context(|| format!("activate {map}"))?;
            let mut actual = world
                .traps
                .iter()
                .flat_map(|t| &t.world.instances)
                .filter_map(|o| {
                    let [net, row] = o.network_identity()?;
                    (net == MAP_OBJECT_NETWORK).then_some((row, o.definition.index))
                })
                .collect::<Vec<_>>();
            actual.sort();
            assert_eq!(actual, expected, "MAP {map}");
            total += actual.len();
            for now in [1, 3001] {
                world.advance_traps(&assets.pvf, now, [].into(), false, None)?;
                assert!(world.objects.iter().all(|o| !o.dynamic()));
                assert!(
                    world.collision_map().passive_objects.len() >= fixed,
                    "MAP {map}"
                );
            }
        }
    }
    assert!(total > 0);
    println!("{} MAP，{} 个动态对象", rows.lines().count(), total);
    Ok(())
}
