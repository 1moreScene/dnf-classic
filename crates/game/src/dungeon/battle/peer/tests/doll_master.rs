//! 人偶玄关原始放置行与控制状态。
use super::*;
use crate::action::Key;

/// 五种控偶师真实施法动画进入帧 6。检查地面对象、弹道和各自的召唤。
#[test]
fn doll_master_release() -> Result<()> {
    for (map, row, id, golem, bubble) in [
        (1807, 0, 37, 31, 48010),
        (1811, 0, 38, 32, 0),
        (1806, 0, 39, 33, 48014),
        (1806, 2, 40, 35, 48010),
        (1802, 6, 50006, 34, 0),
    ] {
        let (pvf, room, mut host, _) = placement_fixture(map, row, 19)?;
        host.install_control(11, None, 0);
        assert_eq!(host.monsters[0].info.monster_index, id);
        let [x, y, _] = host.monsters[0].position();
        let mut local = actor(&pvf, 11, [x + 50, y, 0])?;
        local.runtime.hit_enabled = false;
        let m = &mut host.monsters[0];
        let sight = m.sight.context("missing doll master sight")?;
        m.control.target = Some(Key::Character([0x111, 11]));
        for (distance, expected) in [
            (sight / 10, None),
            (
                sight / 3,
                match id {
                    37 | 40 => Some(4),
                    39 => Some(5),
                    50006 => Some(1),
                    _ => None,
                },
            ),
            (sight * 3 / 4, Some(1)),
        ] {
            let changed = m.choose_doll_cast([x + distance, y, 0], Some(&local), 0, || 0)?;
            assert_eq!(
                changed.then(|| m.doll_master.as_ref().unwrap().cast),
                expected,
                "{id} distance={distance}"
            );
            m.switch(State::Waiting, 0)?;
        }
        let mut scene = death::DeathScene::load(&pvf)?;
        let mut now = 0;
        for mode in [1, 2, 3, 4, 5, 0] {
            let m = &mut host.monsters[0];
            if !m.permits_doll_cast(mode) {
                continue;
            }
            m.control.target = Some(Key::Character([0x111, 11]));
            m.start_doll_cast(mode, now)?;
            assert_eq!(m.state_packet().state, 17);
            assert_eq!(m.attack_armor().is_some(), mode == 0);
            assert_eq!(m.attached.len(), if mode >= 4 { 1 } else { 2 });
            let expected = match mode {
                1 if id == 50006 => 30025,
                1 => 30069,
                4 | 5 => bubble,
                _ => 0,
            };
            let mut observed = false;
            for _ in 0..70 {
                now += 16;
                host.update(&mut local, &room.collision, now, &[])?;
                host.resolve_monster_summons(
                    &pvf,
                    &room.collision,
                    &mut local,
                    &mut scene.scene,
                    now,
                )?;
                let m = &host.monsters[0];
                if m.doll_master.as_ref().unwrap().used && !observed {
                    assert_eq!(m.animation.frame, Some(6));
                    if expected != 0 {
                        let rows = m
                            .objects
                            .instances
                            .iter()
                            .filter(|o| o.definition.index == expected)
                            .collect::<Vec<_>>();
                        assert_eq!(rows.len(), 1, "{id} {mode}");
                        if mode >= 4 {
                            let slot = &rows[0].attack.as_ref().unwrap().active_status[0];
                            assert_eq!(
                                (slot.status, slot.level, slot.duration, slot.probability),
                                if id == 39 {
                                    (5, 19, 5000, 5.)
                                } else {
                                    (7, 19, 3000, 20.)
                                }
                            );
                        }
                    }
                    observed = true;
                }
            }
            assert!(observed, "{id} {mode} {:?}", host.monsters[0].state);
            if mode == 0 {
                assert_eq!(host.monsters.len(), 2);
                assert_eq!(host.monsters[1].info.monster_index, golem);
            }
        }
    }
    Ok(())
}

/// 多格里严格低于三个阈值各发动一次，持续期间检查扣血下界和多目标图层。
#[test]
fn doll_master_control() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let (pvf, room, mut host, group) = placement_fixture(1806, 2, 23)?;
    host.install_control(11, Some(group), 0);
    let mut local = PlayerCharacter::load_job(&pvf, 0, [320., 232., 0.], 0, 0, 60, 0)?;
    local.runtime.network_identity = Some([0x111, 11]);
    let other = actor(&pvf, 22, [345, 220, 0])?;
    local.runtime.hit_enabled = false;
    let mut now = 0;
    for (threshold, period, first) in [(70, 5000, true), (40, 4000, false), (20, 3000, false)] {
        let m = &mut host.monsters[0];
        m.hp = m.max_hp() * threshold / 100;
        host.update(&mut local, &room.collision, now, &[&other])?;
        assert!(!host.monsters[0].dogri_controlling());
        host.monsters[0].hp -= 1;
        now += 16;
        host.update(&mut local, &room.collision, now, &[&other])?;
        assert!(host.monsters[0].dogri_controlling());
        assert_eq!(
            host.monsters[0].dogri_layers().count(),
            if first { 6 } else { 4 }
        );
        assert_eq!(
            local.runtime.has_active_status(ActiveStatus::Confuse),
            first
        );
        local.runtime.hp.value = 65;
        for elapsed in (20..=12000).step_by(20) {
            now += 20;
            local.runtime.resources.now_ms = now;
            local.runtime.update_active_statuses()?;
            host.update(&mut local, &room.collision, now, &[&other])?;
            if elapsed <= 1000 {
                assert_eq!(local.runtime.hp.value, 35);
            }
            if elapsed < 12000 {
                let active = first ^ ((elapsed / period) % 2 == 1);
                assert_eq!(
                    host.monsters[0].dogri_layers().count(),
                    if active { 6 } else { 4 }
                );
                assert_eq!(
                    local.runtime.has_active_status(ActiveStatus::Confuse),
                    active,
                    "{threshold} {elapsed}"
                );
            }
        }
        assert_eq!(local.runtime.hp.value, 5);
        assert!(!local.runtime.has_active_status(ActiveStatus::Confuse));
        assert!(!host.monsters[0].dogri_controlling());
        assert_eq!(host.monsters[0].dogri_layers().count(), 0);
    }
    Ok(())
}

/// 只降低血量，不直接指定招式。两端都从实际 16h 登记召唤，再应用一次 1Dh 强化。
#[test]
fn doll_master_golem() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(1811, 0, 19)?;
    let (_, _, mut peer, _) = placement_fixture(1811, 0, 19)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x - 110, y, 0])?;
    let mut remote = actor(&pvf, 22, [x - 100, y, 0])?;
    let mut scene = death::DeathScene::load(&pvf)?;
    host.monsters[0].hp = host.monsters[0].max_hp() / 4;
    let mut now = 0;
    let mut sent = false;
    while now < 10000 {
        now += 16;
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let m = &host.monsters[0];
        if m.state == State::Custom(0) && !sent {
            let packet = m.state_packet();
            assert_eq!(packet.arguments, [0]);
            peer.monsters[0].right = m.right;
            assert!(peer.receive_object(11, ObjectMessage::State(packet), map)?);
            sent = true;
        }
        host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
        if host.monsters.len() == 2 {
            break;
        }
    }
    assert!(sent);
    assert_eq!(host.monsters.len(), 2);
    let packet = host
        .summons
        .created
        .iter()
        .find_map(|m| dnf_protocol::peer::SummonPacket::decode_body(&m.body).ok())
        .context("missing 16h")?;
    assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), now)?);
    assert!(!peer.receive_summon(&pvf, map, &local, packet, now)?);
    let old = host.monsters[1].attack_values().attack_bonus_percent;
    now = now.max(5001);
    host.monsters[1].set_master(Some(11), now);
    let golem = host.monsters[1].identity();
    let m = &mut host.monsters[0];
    m.doll_master.as_mut().unwrap().linked = Some(golem);
    m.control.recent_attacker = Some(Key::Character([0x111, 11]));
    m.finish_alert(now, || 99)?;
    host.dispatch_alerts(&mut local, &[&remote], now)?;
    assert!(host.summons.created.iter().any(|msg| {
        msg.opcode == dnf_protocol::peer::MONSTER_MESSAGE
            && dnf_protocol::peer::MonsterMessagePacket::decode_body(&msg.body)
                .is_ok_and(|p| p.command == 11 && p.object == golem && p.arguments == [0x111, 11])
    }));
    let m = &mut host.monsters[0];
    m.start_doll_cast(2, now)?;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    for _ in 0..50 {
        now += 16;
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        if host.monsters[0].doll_master.as_ref().unwrap().used {
            break;
        }
    }
    let msg = host
        .summons
        .created
        .iter()
        .filter(|m| m.opcode == dnf_protocol::peer::MONSTER_MESSAGE)
        .find_map(|m| {
            dnf_protocol::peer::MonsterMessagePacket::decode_body(&m.body)
                .ok()
                .filter(|p| p.command == 2)
        })
        .context("missing 1Dh")?;
    assert_eq!(&msg.arguments[..3], &[1, 50, 5000]);
    assert!(peer.receive_monster_message(11, &msg, map, &mut remote, now)?);
    assert!(!peer.receive_monster_message(11, &msg, map, &mut remote, now)?);
    for battle in [&mut host, &mut peer] {
        let g = &mut battle.monsters[1];
        assert_eq!(g.attack_values().attack_bonus_percent, old.map(|v| v + 50.));
        g.advance_equipment(now + 5000, true)?;
        assert_eq!(g.attack_values().attack_bonus_percent, old);
    }
    Ok(())
}

/// 同一多格里在两个席位分别处理 05、15 和受击反击，核对伪造、重放和打断。
#[test]
fn doll_master_peer() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
    };
    let (pvf, room, mut host, group) = placement_fixture(1806, 2, 19)?;
    let (_, _, mut peer, _) = placement_fixture(1806, 2, 19)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x - 110, y, 0])?;
    let mut remote = actor(&pvf, 22, [x - 100, y, 0])?;
    for a in [&mut local, &mut remote] {
        a.runtime.hit_enabled = false;
    }
    let mut now = 0;
    for mode in [4, 1] {
        host.summons.created.clear();
        let m = &mut host.monsters[0];
        m.control.target = Some(Key::Character([0x111, 11]));
        m.start_doll_cast(mode, now)?;
        let mut bad = m.state_packet();
        bad.arguments[0] = 5;
        assert!(!peer.receive_object(11, ObjectMessage::State(bad), map)?);
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        for _ in 0..60 {
            now += 16;
            host.update(&mut local, map, now, &[&remote])?;
            peer.update(&mut remote, map, now, &[&local])?;
            if host.monsters[0].doll_master.as_ref().unwrap().used {
                break;
            }
        }
        let msg = host
            .summons
            .created
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("missing 15h")?;
        if mode == 4 {
            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
            let mut bad = p.clone();
            bad.motion.first[0][0] += 1;
            assert!(!peer.receive_native_throw(11, &bad, map, now)?);
            assert!(peer.receive_native_throw(11, &p, map, now)?);
            assert!(!peer.receive_native_throw(11, &p, map, now)?);
            for battle in [&mut host, &mut peer] {
                let o = battle.monsters[0].objects.instances.last_mut().unwrap();
                let slot = &o.attack.as_ref().unwrap().active_status[0];
                assert_eq!(
                    (slot.status, slot.level, slot.duration),
                    (ActiveStatus::Stone as i32, 19, 3000)
                );
                o.hit(now)?;
            }
        } else {
            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert!(peer.receive_laser(11, &p, map, now)?);
            assert!(!peer.receive_laser(11, &p, map, now)?);
        }
    }
    host.monsters[0].info.monster_type = 3;
    host.monsters[0].begin_alert(|| 0);
    host.monsters[0].hp = host.monsters[0].max_hp() / 2;
    now += 16;
    host.update(&mut local, map, now, &[&remote])?;
    let m = &host.monsters[0];
    assert!(m.dogri_controlling());
    assert!(
        m.objects
            .instances
            .iter()
            .any(|o| o.definition.index == 48013)
    );
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    let field = host
        .summons
        .created
        .iter()
        .filter_map(|m| StationaryObjectPacket::<0>::decode_body(&m.body).ok())
        .find(|p| p.index == 48013)
        .context("missing force field")?;
    assert!(peer.receive_laser(11, &field, map, now)?);
    for elapsed in 0..249 {
        now += 20;
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        if elapsed == 1 {
            for battle in [&host, &peer] {
                let effects = &battle.monsters[0].objects.effects;
                assert_eq!(
                    effects
                        .iter()
                        .filter(|e| e.path.contains("/forcefield/"))
                        .count(),
                    4
                );
            }
        }
    }
    for a in [&local, &remote] {
        assert!(a.runtime.has_active_status(ActiveStatus::Confuse));
    }
    let m = &mut host.monsters[0];
    assert!(m.script_protects(false));
    m.damage_script_armor(m.max_hp());
    now += 20;
    host.update(&mut local, map, now, &[&remote])?;
    let m = &host.monsters[0];
    assert!(!m.dogri_controlling());
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    peer.update(&mut remote, map, now, &[&local])?;
    for a in [&local, &remote] {
        assert!(!a.runtime.has_active_status(ActiveStatus::Confuse));
    }
    Ok(())
}

/// 4A646A 优先在当前 Y 行搜索到边界，再按正负 Y 与正负 X 组合继续。
#[test]
fn doll_master_rock_position() {
    let position = |points: &[[i32; 2]]| {
        CNRDMap::find_position_horizontal([100, 200], 20, 10, |x, y| points.contains(&[x, y]))
    };
    assert_eq!(position(&[[80, 200], [100, 210]]), Some([80, 200]));
    assert_eq!(position(&[[90, 210], [110, 190]]), Some([110, 190]));
    assert_eq!(position(&[[100, 195], [130, 200]]), None);
}

/// 使用真实施法帧、飞行轨迹和双方碰撞框，分开核对命中、STUCK 和避开弹道。
#[test]
fn doll_master_bubble_contact() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Case {
        Hit,
        Stuck,
        Sidestep,
        Pillar,
        Level60,
    }
    for (row, mode, status, end, dx) in [
        (2, 4, ActiveStatus::Stone, "stonebubbleend.ani", 105),
        (0, 5, ActiveStatus::Blind, "blindbubbleend.ani", -85),
    ] {
        for case in [
            Case::Hit,
            Case::Stuck,
            Case::Sidestep,
            Case::Pillar,
            Case::Level60,
        ] {
            if (case == Case::Pillar && row != 0) || (case == Case::Level60 && row != 2) {
                continue;
            }
            let (pvf, room, mut battle, _) = placement_fixture(1806, row, 23)?;
            battle.install_control(11, None, 0);
            let m = &mut battle.monsters[0];
            let [x, y, _] = m.position();
            // 1806 第零行向右会碰到 [515,195] 的 1035 水晶柱，向左是空地。
            let dx = if case == Case::Pillar { 105 } else { dx };
            let level = if case == Case::Level60 { 60 } else { 23 };
            let mut player = PlayerCharacter::load_job(
                &pvf,
                0,
                [(x + dx) as f32, y as f32, 0.],
                0,
                0,
                level,
                0,
            )?;
            player.runtime.network_identity = Some([0x111, 11]);
            player.update(0, &Default::default(), Some(&room.collision))?;
            m.control.target = Some(Key::Character([0x111, 11]));
            m.start_doll_cast(mode, 0)?;
            let mut last_position = None;
            let mut fired = false;
            let mut burst = false;
            let mut afflicted = false;
            for now in (0..=2400).step_by(10) {
                player.runtime.resources.now_ms = now;
                battle.update(&mut player, &room.collision, now, &[])?;
                let objects = &mut battle.monsters[0].objects;
                if let Some(o) = objects.instances.first() {
                    last_position = Some(o.position());
                }
                if !fired && let Some(o) = objects.instances.first_mut() {
                    fired = true;
                    // 固定抽样分支，不改碰撞和异常结算。原 ATK 数值单独由 release 测试核对。
                    let attack = o.attack.as_mut().unwrap();
                    attack.stuck = if case == Case::Stuck { 200. } else { -200. };
                    if case == Case::Level60 {
                        let mut slot = attack.active_status[0].clone();
                        assert_eq!((slot.level, slot.probability), (23, 20.));
                        status.adjust(
                            &player.runtime.resources.statuses.table,
                            slot.level - 60,
                            &mut slot,
                        );
                        assert_eq!(slot.duration, 0);
                    } else if case == Case::Hit {
                        attack.active_status[0].probability = 200.;
                    } else if case == Case::Sidestep {
                        player.runtime.physics.axes[1].position += 100.;
                    }
                }
                let count = objects
                    .effects
                    .iter()
                    .filter(|a| a.path.ends_with(end))
                    .count();
                assert!(count <= 1);
                burst |= count != 0;
                afflicted |= player.runtime.has_active_status(status);
                if fired && objects.instances.is_empty() && objects.effects.is_empty() {
                    break;
                }
            }
            assert!(fired);
            if case == Case::Pillar {
                let [last_x, _, z] = last_position.unwrap();
                assert!(last_x < 515 && z > 0);
            }
            assert_eq!(
                burst,
                matches!(case, Case::Hit | Case::Stuck | Case::Level60),
                "{status:?} {case:?} {last_position:?}"
            );
            assert_eq!(afflicted, case == Case::Hit, "{status:?} {case:?}");
            assert!(battle.monsters[0].objects.instances.is_empty());
        }
    }
    Ok(())
}
