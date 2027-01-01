//! 9204 原图冰面反复触发使用本体 ACT。回避只取消受击反应，不能阻断下一轮。
use super::*;
use crate::dungeon::equipment::tests::{party_room, transfer};
use dnf_protocol::peer::{HIT, HP_DAMAGE, HitPacket};

/// 只取实际放置的第一块冰面，始终按原 MAP 行号回查。
fn ice(scene: &DungeonScene) -> &dnf_game::passive_object::PassiveObject {
    scene
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .find(|o| o.definition.index == 8018)
        .unwrap()
}

/// 不移动角色，交替回避及实际触发倒地。冷却内判交两次都不能产生新请求。
#[test]
fn map_repeat_ice_solo() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = room_fixture(&mut assets, 9204, 50)?;
    scene.combat.battle.monsters.clear();
    let start = active.player.runtime.resources.now_ms;
    scene
        .world
        .advance_traps(&assets.pvf, start, [].into(), false, None)?;
    let id = ice(&scene).local_identity();
    let r = &mut active.player.runtime;
    r.network_identity = Some([0x111, active.actor_id]);
    r.damage.clock = || 0;
    assert!(r.teleport(scene.world.collision_map(), ice(&scene).position()));
    let hp = r.hp.value;
    for round in 0..16 {
        let stuck = round % 2 == 0;
        active
            .player
            .runtime
            .attributes
            .set_base("[stuck resistance]", if stuck { 100000 } else { -100000 })?;
        for elapsed in [0, 1, 2199] {
            let now = start + round * 2200 + elapsed;
            active.player.runtime.resources.now_ms = now;
            scene
                .world
                .advance_traps(&assets.pvf, now, [].into(), false, None)?;
            assert_eq!(ice(&scene).local_identity(), id);
            assert_eq!(ice(&scene).device_attack(), elapsed == 0);
            scene.attack_members(&mut active, &assets.pvf)?;
            assert_eq!(
                ice(&scene).action_pair()?,
                [10, 0],
                "round={round} elapsed={elapsed}"
            );
            let request = active.player.runtime.queue.pending.take();
            assert_eq!(
                request.is_some(),
                elapsed == 0 && !stuck,
                "round={round} elapsed={elapsed}"
            );
            if let Some(p) = request {
                assert_eq!(&p.arguments[3..], &[200, 500]);
            }
            assert_eq!(active.player.runtime.hp.value, hp);
        }
    }
    Ok(())
}

/// 13h 传递 STUCK，房主仍触发重置与换动作。两个席位经历完整冷却，重入时可照常再次命中。
#[test]
fn map_repeat_ice_party() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut guest) = party_room(&mut assets, 10, 0)?;
    let start = local.player.runtime.resources.now_ms;
    for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
        scene.world = room_fixture(&mut assets, 9204, 50)?.0.world;
        scene
            .world
            .advance_traps(&assets.pvf, start, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    let id = ice(&host).local_identity();
    let pos = ice(&host).position();
    for actor in [&mut host.others[0].active, &mut guest] {
        actor.player.runtime.damage.clock = || 0;
        assert!(
            actor
                .player
                .runtime
                .teleport(host.world.collision_map(), pos)
        );
    }
    for round in 0..6 {
        let stuck = round % 2 == 0;
        let mut hits = 0;
        for actor in [&mut host.others[0].active, &mut guest] {
            actor
                .player
                .runtime
                .attributes
                .set_base("[stuck resistance]", if stuck { 100000 } else { -100000 })?;
        }
        for elapsed in [0, 1, 2199] {
            let now = start + round * 2200 + elapsed;
            for (scene, a, remote) in [
                (&mut host, &mut local, false),
                (&mut peer, &mut guest, true),
            ] {
                a.player.runtime.resources.now_ms = now;
                scene.others[0].active.player.runtime.resources.now_ms = now;
                scene
                    .world
                    .advance_traps(&assets.pvf, now, [].into(), remote, None)?;
                scene.collect_objects(a)?;
            }
            // 先同步上一轮动作结束，再处理本轮接触，保持 05、13、33 的先后关系。
            for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
                assert!(peer.receive(9, msg, &mut guest, &assets.pvf)?);
            }
            peer.attack_members(&mut guest, &assets.pvf)?;
            assert!(!peer.outgoing.iter().any(|m| m.opcode == HIT));
            host.attack_members(&mut local, &assets.pvf)?;
            host.collect_objects(&mut local)?;
            for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
                assert_ne!(msg.opcode, HP_DAMAGE);
                if msg.opcode == HIT {
                    let p = HitPacket::decode_body(&msg.body)?;
                    assert_eq!((p.attacker, p.target, p.stuck), (id, [0x111, 10], stuck));
                    hits += 1;
                }
                assert!(peer.receive(9, msg, &mut guest, &assets.pvf)?);
            }
            for scene in [&host, &peer] {
                assert_eq!(
                    ice(scene).action_pair()?,
                    [10, 0],
                    "round={round} elapsed={elapsed}"
                );
            }
            assert_eq!(
                guest.player.runtime.queue.pending.take().is_some(),
                elapsed == 0 && !stuck
            );
        }
        assert_eq!(hits, 1, "round={round}");
    }
    Ok(())
}

/// 原 MAP 行的压力雷在 13h 回避后也要报警，延迟创建 40002。分别检查踏雷、爆炸和两者回收。
#[test]
fn map_repeat_pressure() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for stuck in [false, true] {
        let (mut scene, mut active) = room_fixture(&mut assets, 7001, 47)?;
        scene.combat.battle.monsters.clear();
        let start = active.player.runtime.resources.now_ms;
        scene
            .world
            .advance_traps(&assets.pvf, start, [].into(), false, None)?;
        let mine = scene
            .world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .find(|o| o.definition.index == 340)
            .unwrap();
        let id = mine.local_identity();
        let pos = mine.position();
        let r = &mut active.player.runtime;
        r.network_identity = Some([0x111, active.actor_id]);
        r.attributes
            .set_base("[stuck resistance]", if stuck { 100000 } else { -100000 })?;
        r.damage.clock = || 0;
        for (axis, v) in r.physics.axes.iter_mut().zip(pos) {
            axis.position = v as f32;
        }
        assert!(mine.character_contact(r).is_some());
        let hp = r.hp.value;
        scene.attack_members(&mut active, &assets.pvf)?;
        assert_eq!(active.player.runtime.hp.value, hp);
        active
            .player
            .runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        let mut seen = BTreeSet::new();
        for elapsed in (0..=2000).step_by(20) {
            let now = start + elapsed;
            active.player.runtime.resources.now_ms = now;
            scene.world.advance_traps(
                &assets.pvf,
                now,
                [].into(),
                false,
                Some((0, &mut active.player.objects)),
            )?;
            scene.apply_object_actions(&mut active, &assets.pvf, now)?;
            let p = &mut active.player;
            p.objects.advance_on_map(
                now,
                p.runtime.position(),
                true,
                Some(scene.world.collision_map()),
            )?;
            p.advance_particles(&assets.pvf)?;
            let mine = scene
                .world
                .traps
                .as_ref()
                .unwrap()
                .world
                .instances
                .iter()
                .find(|o| o.local_identity() == id && !o.dead);
            if let Some(o) = mine {
                assert!(!o.attack_enabled, "STUCK={stuck} t={elapsed}");
            }
            for o in p
                .objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 40002 && !o.dead)
            {
                assert!(elapsed >= 500 && mine.is_none());
                assert_eq!((o.position(), o.level), (pos, 100));
                assert!(o.attacks_field_target(0));
                seen.insert(o.local_identity());
            }
            scene.attack_members(&mut active, &assets.pvf)?;
            scene.collect_objects(&mut active)?;
        }
        assert_eq!(seen.len(), 1, "STUCK={stuck}");
        assert!(active.player.runtime.hp.value < hp, "STUCK={stuck}");
        assert!(
            !active
                .player
                .objects
                .instances
                .iter()
                .any(|o| seen.contains(&o.local_identity()))
        );
    }
    Ok(())
}

/// 队员回避压力雷，房主仍发 15h 再发原行的 17h。随后由队员判交 40002，双方各只移除一次。
#[test]
fn map_repeat_pressure_party() -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, StationaryObjectPacket,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut peer, mut guest) = party_room(&mut assets, 10, 0)?;
    let start = local.player.runtime.resources.now_ms;
    for (scene, remote) in [(&mut host, false), (&mut peer, true)] {
        scene.world = room_fixture(&mut assets, 7001, 47)?.0.world;
        scene
            .world
            .advance_traps(&assets.pvf, start, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    let mine = host
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .find(|o| o.definition.index == 340)
        .unwrap();
    let id = mine.local_identity();
    let parent = mine.candidate();
    let [x, y, z] = mine.position();
    for a in [
        &mut local,
        &mut peer.others[0].active,
        &mut guest,
        &mut host.others[0].active,
    ] {
        let r = &mut a.player.runtime;
        r.damage.clock = || 0;
        r.attributes.set_base("[stuck resistance]", 100000)?;
        for (axis, v) in
            r.physics
                .axes
                .iter_mut()
                .zip([if a.actor_id == 9 { x - 180 } else { x }, y, z])
        {
            axis.position = v as f32;
        }
    }
    let hp = guest.player.runtime.hp.value;
    let mut blast = None;
    let mut removed = BTreeSet::new();
    let (mut armed, mut hits, mut reports) = (false, 0, 0);
    for dt in (0..=2000).step_by(20) {
        let now = start + dt;
        for (scene, active, remote) in [
            (&mut host, &mut local, false),
            (&mut peer, &mut guest, true),
        ] {
            for a in [&mut *active, &mut scene.others[0].active] {
                a.player.runtime.resources.now_ms = now;
                if armed {
                    a.player
                        .runtime
                        .attributes
                        .set_base("[stuck resistance]", -100000)?;
                }
            }
            scene.world.advance_traps(
                &assets.pvf,
                now,
                [].into(),
                remote,
                (!remote).then_some((0, &mut active.player.objects)),
            )?;
            for a in [&mut *active, &mut scene.others[0].active] {
                let p = &mut a.player;
                p.objects.advance_on_map(
                    now,
                    p.runtime.position(),
                    true,
                    Some(scene.world.collision_map()),
                )?;
                p.advance_particles(&assets.pvf)?;
            }
            scene.collect_objects(active)?;
        }
        host.attack_members(&mut local, &assets.pvf)?;
        // 与地下城帧末一致。40002 在房主编号池登记，先交付本帧碰撞，再发布其注销。
        local.player.objects.publish_removals(&mut host.outgoing)?;
        for msg in transfer(0, std::mem::take(&mut host.outgoing))? {
            let op = msg.opcode;
            if op == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert_eq!((p.attacker, p.target, p.stuck), (id, [0x111, 10], true));
                assert!(!armed);
                armed = true;
            } else if op == CREATE_PASSIVE_OBJECT {
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert!(armed && dt >= 500 && !removed.contains(&id));
                assert_eq!((p.owner, p.index, p.parameter), (Some(id), 40002, 100));
                assert_eq!(p.direction, parent.right.into());
                let mut wrong = p.clone();
                wrong.direction = dnf_protocol::peer::ObjectDirection::Neutral;
                assert!(!peer.receive(9, wrong.message(), &mut guest, &assets.pvf)?);
                assert!(blast.replace(p.identity).is_none());
            } else if op == DESTROY_OBJECT {
                let old = DestroyObjectPacket::decode_body(&msg.body)?.0;
                assert!(blast.is_some() && (old == id || Some(old) == blast));
                assert!(removed.insert(old));
            }
            assert!(
                peer.receive(9, msg, &mut guest, &assets.pvf)?,
                "房主 {op:x} t={dt}"
            );
        }
        if blast.is_none() {
            assert_eq!(guest.player.runtime.hp.value, hp);
        }
        if let Some(child) = blast
            && removed.contains(&id)
            && hits == 0
        {
            for a in [&local, &peer.others[0].active] {
                let o = a
                    .player
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == child)
                    .unwrap();
                assert_eq!(o.candidate().master, Some(parent.key));
                assert_eq!(o.team, parent.team);
                assert!(o.target_controlled_field() && o.attacks_field_target(0));
            }
        }
        peer.attack_members(&mut guest, &assets.pvf)?;
        for msg in transfer(1, std::mem::take(&mut peer.outgoing))? {
            let op = msg.opcode;
            if op == HIT {
                let p = HitPacket::decode_body(&msg.body)?;
                assert_eq!(
                    (Some(p.attacker), p.target, p.stuck),
                    (blast, [0x111, 10], false)
                );
                hits += 1;
            }
            if op == HP_DAMAGE {
                reports += 1;
            }
            assert!(
                host.receive(10, msg, &mut local, &assets.pvf)?,
                "队员 {op:x} t={dt}"
            );
        }
    }
    assert_eq!((hits, reports, removed.len()), (1, 1, 2));
    assert!(guest.player.runtime.hp.value < hp);
    assert_eq!(
        guest.player.runtime.hp.value,
        host.others[0].active.player.runtime.hp.value
    );
    for a in [&local, &peer.others[0].active] {
        assert!(
            !a.player
                .objects
                .instances
                .iter()
                .any(|o| Some(o.local_identity()) == blast)
        );
    }
    Ok(())
}
