//! 普通攻击物件的召唤须保留 15h 的身份、16h 的实际选择与声明的次数。
use super::*;
use dnf_protocol::peer::{
    BehaviorPacket, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DO_BEHAVIOR, DestroyObjectPacket,
    ObjectMessage, ParticleMovement, PassiveObjectHeader, PassiveObjectPacket, SET_STATE,
    SUMMON_MONSTER, StationaryObjectPacket, SummonPacket,
};

/// 分别检查地面、延时、落地与移动中生成的怪物，观察席不重抽五选一，也不为重复包分配新身份。
#[test]
fn monster_object_live_summon() -> Result<()> {
    live_summon_frames(None, 0, 0, false)
}

/// 收包在本轮更新之前。观察席的运动尚未落地，16h 先于本帧普通 33h 到达，17h 紧随 16h。
#[test]
fn monster_object_live_summon_landing_before_update() -> Result<()> {
    for ticks in 1..=3 {
        live_summon_frames(Some(8581), ticks, 0, false)?;
    }
    Ok(())
}

/// ETC 1 的首个召唤帧和基础动作、双点时钟都应允许在观察席推进动画之前收包。
#[test]
fn monster_object_live_summon_frame_before_update() -> Result<()> {
    for object in [8562, 8623, 8595, 8125] {
        for ticks in 1..=3 {
            live_summon_frames(Some(object), ticks, 0, false)?;
        }
    }
    Ok(())
}

/// 同席 NUDP 仍按原序交付。15h 所在批次延后三帧，后续 33h、16h 和 17h 正常抵达。
#[test]
fn monster_object_live_summon_late_creation() -> Result<()> {
    for object in [8581, 8623, 8595, 8125] {
        live_summon_frames(Some(object), 0, 60, false)?;
    }
    Ok(())
}

/// 523287 在负高度先写 17h，4A8B4D 才执行同帧行为和 16h。观察席既可先更新也可先收包。
#[test]
fn monster_object_live_summon_removal_before_summon() -> Result<()> {
    for ticks in 0..=3 {
        live_summon_frames(Some(8581), ticks, 0, true)?;
    }
    Ok(())
}

/// 双席使用相同房间和更新周期，另让观察席先收本批指令，再补齐该帧的运动和动画。
fn live_summon_frames(
    only: Option<u16>,
    ticks: i32,
    creation_delay: i32,
    remove_first: bool,
) -> Result<()> {
    let (pvf, maps) = super::super::antberr_archive();
    for (map, row, level, slot, object, count, end) in [
        (6803, 1, 56, 2, 8623, 1, 3000),
        (9000, 3, 45, 9, 8125, 4, 10000),
        (16305, 3, 60, 1, 8581, 1, 4000),
        (16305, 3, 60, 2, 8595, 10, 5000),
        (16103, 4, 60, 0, 8562, 1, 8500),
    ] {
        if only.is_some_and(|n| n != object) {
            continue;
        }
        let (room, mut host, group) =
            super::super::placement_with_maps(pvf, maps, map, row, level)?;
        let (_, mut peer, _) = super::super::placement_with_maps(pvf, maps, map, row, level)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(pvf, 11, [x - 60, y, 0])?;
        let mut remote = actor(pvf, 22, [x - 90, y, 0])?;
        local.runtime.hit_enabled = false;
        remote.runtime.hit_enabled = false;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.right = false;
            m.control.target = Some(crate::action::Key::Character([0x111, 11]));
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        }
        let mut sources = BTreeMap::new();
        let mut arrived = Vec::new();
        let mut children = Vec::new();
        let mut landings = BTreeMap::new();
        let mut held = Vec::new();
        let mut release = None;
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut other = crate::particle_scene::ParticleScene::default();
        for now in (0..=end).step_by(20) {
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            for b in [&mut host, &mut peer] {
                let m = &mut b.monsters[0];
                m.next_think = i32::MAX;
                m.next_attack = i32::MAX;
                m.next_destination = i32::MAX;
                if object == 8562 && now == 4000 {
                    assert!(arrived.is_empty());
                    m.switch(State::Attack(m.data.attack_slot(1).unwrap()), now)?;
                }
            }
            host.update(&mut local, &room.collision, now, &[&remote])?;
            host.resolve_monster_summons(pvf, &room.collision, &mut local, &mut scene, now)?;
            if ticks == 0 {
                peer.update(&mut remote, &room.collision, now, &[&local])?;
                peer.resolve_monster_summons(pvf, &room.collision, &mut remote, &mut other, now)?;
                assert!(peer.summons.last_messages.is_empty());
            }
            let mut out = Vec::new();
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            if creation_delay > 0 {
                if release.is_none()
                    && out.iter().any(|msg| {
                        msg.opcode == CREATE_PASSIVE_OBJECT
                            && PassiveObjectHeader::decode(&msg.body)
                                .is_ok_and(|h| h.index == object)
                    })
                {
                    release = Some(now + creation_delay);
                }
                if let Some(at) = release
                    && now <= at
                {
                    held.append(&mut out);
                    if now == at {
                        out = std::mem::take(&mut held);
                    }
                }
            }
            if remove_first && out.iter().any(|msg| msg.opcode == SUMMON_MONSTER) {
                out.sort_by_key(|msg| match msg.opcode {
                    DESTROY_OBJECT => 0,
                    DO_BEHAVIOR => 1,
                    CREATE_PASSIVE_OBJECT => 2,
                    _ => 3,
                });
                if ticks == 3 {
                    // 故意在 17h 与后续 33h 间补一帧回收，不能要求原实体仍在活动表。
                    held = out.split_off(out.partition_point(|msg| msg.opcode == DESTROY_OBJECT));
                }
            } else if remove_first && !held.is_empty() {
                held.append(&mut out);
                out = std::mem::take(&mut held);
            }
            let receiving = out.iter().any(|msg| msg.opcode == SUMMON_MONSTER);
            if !remove_first && ticks > 0 && receiving {
                // 人工将当帧的 33h 排到 16h / 17h 之后。可靠的 15h、05h、16h、17h 保持原序。
                out.sort_by_key(|msg| msg.opcode == DO_BEHAVIOR);
            }
            let mut replay_creation = None;
            for msg in out {
                match msg.opcode {
                    SET_STATE => {
                        if let Some(packet) =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                            && sources.contains_key(&packet.identity())
                        {
                            assert!(
                                peer.receive_object(11, packet, &room.collision)?,
                                "05h {object} t={now}"
                            );
                        }
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        if object == 8581 && (remove_first || ticks == 0) && h.index == 8561 {
                            let child = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                            assert!(sources.contains_key(&child.owner.unwrap()));
                            let world = &mut peer.monsters[0].objects;
                            let mut bad = child.clone();
                            bad.parameter += 1;
                            assert_ne!(world.receive_registered_child(pvf, &bad, now)?, Some(true));
                            assert_eq!(
                                world.receive_registered_child(pvf, &child, now)?,
                                Some(true),
                                "15h 8561 t={now} ticks={ticks}"
                            );
                            bad = child.clone();
                            bad.identity[1] = u16::MAX - 1;
                            assert_ne!(world.receive_registered_child(pvf, &bad, now)?, Some(true));
                            children.push(child.identity);
                            continue;
                        }
                        if h.index != object {
                            continue;
                        }
                        let owner = h.owner.unwrap();
                        if ticks > 0 {
                            // 接收端遇到尚未登记的 17h，不能预先清掉稍后才登记的物件。
                            assert!(!peer.receive_object(
                                11,
                                ObjectMessage::Destroy(h.identity),
                                &room.collision
                            )?);
                        }
                        assert!(
                            peer.receive_summon_creation(11, owner, h.identity, &msg, now)?,
                            "15h {object} t={now}"
                        );
                        assert!(sources.insert(h.identity, now).is_none());
                        if ticks == 1 && object == 8581 && !remove_first {
                            // 先收可靠 15h 再推进本席的创建帧，不能因此重开同一条 CREATE 的次数。
                            let mut p = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                &msg.body,
                            )?;
                            p.identity[1] = u16::MAX - 3;
                            let mut replay = msg.clone();
                            replay.body = p.encode_particle()?;
                            replay_creation = Some((owner, p.identity, replay));
                        }
                    }
                    DO_BEHAVIOR => {
                        let p = BehaviorPacket::decode_body(&msg.body)?;
                        // 普通 33h 可以晚到或缺席。召唤必须以可靠 16h 中的实际抽取为准。
                        if sources.contains_key(&p.source) && (object != 8623 || creation_delay > 0)
                        {
                            if remove_first && receiving {
                                let mut bad = p.clone();
                                bad.targets[0][1] = u16::MAX - 1;
                                assert!(!peer.receive_monster_behavior(11, &bad, now)?);
                                assert!(!peer.receive_monster_behavior(22, &p, now)?);
                                assert!(peer.receive_monster_behavior(11, &p, now)?, "33h {p:?}");
                                assert!(!peer.receive_monster_behavior(11, &p, now)?);
                                continue;
                            }
                            assert_eq!(
                                peer.receive_monster_behavior(11, &p, now)?,
                                !(object == 8581 && ticks > 0 && receiving),
                                "33h {object} t={now} p={p:?}"
                            );
                        }
                    }
                    SUMMON_MONSTER => {
                        let p = SummonPacket::decode_body(&msg.body)?;
                        let Some(&start) = sources.get(&p.source) else {
                            continue;
                        };
                        let m = &p.monsters[0];
                        let mut crossing = None;
                        assert_eq!(p.team, 100);
                        match object {
                            8623 => {
                                assert!(matches!(m.index, 403 | 404 | 406 | 1000 | 1001));
                                assert_eq!((m.level, m.action), (55, 1));
                                assert_eq!(m.data, [0, 0, 0, 0, 50, 0, 0, 2]);
                            }
                            8125 => {
                                assert_eq!((m.index, m.level), (1012, 50));
                                assert_eq!(
                                    m.position,
                                    [[125, 354, 0], [434, 368, 0]][arrived.len() % 2]
                                );
                                assert!(
                                    now - start + creation_delay
                                        >= 3000 * (1 + arrived.len() as i32 / 2)
                                );
                            }
                            8581 => {
                                assert_eq!((m.index, m.level), (61136, 60));
                                if remove_first {
                                    assert!(peer.summons.last_sources.contains_key(&p.source));
                                    assert!(
                                        !peer.monsters[0]
                                            .objects
                                            .instances
                                            .iter()
                                            .any(|o| o.peer_id == Some(p.source) && !o.dead)
                                    );
                                } else if ticks > 0 {
                                    let position = peer.monsters[0]
                                        .objects
                                        .instances
                                        .iter()
                                        .find(|o| o.peer_id == Some(p.source))
                                        .unwrap()
                                        .position();
                                    assert!(position[2] > 0, "观察席先行落地 {position:?}");
                                    assert!(!peer.receive_summon(
                                        pvf,
                                        &room.collision,
                                        &local,
                                        p.clone(),
                                        now - 20
                                    )?);
                                    crossing = Some(position);
                                    landings.insert(p.source, p.clone());
                                }
                            }
                            8595 => assert_eq!((m.index, m.level), (60002, 60)),
                            8562 => {
                                assert!(matches!(m.index, 13 | 14 | 50071 | 15 | 12 | 5004));
                                assert_eq!((m.level, m.position[2], m.action), (60, 30, 1));
                                assert_eq!(m.data, [0, 0, 0, 0, 50, 0, 0, 2]);
                            }
                            _ => unreachable!(),
                        }
                        let mut bad = p.clone();
                        bad.monsters[0].level += 1;
                        assert!(!peer.receive_summon(pvf, &room.collision, &local, bad, now)?);
                        let mut bad = p.clone();
                        bad.monsters[0].position[2] += 1;
                        assert!(!peer.receive_summon(pvf, &room.collision, &local, bad, now)?);
                        let mut bad = p.clone();
                        bad.monsters[0].index = 1;
                        assert!(!peer.receive_summon(pvf, &room.collision, &local, bad, now)?);
                        if object == 8623 {
                            let mut bad = p.clone();
                            bad.monsters[0].data[4] += 1;
                            assert!(!peer.receive_summon(
                                pvf,
                                &room.collision,
                                &local,
                                bad,
                                now
                            )?);
                        }
                        if object == 8125 || object == 8623 {
                            assert!(!peer.receive_summon(
                                pvf,
                                &room.collision,
                                &local,
                                p.clone(),
                                start
                            )?);
                        }
                        assert!(
                            peer.receive_summon(pvf, &room.collision, &local, p.clone(), now)?,
                            "16h {object} t={now} ticks={ticks}, {p:?}"
                        );
                        assert!(!peer.receive_summon(
                            pvf,
                            &room.collision,
                            &local,
                            p.clone(),
                            now
                        )?);
                        let mut replay = p.clone();
                        replay.monsters[0].identity[1] = u16::MAX - 1;
                        assert!(!peer.receive_summon(pvf, &room.collision, &local, replay, now)?);
                        if let Some(position) = crossing {
                            assert_eq!(
                                peer.monsters[0]
                                    .objects
                                    .instances
                                    .iter()
                                    .find(|o| o.peer_id == Some(p.source))
                                    .unwrap()
                                    .position(),
                                position
                            );
                        }
                        arrived.push(m.identity);
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        if sources.contains_key(&id) {
                            assert!(
                                peer.receive_object_at(
                                    11,
                                    dnf_protocol::peer::ObjectMessage::Destroy(id),
                                    &room.collision,
                                    Some(now)
                                )?,
                                "17h {object} t={now}"
                            );
                            if remove_first {
                                assert!(!peer.receive_object_at(
                                    11,
                                    ObjectMessage::Destroy(id),
                                    &room.collision,
                                    Some(now)
                                )?);
                            } else if let Some(mut old) = landings.remove(&id) {
                                old.monsters[0].identity[1] = u16::MAX - 2;
                                assert!(!peer.receive_summon(
                                    pvf,
                                    &room.collision,
                                    &local,
                                    old,
                                    now
                                )?);
                                assert!(!peer.receive_object(
                                    11,
                                    ObjectMessage::Destroy(id),
                                    &room.collision
                                )?);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if ticks > 0
                && (now % (20 * ticks) == 0
                    || receiving
                    || remove_first && !held.is_empty()
                    || now == end)
            {
                peer.update(&mut remote, &room.collision, now, &[&local])?;
                peer.resolve_monster_summons(pvf, &room.collision, &mut remote, &mut other, now)?;
                assert!(peer.summons.last_messages.is_empty());
            }
            if let Some((owner, id, replay)) = replay_creation {
                assert!(
                    !peer.receive_summon_creation(11, owner, id, &replay, now)?,
                    "已收到的 15h 在观察席补帧后又被接收 t={now}"
                );
            }
        }
        assert_eq!(arrived.len(), count, "OBJ {object}，来源 {sources:?}");
        if object == 8581 && (remove_first || ticks == 0) {
            assert_eq!(children.len(), 1);
            for b in [&host, &peer] {
                assert!(b.monsters[0].objects.instances.iter().any(|o| !o.dead
                    && o.definition.index == 8561
                    && o.peer_id == Some(children[0])));
            }
        }
        assert!(landings.is_empty(), "8581 缺少 17h");
        assert_eq!(
            arrived.iter().copied().collect::<BTreeSet<_>>().len(),
            count
        );
        for b in [&host, &peer] {
            assert!(b.summons.active_deliveries.is_empty());
            assert!(
                sources
                    .keys()
                    .all(|id| !b.summons.last_sources.contains_key(id))
            );
            assert_eq!(
                b.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .any(|o| !o.dead && o.definition.index == u32::from(object)),
                object == 8125
            );
        }
    }
    Ok(())
}
