//! 树精丛林的实际摆放、受体、动画帧和异席状态通知。
use super::*;

/// 85FF70 由普通巡敌进入模式四，真正选择并治疗同队其他种类。300 像素边界取场景距离。
#[test]
fn jungle_lugaru_natural_cast() -> Result<()> {
    let (pvf, room, mut b, group) = placement_fixture(3204, 1, 31)?;
    let [x, y, _] = b.monsters[0].position();
    let mut local = actor(&pvf, 11, [x + 120, y, 0])?;
    let mut info = b.monsters[0].info.clone();
    info.monster_index = 5002;
    info.is_box_monster = 1;
    info.monster_unique_id += 1;
    b.release_box_monster(&pvf, &room, info, [x + 300, y, 0], 0)?;
    b.install_control(11, Some(group), 0);
    let target = b.monsters[1].identity();
    b.monsters[1].hp = b.monsters[1].max_hp() / 4;
    assert_eq!(
        b.monsters[0].white_candidate(b.monsters.iter(), || 70),
        Some(target)
    );
    b.monsters[1].position[0] += 1.;
    assert_eq!(
        b.monsters[0].white_candidate(b.monsters.iter(), || panic!()),
        None
    );
    b.monsters[1].position[0] = (x + 10) as f32;
    b.monsters[1].set_master(Some(22), 0);
    b.monsters[0].set_master(Some(11), 0);
    b.monsters[0].next_attack = i32::MAX;
    let mut cast = false;
    for now in (0..45000).step_by(50) {
        b.update(&mut local, &room.collision, now, &[])?;
        if b.monsters[0].white_target() == Some(target) {
            cast = true;
        }
        if !b.monsters[1].recovery.is_empty() {
            assert!(cast);
            return Ok(());
        }
    }
    anyhow::bail!(
        "未观察到同队恢复，目标 {:?}，模式 {}，已施法 {cast}",
        b.monsters[0].control.target,
        b.monsters[0].native_ai_mode.mode
    )
}

/// 85BE4F 第三帧清除命中历史，即使角色没有重新进入范围，也可被第二爪命中。
#[test]
fn jungle_lugaru_claws() -> Result<()> {
    let (pvf, room, mut b, _) = placement_fixture(3216, 3, 31)?;
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, _] = m.position();
    let mut p = actor(&pvf, 11, [x + 55, y, 0])?;
    p.update(0, &Default::default(), Some(&room.collision))?;
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    p.runtime.attributes.set_base("[hp max]", 1000000)?;
    p.runtime.assign_hp(1000000, true);
    m.right = true;
    m.set_master(Some(11), 0);
    m.probe_attack(0, 0)?;
    assert!(m.active());
    assert_eq!(p.runtime.position(), [x + 55, y, 0]);
    for frame in [1, 3] {
        let target = p
            .runtime
            .resources
            .motions
            .current_frame()
            .context("无受击帧")?;
        let boxes = &m.animation.clip.frames[frame].attack_boxes;
        assert!(
            intersect_animation_boxes(
                boxes,
                m.position(),
                m.right,
                &target.damage_boxes,
                p.runtime.position(),
                p.runtime.resources.facing == MovementDirection::Right
            )
            .is_some(),
            "{boxes:?} {:?}",
            target.damage_boxes
        );
    }
    let mut hits = vec![];
    for now in (0..2000).step_by(10) {
        let hp = p.runtime.hp.value;
        b.update(&mut p, &room.collision, now, &[])?;
        let m = &b.monsters[0];
        if p.runtime.hp.value < hp {
            hits.push(m.animation.frame);
        }
        if !matches!(m.state, State::Attack(_)) {
            break;
        }
    }
    assert_eq!(hits, [Some(1), Some(3)]);
    Ok(())
}

/// 85F960 的半血、距离和抽签边界。8[5,a,b] 广播后两端由同一帧启动恢复。
#[test]
fn jungle_lugaru_healing() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(3204, 1, 31)?;
    let (_, _, mut peer, _) = placement_fixture(3204, 1, 31)?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x + 200, y, 0])?;
    let mut remote = actor(&pvf, 22, [x + 200, y, 0])?;
    let id = host.monsters[0].identity();
    let max = host.monsters[0].max_hp();
    for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
        b.install_control(seat, Some(group), 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        assert_eq!(m.info.monster_index, 5003);
        assert_eq!(m.data.white_levels, Some([8, 19]));
        m.hp = max / 2;
        m.condition = Some([0, 0]);
        assert_eq!(m.white_candidate(std::iter::once(&*m), || panic!()), None);
        m.hp = max / 4;
        assert_eq!(m.white_candidate(std::iter::once(&*m), || 69), None);
        assert_eq!(m.white_candidate(std::iter::once(&*m), || 70), Some(id));
        m.condition = Some([2, 0]);
        assert_eq!(m.white_candidate(std::iter::once(&*m), || panic!()), None);
        assert!(!m.white_anti_jump([x + 100, y, 61], 6, || panic!()));
        assert!(!m.white_anti_jump([x + 99, y, 60], 7, || panic!()));
        assert!(m.white_anti_jump([x + 99, y, 61], 6, || 29));
        assert!(!m.white_anti_jump([x + 99, y, 61], 6, || 30));
        m.condition = Some([0, 1]);
        assert!(!m.white_anti_jump([x - 99, y, 61], 7, || 15));
        assert!(m.white_anti_jump([x - 99, y, 61], 7, || 14));
    }
    assert!(host.monsters[0].cast_white_healing(id, 0)?);
    let packet = host.monsters[0].state_packet();
    assert_eq!(packet.arguments, [5, i32::from(id[0]), i32::from(id[1])]);
    let mut invalid = packet.clone();
    invalid.arguments[2] += 1;
    assert!(!peer.receive_object(11, ObjectMessage::State(invalid), map)?);
    assert!(peer.receive_object(11, ObjectMessage::State(packet.clone()), map)?);
    assert!(!peer.receive_object(11, ObjectMessage::State(packet), map)?);
    let mut heal = None;
    let mut rest = None;
    for now in (0..4000).step_by(10) {
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let m = &host.monsters[0];
        assert_eq!(m.sync.delayed.len(), peer.monsters[0].sync.delayed.len());
        if !m.sync.delayed.is_empty() && heal.is_none() {
            assert_eq!(m.animation.frame, Some(6));
            assert_eq!(m.recovery.len(), 1);
            heal = Some(now);
        }
        if m.state == State::Held {
            assert_eq!(m.attack_motion.extra, Some(2));
            assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
            assert_eq!(peer.monsters[0].attack_motion.extra, Some(2));
            rest = Some(now);
            break;
        }
    }
    let rest = rest.context("未进入休息")?;
    assert!(heal.is_some_and(|t| t < rest));
    host.update(&mut local, map, rest + 5000, &[&remote])?;
    let m = &mut host.monsters[0];
    assert_eq!(m.state, State::Held);
    assert_eq!(m.hp, max / 4 + max / 2);
    assert!(!m.cast_white_healing(id, rest + 5000)?);
    m.sync_hold(rest + 5001, true)?;
    assert_eq!(m.state, State::Waiting);
    for t in [rest + 5002, rest + 10005] {
        assert!(m.cast_white_healing(id, t)?);
        m.switch(State::Waiting, t + 1)?;
        m.sync_hold(t + 2, true)?;
        assert_eq!(m.state, State::Held);
        m.sync_hold(t + 5002, true)?;
        assert_eq!(m.white_candidate(std::iter::empty(), || panic!()), None);
        assert_eq!(
            m.white_candidate(std::iter::once(&*m), || panic!()),
            Some(id)
        );
    }
    assert!(!m.cast_white_healing(id, rest + 16000)?);
    Ok(())
}

/// 85C090 与 4FAF50 使用相同目标。ETC0 的 ATK 在正常状态九末帧出伤，段数取当前 MOB。
#[test]
fn jungle_lugaru_bite() -> Result<()> {
    for (map, row, id) in [
        (3216, 3, 5001),
        (3204, 3, 5002),
        (3204, 1, 5003),
        (3206, 3, 50000),
    ] {
        let (pvf, room, mut b, group) = placement_fixture(map, row, 31)?;
        let map = &room.collision;
        b.install_control(11, Some(group), 0);
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        m.set_master(Some(11), 0);
        let [x, y, _] = m.position();
        let mut p = actor(&pvf, 11, [x + 10, y, 0])?;
        p.runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        p.runtime.attributes.set_base("[hp max]", 1000000)?;
        p.runtime.assign_hp(1000000, true);
        let other = actor(&pvf, 22, [x + 300, y, 0])?;
        m.right = true;
        m.probe_attack(3, 0)?;
        assert!(m.try_bite(map, &mut p, 0)?);
        assert_eq!(m.state_packet().state, 17);
        let mut hits = 0;
        for now in (0..10000).step_by(10) {
            p.update(now, &Default::default(), Some(map))?;
            b.update(&mut p, map, now, &[&other])?;
            let hold = b.monster_hold([0x111, 11]);
            if p.runtime
                .update_body_hold(hold, map, hold.is_some(), false, None)
            {
                p.apply_notifications(None)?;
            }
            let m = &b.monsters[0];
            if hold.is_some() {
                assert!(m.blocks_status_install());
                assert_eq!(m.position(), [x - 20, y + 1, 40]);
                let atk = &m.attack_body().frame_attacks[&0];
                assert!(atk.blood);
                let status = &atk.active_status[0];
                assert_eq!(
                    (status.probability, status.duration),
                    match id {
                        5002 => (10., 10000),
                        5003 => (15., 5000),
                        _ => (0., 0),
                    }
                );
            }
            for hit in std::mem::take(&mut b.hits) {
                assert_eq!(hit.target, [0x111, 11]);
                assert!(!hit.stuck);
                hits += 1;
            }
            if m.state_packet().state == 18 {
                assert!(hold.is_none());
                break;
            }
        }
        assert_eq!(hits, 3, "{id}");
        assert!(p.runtime.hp.value < 1000000);
    }
    Ok(())
}

/// 3255 第 1 行神官没有攻击零。两个原槽按独立高度发出同一 30014。
#[test]
fn jungle_lugaru_craxy() -> Result<()> {
    use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
    let (pvf, room, mut host, group) = placement_fixture(3255, 1, 31)?;
    let mut local = actor(&pvf, 11, [180, 60, 0])?;
    let remote = actor(&pvf, 22, [180, 60, 0])?;
    host.install_control(11, Some(group), 0);
    let m = &mut host.monsters[0];
    m.set_master(Some(11), 0);
    assert_eq!(m.info.monster_index, 263);
    assert!(m.data.attack_slot(0).is_none());
    for (slot, height) in [(1, 50), (2, 20)] {
        let start = (slot - 1) as i32 * 3000;
        host.monsters[0].probe_attack(slot, start)?;
        let mut shot = None;
        for t in (start..start + 2000).step_by(10) {
            host.update(&mut local, &room.collision, t, &[&remote])?;
            if let Some(msg) = host.summons.created.pop() {
                shot = Some(PassiveObjectPacket::<ParticleMovement>::decode_particle(
                    &msg.body,
                )?);
                break;
            }
        }
        let shot = shot.context("神官未投掷")?;
        assert_eq!((shot.index, shot.motion.position[2]), (30014, height));
    }
    Ok(())
}

/// 835730 只让怪物控制端抽取。833BF0 的 42004 只由受体控制端发送，重挂替换旧计时。
#[test]
fn jungle_lugaru_twilight() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(3255, 7, 33)?;
    let (_, _, mut peer, _) = placement_fixture(3255, 7, 33)?;
    let mut victim = actor(&pvf, 22, [240, 160, 0])?;
    let target = [0x111, 22];
    for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
        b.install_control(seat, Some(group), 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        assert_eq!(m.info.monster_index, 50011);
        m.roll_twilight(target, || panic!());
        m.probe_attack(0, 0)?;
    }
    let m = &mut host.monsters[0];
    m.roll_twilight(target, || 30);
    assert!(m.native.fire_pending.is_empty());
    m.roll_twilight(target, || 29);
    let owner = m.identity();
    host.resolve_timed_fire(0, 0, true);
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0; 2], 0, &mut out)?;
    let mut notified = false;
    for msg in transfer(0, out)? {
        if msg.opcode != SET_STATE {
            continue;
        }
        if let Some(ObjectMessage::State(packet)) =
            ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?
            && packet.state == 19
        {
            assert_eq!(packet.arguments, [0x111, 22]);
            let msg = || ObjectMessage::State(packet.clone());
            assert!(!peer.receive_object(22, msg(), &room.collision)?);
            assert!(peer.receive_object(11, msg(), &room.collision)?);
            assert!(!peer.receive_object(11, msg(), &room.collision)?);
            notified = true;
        }
    }
    assert!(notified);
    assert!(peer.monsters[0].twilight_attack());
    let actors = [(
        target,
        victim.runtime.position(),
        victim.runtime.height,
        0,
        0x111,
    )];
    for (now, tick) in [
        (999, false),
        (1000, true),
        (1999, false),
        (2000, true),
        (7500, true),
        (10000, true),
        (11000, false),
    ] {
        host.advance_timed_fire(&mut victim, &actors, now)?;
        assert!(host.take_native_contacts().is_empty());
        peer.advance_timed_fire(&mut victim, &actors, now)?;
        let contacts = peer.take_native_contacts();
        assert_eq!(contacts.len(), usize::from(tick));
        for (mut p, _) in contacts {
            assert_eq!(
                (p.owner, p.target, p.index, p.parameter),
                (Some(owner), target, 42004, 20)
            );
            assert_eq!(
                p.contact,
                [240, 160, (victim.runtime.height / 2) as i16, 0, 0, 0]
            );
            assert!(host.native_contact_source(22, &p).is_some());
            assert!(host.native_contact_source(11, &p).is_none());
            let o = crate::character::active_status::StatusAttack::create(
                &pvf,
                &mut victim.objects,
                &mut p,
                None,
                now,
            )?;
            assert_eq!(o.attack.unwrap().damage, 20.);
            p.parameter += 1;
            assert!(host.native_contact_source(22, &p).is_none());
        }
    }
    assert!(peer.fire_timers.is_empty());
    for now in [12000, 12900] {
        peer.monsters[0].roll_twilight(target, || 0);
        peer.resolve_timed_fire(0, now, false);
    }
    peer.advance_timed_fire(&mut victim, &actors, 13000)?;
    assert!(peer.take_native_contacts().is_empty());
    peer.advance_timed_fire(&mut victim, &actors, 13900)?;
    assert_eq!(peer.take_native_contacts().len(), 1);
    peer.advance_timed_fire(&mut victim, &[], 14000)?;
    assert!(peer.fire_timers.is_empty());
    Ok(())
}
