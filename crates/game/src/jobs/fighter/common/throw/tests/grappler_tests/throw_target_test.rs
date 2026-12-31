//! 抛投时使用真实技能物件，按当帧完整身份判断受体是否还在房间。
use super::*;

/// 相同低位的其它怪物不能延长原受体的寿命，清理也不能在重复采样时重新绑定。
#[test]
fn fighter_grappler_throw_body_target_scene() -> Result<()> {
    let a = archive()?;
    let mut local = grappler(&a, 49, true)?;
    frame(&mut local, 1, true)?;
    touch(&mut local, true)?;
    local.apply_local_notifications()?;
    local.receive_state(&request(CharacterState::from_native(50), vec![1, 0, 2]))?;
    let mut messages = vec![];
    for now in (11..3011).step_by(10) {
        frame(&mut local, now, false)?;
        local.objects.publish_creations(0, &mut messages)?;
        if !messages.is_empty() {
            break;
        }
    }
    let body = StationaryObjectPacket::<31>::decode_body(&messages[0].body)?;
    assert_eq!(body.parameter, KEY as i32);
    for (alive, hp, id) in [
        (true, Some(0), TARGET),
        (false, Some(1), TARGET),
        (true, Some(1), [TARGET[0] ^ 1, TARGET[1]]),
        (true, Some(1), [TARGET[0], TARGET[1] ^ 1]),
    ] {
        let mut peer = grappler(&a, 49, false)?;
        targets(&mut peer, &[TARGET]);
        peer.receive_state(&request(CharacterState::from_native(22), vec![49]))?;
        assert!(peer.bind_peer_grab(TARGET, 50));
        peer.receive_state(&request(CharacterState::from_native(50), vec![0, KEY as i32]))?;
        peer.receive_state(&request(CharacterState::from_native(50), vec![1, 0, 2]))?;
        assert!(peer.receive_skill_object(body.clone(), 0, 1)?);
        let scene = peer.objects.action_scene().to_vec();
        let target = *scene.iter().find(|c| c.network == Some(TARGET)).unwrap();
        assert!(peer.objects.instances[0].thrown_by_skill());
        peer.check_grab_target(&scene);
        assert_eq!(peer.objects.instances[0].body_target, Some(KEY));
        peer.check_grab_target(&[crate::action::Candidate { hp: None, ..target }]);
        assert_eq!(peer.objects.instances[0].body_target, Some(KEY));
        peer.check_grab_target(&[crate::action::Candidate {
            key: crate::action::Key::Monster(id),
            network: Some(id),
            alive,
            hp,
            ..target
        }]);
        assert_eq!(peer.objects.instances[0].body_target, None);
        peer.check_grab_target(&scene);
        assert_eq!(peer.objects.instances[0].body_target, None);
    }
    Ok(())
}
