use super::*;
use dnf_protocol::peer::SkillEffectPacket;

/// 15608 原 AIC 没有装置动作。正确控制者的 104、105、106 属于职业拒绝，错误席位及错身份不应认领。
#[test]
fn unregistered_skill() -> Result<()> {
    let (_pvf, _room, host, mut peer, _, _) = fixture()?;
    let identity = host.apcs[0].identity();
    assert_eq!(identity, peer.apcs[0].identity());
    assert_eq!(peer.apcs[0].master, Some(11));
    for skill in 104..=106 {
        for (owner, sender) in [
            (identity, 22),
            (identity, 33),
            ([identity[0], 11], 11),
            (identity, 11),
        ] {
            let body = SkillEffectPacket {
                identity: owner,
                skill,
                data: [0],
            }
            .message()
            .body;
            let found = route_apc(&mut peer, sender, &body, owner == identity && sender == 11)?;
            assert!(!found);
            println!("P7 denied {owner:?} {sender} {skill} {found}");
        }
        peer.apcs[0].acknowledged = true;
        let body = SkillEffectPacket {
            identity,
            skill,
            data: [0],
        }
        .message()
        .body;
        assert!(!route_apc(&mut peer, 11, &body, false)?);
        peer.apcs[0].acknowledged = false;
    }
    Ok(())
}
