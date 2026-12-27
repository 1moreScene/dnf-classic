//! 角色与受体由不同席位控制时的 05、抓住和失去来源。
use super::*;

/// 第二席施放抛投。怪物仍属第一席，只有原控制者可以确认拘束和离场释放。
#[test]
fn fighter_grappler_distinct_controllers() -> Result<()> {
    use crate::character::{StateRequest, state::CharacterState};
    let (a, room, mut host, party) = fixture()?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let map = &room.collision;
    let id = host.monsters[0].identity();
    let key = (u32::from(id[0]) << 16) | u32::from(id[1]);
    let mut p = PlayerCharacter::load_job(&a, 1, [320., 100., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.install_skills(&a, &[[49, 1]])?;
    p.update(0, &Default::default(), None)?;
    p.runtime.controlling = false;
    p.runtime.physics.locally_controlled = false;
    p.objects.remote = true;
    let request = |state, arguments| StateRequest {
        state: CharacterState::from_native(state),
        arguments,
        priority: 1,
        sent: true,
    };
    p.receive_state(&request(22, vec![49]))?;
    assert!(p.bind_peer_grab(id, 50));
    p.receive_state(&request(50, vec![0, key as i32]))?;
    assert_eq!(p.grab_target(), Some(key));
    for b in [&mut host, &mut guest] {
        let local = b.roster.local;
        let m = &mut b.monsters[0];
        assert_eq!(m.master(), Some(11));
        m.animation.advance(0)?;
        let previous = (m.position(), m.right);
        let bound = m.sync_grab(std::iter::once(&p), map, 10, m.master() == Some(local))?;
        m.sync_hold(10, m.master() == Some(local))?;
        assert_eq!(m.state == State::Held, local == 11);
        assert_eq!(bound, local == 11);
        if local != 11 {
            assert_eq!((m.position(), m.right), previous, "状态九尚未送达");
        }
    }
    let packet = host.monsters[0].state_packet();
    assert_eq!(packet.state, 9);
    assert!(packet.arguments.is_empty());
    assert!(!host.receive_object(22, ObjectMessage::State(packet.clone()), map)?);
    assert!(guest.receive_object(11, ObjectMessage::State(packet), map)?);
    assert_eq!(guest.monsters[0].state, State::Held);
    let m = &mut guest.monsters[0];
    assert!(m.sync_grab(std::iter::once(&p), map, 11, false)?);
    m.sync_hold(11, false)?;
    assert_eq!(m.position(), host.monsters[0].position());
    let m = &mut host.monsters[0];
    assert!(!m.sync_grab(std::iter::empty(), map, 20, true)?);
    m.sync_hold(20, true)?;
    assert!(m.held.is_none());
    assert_eq!(m.state, State::Damage);
    assert_eq!(guest.monsters[0].state, State::Held);
    let release = host.monsters[0].state_packet();
    assert_eq!(release.state, 4);
    assert!(!host.receive_object(22, ObjectMessage::State(release.clone()), map)?);
    assert!(guest.receive_object(11, ObjectMessage::State(release), map)?);
    // 攻击者与受体分席。先收到受体的解抓，攻击者的收招还在另一条连接上。
    let m = &mut guest.monsters[0];
    m.position[0] += 40.;
    let landing = m.position();
    assert!(!m.sync_grab(std::iter::once(&p), map, 21, false)?);
    m.sync_hold(21, false)?;
    assert_eq!(m.position(), landing);
    assert!(m.held.is_none());
    for b in [&mut host, &mut guest] {
        let local = b.roster.local;
        let m = &mut b.monsters[0];
        assert_eq!(m.master(), Some(11));
        assert_eq!(m.state, State::Damage);
        assert!(!m.super_armor());
        assert!(!m.sync_grab(std::iter::empty(), map, 30, m.master() == Some(local))?);
        assert!(m.held.is_none());
    }
    Ok(())
}
