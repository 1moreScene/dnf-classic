//! 七房常驻民兵通过原 MAP、普通 05、真实碰撞与正式 Canvas 检查玩家受击反馈。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::{
    dungeon::{MapCreateInfo, MapInfo, MapMonster},
    party::Party,
    peer::{MotionPacket, ObjectMessage, SetStatePacket},
};

/// 使用正式 MAP 原怪物行，控制者通过普通运动/攻击状态通知进入指定原动作。
fn setup(
    assets: &mut Assets,
    right: bool,
    stuck: bool,
    map_index: u16,
    row: u8,
    slot: i32,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut scene, mut active) = placed(assets, right, map_index, row, 58)?;
    let id = scene.combat.battle.monsters[0].identity();
    let p = scene.world.ground_position([300, 360]);
    assert!(scene.combat.battle.receive_object(
        11,
        ObjectMessage::State(SetStatePacket {
            network_id: id[0],
            object_id: id[1],
            state: 8,
            arguments: vec![slot]
        }),
        scene.world.collision_map()
    )?);
    let r = &mut active.player.runtime;
    r.attributes.set_base("[hp max]", 1_000_000)?;
    r.assign_hp(r.attributes.integer("[hp max]")?, true);
    r.attack_enabled = false;
    r.attributes
        .set_base("[stuck resistance]", if stuck { 100_000 } else { -100_000 })?;
    r.damage.clock = || 0;
    for (axis, value) in
        r.physics
            .axes
            .iter_mut()
            .zip([p[0] + if right { 35 } else { -35 }, p[1], 0])
    {
        axis.position = value as f32;
        axis.velocity = 0.;
    }
    // 复用已封装的公共装备霸体来源，只给夹具防止普通伤害动作中断绘制。
    active.effects.buffs.apply("superarmor", 0, 10_000);
    active
        .effects
        .buffs
        .sync(&mut active.player, &assets.pvf, 0)?;
    Ok((scene, active))
}

/// 原民兵攻击左右与STUCK四案均出现玩家霸体受击光/粒子，正式素材的结束差分归零。
#[test]
fn noirpera_resident_hit_feedback_canvas() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/noirpera/render/resident-feedback");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut results = Vec::new();
    for right in [false, true] {
        for stuck in [false, true] {
            let (mut room, mut active) = setup(&mut assets, right, stuck, 7101, 0, 0)?;
            let initial = active.player.runtime.hp.value;
            let mut hit_at = None;
            for now in (0..=3000).step_by(10) {
                active
                    .player
                    .update(now, &Default::default(), Some(room.world.collision_map()))?;
                room.combat.battle.update(
                    &mut active.player,
                    room.world.collision_map(),
                    now,
                    &[],
                )?;
                active.player.advance_particles(&assets.pvf)?;
                if !room.combat.battle.effects.is_empty() {
                    hit_at = Some(now);
                    break;
                }
            }
            let hit = hit_at.context("resident militia never hit the real player box")?;
            assert_eq!(active.player.runtime.hp.value == initial, stuck);
            assert!(active.player.effects.body.light.is_some());
            assert!(!active.player.particles.particles.is_empty());
            for (phase, now) in [("hit", hit), ("end", hit + 601)] {
                if phase == "end" {
                    active.player.update(
                        now,
                        &Default::default(),
                        Some(room.world.collision_map()),
                    )?;
                    active.player.advance_particles(&assets.pvf)?;
                }
                let mut full = Canvas::new(640, 480)?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut full,
                )?;
                let light = active.player.effects.body.light.take();
                let particles = std::mem::take(&mut active.player.particles);
                let mut base = Canvas::new(640, 480)?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut base,
                )?;
                active.player.effects.body.light = light;
                active.player.particles = particles;
                let pixels = full
                    .pixels
                    .iter()
                    .zip(&base.pixels)
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(pixels > 0, phase == "hit", "{right} {stuck} {phase}");
                let file = out.join(format!(
                    "militia-{}-{}-{phase}.png",
                    if right { "right" } else { "left" },
                    if stuck { "stuck" } else { "hit" }
                ));
                if file.exists() {
                    std::fs::remove_file(&file)?;
                }
                full.save(&file)?;
                results.push(serde_json::json!({"right":right,"stuck":stuck,"phase":phase,"time":now,"pixels":pixels,
                "hp":active.player.runtime.hp.value,"source":61003,"map":7101}));
            }
        }
    }
    std::fs::write(
        out.join("feedback.json"),
        serde_json::to_vec_pretty(&results)?,
    )?;
    Ok(())
}

/// 7102 原队长第三槽需要两个独立阵。每个阵和出生的每个民兵都必须实际贡献画布像素。
#[test]
fn noirpera_captain_summon_canvas() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/noirpera/render/captain");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = Vec::new();
    for right in [false, true] {
        let (mut room, mut active) = setup(&mut assets, right, false, 7102, 6, 3)?;
        assert_eq!(room.combat.battle.monsters[0].info.monster_index, 56000);
        room.combat.battle.install_control(active.actor_id, None, 0);
        let mut particles = dnf_game::particle_scene::ParticleScene::default();
        let mut stages = [false; 2];
        for now in (0..=8000).step_by(20) {
            let map = room.world.collision_map();
            active.player.update(now, &Default::default(), Some(map))?;
            let battle = &mut room.combat.battle;
            battle.update(&mut active.player, map, now, &[])?;
            battle.resolve_monster_summons(
                &assets.pvf,
                map,
                &mut active.player,
                &mut particles,
                now,
            )?;
            let circles = battle.monster_circles();
            let soldiers = battle
                .monsters
                .iter()
                .filter(|m| m.info.monster_index == 61003)
                .collect::<Vec<_>>();
            let (stage, items) = if !stages[0] && circles.len() == 2 {
                (
                    0,
                    circles
                        .iter()
                        .enumerate()
                        .map(|(i, c)| (format!("monster-circle-{i}-"), c.position))
                        .collect::<Vec<_>>(),
                )
            } else if stages[0] && circles.is_empty() && soldiers.len() == 2 {
                (
                    1,
                    soldiers
                        .iter()
                        .map(|m| {
                            let [a, b] = m.identity();
                            (format!("mob-{a}-{b}-"), m.position())
                        })
                        .collect::<Vec<_>>(),
                )
            } else {
                continue;
            };
            let mut counts = Vec::new();
            for (n, (prefix, [x, y, _])) in items.iter().enumerate() {
                room.world.follow_world([*x, *y]);
                let mut view = room.scene(&mut assets, &mut font, &active)?;
                let mut full = Canvas::new(640, 480)?;
                view.render(&mut assets, &mut font, &mut full)?;
                for (i, c) in view.document.controls.iter().enumerate() {
                    if c.name.starts_with(prefix) {
                        view.states[i].visible = false;
                    }
                }
                let mut without = Canvas::new(640, 480)?;
                view.render(&mut assets, &mut font, &mut without)?;
                let pixels = full
                    .pixels
                    .iter()
                    .zip(&without.pixels)
                    .filter(|(a, b)| a != b)
                    .count();
                counts.push(pixels);
                if pixels > 0 {
                    let path = out.join(format!("{right}-{stage}-{n}.png"));
                    if path.exists() {
                        std::fs::remove_file(&path)?;
                    }
                    full.save(&path)?;
                }
            }
            if counts.iter().all(|&n| n > 0) {
                stages[stage] = true;
                rows.push(
                    serde_json::json!({"right":right,"stage":stage,"at":now,"pixels":counts}),
                );
                if stage == 1 {
                    break;
                }
            }
        }
        assert_eq!(stages, [true, true], "{right} {rows:?}");
    }
    std::fs::write(out.join("summons.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}

/// 用原 MAP 7001 的冰奈斯接收定点创建。只隐藏冰波本身，检查左右朝向均有真实绘制。
#[test]
fn noirpera_naias_wave_canvas() -> Result<()> {
    use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    for right in [false, true] {
        let (mut room, mut active) = setup(&mut assets, right, false, 7001, 1, 1)?;
        let pos = room.world.ground_position([350, 360]);
        let p = StationaryObjectPacket::<0> {
            owner: Some(room.combat.battle.monsters[0].identity()),
            identity: [passive_network(0), 731],
            index: 30094,
            parameter: 1,
            position: [pos[0] as i16, pos[1] as i16, 0],
            direction: right.into(),
            data: [],
        };
        assert_eq!(room.combat.battle.receive_naias(11, &p, 0)?, Some(true));
        let mut visible = false;
        for now in (0..=2500).step_by(20) {
            active
                .player
                .update(now, &Default::default(), Some(room.world.collision_map()))?;
            room.combat
                .battle
                .update(&mut active.player, room.world.collision_map(), now, &[])?;
            let objects = &room.combat.battle.monsters[0].objects.instances;
            if objects.is_empty() {
                break;
            }
            if !objects
                .iter()
                .any(|o| o.definition.index == 30094 && !o.attack_boxes().is_empty())
            {
                continue;
            }
            let mut full = Canvas::new(640, 480)?;
            room.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut full,
            )?;
            let wave = room.combat.battle.monsters[0].objects.instances.remove(0);
            assert_eq!(wave.definition.index, 30094);
            let mut base = Canvas::new(640, 480)?;
            room.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut base,
            )?;
            visible = full.pixels != base.pixels;
            break;
        }
        assert!(visible, "IceWaveUp direction={right}");
    }
    Ok(())
}

/// 只发原摆放和移动，允许常驻接触类直接进入附着，避免先强制一轮攻击。
fn placed(
    assets: &mut Assets,
    right: bool,
    map_index: u16,
    row: u8,
    level: u8,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut scene, active) = meteor_test::setup_monsters(assets, 0, 1, (11, 33))?;
    assets.mount("dungeon-event-resources.json")?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let map = &maps.maps[&map_index];
    let room = scene.entry.loading_room()?;
    room.map_index = map_index;
    room.start.info = MapInfo::Create(MapCreateInfo {
        map_index,
        monsters: vec![MapMonster {
            prefix: 0,
            list_index: row,
            monster_unique_id: 10000,
            monster_index: map
                .map
                .dungeon
                .placement(row)
                .context("missing original militia placement")?
                .index
                .try_into()?,
            monster_level: level,
            monster_type: 0,
            is_box_monster: 0,
            box_index: 0,
        }],
        items: Vec::new(),
        hell_enabled: 0,
    });
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &map.path, &map.map)?;
    scene.world = MapScene::load_dungeon(assets, &maps, room)?;
    scene.combat = combat::RoomCombat::load(assets, &maps, room, false, 0)?;
    let p = scene.world.ground_position([300, 360]);
    let id = scene.combat.battle.monsters[0].identity();
    scene.combat.battle.install_control(
        active.actor_id,
        Some(Party {
            id: 1,
            title: 0,
            capacity: 2,
            members: [Some(11), Some(active.actor_id), None, None],
            leader: 0,
        }),
        0,
    );
    assert!(scene.combat.battle.receive_object(
        11,
        ObjectMessage::Motion(MotionPacket {
            object: id,
            owner: [0x111, 11],
            room: [0; 2],
            position: [p[0] as f32, p[1] as f32, 0.],
            velocity: [0.; 3],
            acceleration: [0; 3],
            remaining: [-1; 3],
            direction: u8::from(right)
        }),
        scene.world.collision_map()
    )?);
    scene.world.follow_world(p);
    Ok((scene, active))
}

/// 通过真实席位的 05 和房间对象更新进入抓取，检查附着、角色动作和解除。
#[test]
fn underfoot_young_spider_canvas() -> Result<()> {
    use dnf_game::character::state::CharacterState;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    for right in [false, true] {
        let (mut room, mut active) = placed(&mut assets, right, 31010, 0, 38)?;
        let id = room.combat.battle.monsters[0].identity();
        let pos = room.combat.battle.monsters[0].position();
        let victim = [0x111, active.actor_id];
        active.player.runtime.network_identity = Some(victim);
        for (axis, value) in active.player.runtime.physics.axes.iter_mut().zip(pos) {
            axis.position = value as f32;
            axis.velocity = 0.;
        }
        for (now, state, arguments) in [
            (0, 17, vec![0x111, active.actor_id.into()]),
            (10, 18, vec![]),
        ] {
            assert!(room.combat.battle.receive_object(
                11,
                ObjectMessage::State(SetStatePacket {
                    network_id: id[0],
                    object_id: id[1],
                    state,
                    arguments
                }),
                room.world.collision_map()
            )?);
            active
                .player
                .update(now, &Default::default(), Some(room.world.collision_map()))?;
            room.combat
                .battle
                .update(&mut active.player, room.world.collision_map(), now, &[])?;
            room.apply_object_actions(&mut active, &assets.pvf, now)?;
            let actor = &active.player.runtime;
            assert_eq!(room.combat.battle.monster_hold(victim).is_some(), state == 17);
            if state == 18 {
                assert_eq!(actor.action.state, CharacterState::Damage);
                continue;
            }
            assert_eq!(actor.action.state, CharacterState::Down);
            let [x, y, z] = actor.position();
            assert_eq!(
                room.combat.battle.monsters[0].position(),
                [x, y + 1, z + 20]
            );
            let mut full = Canvas::new(640, 480)?;
            room.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut full,
            )?;
            let spider = room.combat.battle.monsters.remove(0);
            let mut base = Canvas::new(640, 480)?;
            room.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut base,
            )?;
            assert!(full.pixels != base.pixels, "missing attached spider");
            room.combat.battle.monsters.push(spider);
        }
    }
    Ok(())
}
