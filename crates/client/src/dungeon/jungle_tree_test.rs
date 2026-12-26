//! 树精和树魔从 04、05 进入战斗画面，向左右分别播放预备、持续和退出阶段。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::{
    dungeon::{MapCreateInfo, MapInfo, MapMonster, StartMap},
    party::Party,
    peer::{MotionPacket, ObjectMessage, SetStatePacket},
};

/// 正常进图后直接解码地刺、种子、爆炸和抓取的逐帧图像，测试不能自行补挂清单。
#[test]
fn jungle_tree_pixels_objects() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, _) = benchmark_room::setup_monsters(&mut assets, 0, 1, (4, 22))?;
    let monster = &mut room.combat.battle.monsters[0];
    let [x, y, _] = monster.position();
    let indices = [30038, 30039, 30040, 30030, 30031, 30033];
    for index in indices {
        let definition = ObjectDefinition::load(&assets.pvf, index)?;
        monster
            .objects
            .create(definition.into(), [x as f32, y as f32, 0.], true, 0)?;
    }
    let objects = &monster.objects.instances;
    assert_eq!(objects.len(), indices.len());
    for path in objects.iter().map(|obj| obj.animation_path()).chain([
        "monster/dendroid/commonani/grab.ani",
        "monster/dendroid/commonani/grabattack.ani",
    ]) {
        let clip = assets.animation(path)?;
        assert!(clip.frames.iter().any(|f| f.image.is_some()), "{path}");
        for (image, frame) in clip.frames.iter().filter_map(|f| f.image.as_ref()) {
            assets.sprite(image, *frame)?;
        }
    }
    Ok(())
}

/// 每次隐藏指定主体或治疗附层并比较全部像素，避免把已登记但没有绘制的动作算作通过。
#[test]
fn jungle_tree_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    for (index, row, id, kind) in [(3201, 0, 500, 1), (3217, 2, 501, 2), (3251, 6, 502, 1)] {
        for right in [true, false] {
            let (mut scene, mut active) =
                benchmark_room::setup_monsters(&mut assets, 0, 0, (4, 22))?;
            let layout = scene.entry.layout().context("layout")?;
            let position = layout
                .rooms
                .iter()
                .find(|r| r.maps.contains(&index))
                .context("jungle map")?
                .position;
            let start = StartMap {
                position,
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index: index,
                    monsters: vec![MapMonster {
                        prefix: 0,
                        list_index: row,
                        monster_unique_id: 10000,
                        monster_index: id,
                        monster_level: if id == 502 { 32 } else { 31 },
                        monster_type: if id == 502 { 3 } else { 0 },
                        is_box_monster: 0,
                        box_index: 0,
                    }],
                    items: vec![],
                    hell_enabled: 0,
                }),
            };
            let mut room = layout.room(&assets.pvf, &maps, scene.entry.script(), start)?;
            scene.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
            scene.combat = combat::RoomCombat::load(&mut assets, &maps, &room, false, 0)?;
            *scene.entry.loading_room()? = room;
            scene.bind_map_contents(&active)?;
            scene
                .world
                .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
            let [x, y] = scene.world.ground_position([480, 280]);
            scene.world.follow_world([x, y]);
            let b = &mut scene.combat.battle;
            b.install_control(
                active.actor_id,
                Some(Party {
                    id: 1,
                    title: 0,
                    capacity: 2,
                    members: [Some(22), Some(active.actor_id), None, None],
                    leader: 0,
                }),
                0,
            );
            let object = b.monsters[0].identity();
            assert!(b.receive_object(
                22,
                ObjectMessage::Motion(MotionPacket {
                    object,
                    owner: [0x111, 22],
                    room: [0; 2],
                    position: [x as f32, y as f32, 0.],
                    velocity: [0.; 3],
                    acceleration: [0; 3],
                    remaining: [-1; 3],
                    direction: right.into()
                }),
                scene.world.collision_map()
            )?);
            let state = |state, arguments| {
                ObjectMessage::State(SetStatePacket {
                    network_id: object[0],
                    object_id: object[1],
                    state,
                    arguments,
                })
            };
            assert!(b.receive_object(22, state(19, vec![kind]), scene.world.collision_map())?);
            // 接收席的待机和拔根均由 05 推进，治疗时主体仍处于状态 19。
            for (now, change) in [
                (100, None),
                (1500, None),
                (3000, None),
                (4300, (kind == 1).then_some(0)),
                (6800, None),
                (9500, Some(20)),
                (10800, Some(0)),
            ] {
                let b = &mut scene.combat.battle;
                if let Some(v) = change {
                    assert!(b.receive_object(22, state(v, vec![]), scene.world.collision_map())?);
                }
                active.player.runtime.resources.now_ms = now;
                b.update(&mut active.player, scene.world.collision_map(), now, &[])?;
                let m = &b.monsters[0];
                // HealEffectStay 在挂入首帧为全透明，经过半程才比较插值后的绿色层。
                let effect = kind == 2 && now == 6800;
                let name = if effect {
                    let n = m
                        .attached
                        .iter()
                        .position(|(a, _)| a.layer == 100)
                        .context("missing ETC 8")?;
                    format!("mob-sub-{}-{}-{n}", object[0], object[1])
                } else {
                    format!("mob-{}-{}-{}", object[0], object[1], m.body_layer())
                };
                let mut frame = scene.scene(&mut assets, &mut font, &active)?;
                let mut visible = Canvas::new(640, 480)?;
                let mut hidden = Canvas::new(640, 480)?;
                frame.render(&mut assets, &mut font, &mut visible)?;
                let handle = frame.find(&name)?;
                frame.set_alpha(handle, 0)?;
                frame.render(&mut assets, &mut font, &mut hidden)?;
                assert!(visible.pixels != hidden.pixels, "{id} {right} {now} {name}");
            }
        }
    }
    Ok(())
}
