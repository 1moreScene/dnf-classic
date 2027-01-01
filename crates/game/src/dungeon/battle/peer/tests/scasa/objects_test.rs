//! 9310 领主技能创建的碰撞体，各自持有攻击框、命中历史和 15h 登记的身份。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{
    DESTROY_OBJECT, DestroyObjectPacket, HP_DAMAGE, HpDamagePacket, passive_network,
};

/// 将角色放在攻击物出现的位置，沿房间的真实物件判交与受体扣血入口核对 14h。
#[test]
fn scasa_passive_reports() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (slot, point, expected) in [
        (9, [811, 185, 0], 8142),
        (2, [311, 285, 0], 8148),
        (11, [630, 250, 0], 8147),
        (11, [311, 285, 0], 8700),
    ] {
        let (room, mut battle, _) = placement_with_maps(pvf, maps, 9310, 0, 60)?;
        battle.install_control(11, None, 0);
        let mut local = defender(pvf, &room, 11, point, false)?;
        let m = &mut battle.monsters[0];
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let root = m.identity();
        let mut found = false;
        for now in (0..=1650).step_by(10) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            for report in local.runtime.damage.reports.drain(..) {
                let Some(o) =
                    m.objects.instances.iter().find(|o| {
                        o.peer_id == Some(report.attacker) && o.definition.index == expected
                    })
                else {
                    continue;
                };
                assert_eq!(report.target, [0x111, 11]);
                let wire = transfer(0, vec![report.message()])?;
                assert_eq!((wire[0].kind, wire[0].opcode), (2, HP_DAMAGE));
                assert_eq!(HpDamagePacket::decode_body(&wire[0].body)?, report);
                assert!(report.damage > 0 && report.applied > 0);
                assert_eq!(report.additional, 0);
                assert_ne!(report.attacker, root);
                assert!(battle.equipment_hits.iter().any(|(event, ctx)| {
                    matches!(event, EquipmentEvent::Hit) && ctx.target == Some(report.attacker)
                }));
                assert!(!o.attack_boxes().is_empty());
                assert!(!local.runtime.damage.last_hit.recent_other(now, root));
                assert!(
                    local
                        .runtime
                        .damage
                        .last_hit
                        .recent_other(now, report.attacker)
                );
                found = true;
            }
            if found {
                break;
            }
        }
        assert!(found, "未收到物件 {expected} 的有效伤害");
    }
    Ok(())
}

/// 故意将吼叫与已生成的风暴叠在一起。只有风暴碰到角色时，本体仍应走未命中分支。
#[test]
fn scasa_storm_during_shout() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (room, mut battle, _) = placement_with_maps(pvf, maps, 9310, 0, 60)?;
    battle.install_control(11, None, 0);
    let mut local = defender(pvf, &room, 11, [811, 185, 0], false)?;
    battle.monsters[0].switch(State::Attack(9), 0)?;
    let mut storm = None;
    let mut hits = 0;
    let mut next = None;
    for now in (0..=2600).step_by(10) {
        local.runtime.resources.now_ms = now;
        local.runtime.hit_enabled = storm.is_some();
        battle.update(&mut local, &room.collision, now, &[])?;
        let m = &mut battle.monsters[0];
        match m.state {
            State::Attack(9) => {
                if let Some(o) = m
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 8142)
                {
                    storm = o.peer_id;
                    m.switch(State::Attack(6), now)?;
                }
            }
            State::Attack(6) => {
                assert!(m.act_movement.as_ref().unwrap().successes.is_empty());
                hits += local
                    .runtime
                    .damage
                    .reports
                    .iter()
                    .filter(|p| Some(p.attacker) == storm)
                    .count();
            }
            State::Attack(i) => {
                next = Some(m.data.skills[i].index);
                break;
            }
            _ => {}
        }
        local.runtime.damage.reports.clear();
    }
    assert!(hits > 0);
    assert_eq!(next, Some(8));
    Ok(())
}

/// 8148 由主动画第三帧开始判交，单独留场满六秒切换破碎动作，破碎帧号 5 注销。
#[test]
fn scasa_ice_timeout() -> Result<()> {
    let (pvf, _) = antberr_archive();
    let mut world = ObjectWorld::default();
    let definition = Arc::new(ObjectDefinition::load(pvf, 8148)?);
    world.create_stationary(
        definition,
        [311, 285, 0],
        true,
        0,
        0,
        (passive_network(0), Some(9)),
    )?;
    for age in [0, 49, 50, 99, 100, 5999, 6000, 6001, 6269, 6270] {
        world.advance(age, [11, 285, 0], true)?;
        if age == 6270 {
            assert!(world.instances.is_empty());
            continue;
        }
        let o = &world.instances[0];
        assert_eq!(
            !o.attack_boxes().is_empty(),
            (100..6000).contains(&age),
            "{age}"
        );
        assert_eq!(o.animation_path().ends_with("broken.ani"), age >= 6000);
        if age != 6000 {
            assert_eq!(o.attached.len(), if age > 6000 { 2 } else { 1 }, "{age}");
        }
    }
    Ok(())
}

/// 风暴的 DIRECT DO BEHAVIOR 和各次 ATTACKRECT RESET 都由物件控制端发 33h。
#[test]
fn scasa_storm_reset() -> Result<()> {
    let (pvf, _) = antberr_archive();
    let definition = Arc::new(ObjectDefinition::load(pvf, 8142)?);
    let (mut host, mut peer) = (ObjectWorld::default(), ObjectWorld::default());
    let id = [passive_network(0), 9];
    for (world, remote) in [(&mut host, false), (&mut peer, true)] {
        world.install_scene([0x111, 11], remote, Arc::from([]));
        world.create_stationary(
            definition.clone(),
            [811, 185, 0],
            true,
            0,
            0,
            (id[0], Some(id[1])),
        )?;
    }
    let mut resets = Vec::new();
    let mut direct = 0;
    let mut removed = 0;
    for age in (0..=10000).step_by(20) {
        for world in [&mut host, &mut peer] {
            // create_stationary 建立实例时已执行本地第 0 帧。后续逐帧放入上一击的历史。
            if age > 0 {
                world.instances[0].history.objects.insert(11);
            }
            world.advance(age, [11, 285, 0], true)?;
        }
        for msg in transfer(0, host.take_messages())? {
            if msg.opcode == DESTROY_OBJECT {
                assert_eq!(age, 10000);
                assert_eq!(DestroyObjectPacket::decode_body(&msg.body)?.0, id);
                peer.receive_destroy(id)?;
                removed += 1;
            } else if msg.opcode == DO_BEHAVIOR {
                let p = BehaviorPacket::decode_body(&msg.body)?;
                assert_eq!((msg.kind, p.source), (1, id));
                if p.behavior == 3 {
                    assert_eq!((age, p.trigger), (0, 0));
                    direct += 1;
                } else if p.behavior == 1 {
                    resets.push(age);
                }
                peer.receive_behavior(&p, age)?;
            }
        }
        assert!(peer.take_messages().is_empty());
        if age < 10000 {
            for world in [&host, &peer] {
                assert_eq!(
                    world.instances[0].history.objects.is_empty(),
                    resets.last() == Some(&age),
                    "{age}"
                );
            }
        }
    }
    assert_eq!(&resets[..8], &[0, 40, 120, 200, 280, 360, 440, 480]);
    assert_eq!((direct, removed), (1, 1));
    assert!(host.instances.is_empty());
    peer.advance(10001, [11, 285, 0], true)?;
    assert!(peer.instances.is_empty());
    Ok(())
}
