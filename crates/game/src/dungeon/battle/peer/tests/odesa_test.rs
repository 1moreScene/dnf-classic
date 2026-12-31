//! 热血八番街的原图实例，怪物出手与弹体后续行为分别验证。
use super::*;
#[path = "odesa/rocket_ai_test.rs"]
mod rocket_ai;
#[path = "odesa/street_ai_test.rs"]
mod street_ai;

/// 整组测试只解析一次地图目录。每个回放独立创建房间、怪物和攻击状态。
fn odesa(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = super::fortress_ai::archive();
    let (room, battle, group) = placement_with_maps(pvf, maps, map, row, level)?;
    Ok((pvf, room, battle, group))
}

/// 选择控制席的当前目标，保持其可见但不因受击提前中断脚本。
fn prepare(p: &mut PlayerCharacter, m: &mut Monster, slot: usize, right: bool) -> Result<()> {
    let pos = p.runtime.position();
    let target = super::candidate_test::character(11, 0, pos);
    p.runtime.hit_enabled = false;
    p.objects.install_scene(
        p.runtime.network_identity.unwrap(),
        false,
        Arc::from([target]),
    );
    m.set_master(Some(11), 0);
    m.control.target = Some(target.key);
    m.right = right;
    m.switch(
        State::Attack(m.data.attack_slot(slot).context("缺少原招式")?),
        0,
    )
}

/// 火箭炮塔、碉堡和火箭侠从原动作出手，至独立弹体产生最终攻击框和回收。
#[test]
fn odesa_object_chains() -> Result<()> {
    for (map, row, level, slot, chain) in [
        // 同一随机序列的 Y 偏移 -45。原行 0 落在 OdesaNarrow 的禁行格，行 4 落在扩展通行格。
        (11113, 0, 55, 0, &[8171, 48012, 8174][..]),
        (11113, 4, 55, 0, &[8171, 48012, 8174, 8030]),
        (11122, 3, 55, 0, &[8031, 8048]),
        (11123, 3, 58, 11, &[8171, 48012, 8174, 8030]),
    ] {
        let (pvf, room, mut b, _) = odesa(map, row, level)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        let right = x < room.collision.columns() as i32 * 8;
        let mut p = actor(pvf, 11, [x + if right { 90 } else { -90 }, y, 0])?;
        prepare(&mut p, m, slot, right)?;
        let mut seen = BTreeMap::new();
        let mut hit = false;
        let mut scene = crate::particle_scene::ParticleScene::default();
        for now in (0..=6000).step_by(20) {
            p.runtime.resources.now_ms = now;
            b.update(&mut p, &room.collision, now, &[])?;
            b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            let m = &mut b.monsters[0];
            p.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            for o in &m.objects.instances {
                seen.entry(o.id)
                    .or_insert((o.definition.index, o.position(), now));
                if Some(&o.definition.index) == chain.last() {
                    assert!(o.attack.is_some() && o.inherited_attack.is_some());
                    if o.definition.index == 8030 {
                        assert_eq!(o.team, Some(50));
                    }
                    hit |= o
                        .animation
                        .as_ref()
                        .and_then(|a| a.current_frame())
                        .is_some_and(|f| !f.attack_boxes.is_empty());
                }
            }
            b.finish_solo_frame()?;
        }
        for &index in chain {
            let n = seen.values().filter(|(v, _, _)| *v == index).count();
            assert!(
                n >= if slot == 11 { 8 } else { 1 },
                "map={map} index={index} {seen:?} outputs={:?}",
                b.monsters[0].objects.outputs
            );
        }
        if chain.last() == Some(&8174) {
            let (_, [x, y, _], _) = seen.values().find(|r| r.0 == 8174).unwrap();
            assert_eq!(
                room.collision.pass_type(*x as usize / 16, *y as usize / 12),
                2
            );
            assert!(seen.values().all(|r| r.0 != 8030));
        } else {
            assert!(hit, "map={map} {seen:?}");
        }
    }
    Ok(())
}

/// 控制席发送预警后，火箭本体先于落弹消失。观察席只在 15 到达时产生落弹和爆炸。
#[test]
fn odesa_rocket_peer() -> Result<()> {
    let (pvf, room, mut host, group) = odesa(11113, 4, 55)?;
    let (_, _, mut peer, _) = odesa(11113, 4, 55)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let right = x < room.collision.columns() as i32 * 8;
    let pos = [x + if right { 90 } else { -90 }, y, 0];
    let mut local = actor(pvf, 11, pos)?;
    let mut remote = actor(pvf, 22, pos)?;
    prepare(&mut local, &mut host.monsters[0], 0, right)?;
    prepare(&mut remote, &mut peer.monsters[0], 0, right)?;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut observed = vec![];
    for now in (0..=5000).step_by(20) {
        local.runtime.resources.now_ms = now;
        remote.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        host.resolve_monster_summons(pvf, &room.collision, &mut local, &mut scene, now)?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0, 0], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    assert!(
                        peer.receive_monster_behavior(11, &p, now)?,
                        "t={now} {p:?} seen={observed:?}"
                    );
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    assert!(
                        peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?,
                        "t={now} 17 {id:?}"
                    );
                }
                CREATE_PASSIVE_OBJECT => {
                    let header = PassiveObjectHeader::decode(&msg.body)?;
                    if let Ok(child) = WarningChild::decode(&msg.body) {
                        let owner = header.owner.unwrap();
                        assert!(peer.monsters[0].objects.has_warning_owner(owner));
                        assert!(!peer.has_object(owner));
                        assert!(peer.receive_monster_warning_child(11, &child, now)?);
                        assert!(!peer.receive_monster_warning_child(11, &child, now)?);
                    } else if let Ok(mut p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                        assert!(!peer.receive_monster_act_warning(pvf, 22, &p, now)?);
                        p.position[0] += 1;
                        assert!(!peer.receive_monster_act_warning(pvf, 11, &p, now)?);
                        p.position[0] -= 1;
                        assert!(
                            peer.receive_monster_act_warning(pvf, 11, &p, now)?,
                            "t={now} {p:?}"
                        );
                        assert!(!peer.receive_monster_act_warning(pvf, 11, &p, now)?);
                    } else if let Ok(p) =
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
                    {
                        assert!(
                            peer.receive_monster_moving_child(pvf, 11, &p, now)?,
                            "t={now} {p:?}"
                        );
                        assert!(!peer.receive_monster_moving_child(pvf, 11, &p, now)?);
                    } else {
                        assert!(peer.receive_monster_creation(
                            11,
                            header.owner.unwrap(),
                            header.identity,
                            &msg,
                            now,
                            &remote.objects
                        )?);
                    }
                    observed.push(header.index);
                    let o = peer.monsters[0]
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.local_identity() == header.identity)
                        .context("缺少观察席物件")?;
                    assert!(!o.isMyControlObject());
                    if header.index == 8030 {
                        assert_eq!(o.team, Some(50));
                        assert!(o.attack.is_some() && o.inherited_attack.is_some());
                        assert_eq!(observed, [8171, 48012, 8174, 8030]);
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }
    anyhow::bail!("未收到落弹爆炸 {observed:?}")
}

/// 从原房间模板进入普通攻击树，保留攻击等待期、距离和生命值阶段判断。
#[test]
fn odesa_decisions() -> Result<()> {
    for (map, row, index, choices) in [
        (11103, 0, 61300, &[(100, 30, 0, 0)][..]),
        (11103, 2, 61301, &[(100, 140, 0, 1)]),
        (11103, 5, 56303, &[(100, 300, 0, 4), (100, 8, 0, 1)]),
        (11107, 0, 61303, &[(100, 120, 0, 0)]),
        (11113, 0, 61306, &[(100, 140, 0, 0)]),
        (11118, 4, 56301, &[(100, 150, -30, 4), (100, 150, 30, 5)]),
        (11122, 3, 61305, &[(100, 140, 0, 0)]),
        (
            11123,
            3,
            61708,
            &[
                (100, 100, 0, 12),
                (100, 300, 0, 9),
                (60, 180, 0, 13),
                (60, 310, 0, 11),
                (30, 300, 0, 10),
            ],
        ),
    ] {
        let (_, _, mut b, _) = odesa(map, row, 55)?;
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, index);
        let [x, y, _] = m.position();
        m.right = true;
        for (i, &(hp, dx, dy, expected)) in choices.iter().enumerate() {
            m.hp = m.max_hp() * hp / 100;
            let now = (i as i32 + 1) * 5000;
            let actual = m
                .decide_attack([x + dx, y + dy, 0], 0, now, || 0, |_, _| 0)
                .map(|n| m.data.skills[n].index);
            assert_eq!(actual, Some(expected), "MOB {index} hp={hp} x={dx} y={dy}");
        }
    }
    Ok(())
}

/// 8172 与同构的 30423 各自使用原表速度。撤销时只有控制席创建，观察席只回放一次。
#[test]
fn odesa_drop_bomb() -> Result<()> {
    use crate::action::Command;
    use crate::passive_object::ObjectDefinition;
    for (index, child, acceleration) in [(8172, 8175, -1700.), (30423, 30424, -1500.)] {
        let (pvf, room, mut host, group) = odesa(11123, 3, 58)?;
        let (_, _, mut peer, _) = odesa(11123, 3, 58)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        for b in [&mut host, &mut peer] {
            b.monsters[0].set_master(Some(11), 0);
        }
        let owner = host.monsters[0].identity();
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(pvf, 11, [x - 90, y, 0])?;
        let mut remote = actor(pvf, 22, [x - 100, y, 0])?;
        let def = Arc::new(ObjectDefinition::load(pvf, index)?);
        let id = host.monsters[0].publish_stationary(
            &mut local,
            &mut host.summons,
            0,
            true,
            0,
            owner,
            def.clone(),
            [x, y, 400],
            false.into(),
            0,
            false,
        )?;
        let msg = host.summons.created.pop().context("未发出投弹")?;
        let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
        peer.monsters[0].install_stationary(&packet, def, 0)?;
        let mut exploded = false;
        for now in (0..=1100).step_by(20) {
            local.runtime.resources.now_ms = now;
            remote.runtime.resources.now_ms = now;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            peer.update(&mut remote, &room.collision, now, &[&local])?;
            if now == 100 {
                let o = host.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.id == id)
                    .context("未落地前投弹消失")?;
                assert!((o.motion.velocity[2] - (-100. + acceleration * 0.1)).abs() < 0.01);
            }
            for msg in std::mem::take(&mut host.summons.created) {
                let mut p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(p.index, child);
                assert_eq!(p.owner, Some(owner));
                assert_eq!(p.parameter, 0);
                let source = peer.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == packet.identity)
                    .context("未回放投弹")?;
                assert_eq!(p.position.map(i32::from), [x, y, source.position()[2] + 20]);
                p.position[2] += 1;
                assert!(!peer.receive_native_child(pvf, 11, &p, now)?);
                p.position[2] -= 1;
                assert!(peer.receive_native_child(pvf, 11, &p, now)?);
                assert!(!peer.receive_native_child(pvf, 11, &p, now)?);
                assert!(peer.receive_object(
                    11,
                    ObjectMessage::Destroy(packet.identity),
                    &room.collision
                )?);
                let o = peer.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.local_identity() == p.identity)
                    .unwrap();
                assert!(o.attack.is_some() && o.inherited_attack.is_some());
                assert!(!exploded);
                exploded = true;
            }
        }
        assert!(exploded);
        for m in [&mut host.monsters[0], &mut peer.monsters[0]] {
            let commands = &m.objects.outputs;
            assert_eq!(
                commands
                    .iter()
                    .filter(|c| matches!(&c.3,Command::Sound(s) if s=="BOMB_DROP"))
                    .count(),
                1
            );
            assert_eq!(
                commands
                    .iter()
                    .filter(|c| matches!(c.3, Command::Shake([5, 400])))
                    .count(),
                1
            );
            assert!(
                commands
                    .iter()
                    .any(|c| matches!(&c.3, Command::Particle(_, [0, 0, 40])))
            );
            local.particles.advance_monster_particles(
                pvf,
                &mut m.objects,
                &mut m.object_particles,
                1100,
            )?;
        }
    }
    Ok(())
}

/// 西切夫的施法记录进入范围时的 MP，恢复不触发，掉到基准以下才发出火花。
#[test]
fn odesa_mirror() -> Result<()> {
    let (pvf, room, mut battle, _) = odesa(11103, 5, 55)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut local = actor(pvf, 11, [x + 60, y, 0])?;
    prepare(&mut local, m, 4, true)?;
    let mut start = None;
    for now in (0..=3500).step_by(20) {
        let elapsed = now - start.unwrap_or(now);
        local.runtime.resources.now_ms = now;
        local.usage.mp.value = if elapsed >= 100 {
            80
        } else if elapsed >= 60 {
            120
        } else {
            100
        };
        battle.update(&mut local, &room.collision, now, &[])?;
        for o in &battle.monsters[0].objects.instances {
            if o.definition.index == 30401 {
                start.get_or_insert(now);
                assert_eq!(o.position(), [x + 50, y, 60]);
            }
            if o.definition.index == 30391 {
                assert_eq!(elapsed, 100);
                assert_eq!(o.attack.as_ref().unwrap().damage, 80.);
                return Ok(());
            }
        }
    }
    anyhow::bail!("观察者未记录 MP 消耗")
}

/// 同房的护卫收到号令，保留目标、命令值和失效时间，并使用命令分支决策。
#[test]
fn odesa_order() -> Result<()> {
    let (pvf, room, mut battle, _) = odesa(11103, 5, 55)?;
    let (_, _, mut guard, _) = odesa(11103, 0, 55)?;
    guard.monsters[0].info.monster_unique_id += 1;
    battle.monsters.append(&mut guard.monsters);
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let pos = m.position();
    let mut p = actor(pvf, 11, pos)?;
    prepare(&mut p, m, 2, true)?;
    for now in (0..=3000).step_by(20) {
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        let guard = &mut battle.monsters[1];
        if let Some(order) = &guard.order {
            assert_eq!(order.command, 1);
            guard.switch(State::Waiting, now)?;
            let slot = guard.decide_attack(pos, 0, now + 3000, || 0, |_, _| 0);
            assert_eq!(slot, guard.data.attack_slot(1));
            assert_eq!(guard.command_focus(now + 4999), Some([0x111, 11]));
            assert_eq!(guard.command_focus(now + 5000), None);
            return Ok(());
        }
    }
    anyhow::bail!("护卫未收到西切夫的号令")
}

/// 原受击脚本各自决定切换时机，验证四份动作的替换以及火箭侠半血以下的事件霸体。
#[test]
fn odesa_break_and_armor() -> Result<()> {
    for (room, row, threshold) in [(11122, 3, 50), (11113, 0, 33)] {
        let (pvf, room, mut b, _) = odesa(room, row, 55)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        let mut local = actor(pvf, 11, m.position())?;
        local.runtime.hit_enabled = false;
        m.hp = m.max_hp() * (threshold - 1) / 100;
        m.switch(State::Knockback(0), 0)?;
        for now in (0..=600).step_by(20) {
            local.runtime.resources.now_ms = now;
            b.update(&mut local, &room.collision, now, &[])?;
            if b.monsters[0].action_files.len() == 4 {
                break;
            }
        }
        assert_eq!(b.monsters[0].action_files.len(), 4, "HP {threshold}%");
    }
    let (_, _, mut b, _) = odesa(11123, 3, 58)?;
    let m = &mut b.monsters[0];
    m.advance_script_armor(0, true)?;
    assert!(!m.script_protects(true));
    m.hp = m.max_hp() * 49 / 100;
    m.advance_script_armor(20, true)?;
    assert!(m.script_protects(true));
    m.advance_script_armor(100021, true)?;
    assert!(!m.script_protects(true));
    Ok(())
}
