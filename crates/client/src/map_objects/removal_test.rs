//! 用原始 MAP 行和实际 ACT 复核离场监听、接收端动作与动态碰撞表。
use super::*;
use dnf_game::{
    action::{Candidate, Key, Kind},
    dungeon::MapCatalog,
};
use dnf_protocol::peer::*;
use std::sync::Arc;

/// 用不同网络身份区分同模板的怪物。
fn monster(index: u32, uid: u16) -> Candidate {
    let identity = [1, uid];
    Candidate {
        key: Key::Monster(identity),
        network: Some(identity),
        kind: Kind::Monster(index),
        team: Some(100),
        position: [500, 220, 0],
        right: false,
        level: 1,
        hp: Some(1),
        max: Some(1),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    }
}

/// 对同一份 MAP 分别建立控制端和接收端，核对原始行号未因筛选改变。
#[test]
fn removal_gate_map() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-maps-resources.json")?;
    assets.mount("dungeon-breakable-resources.json")?;
    assets.mount("dungeon-room-edges-resources.json")?;
    assets.mount("dungeon-mechanism-resources.json")?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (map, object, first, second, count) in
        [(9001, 8128, 1012, 1012, 12), (16108, 8363, 61520, 56507, 5)]
    {
        let data = &maps.maps[&map];
        let mut load = || {
            MapScene::load(
                &mut assets,
                data.path.clone(),
                data.map.clone(),
                vec![],
                None,
            )
        };
        let mut host = load()?;
        let mut peer = load()?;
        let rows: Vec<_> = data
            .map
            .passive_objects
            .iter()
            .enumerate()
            .filter(|(_, r)| r[0] == object)
            .map(|(i, r)| ([MAP_OBJECT_NETWORK, i as u16], [r[1], r[2], r[3]]))
            .collect();
        assert_eq!(rows.len(), count);
        for scene in [&mut host, &mut peer] {
            let traps = scene.traps.as_mut().context("缺少地图机关")?;
            traps.minimum_required_level = Some(1);
            traps.basis_level = Some(1);
        }
        let a = monster(first, 1);
        let b = monster(second, 2);
        let extra = monster(3, 3);
        let mut actor = dnf_game::passive_object::ObjectWorld::default();
        let mut other = dnf_game::passive_object::ObjectWorld::default();
        actor.install_scene([1, 7], false, [].into());
        other.install_scene([1, 7], true, [].into());
        let mut particles = dnf_game::particle_scene::ParticleScene::default();
        let mut produced = 0;
        for (now, active, burning, gone) in [
            (0, vec![a, b, extra], false, false),
            (20, vec![a, b], false, false),
            (50, vec![a], first != second, false),
            (51, vec![a], first != second, false),
            (100, vec![], true, false),
            (101, vec![], true, false),
            // 离场通知在本次推进末尾派发，下一次推进才执行新动作的 ON SET ACTION。
            (5050, vec![], true, false),
            (5051, vec![], true, first != second),
            (5100, vec![], true, first != second),
            (5101, vec![], true, true),
        ] {
            let active: Arc<[Candidate]> = active.into();
            host.advance_traps(
                &assets.pvf,
                now,
                active.clone(),
                false,
                Some((0, &mut actor)),
            )?;
            peer.advance_traps(&assets.pvf, now, active, true, Some((0, &mut other)))?;
            let remote = &mut peer.traps.as_mut().unwrap().world;
            for packet in host.traps.as_mut().unwrap().world.take_messages() {
                match packet.opcode {
                    DO_BEHAVIOR => {
                        remote.receive_behavior(&BehaviorPacket::decode_body(&packet.body)?, now)?
                    }
                    SET_STATE => remote
                        .receive_object_state(&SetStatePacket::decode_body(&packet.body)?, now)?,
                    DESTROY_OBJECT => {
                        remote.receive_destroy(DestroyObjectPacket::decode_body(&packet.body)?.0)?
                    }
                    _ => panic!("unexpected MAP packet {}", packet.opcode),
                }
                remote.route_map_children(0, &mut other);
            }
            particles.advance(&assets.pvf, &mut actor, now)?;
            for packet in actor.take_messages() {
                assert_eq!(packet.opcode, CREATE_PASSIVE_OBJECT);
                let p = StationaryObjectPacket::<0>::decode_body(&packet.body)?;
                assert_eq!(p.index, 40008);
                assert!(rows.iter().any(|(id, _)| Some(*id) == p.owner));
                assert!(other.receive_child(&assets.pvf, &p, now)?);
                produced += 1;
            }
            assert_eq!(produced, if gone { count } else { 0 });
            assert!(other.take_messages().is_empty());
            assert!(remote.take_messages().is_empty());
            peer.refresh_map_collision();
            for scene in [&host, &peer] {
                assert!(!scene.objects.iter().any(|o| o.id == object as u32));
                let world = &scene.traps.as_ref().unwrap().world;
                for &(id, pos) in &rows {
                    let instance = world
                        .instances
                        .iter()
                        .find(|o| !o.dead && o.network_identity() == Some(id));
                    assert_eq!(instance.is_none(), gone, "map={map} now={now} id={id:?}");
                    if let Some(o) = instance {
                        assert_eq!(o.definition.index, object as u32);
                        assert_eq!(o.position(), pos);
                        assert_eq!(
                            o.action_pair()?,
                            if burning { [10, 0] } else { [0, 0] },
                            "map={map} now={now}"
                        );
                        assert_eq!(
                            o.animation_path()
                                .to_ascii_lowercase()
                                .ends_with("eventbarrierfire.ani"),
                            burning
                        );
                    }
                    assert_eq!(
                        scene
                            .collision_map
                            .passive_objects
                            .iter()
                            .any(|c| c.footprint.position == pos),
                        !gone
                    );
                }
            }
        }
    }
    Ok(())
}
