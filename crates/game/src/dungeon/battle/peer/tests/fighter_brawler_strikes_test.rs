//! 同一洛兰目标上的两张网。怪物控制者收发 0E、05，另一个施放者只从回包改变怪物状态。
use super::*;
use crate::{
    character::{
        StateRequest,
        active_status::{ActiveStatus, ActiveStatusSource},
    },
    collision::CollisionBox,
    jobs::fighter::FighterState,
};
use dnf_protocol::peer::{ActiveStatusPacket, HitPacket};

/// 复用 04、05 的编码和分发，核对观察端在接收 05 前仍保留旧状态。
fn deliver_web_state(
    host: &mut Battle,
    guest: &mut Battle,
    map: &CNRDMap,
    now: i32,
    state: u8,
) -> Result<()> {
    let mut out = vec![];
    let owner = [0x111, 11];
    host.monsters[0].collect(owner, [0; 2], now, &mut out)?;
    let mut states = vec![];
    let mut motion = false;
    for msg in out {
        if let Some(packet) = ObjectMessage::decode(&msg, [0; 2], owner, |id| guest.motion(id))? {
            match &packet {
                ObjectMessage::State(p) => {
                    assert!(p.arguments.is_empty());
                    states.push(p.state);
                }
                ObjectMessage::Motion(_) => motion = true,
                _ => continue,
            }
            assert!(guest.receive_object(11, packet, map)?);
        }
    }
    assert_eq!(states, [state]);
    assert!(motion);
    assert_eq!(host.monsters[0].state, guest.monsters[0].state);
    assert_eq!(host.monsters[0].position(), guest.monsters[0].position());
    Ok(())
}

/// 两名街霸各自控制一次 13。指定已通过的碰撞和 STUCK，命中回调、异常、动作、通行和释放均走生产入口。
#[test]
fn fighter_brawler_strikes_two_casters_one_monster() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut guest = Battle::load(a, maps, &room, false, 0)?;
    let [x, y, z] = host.monsters[0].position();
    let target = host.monsters[0].identity();
    let request = |state| StateRequest {
        state,
        arguments: vec![],
        priority: 1,
        sent: true,
    };
    let mut players = vec![];
    for (b, local) in [(&mut host, 11), (&mut guest, 22)] {
        b.install_control(local, Some(group.clone()), 0);
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.hp = 100000;
        m.animation.advance(0)?;
        assert!(m.has_damage_box());
        for (id, offset, facing) in [
            (11, -90, MovementDirection::Right),
            (22, 90, MovementDirection::Left),
        ] {
            let owner = [0x111, id];
            let mut p = PlayerCharacter::load_job(
                a,
                1,
                [(x + offset) as f32, y as f32, z as f32],
                0,
                0,
                60,
                3,
            )?;
            p.runtime.network_identity = Some(owner);
            p.skill_environment.network_identity = Some(owner);
            p.runtime.controlling = id == local;
            p.runtime.physics.locally_controlled = id == local;
            p.runtime.resources.facing = facing;
            p.objects.install_scene(owner, id != local, [].into());
            p.install_skills(a, &[[13, 5], [52, 1]])?;
            p.update(0, &Default::default(), None)?;
            p.receive_state(&request(CharacterState::for_job(FighterState::ThrowWeb)))?;
            players.push(p);
        }
    }
    for (id, source_index, host_index, guest_index) in [(11, 0, 0, 2), (22, 3, 1, 3)] {
        let owner = [0x111, id];
        let bounds = CollisionBox::from_bounds([x, y, z, 1, 1, 1]);
        let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut players[source_index],
            owner,
            target,
            bounds,
        );
        let packet = HitPacket::decode_body(&packet.encode_body())?;
        for (b, i, controls) in [
            (&mut host, host_index, true),
            (&mut guest, guest_index, false),
        ] {
            let m = &mut b.monsters[0];
            let p = &mut players[i];
            assert!(m.receive_attack(p, &packet, controls, &b.rules, &mut b.effects, None)?);
            assert!(!m.receive_attack(p, &packet, controls, &b.rules, &mut b.effects, None)?);
        }
        let source = ActiveStatusSource::character(&players[guest_index].runtime)?;
        let statuses = host.monsters[0].statuses.as_mut().context("缺少束缚")?;
        let status = statuses.outgoing.pop().context("缺少 0E")?;
        let status = ActiveStatusPacket::decode_body(&status.message()?.body)?;
        assert_eq!(status.status, ActiveStatus::Hold as u8);
        assert!(!guest.receive_monster_status(a, 33, &status, source, 0)?);
        let changed = guest.receive_monster_status(a, 11, &status, source, 0)?;
        if id == 11 {
            assert!(changed);
        }
    }
    for (b, controls) in [(&mut host, true), (&mut guest, false)] {
        let m = &mut b.monsters[0];
        let statuses = m.statuses.as_ref().unwrap();
        assert!(statuses.has(ActiveStatus::Hold) && statuses.outgoing.is_empty());
        m.advance_brawler_target(1, &room.collision);
        m.sync_hold(1, controls)?;
        assert_eq!(m.state == State::Held, controls);
        assert_eq!(
            m.reaction
                .runtime
                .brawler
                .adjust_damage(991, std::iter::empty()),
            1199
        );
    }
    deliver_web_state(&mut host, &mut guest, &room.collision, 1, 9)?;
    // 13 确认后 4F9350 暂停主体；不能拿未停顿的累计帧时长直接当成世界时间。
    let pause = players[0]
        .runtime
        .hit_pause
        .context("未收到投网命中停顿")?
        .until_ms;
    for p in &players {
        assert_eq!(p.runtime.hit_pause.unwrap().until_ms, pause);
    }
    let clock = players[0].runtime.resources.current_motion().unwrap().1;
    let (start, end) = (
        pause + clock.GetFrameStartTime(7),
        pause + clock.GetFrameStartTime(8),
    );
    for now in [pause, start, (start + end) / 2, end] {
        for p in &mut players {
            p.update(now, &Default::default(), None)?;
        }
        for (b, controls) in [(&mut host, true), (&mut guest, false)] {
            let m = &mut b.monsters[0];
            m.advance_brawler_target(now, &room.collision);
            m.sync_hold(now, controls)?;
            assert_eq!(m.state, State::Held);
        }
        assert_eq!(host.monsters[0].position(), guest.monsters[0].position());
        if now <= start {
            assert_eq!(host.monsters[0].position()[0], x);
        } else if now < end {
            // 动作时长按攻速取整后可为奇数，世界时钟也只取整毫秒。
            assert_eq!(
                host.monsters[0].position()[0],
                x + 40 * (now - start) / (end - start),
                "t={now}, start={start}, end={end}"
            );
        }
    }
    assert_eq!(host.monsters[0].position()[0], x + 40);
    let release = end + players[0].runtime.skills.skills[&52].static_data(0, None);
    for (i, p) in players.iter_mut().enumerate() {
        if i % 2 == 1 {
            p.update(end + 10, &Default::default(), None)?;
        }
        p.receive_state(&request(CharacterState::Standing))?;
    }
    for now in [release - 1, release] {
        for (b, controls) in [(&mut host, true), (&mut guest, false)] {
            let m = &mut b.monsters[0];
            m.advance_brawler_target(now, &room.collision);
            m.sync_hold(now, controls)?;
            assert_eq!(m.state == State::Waiting, controls && now == release);
        }
    }
    deliver_web_state(&mut host, &mut guest, &room.collision, release, 0)?;
    Ok(())
}
