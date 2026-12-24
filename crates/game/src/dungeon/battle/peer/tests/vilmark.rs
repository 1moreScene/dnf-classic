//! 比尔马克帝国试验场的真实摆放行、生成器和两席收包。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, MAP_OBJECT_NETWORK, SET_STATE,
    SUMMON_MONSTER, SetStatePacket, StationaryObjectPacket,
};

/// 三种猫妖都要验证地面冲击和两类飞扑，跨过落地帧也不能在空中原地挥爪。
#[test]
fn vilmark_lugaru() -> Result<()> {
    for (map, row, id) in [
        (5201, 0, 5005),
        (5204, 0, 5007),
        (5204, 3, 50072),
        (5205, 0, 5005),
    ] {
        let (_, room, mut battle, _) = placement_fixture(map, row, 52)?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let origin = m.position()[0];
        for sign in [-1, 1] {
            for slot in 0..=4 {
                let i = m
                    .data
                    .attack_slot(slot)
                    .with_context(|| format!("MOB {id} slot {slot}"))?;
                m.right = sign > 0;
                m.position = [origin as f32, 235., 0.];
                m.switch(State::Attack(i), 0)?;
                let mut rng = crate::random::SeededRandom { seed: 123 };
                let mut peak = 0;
                let mut land = None;
                for now in (16..=3000).step_by(16) {
                    let mut entered = m.advance_body(now)?;
                    m.advance_attack_motion(
                        &room.collision,
                        now,
                        16,
                        &mut entered,
                        true,
                        [origin + sign * 100, 255, 0],
                        [30, 20],
                        &mut rng,
                    )?;
                    let z = m.position()[2];
                    peak = peak.max(z);
                    if peak > 0 && m.position[2] <= 0. {
                        land = m.animation.frame;
                        break;
                    }
                    if m.animation.finished {
                        break;
                    }
                }
                let [x, y, z] = m.position();
                eprintln!("MAP {map} MOB {id} slot {slot} → {x} {y} {z} peak {peak} land {land:?}");
                assert!((x - origin) * sign > 0);
                assert_eq!(z, 0);
                if slot == 0 {
                    assert_eq!((peak, y), (0, 235));
                } else {
                    assert!(peak > 0 && y > 235);
                    assert_eq!(land, Some(if slot <= 2 { 6 } else { 2 }));
                }
            }
        }
    }
    Ok(())
}

/// 真实 05、15、16、17 顺序。接收席不能提前出怪，也不能复用一个阵生成两只。
#[test]
fn vilmark_generator() -> Result<()> {
    for (map_id, id, index, delay) in [(5202, 837, 5006, 2000), (5203, 838, 16, 6000)] {
        let (pvf, room, mut host, party) = map_fixture(map_id, 52)?;
        let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
        host.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        let mut local = actor(&pvf, 11, [500, 180, 0])?;
        let remote = actor(&pvf, 11, [500, 180, 0])?;
        let mut world = ObjectWorld::default();
        let mut replica = ObjectWorld::default();
        for (w, r) in [(&mut world, false), (&mut replica, true)] {
            w.install_map_control(Arc::from([]), r);
            w.create_stationary(
                ObjectDefinition::load(&pvf, id)?.into(),
                [500, 180, 0],
                true,
                1,
                0,
                (MAP_OBJECT_NETWORK, Some(2)),
            )?;
        }
        let map = &room.collision;
        let mut seen = vec![];
        for now in [0, delay]
            .into_iter()
            .chain((delay + 1..delay + 2000).step_by(16))
        {
            world.update_devices(&pvf, 0, &mut local.objects, now)?;
            host.update_map_summons(&pvf, map, &mut local, &mut world, now)?;
            host.resolve_act_summons(&pvf, map, &mut local, now)?;
            let mut out = world.take_messages();
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                match msg.opcode {
                    SET_STATE => {
                        let p = SetStatePacket::decode_body(&msg.body)?;
                        if p.network_id != MAP_OBJECT_NETWORK {
                            continue;
                        }
                        guest.receive_map_state(&mut replica, &p, now)?;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let p = StationaryObjectPacket::<10>::decode_body(&msg.body)?;
                        assert_eq!(now, delay + 1);
                        assert_eq!(p.position, [430, 179, 0]);
                        assert_eq!(host.monsters.len(), 1);
                        let mut bad = p.clone();
                        bad.data[0] ^= 1;
                        assert!(!guest.receive_generator_circle(&pvf, &replica, 11, &bad, now)?);
                        assert!(guest.receive_generator_circle(&pvf, &replica, 11, &p, now)?);
                        assert!(!guest.receive_generator_circle(&pvf, &replica, 11, &p, now)?);
                    }
                    SUMMON_MONSTER => {
                        let p = SummonPacket::decode_body(&msg.body)?;
                        let c = &host.monster_circles()[0];
                        assert!(c.layers[1].1.frame.unwrap() >= 9);
                        assert_ne!(p.monsters[0].identity, c.id);
                        assert_eq!((p.monsters[0].index, p.monsters[0].level), (index, 52));
                        let mut bad = p.clone();
                        bad.monsters[0].position[1] += 1;
                        assert!(!guest.receive_map_summon(
                            &pvf,
                            map,
                            &remote,
                            &mut replica,
                            bad,
                            now
                        )?);
                        assert!(guest.receive_map_summon(
                            &pvf,
                            map,
                            &remote,
                            &mut replica,
                            p.clone(),
                            now
                        )?);
                        assert!(!guest.receive_map_summon(
                            &pvf,
                            map,
                            &remote,
                            &mut replica,
                            p,
                            now
                        )?);
                    }
                    DESTROY_OBJECT => {
                        assert!(guest.remove_monster_circle(
                            11,
                            DestroyObjectPacket::decode_body(&msg.body)?.0
                        ))
                    }
                    _ => continue,
                }
                seen.push(msg.opcode);
            }
            if seen.last() == Some(&DESTROY_OBJECT) {
                break;
            }
        }
        assert_eq!(
            seen,
            [
                SET_STATE,
                CREATE_PASSIVE_OBJECT,
                SUMMON_MONSTER,
                DESTROY_OBJECT
            ]
        );
        for b in [&host, &guest] {
            assert!(b.monster_circles().is_empty());
            assert_eq!(b.monsters.len(), 2);
            let expected = if index == 16 { 0.4 } else { 1. };
            assert!((b.monsters[1].motion_scale() - expected).abs() < 1e-6);
        }
    }
    Ok(())
}

/// 一次更新跨过召唤阵末帧时，先跑怪物更新也不会提前收走阵或漏发下一波。
#[test]
fn vilmark_generator_long_frame() -> Result<()> {
    let (pvf, room, mut battle, _) = map_fixture(5203, 52)?;
    battle.install_control(11, None, 0);
    let mut player = actor(&pvf, 11, [500, 180, 0])?;
    let mut world = ObjectWorld::default();
    world.install_map_control(Arc::from([]), false);
    world.create_stationary(
        ObjectDefinition::load(&pvf, 838)?.into(),
        [500, 180, 0],
        true,
        1,
        0,
        (MAP_OBJECT_NETWORK, Some(2)),
    )?;
    let map = &room.collision;
    for (wave, start) in [6001, 12002].into_iter().enumerate() {
        world.update_devices(&pvf, 0, &mut player.objects, start)?;
        assert!(!battle.update_map_summons(&pvf, map, &mut player, &mut world, start)?);
        assert_eq!(battle.monster_circles().len(), 1);
        let now = start + battle.monster_circles()[0].layers[1].1.clip.duration_ms() + 1;
        battle.resolve_act_summons(&pvf, map, &mut player, now)?;
        assert!(battle.update_map_summons(&pvf, map, &mut player, &mut world, now)?);
        battle.resolve_act_summons(&pvf, map, &mut player, now)?;
        assert!(battle.monster_circles().is_empty());
        assert_eq!(battle.monsters.len(), wave + 2);
    }
    Ok(())
}
