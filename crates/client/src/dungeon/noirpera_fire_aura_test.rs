//! 布兰兹原ETC4附层及FireAura.ptl经正式挂载、Battle生产与Canvas绘制。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::{
    dungeon::{MapCreateInfo, MapInfo, MapMonster},
    party::Party,
    peer::{MotionPacket, ObjectMessage},
};

/// 使用Noire封印房及其真实可达1050，原普通04设置位置朝向，受体由另一席控制。
pub(super) fn setup(assets: &mut Assets, right: bool) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut scene, mut active) = benchmark_room::setup_level(assets, 0, 1, (5, 1502), 27675, 60)?;
    assets.mount("dungeon-event-resources.json")?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let map = &maps.maps[&60036];
    use dnf_pvf::town::{dungeon_map::SpecialObjectContent, hellparty::HellParty};
    let rules = HellParty::load(&assets.pvf)?;
    let gate = map
        .map
        .dungeon
        .special_passive_objects
        .first()
        .context("missing gate")?;
    let (wave, group) = gate
        .contents
        .iter()
        .find_map(|c| {
            let SpecialObjectContent::HellParty(rows) = c else {
                return None;
            };
            rows.iter().find_map(|&[key, _, wave]| {
                let group = rules.groups.get(&u16::try_from(key).ok()?)?;
                group
                    .members
                    .contains(&(1050, false))
                    .then_some((wave, group))
            })
        })
        .context("no Braze group in 60036")?;
    let room = scene.entry.loading_room()?;
    room.map_index = 60036;
    room.gates.clear();
    room.start.dungeon_flags = group.grade;
    let mut monsters = vec![];
    for &(index, apc) in &group.members {
        monsters.push(MapMonster {
            prefix: wave.try_into()?,
            list_index: monsters.len().try_into()?,
            monster_unique_id: 10000 + monsters.len() as u16,
            monster_index: index,
            monster_level: 58,
            monster_type: if apc { 5 } else { 0 },
            is_box_monster: 1,
            box_index: 0,
        });
    }
    room.start.info = MapInfo::Create(MapCreateInfo {
        map_index: 60036,
        monsters,
        items: Vec::new(),
        hell_enabled: 1,
    });
    room.collision = dnf_game::world::CNRDMap::load(&assets.pvf, &map.path, &map.map)?;
    scene.world = MapScene::load_dungeon(assets, &maps, room)?;
    scene.combat = combat::RoomCombat::load(assets, &maps, room, false, 0)?;
    scene
        .combat
        .battle
        .install_control(active.actor_id, None, 0);
    scene.bind_map_contents(&active)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    // 用原门的两段耐久和四只守护者走正式波次，不能把预留成员填成常驻地图行。
    for now in 0..=3 {
        let traps = &mut scene
            .world
            .traps
            .as_mut()
            .context("missing seal scene")?
            .world;
        let door = traps
            .instances
            .iter_mut()
            .find(|o| o.definition.index as i32 == gate.index)
            .context("missing seal door")?;
        if now == 1 || now == 3 {
            door.damage(
                if now == 1 {
                    door.hp.context("seal HP")?
                } else {
                    1
                },
                true,
                now,
            )?;
        }
        if now == 2 {
            assert_eq!(scene.combat.battle.monsters.len(), 4);
            for m in &mut scene.combat.battle.monsters {
                m.confirm_death()?;
            }
        }
        scene.combat.battle.update_map_summons(
            &assets.pvf,
            &scene.world.collision_map,
            &mut active.player,
            traps,
            now,
        )?;
    }
    assert!(scene.combat.battle.hell_waves.take_start());
    scene
        .combat
        .battle
        .monsters
        .retain(|m| m.info.monster_index == 1050);
    assert_eq!(scene.combat.battle.monsters.len(), 1);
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
        3,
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
            direction: right.into()
        }),
        scene.world.collision_map()
    )?);
    for (axis, value) in active
        .player
        .runtime
        .physics
        .axes
        .iter_mut()
        .zip([p[0] + 100, p[1], 0])
    {
        axis.position = value as f32;
        axis.velocity = 0.;
    }
    active.player.runtime.attack_enabled = false;
    active
        .player
        .update(3, &Default::default(), Some(scene.world.collision_map()))?;
    scene.world.follow_world(p);
    Ok((scene, active))
}

/// 左右朝向的起手/减抗后/注销回收各保留正式离屏帧，差分只隐藏原独立附层和已产生粒子。
#[test]
fn noirpera_fire_resistance_aura_canvas() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/noirpera/render/fire-aura");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = Vec::new();
    for right in [false, true] {
        let (mut room, mut active) = setup(&mut assets, right)?;
        let base = active
            .player
            .runtime
            .attributes
            .integer("[fire resistance]")?;
        for (phase, now) in [
            ("start", 4),
            ("emission", 1004),
            ("active", 1505),
            ("end", 2507),
        ] {
            if phase == "end" {
                // 38 只确认死亡。50E979 的淡出和光环退场均由后续战斗帧消费。
                room.combat.battle.monsters[0].confirm_death()?;
            }
            active
                .player
                .update(now, &Default::default(), Some(room.world.collision_map()))?;
            room.combat
                .battle
                .update(&mut active.player, room.world.collision_map(), now, &[])?;
            assert_eq!(room.combat.battle.monsters[0].visible(), phase != "end");
            active.player.runtime.resources.now_ms = now;
            active.player.advance_particles(&assets.pvf)?;
            assert_eq!(
                active
                    .player
                    .runtime
                    .attributes
                    .integer("[fire resistance]")?,
                base - if phase == "active" { 50 } else { 0 }
            );
            let paths = room.combat.battle.monsters[0]
                .native_appendage_layers()
                .map(|(a, _)| a.path.clone())
                .collect::<Vec<_>>();
            let mut full = Canvas::new(640, 480)?;
            room.scene(&mut assets, &mut font, &active)?.render(
                &mut assets,
                &mut font,
                &mut full,
            )?;
            let particles = std::mem::take(&mut active.player.particles);
            let mut hidden_scene = room.scene(&mut assets, &mut font, &active)?;
            // 单独量化受体粒子，避免仅有来源 ETC4 仍通过整组差分。
            let mut body = Canvas::new(640, 480)?;
            hidden_scene.render(&mut assets, &mut font, &mut body)?;
            let particle_pixels = full
                .pixels
                .iter()
                .zip(&body.pixels)
                .filter(|(a, b)| a != b)
                .count();
            for (i, c) in hidden_scene.document.controls.iter().enumerate() {
                if matches!(c.parameters(),Ok(dnf_pvf::ui::Parameters::Animation{path}) if paths.iter().any(|p|p.eq_ignore_ascii_case(&path)))
                {
                    hidden_scene.states[i].visible = false;
                }
            }
            let mut hidden = Canvas::new(640, 480)?;
            hidden_scene.render(&mut assets, &mut font, &mut hidden)?;
            active.player.particles = particles;
            let pixels = full
                .pixels
                .iter()
                .zip(&hidden.pixels)
                .filter(|(a, b)| a != b)
                .count();
            let layer_pixels = body
                .pixels
                .iter()
                .zip(&hidden.pixels)
                .filter(|(a, b)| a != b)
                .count();
            if phase == "active" {
                assert!(layer_pixels > 0, "ETC4 formal assets invisible");
                assert!(particle_pixels > 0, "FireAura PTL invisible");
            }
            if phase == "end" {
                assert_eq!(pixels, 0, "FireAura left stale render nodes");
            }
            let file = out.join(format!("{right}-{phase}.png"));
            if file.exists() {
                std::fs::remove_file(&file)?;
            }
            full.save(&file)?;
            rows.push(serde_json::json!({"right":right,"phase":phase,"time":now,"pixels":pixels,"layer_pixels":layer_pixels,"particle_pixels":particle_pixels}));
        }
    }
    std::fs::write(
        out.join("fire-aura.json"),
        serde_json::to_vec_pretty(&rows)?,
    )?;
    Ok(())
}
