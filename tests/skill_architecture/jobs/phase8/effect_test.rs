//! 两个职业的 74 号通知不可因同号而相互接收。
use anyhow::Result;
use dnf_protocol::peer::{SkillEffectPacket, WaveSpinChange, WaveSpinEffect};

/// 8 字节忏悔、变速及多目标拘束分别核验定宽和变长参数，拒绝截断和尾随数据。
#[test]
fn both_effects_keep_their_own_payload() -> Result<()> {
    const SKILL: u8 = 74;
    let identity = [0x111, 2];
    let hammer = SkillEffectPacket {
        identity,
        skill: SKILL,
        data: [4, 0, 7, 0, 20, 0, 0, 0],
    };
    let body = hammer.message().body;
    assert_eq!(SkillEffectPacket::<8>::decode_body(&body)?, hammer);
    assert!(WaveSpinEffect::decode_body(&body).is_err());
    for effect in [
        WaveSpinChange::Speed(1.25),
        WaveSpinChange::Hold(vec![]),
        WaveSpinChange::Hold(vec![[1, 3], [4, 8]]),
    ] {
        let packet = WaveSpinEffect { identity, effect };
        let mut body = packet.message()?.body;
        assert_eq!(WaveSpinEffect::decode_body(&body)?, packet);
        assert!(SkillEffectPacket::<8>::decode_body(&body).is_err());
        let (header, _) = SkillEffectPacket::decode_data(&body)?;
        assert_eq!((header.identity, header.skill), (identity, SKILL));
        assert!(WaveSpinEffect::decode_body(&body[..body.len() - 1]).is_err());
        body.push(0);
        assert!(WaveSpinEffect::decode_body(&body).is_err());
    }
    Ok(())
}
