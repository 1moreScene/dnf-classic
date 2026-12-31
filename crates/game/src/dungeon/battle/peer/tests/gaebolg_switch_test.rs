//! 开关起播、先收物件和越帧出手用同一份 15h 实际报文验证。
use super::*;
use dnf_protocol::peer::GAEBOLG_DATA_SIZE;

/// 观察席提前收拳仍播放开关，过第四帧后沿用出手时的参数。换一个实例号重发也不得复制拳。
#[test]
fn gaebolg_switch_delivery_and_snapshot() -> Result<()> {
    let (a, _) = antberr_archive();
    let make = |remote| mechanic(a, 11, [400, 260, 0], 1, true, remote);
    let request = StateRequest {
        state: CharacterState::for_job(GunnerState::GaebolgPunch),
        arguments: vec![],
        priority: 1,
        sent: true,
    };
    let mut host = make(false)?;
    host.receive_state(&request)?;
    let mut wire = vec![];
    for now in [40, 1200, 1220] {
        host.update(now, &Default::default(), None)?;
        host.objects.publish_creations(0, &mut wire)?;
    }
    assert_eq!(wire.len(), 1);
    assert_eq!(wire[0].opcode, CREATE_PASSIVE_OBJECT);
    let packet = StationaryObjectPacket::<GAEBOLG_DATA_SIZE>::decode_body(&wire[0].body)?;
    for early in [true, false] {
        let mut peer = make(true)?;
        peer.receive_state(&request)?;
        let now = if early { 40 } else { 1200 };
        peer.update(now, &Default::default(), None)?;
        assert_eq!(peer.objects.effects.len(), usize::from(!early));
        if !early {
            peer.runtime
                .skills
                .skills
                .get_mut(&PUNCH)
                .unwrap()
                .data
                .static_data[0] += 1;
        }
        let mut bad = packet.clone();
        bad.data[0] ^= 1;
        assert!(!peer.receive_skill_object(bad, 0, now)?);
        assert!(peer.receive_skill_object(packet.clone(), 0, now)?);
        peer.update(1220, &Default::default(), None)?;
        let mut retry = packet.clone();
        retry.identity[1] += 1;
        assert!(!peer.receive_skill_object(retry, 0, 1220)?);
        assert_eq!(peer.objects.instances.len(), 1);
        assert_eq!(peer.objects.effects.len(), 1);
        let mut echo = vec![];
        peer.objects.publish_creations(0, &mut echo)?;
        assert!(echo.is_empty());
        peer.receive_state(&StateRequest {
            state: CharacterState::Standing,
            ..request.clone()
        })?;
        assert_eq!(peer.objects.instances.len(), 1);
        assert!(!peer.receive_skill_object(packet.clone(), 0, 1220)?);
    }
    Ok(())
}
