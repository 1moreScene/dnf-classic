//! 通过原 MAP 和 ACT 驱动领主房。slots 保留自然选招，下文另隔离各动作的表现。
#[path = "scasa/slots_test.rs"]
mod slots;
#[path = "scasa/objects_test.rs"]
mod objects;
#[path = "scasa/shout_test.rs"]
mod shout;
use super::*;
use crate::action::Candidate;
use super::candidate_test::character;
use dnf_protocol::peer::{
    BehaviorPacket, CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, StationaryObjectPacket,
};

/// 为真实判交装载角色动作。提高生命以观察多次攻击，用回避率分别覆盖普通受击和 STUCK。
fn defender(pvf: &Archive, room: &Room, id: u16, point: [i32; 3], dodge: bool) -> Result<PlayerCharacter> {
    let mut p = actor(pvf, id, point)?;
    p.update(0, &Default::default(), Some(&room.collision))?;
    p.runtime.attributes.set_base("[hp max]", 1000000)?;
    p.runtime.assign_hp(1000000, true);
    p.runtime
        .attributes
        .set_base("[stuck resistance]", if dodge { 100000 } else { -100000 })?;
    Ok(p)
}

/// 首次控制和追踪不改变 MAP 锚点，真实的初次决策应使用与角色相距 399 的坐标。
#[test]
fn scasa_anchor() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(9310, 0, 60)?;
    battle.install_control(11, None, 0);
    let mut local = actor(&pvf, 11, [410, 284, 0])?;
    let mut attacks = Vec::new();
    for now in (0..=5000).step_by(20) {
        battle.update(&mut local, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.position(), [11, 285, 0]);
        assert!(m.right);
        if let State::Attack(i) = m.state {
            attacks.push(m.data.skills[i].index);
        }
    }
    assert_eq!(attacks.first(), Some(&11));
    Ok(())
}

/// 按原时间步进，逐次核对八批坐标、统一破碎、风向、技能分支与跳帧后的附层。
#[test]
fn scasa_actions() -> Result<()> {
    for (slot, expected, end) in [
        (0, &[0, 1, 2, 3][..], 10000),
        (4, &[4], 2700),
        (5, &[5, 6, 8, 9, 10], 14600),
        (6, &[6, 20], 7600),
        (11, &[11], 2450),
        (24, &[24, 25, 26], 4900),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(9310, 0, 60)?;
        battle.install_control(11, None, 0);
        // 吼叫循环由主体实际判交转入三连踩。准备动作的另一组站位位于框外，转入暴风。
        let point = if slot == 6 { [470, 285, 0] } else { [630, 250, 0] };
        let mut local = if slot == 6 {
            defender(&pvf, &room, 11, point, false)?
        } else {
            actor(&pvf, 11, point)?
        };
        local
            .objects
            .install_scene([0x111, 11], false, Arc::from([character(11, 0, point)]));
        let m = &mut battle.monsters[0];
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        let mut states = vec![];
        let mut ice = vec![];
        let mut stomps = 0;
        let mut last_stomp = false;
        let mut storm = false;
        let mut scratch = false;
        for now in (0..=end).step_by(20) {
            local.runtime.resources.now_ms = now;
            battle.update(&mut local, &room.collision, now, &[])?;
            battle.advance_revival_actors(now)?;
            let m = &mut battle.monsters[0];
            assert_eq!(m.position(), [11, 285, 0]);
            if let State::Attack(i) = m.state {
                let index = m.data.skills[i].index;
                if states.last() != Some(&index) {
                    states.push(index);
                }
                if index == 4 {
                    scratch |= m
                        .animation
                        .current_frame()
                        .is_some_and(|f| !f.attack_boxes.is_empty());
                }
                if index == 20 && m.animation.frame == Some(5) {
                    assert!(m.attached.len() >= 11);
                    assert_eq!(m.attached[0].0.clock.frame, Some(5));
                }
            }
            let objects = &m.objects.instances;
            let columns: Vec<_> = objects
                .iter()
                .filter(|o| o.definition.index == 8148)
                .map(|o| o.position())
                .collect();
            if columns.len() > ice.len() {
                assert!(columns.starts_with(&ice));
                ice = columns;
            }
            let stomp = objects.iter().any(|o| o.definition.index == 8147);
            if stomp && !last_stomp {
                assert!(objects.iter().any(|o| o.definition.index == 8700));
                assert!(
                    objects
                        .iter()
                        .any(|o| o.definition.index == 8147 && o.position() == [311, 285, 0])
                );
                stomps += 1;
            }
            last_stomp = stomp;
            storm |= objects
                .iter()
                .any(|o| o.definition.index == 8142 && o.position() == [811, 185, 0]);
            local.particles.advance_monster_particles(
                &pvf,
                &mut m.objects,
                &mut m.object_particles,
                now,
            )?;
            assert!(m.object_particles.is_none());
            if slot == 0 && now == 3000 {
                assert_eq!(local.runtime.position(), [530, 250, 0]);
            }
            if slot == 5 && now == 6000 {
                assert!(local.runtime.position()[0] < point[0]);
            }
        }
        assert_eq!(states, expected, "slot {slot}");
        assert_eq!(
            stomps,
            match slot {
                6 => 3,
                11 => 1,
                _ => 0,
            }
        );
        assert_eq!(storm, slot == 5);
        assert_eq!(scratch, slot == 4);
        if slot == 0 {
            let mut expected = vec![[311, 285, 0], [411, 335, 0], [411, 235, 0]];
            for x in (511..=1011).step_by(100) {
                for y in [385, 285, 185] {
                    expected.push([x, y, 0]);
                }
            }
            assert_eq!(ice, expected);
            assert!(battle.monsters[0].objects.instances.is_empty());
            let mut flashes = local.effects.visible_flashes(|_| false);
            let flash = flashes.next().context("吸气的底层闪屏")?;
            assert_eq!(flash.spans, [1500, 6000, 2000]);
            assert_eq!(flash.layer, dnf_pvf::town::Layer::Bottom);
            assert!(flashes.next().is_none());
            assert!(local.particles.particles.len() > 1);
        }
        if slot == 5 {
            assert!(local.runtime.position()[0] > point[0]);
            assert!(!local.particles.particles.is_empty());
        }
    }
    Ok(())
}

/// 抓挠的两组框在基准点的纵向两侧。第 7 帧只扫高处，地面角色在第 8、9 帧才相交。
#[test]
fn scasa_scratch_contact() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (point, expected) in [
        ([170, 325, 0], Some(3)),
        ([170, 375, 0], Some(4)),
        ([370, 235, 50], Some(7)),
        ([370, 235, 0], Some(8)),
        ([260, 235, 0], Some(9)),
        ([370, 325, 0], None),
    ] {
        let (room, mut battle, _) = placement_with_maps(pvf, maps, 9310, 0, 60)?;
        battle.install_control(11, None, 0);
        let mut local = defender(pvf, &room, 11, [470, 285, 0], false)?;
        // 首次角色更新会纠正出生位置。逐帧固定采样点，纵向 375 的脚下框只与第 4 帧相交。
        battle.monsters[0].switch(State::Attack(4), 0)?;
        let mut hits = vec![];
        for now in (0..=2700).step_by(10) {
            local.runtime.resources.now_ms = now;
            for (axis, value) in local.runtime.physics.axes.iter_mut().zip(point) {
                axis.position = value as f32;
            }
            assert_eq!(local.runtime.position(), point);
            battle.update(&mut local, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            for report in local.runtime.damage.reports.drain(..) {
                assert_eq!(report.attacker, m.identity());
                hits.push(m.animation.frame.context("抓挠相交帧")?);
            }
        }
        assert_eq!(hits, expected.as_slice(), "{point:?}");
    }
    Ok(())
}

/// 待机累计受击而非帧数。二十次切入原表的随机反馈槽。
#[test]
fn scasa_damage() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(9310, 0, 60)?;
    battle.install_control(11, None, 0);
    let mut local = actor(&pvf, 11, [630, 250, 0])?;
    for now in 0..=20 {
        if now > 0 {
            battle.monsters[0].action_trigger(crate::action::Event::Damage, now);
        }
        battle.update(&mut local, &room.collision, now, &[])?;
        if now < 20 {
            assert!(matches!(battle.monsters[0].state, State::Waiting));
        }
    }
    assert!(matches!(battle.monsters[0].state, State::Attack(13..=15)));
    Ok(())
}

/// 以两席身份回放 33 和 15，拒绝非控制席、错槽、重复与伪造坐标。
#[test]
fn scasa_peer_wind() -> Result<()> {
    let (pvf, room, mut host, party) = placement_fixture(9310, 0, 60)?;
    let (_, _, mut peer, _) = placement_fixture(9310, 0, 60)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let mut local = actor(&pvf, 11, [630, 250, 0])?;
    let mut remote = actor(&pvf, 22, [680, 250, 0])?;
    let scene: Arc<[Candidate]> = Arc::from([
        character(11, 0, local.runtime.position()),
        character(22, 1, remote.runtime.position()),
    ]);
    local
        .objects
        .install_scene([0x111, 11], false, scene.clone());
    remote.objects.install_scene([0x111, 22], false, scene);
    host.monsters[0].switch(State::Attack(8), 0)?;
    peer.monsters[0].switch(State::Attack(8), 0)?;
    let mut sent = 0;
    for now in (0..=2600).step_by(20) {
        host.update(&mut local, &room.collision, now, &[&remote])?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in out {
            match msg.opcode {
                DO_BEHAVIOR => {
                    let mut p = BehaviorPacket::decode_body(&msg.body)?;
                    if p.source != host.monsters[0].identity() {
                        continue;
                    }
                    assert!(!peer.receive_wind(22, &p, &remote, now));
                    p.action[1] += 1;
                    assert!(!peer.receive_wind(11, &p, &remote, now));
                    p.action[1] -= 1;
                    assert!(peer.receive_wind(11, &p, &remote, now));
                    assert!(!peer.receive_wind(11, &p, &remote, now));
                    sent += 1;
                }
                CREATE_PASSIVE_OBJECT => {
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    let id = p.identity;
                    let owner = p.owner.unwrap();
                    let mut bad = msg.clone();
                    *bad.body.last_mut().unwrap() ^= 1;
                    assert!(!peer.receive_summon_creation(11, owner, id, &bad, now)?);
                    assert!(peer.receive_summon_creation(11, owner, id, &msg, now)?);
                    assert!(!peer.receive_summon_creation(11, owner, id, &msg, now)?);
                    sent += 1;
                }
                _ => {}
            }
        }
        if now == 1000 {
            assert_eq!(remote.runtime.position(), [630, 250, 0]);
        }
        if host.monsters[0].state != peer.monsters[0].state {
            let p = host.monsters[0].state_packet();
            assert!(peer.receive_object(11, ObjectMessage::State(p), &room.collision)?);
        }
    }
    assert_eq!(sent, 3);
    assert!(remote.runtime.position()[0] > 680);
    assert_eq!(peer.monsters[0].objects.instances.len(), 1);
    Ok(())
}

/// 8147 的低空框经实际角色碰撞结算，足够高时可跳过。水平位置远离 8700 的局部冲击波。
#[test]
fn scasa_stomp_contact() -> Result<()> {
    for z in [0, 80] {
        let (pvf, room, mut battle, _) = placement_fixture(9310, 0, 60)?;
        battle.install_control(11, None, 0);
        let mut local = actor(&pvf, 11, [630, 250, 0])?;
        local.update(0, &Default::default(), Some(&room.collision))?;
        let before = local.runtime.hp.value;
        battle.monsters[0].switch(State::Attack(11), 0)?;
        for now in (0..=1600).step_by(20) {
            local.runtime.resources.now_ms = now;
            local.runtime.physics.axes[2].position = z as f32;
            battle.update(&mut local, &room.collision, now, &[])?;
        }
        assert_eq!(
            local.runtime.hp.value < before,
            z == 0,
            "z={z}, hp={before} -> {}",
            local.runtime.hp.value
        );
    }
    Ok(())
}

/// 风力受地图障碍、目标高度及施放者离场约束，普通行走速度和纵轴速度均不被改写。
#[test]
fn scasa_wind_collision() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(9310, 0, 60)?;
    battle.install_control(11, None, 0);
    let mut local = actor(&pvf, 11, [630, 250, 70])?;
    let id = [0x111, 11];
    let packet = BehaviorPacket {
        source: battle.monsters[0].identity(),
        action: [9, 8],
        trigger: 0,
        behavior: 2,
        targets: vec![id],
    };
    local.runtime.physics.axes[0].velocity = 80.;
    local.runtime.physics.axes[2].velocity = 10.;
    battle.winds.install(&packet, [2, 3, 2, 1, 2000], 0);
    battle.advance_wind(&mut local, &room.collision, 29);
    assert_eq!(local.runtime.position(), [630, 250, 70]);
    battle.advance_wind(&mut local, &room.collision, 49);
    assert_eq!(local.runtime.position(), [627, 246, 70]);
    assert_eq!(local.runtime.physics.axes[0].velocity, 80.);
    assert_eq!(local.runtime.physics.axes[2].velocity, 10.);
    local.runtime.physics.axes[0].position = 410.;
    local.runtime.physics.axes[1].position = 284.;
    battle.winds.install(&packet, [2, 0, 2, 0, 2000], 49);
    battle.advance_wind(&mut local, &room.collision, 89);
    assert_eq!(local.runtime.position(), [410, 284, 70]);
    local.runtime.physics.axes[0].position = 630.;
    battle.advance_wind(&mut local, &room.collision, 129);
    assert_eq!(local.runtime.position(), [628, 284, 70]);
    battle.monsters[0].confirm_death()?;
    battle.advance_wind(&mut local, &room.collision, 169);
    assert_eq!(local.runtime.position(), [628, 284, 70]);
    Ok(())
}
