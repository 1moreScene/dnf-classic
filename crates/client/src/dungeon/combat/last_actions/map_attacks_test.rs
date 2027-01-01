//! 原 MAP 行上的攻击、跨表派生和移除后的来源继承。
use super::*;
use crate::dungeon::equipment::tests::{party_room, transfer};
use dnf_game::{character::active_status::ActiveStatus, combat::hit_history::HitHistory};
use dnf_protocol::peer::{HIT, HP_DAMAGE, HitPacket, MAP_OBJECT_NETWORK};

/// 南部溪谷四张图共 49 行。帧区间每轮只执行一次，受体出框后不结算，重复报文不能再命中。
#[test]
fn southern_valley_pond() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut guest) = party_room(&mut assets, 10, 0)?;
    let start = guest.player.runtime.resources.now_ms;
    for (map, count) in [(12004, 25), (12010, 8), (12011, 8), (12001, 8)] {
        let (mut scene, _) = room_fixture(&mut assets, map, 50)?;
        scene
            .world
            .advance_traps(&assets.pvf, start, [].into(), false, None)?;
        let rows = &maps.maps[&map].map.passive_objects;
        let objects = &scene.world.traps.as_ref().unwrap().world.instances;
        assert_eq!(
            objects
                .iter()
                .filter(|o| o.definition.index == 8458)
                .count(),
            count
        );
        for (row, p) in rows.iter().enumerate().filter(|(_, p)| p[0] == 8458) {
            let id = [MAP_OBJECT_NETWORK, row as u16];
            let o = objects.iter().find(|o| o.local_identity() == id).unwrap();
            assert_eq!(o.position(), [p[1], p[2], p[3]]);
            assert!(o.target_controlled_field() && o.attacks_field_target(0));
            assert!(!o.attacks_field_target(100));
            assert_eq!(o.attack_boxes(), [[-29, -10, -14, 62, 20, 36]]);
            let atk = o.attack.as_ref().unwrap();
            assert_eq!(atk.damage, 100.);
            assert_eq!(atk.active_status[0].status, ActiveStatus::Bleeding as i32);
            assert!(
                o.field_status_source(ActiveStatus::Bleeding as u8)
                    .is_some()
            );
            assert!(o.field_status_source(ActiveStatus::Freeze as u8).is_none());
        }
        assert!(scene.world.objects.iter().all(|o| o.id != 8458));
        if map == 12001 {
            host.world = scene.world;
        }
    }
    peer.world = room_fixture(&mut assets, 12001, 50)?.0.world;
    peer.world
        .advance_traps(&assets.pvf, start, [].into(), true, None)?;
    let row = maps.maps[&12001]
        .map
        .passive_objects
        .iter()
        .position(|p| p[0] == 8458)
        .unwrap();
    let id = [MAP_OBJECT_NETWORK, row as u16];
    let [_, x, y, _] = maps.maps[&12001].map.passive_objects[row];
    for a in [
        &mut local,
        &mut host.others[0].active,
        &mut guest,
        &mut peer.others[0].active,
    ] {
        let r = &mut a.player.runtime;
        r.damage.clock = || 0;
        r.attributes.set_base("[stuck resistance]", -100000)?;
        for (axis, n) in
            r.physics
                .axes
                .iter_mut()
                .zip([if a.actor_id == 9 { x - 150 } else { x }, y, 0])
        {
            axis.position = n as f32;
        }
    }
    host.outgoing.clear();
    peer.outgoing.clear();
    for (dt, hit) in [
        (0, true),
        (20, false),
        (1499, false),
        (1500, false),
        (1600, false),
        (3000, false),
        (3020, true),
    ] {
        for (scene, active, remote) in [
            (&mut host, &mut local, false),
            (&mut peer, &mut guest, true),
        ] {
            let now = start + dt;
            for a in [&mut *active, &mut scene.others[0].active] {
                a.player.runtime.resources.now_ms = now;
                if a.actor_id == 10 {
                    a.player.runtime.physics.axes[0].position = if dt == 3000 {
                        (x - 150) as f32
                    } else {
                        x as f32
                    };
                }
            }
            scene
                .world
                .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
            scene.collect_objects(active)?;
        }
        for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
            assert!(peer.receive(9, msg, &mut guest, &assets.pvf)?);
        }
        let before = guest.player.runtime.hp.value;
        host.attack_members(&mut local, &assets.pvf)?;
        assert!(!host.outgoing.iter().any(|m| m.opcode == HIT));
        peer.attack_members(&mut guest, &assets.pvf)?;
        let after = guest.player.runtime.hp.value;
        assert_eq!(after < before, hit, "{dt} ms");
        peer.attack_members(&mut guest, &assets.pvf)?;
        assert_eq!(guest.player.runtime.hp.value, after);
        for p in std::mem::take(&mut guest.player.runtime.resources.statuses.outgoing) {
            assert_eq!(
                (p.source, p.parent, p.status),
                (Some(id), None, ActiveStatus::Bleeding as u8)
            );
            peer.outgoing.push(p.message()?);
        }
        let mut counts = [0; 2];
        for msg in transfer(1, std::mem::take(&mut peer.outgoing))? {
            if msg.opcode == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert_eq!(p.attacker, id);
                assert!(!p.stuck);
                counts[0] += 1;
            } else if msg.opcode == HP_DAMAGE {
                counts[1] += 1;
            }
            assert!(
                host.receive(10, msg.clone(), &mut local, &assets.pvf)?,
                "{} at {dt}",
                msg.opcode
            );
            if msg.opcode == HIT {
                assert!(!host.receive(10, msg, &mut local, &assets.pvf)?);
            }
        }
        assert_eq!(counts, [usize::from(hit); 2]);
        assert_eq!(host.others[0].active.player.runtime.hp.value, after);
    }
    Ok(())
}

/// 悲鸣洞穴 8665 发射后同帧注销。魔法阵和血柱均须继承 MAP 阵营，分别按 PTL 和 ANI 结束。
#[test]
fn screaming_cave_field_chain() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut d, mut a) = room_fixture(&mut assets, 6804, 56)?;
    let target = HitHistory::party_target(a.player.runtime.network_identity.unwrap());
    a.player
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    let mut spawned = BTreeSet::new();
    let mut contacts = BTreeSet::new();
    let mut magic_start = None;
    for now in (0..=13000).step_by(20) {
        a.player.runtime.resources.now_ms = now;
        d.update_auras(&mut a, &assets.pvf, now)?;
        let player = &mut a.player;
        player.objects.advance_on_map(
            now,
            player.runtime.position(),
            true,
            Some(d.world.collision_map()),
        )?;
        player.advance_particles(&assets.pvf)?;
        d.apply_object_actions(&mut a, &assets.pvf, now)?;
        let player = &mut a.player;
        for o in player
            .objects
            .instances
            .iter()
            .filter(|o| !o.dead && matches!(o.definition.index, 8664 | 8642))
        {
            let index = o.definition.index;
            assert!(o.map_source_level.is_some(), "{index} at {now}");
            assert_eq!(o.team, Some(100));
            assert!(o.target_controlled_field() && o.attacks_field_target(0));
            if index == 8664 {
                assert!(
                    player
                        .objects
                        .instances
                        .iter()
                        .all(|b| b.dead || b.definition.index != 8665)
                );
                magic_start.get_or_insert(now);
            }
            spawned.insert(o.local_identity());
            if !contacts.contains(&index) && !o.attack_boxes().is_empty() {
                for (axis, n) in player.runtime.physics.axes.iter_mut().zip(o.position()) {
                    axis.position = n as f32;
                }
            }
        }
        d.attack_members(&mut a, &assets.pvf)?;
        for o in &a.player.objects.instances {
            if matches!(o.definition.index, 8664 | 8642) && o.history.objects.contains(&target) {
                contacts.insert(o.definition.index);
            }
        }
        d.collect_objects(&mut a)?;
        if magic_start.is_some_and(|start| now - start >= 9020) {
            assert!(
                a.player
                    .objects
                    .instances
                    .iter()
                    .all(|o| !spawned.contains(&o.local_identity()))
            );
            break;
        }
    }
    assert!(spawned.len() >= 3, "{spawned:?}");
    assert_eq!(contacts, BTreeSet::from([8664, 8642]));
    Ok(())
}
