//! 水系原生物件使用正式 MOB 创建、公共阶段推进和最终 Canvas 绘制。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::passive_object::ObjectDefinition;
use dnf_protocol::{
    dungeon::{MapCreateInfo, MapInfo, MapMonster},
    party::Party,
    peer::{MotionPacket, ObjectMessage, SetStatePacket},
};

/// 原 MAP 行与普通 04/05 装入物件世界，绘制夹具直接使用同一公共工厂；生产者另有两席回归。
fn setup(
    assets: &mut Assets,
    slot: i32,
    right: bool,
) -> Result<(DungeonScene, ActiveCharacter, [i32; 2])> {
    let (mut scene, mut active) = meteor_test::setup_monsters(assets, 0, 1, (11, 33))?;
    assets.mount("dungeon-event-resources.json")?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let source = &maps.maps[&7106];
    let room = scene.entry.loading_room()?;
    room.map_index = 7106;
    room.start.info = MapInfo::Create(MapCreateInfo {
        map_index: 7106,
        monsters: vec![MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: source
                .map
                .dungeon
                .placement(0)
                .context("missing original placement")?
                .index
                .try_into()?,
            monster_level: 58,
            monster_type: 0,
            is_box_monster: 0,
            box_index: 0,
        }],
        items: Vec::new(),
        hell_enabled: 0,
    });
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &source.path, &source.map)?;
    scene.world = MapScene::load_dungeon(assets, &maps, room)?;
    scene.combat = combat::RoomCombat::load(assets, &maps, room, false, 0)?;
    let point = scene.world.ground_position([300, 360]);
    let id = scene.combat.battle.monsters[0].identity();
    let actor = active.actor_id;
    scene.combat.battle.install_control(
        actor,
        Some(Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(22), Some(actor), None, None],
            leader: 0,
        }),
        0,
    );
    assert!(scene.combat.battle.receive_object(
        22,
        ObjectMessage::Motion(MotionPacket {
            object: id,
            owner: [0x111, 22],
            room: [0; 2],
            position: [point[0] as f32, point[1] as f32, 0.],
            velocity: [0.; 3],
            acceleration: [0; 3],
            remaining: [-1; 3],
            direction: u8::from(right)
        }),
        scene.world.collision_map()
    )?);
    assert!(scene.combat.battle.receive_object(
        22,
        ObjectMessage::State(SetStatePacket {
            network_id: id[0],
            object_id: id[1],
            state: 9,
            arguments: Vec::new()
        }),
        scene.world.collision_map()
    )?);
    scene.combat.battle.install_control(actor, None, 0);
    let m = &mut scene.combat.battle.monsters[0];
    m.right = right;
    let parent = m.object_candidate().context("missing native source")?;
    m.objects
        .install_scene(id, false, std::sync::Arc::from([parent]));
    let index = match slot {
        2 => 30514,
        3 => 30513,
        4 => 30515,
        _ => unreachable!(),
    };
    m.objects.create_stationary(
        std::sync::Arc::new(ObjectDefinition::load(&assets.pvf, index)?),
        [
            point[0]
                + if slot == 4 {
                    0
                } else if right {
                    60
                } else {
                    -60
                },
            point[1],
            if slot == 4 { 0 } else { 60 },
        ],
        right,
        0,
        0,
        (0xF000, Some(77)),
    )?;
    active.player.runtime.attack_enabled = false;
    active.player.runtime.hit_enabled = slot == 3;
    let distance = if slot == 4 { 100 } else { 300 };
    for (a, p) in active.player.runtime.physics.axes.iter_mut().zip([
        point[0] + if right { distance } else { -distance },
        point[1],
        0,
    ]) {
        a.position = p as f32;
        a.velocity = 0.;
    }
    scene.world.follow_world(point);
    Ok((scene, active, point))
}

/// 同帧仅移除指定编号，蒸汽另去自己的粒子；黑云与同场落雷各自差分，附层和主体单独计数。
fn render(
    scene: &mut DungeonScene,
    active: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    index: u32,
) -> Result<(Canvas, usize, usize, usize)> {
    let mut canvas = Canvas::new(640, 480)?;
    scene
        .scene(assets, font, active)?
        .render(assets, font, &mut canvas)?;
    let mut objects = Vec::new();
    for (i, object) in std::mem::take(&mut scene.combat.battle.monsters[0].objects.instances)
        .into_iter()
        .enumerate()
    {
        if object.definition.index == index {
            objects.push((i, object));
        } else {
            scene.combat.battle.monsters[0]
                .objects
                .instances
                .push(object);
        }
    }
    let particles = if index == 30514 {
        std::mem::take(&mut active.player.particles.particles)
    } else {
        Vec::new()
    };
    let mut base = Canvas::new(640, 480)?;
    scene
        .scene(assets, font, active)?
        .render(assets, font, &mut base)?;
    let visible = canvas
        .pixels
        .iter()
        .zip(&base.pixels)
        .filter(|(a, b)| a != b)
        .count();
    for (i, object) in objects {
        scene.combat.battle.monsters[0]
            .objects
            .instances
            .insert(i, object);
    }
    if index == 30514 {
        active.player.particles.particles = particles;
    }
    let attached = scene.combat.battle.monsters[0]
        .objects
        .instances
        .iter_mut()
        .filter(|o| o.definition.index == index)
        .map(|o| std::mem::take(&mut o.attached))
        .collect::<Vec<_>>();
    let mut body = Canvas::new(640, 480)?;
    scene
        .scene(assets, font, active)?
        .render(assets, font, &mut body)?;
    let layers = canvas
        .pixels
        .iter()
        .zip(&body.pixels)
        .filter(|(a, b)| a != b)
        .count();
    let main = body
        .pixels
        .iter()
        .zip(&base.pixels)
        .filter(|(a, b)| a != b)
        .count();
    for (o, layers) in scene.combat.battle.monsters[0]
        .objects
        .instances
        .iter_mut()
        .filter(|o| o.definition.index == index)
        .zip(attached)
    {
        o.attached = layers;
    }
    Ok((canvas, visible, layers, main))
}

/// 两朝向的水泡四阶段、蒸汽两份 PTL、黑云四对主体/闪光及原落雷后继经过正式 Canvas。
#[test]
fn noirpera_vapor_objects_canvas() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/noirpera/render/vapor");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = Vec::new();
    for (slot, index) in [(3, 30513), (2, 30514), (4, 30515)] {
        for right in [false, true] {
            let (mut scene, mut active, point) = setup(&mut assets, slot, right)?;
            let mut seen = std::collections::BTreeSet::new();
            let mut capture = false;
            let limit = if index == 30513 { 9500 } else { 62000 };
            for now in (0..=limit).step_by(20) {
                active.player.update(
                    now,
                    &Default::default(),
                    Some(scene.world.collision_map()),
                )?;
                scene.combat.battle.update(
                    &mut active.player,
                    scene.world.collision_map(),
                    now,
                    &[],
                )?;
                active.player.advance_particles(&assets.pvf)?;
                let mut phases = Vec::new();
                for o in &scene.combat.battle.monsters[0].objects.instances {
                    if o.definition.index == index {
                        let name = o
                            .animation_path()
                            .rsplit('/')
                            .next()
                            .unwrap()
                            .to_ascii_lowercase();
                        let phase = if index == 30514 {
                            "active".to_owned()
                        } else {
                            name.trim_end_matches(".ani").to_owned()
                        };
                        phases.push((index, phase, o.animation_path().to_owned()));
                    } else if o.definition.index == 30070 {
                        phases.push((30070, "thunderbolt".into(), o.animation_path().into()));
                    }
                }
                for (kind, phase, path) in phases {
                    if seen.contains(&(kind, phase.clone())) {
                        continue;
                    }
                    let (canvas, count, layers, main) =
                        render(&mut scene, &mut active, &mut assets, &mut font, kind)?;
                    if count == 0 || kind == 30515 && (layers == 0 || main == 0) {
                        continue;
                    }
                    let particles = active
                        .player
                        .particles
                        .particles
                        .iter()
                        .filter_map(|p| match &p.visual {
                            dnf_game::particle_scene::Visual::Animation(path, _) => {
                                Some(path.as_ref())
                            }
                            _ => None,
                        })
                        .collect::<std::collections::BTreeSet<_>>();
                    if kind == 30514
                        && !(particles.iter().any(|p| p.ends_with("/steam2.ani"))
                            && particles.iter().any(|p| {
                                p.ends_with("/steam3.ani") || p.ends_with("/steam3_1.ani")
                            }))
                    {
                        continue;
                    }
                    let file = out.join(format!(
                        "{kind}-{}-{phase}.png",
                        if right { "right" } else { "left" }
                    ));
                    if file.exists() {
                        std::fs::remove_file(&file)?;
                    }
                    canvas.save(&file)?;
                    rows.push(serde_json::json!({"index":kind,"right":right,"phase":phase,"time":now,"path":path,
                        "visible_pixels":count,"layer_pixels":layers,"main_pixels":main,"particle_paths":particles}));
                    seen.insert((kind, phase.clone()));
                    if index == 30513 && !capture {
                        let o = scene.combat.battle.monsters[0]
                            .objects
                            .instances
                            .iter()
                            .find(|o| o.definition.index == index)
                            .context("missing flight bubble")?;
                        let b = o.attack_boxes()[0];
                        let target = active
                            .player
                            .runtime
                            .resources
                            .motions
                            .current_frame()
                            .context("missing target frame")?
                            .damage_boxes[0];
                        let origin = o.position();
                        let x = if right { b[0] } else { -b[0] - b[3] };
                        for (axis, position) in [
                            origin[0] + x + b[3] / 2 - target[0] - target[3] / 2,
                            origin[1] + b[1] + b[4] / 2 - target[1] - target[4] / 2,
                            origin[2] + b[2] + b[5] / 2 - target[2] - target[5] / 2,
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            active.player.runtime.physics.axes[axis].position = position as f32;
                            active.player.runtime.physics.axes[axis].velocity = 0.;
                        }
                        capture = true;
                    }
                }
                if now == limit {
                    assert!(
                        !scene.combat.battle.monsters[0]
                            .objects
                            .instances
                            .iter()
                            .any(|o| o.definition.index == index),
                        "{index} not removed"
                    );
                    let (canvas, count, layers, main) =
                        render(&mut scene, &mut active, &mut assets, &mut font, index)?;
                    let file = out.join(format!(
                        "{index}-{}-end.png",
                        if right { "right" } else { "left" }
                    ));
                    if file.exists() {
                        std::fs::remove_file(&file)?;
                    }
                    canvas.save(&file)?;
                    rows.push(serde_json::json!({"index":index,"right":right,"phase":"end","time":now,"visible_pixels":count,"layer_pixels":layers,"main_pixels":main}));
                }
                scene.world.follow_world(point);
            }
            let expected = if index == 30513 {
                4
            } else if index == 30514 {
                1
            } else {
                5
            };
            assert_eq!(seen.len(), expected, "{index} {right} {seen:?}");
        }
    }
    std::fs::write(out.join("objects.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
