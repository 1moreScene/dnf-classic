//! 用组队入口实际使用的 1Ah 接收器核对同编号、异长、错席和离线消费。
use super::*;

/// 没有施法动作时两种 74 通知均被明确拒收，错误宽度不能落入通用回血或吸收。
#[test]
fn phase8_effect_recipient_and_width() -> Result<()> {
    let (pvf, _room, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut local = actor(&pvf, 11, [0; 3])?;
    let mut remote = actor(&pvf, 12, [0; 3])?;
    remote.runtime.controlling = false;
    remote.runtime.physics.locally_controlled = false;
    let mut receive = |body: &[u8]| {
        battle.receive_remote_skill_effect(12, 1, &mut remote, &mut local, body, None, 0)
    };
    for identity in [[0x111, 12], [0x111, 11], [0x111, 13]] {
        let h = SkillEffectPacket {
            identity,
            skill: WaveSpinEffect::SKILL,
            data: [],
        };
        assert!(!receive(&h.with_data([0; 8]).message().body)?);
        for effect in [
            WaveSpinChange::Speed(1.0),
            WaveSpinChange::Hold(vec![]),
            WaveSpinChange::Hold(vec![[0x211, 3]]),
        ] {
            let body = WaveSpinEffect { identity, effect }.message()?.body;
            assert!(!receive(&body)?);
            assert!(receive(&body[..body.len() - 1]).is_err());
        }
        assert!(receive(&h.with_data([0; 6]).message().body).is_err());
        assert!(receive(&h.with_data([0; 10]).message().body).is_err());
    }
    Ok(())
}

/// 无输出的一帧仍取走通知。恢复联机后同帧重复项保持顺序，下一帧不重放。
#[test]
fn phase8_offline_and_duplicate_notifications() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut p = actor(&pvf, 11, [0; 3])?;
    const CANDY_SKILL: u8 = 97;
    let packet = SkillEffectPacket {
        identity: p.runtime.network_identity.unwrap(),
        skill: CANDY_SKILL,
        data: [1],
    };
    p.runtime.common_skills.stock_notifications.push(packet);
    p.drain_skill_effects(None);
    let mut out = vec![];
    p.drain_skill_effects(Some(&mut out));
    assert!(out.is_empty());
    let batch = [
        packet,
        SkillEffectPacket {
            data: [2],
            ..packet
        },
        packet,
    ];
    p.runtime.common_skills.stock_notifications.extend(batch);
    p.drain_skill_effects(Some(&mut out));
    p.drain_skill_effects(Some(&mut out));
    assert_eq!(out, batch.map(|p| p.message()));
    Ok(())
}

/// 945D74 无受体的三个物件通知终止于查找。相同技能号的双刀仍检查完整载荷和延迟。
#[test]
fn phase11_absent_object_effects_and_dual_hits() -> Result<()> {
    use dnf_protocol::peer::{DualSwordHitPacket, passive_network};
    let (pvf, _room, mut battle, party) = fixture()?;
    let sender = party.members[1].unwrap();
    battle.install_control(11, Some(party), 0);
    let mut local = actor(&pvf, 11, [0; 3])?;
    let mut remote = actor(&pvf, sender, [0; 3])?;
    remote.runtime.controlling = false;
    remote.runtime.physics.locally_controlled = false;
    let mut receive = |body: &[u8]| {
        battle.receive_remote_skill_effect(sender, 1, &mut remote, &mut local, body, None, 0)
    };
    let identity = [passive_network(1), 345];
    let h = SkillEffectPacket { identity, skill: 0, data: [] };
    for packet in [
        h.with_data([17, 1, 11, 0]).message(),
        h.with_data([17, 1, 11, 0, 0, 0, 0, 0]).message(),
        SkillEffectPacket { identity, skill: 2, data: [17, 1, 11, 0, 0] }.message(),
    ] {
        assert!(!receive(&packet.body)?);
        assert!(receive(&packet.body[..packet.body.len() - 1]).is_err());
    }
    assert!(receive(&h.with_data([0; 7]).message().body).is_err());
    let dual = DualSwordHitPacket {
        identity,
        target: [0x111, 11],
        center: [0; 3],
        delay: 50,
        direction: 0,
        follow_owner: false,
        bleeding: None,
    };
    for packet in [
        dual,
        DualSwordHitPacket { delay: 200, follow_owner: true, ..dual },
        DualSwordHitPacket { delay: 70, bleeding: Some((1f32.to_bits(), 1, 100, 1)), ..dual },
    ] {
        let message = packet.message();
        assert_eq!(DualSwordHitPacket::decode_body(&message.body)?, packet);
        assert!(!receive(&message.body)?);
    }
    let invalid = DualSwordHitPacket { delay: 51, ..dual };
    assert!(receive(&invalid.message().body).is_err());
    Ok(())
}
