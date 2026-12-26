//! 826A8B 的下级精灵描边沿用 4A7141 的八向普通混合。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::{
    party::Party,
    peer::{ObjectMessage, SetStatePacket},
};

/// 05h 受击参数和恢复状态都通过实际接收入口，比较同一装备、同一时钟的左右朝向像素。
#[test]
fn temple_spirit_outline_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut scene, mut active) = super::super::meteor_test::setup(&mut assets, 0)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    for index in [602, 603] {
        let room = scene.entry.loading_room()?;
        let MapInfo::Create(data) = &mut room.start.info else {
            unreachable!()
        };
        maps.maps
            .get_mut(&room.map_index)
            .unwrap()
            .map
            .dungeon
            .monsters[0]
            .index = index;
        data.monsters[0].monster_index = index as u16;
        let mut battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
        battle.install_control(
            active.actor_id,
            Some(Party {
                id: 1,
                members: [Some(11), Some(active.actor_id), None, None],
                title: 0,
                capacity: 4,
                leader: 0,
            }),
            0,
        );
        battle.update(&mut active.player, scene.world.collision_map(), 0, &[])?;
        let m = &battle.monsters[0];
        let [x, y, _] = m.position();
        let [network_id, object_id] = m.identity();
        let packet = |state, arguments| {
            ObjectMessage::State(SetStatePacket {
                network_id,
                object_id,
                state,
                arguments,
            })
        };
        scene.world.follow_world([x, y]);
        scene.combat.battle = battle;
        for d in [0, 1] {
            assert!(scene.combat.battle.receive_object(
                11,
                packet(3, vec![d, 100, 0, 0, 1000, 2]),
                scene.world.collision_map()
            )?);
            let m = &mut scene.combat.battle.monsters[0];
            m.animation.advance(0)?;
            assert_eq!(m.right, d == 1);
            assert_eq!(m.hit_outline(), Some([12, 104, 255, 255]));
            assert!(m.armor.is_none());
            let mut frame = scene.scene(&mut assets, &mut font, &mut active)?;
            let mut with = Canvas::new(640, 480)?;
            frame.render(&mut assets, &mut font, &mut with)?;
            assert_eq!(frame.actor_effects.len(), 1);
            frame.actor_effects.clear();
            let mut without = Canvas::new(640, 480)?;
            frame.render(&mut assets, &mut font, &mut without)?;
            assert!(with.pixels != without.pixels, "{index} {d}");
            assert!(scene.combat.battle.receive_object(
                11,
                packet(0, vec![]),
                scene.world.collision_map()
            )?);
            assert!(scene.combat.battle.monsters[0].hit_outline().is_none());
        }
    }
    Ok(())
}
