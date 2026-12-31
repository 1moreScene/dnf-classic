use super::*;
use crate as dnf_game;
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{APC_NETWORK, ParticleMovement, PassiveObjectHeader, PassiveObjectPacket},
};

/// 开工快照 receive_inner 已通过前置检查的运动分支。驱动逐字核对这段表达式仍来自封存版。
#[rustfmt::skip]
fn original(header:&PassiveObjectHeader,message:&PeerMessage)->Result<bool>{
    Ok(
dnf_game::jobs::player::PlayerCharacter::fighter_following(header.index, header.owner, header.secondary)
                || (header.secondary == [u16::MAX, 0]
                    // 764543 的 24022 含 PTL 多轴块与 11 字节参数，须保留到职业入口复核。
                    && (dnf_game::jobs::swordman::moving_mastery_object(header.index) || matches!(header.index,22248|24022) || dnf_game::jobs::player::PlayerCharacter::fighter_moving(header.index)
                        // 6FED30 的手雷含附加区，玩家和 APC 必须同样走完整运动包。
                        || dnf_game::jobs::player::PlayerCharacter::napalm_moving(header.index)
                        || dnf_game::jobs::player::PlayerCharacter::grenade_moving(header.index)
                        || header.owner.is_some_and(|id| id[0] == APC_NETWORK)
                            && dnf_game::jobs::mage::moving_spell_object(header.index)
                        || PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?
                            .data.is_empty()))
    )
}

/// 从已生成的 G 系运动报文只替换待查字段，错归属和截断必须保留预筛与完整解码的不同拒绝时点。
#[test]
fn particle_gate() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, 2, false)?;
    let mut q = player(&a, 2, true)?;
    for v in [&mut p, &mut q] {
        cast(v, 79)?;
    }
    assert_eq!(relay(&mut p, &mut q, 0, 0)?, [22247]);
    for now in [300, 301] {
        for v in [&mut p, &mut q] {
            tick(v, now)?;
        }
    }
    let mut wire = vec![];
    p.objects.publish_creations(0, &mut wire)?;
    let mut message = wire
        .into_iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .unwrap();
    let mut packet = Bullet::decode_particle(&message.body)?;
    let mut counts = [0; 3];
    let mut invalid = 0;
    for index in [22248, 24022, 21007, 23010, 20045, 20046, 22004] {
        for owner in [[APC_NETWORK, 7], [0x211, 10001]] {
            for secondary in [[u16::MAX, 0], [u16::MAX; 2], owner, [0x111, 88]] {
                for size in [0, 2] {
                    packet.index = index;
                    packet.owner = owner;
                    packet.secondary = secondary;
                    packet.data = vec![5; size];
                    message.body = packet.encode_particle()?;
                    if secondary == [0x111, 88] {
                        // 944CEE 在预筛前已拒绝无关的第二归属。全量解析也必须拒绝。
                        assert!(PassiveObjectHeader::decode(&message.body).is_err());
                        assert!(Bullet::decode_particle(&message.body).is_err());
                        invalid += 1;
                        continue;
                    }
                    let h = PassiveObjectHeader::decode(&message.body)?;
                    for cut in [false, true] {
                        if cut {
                            message.body.truncate(22);
                        }
                        let expected = original(&h, &message);
                        let new = PlayerCharacter::accepts_moving_payload(&h, &message.body);
                        assert_eq!(expected.is_err(), new.is_err());
                        let result = new.ok();
                        assert_eq!(expected.ok(), result);
                        if cut {
                            assert!(Bullet::decode_particle(&message.body).is_err());
                        }
                        if secondary == owner && index == 21007 {
                            assert_eq!(result, Some(true));
                        }
                        if secondary == [u16::MAX, 0] && index == 23010 && !cut && size == 2 {
                            assert_eq!(result, Some(owner[0] == APC_NETWORK));
                        }
                        counts[match result {
                            None => 0,
                            Some(false) => 1,
                            Some(true) => 2,
                        }] += 1;
                    }
                }
            }
        }
    }
    assert!(counts.iter().all(|n| *n > 0));
    assert_eq!(invalid, 28);
    assert_eq!(counts.iter().sum::<i32>(), 168);
    println!("P7 particle {counts:?} {invalid}");
    Ok(())
}
