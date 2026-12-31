//! 寸拳施放者和怪物控制席分离的 13h、15h 重放。
use super::*;
use crate::{
    character::{StateRequest, state::CharacterState},
    collision::CollisionBox,
};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

/// 两份副本只交换正式命中与创建报文，保留各自的怪物和角色命中历史。
#[test]
fn fighter_striker_party_wave() -> Result<()> {
    let (pvf, _, mut host, group) = fixture()?;
    let (_, _, mut guest, _) = fixture()?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    let owner = [0x111, 22];
    let pos = host.monsters[0].position();
    let start = [(pos[0] - 30) as f32, pos[1] as f32, pos[2] as f32];
    let mut source = PlayerCharacter::load_job(&pvf, 1, start, 0, 0, 60, 2)?;
    let mut replica = PlayerCharacter::load_job(&pvf, 1, start, 0, 0, 60, 2)?;
    let mut allocator = actor(&pvf, 11, pos)?;
    for (p, b, local) in [
        (&mut source, &mut guest, true),
        (&mut replica, &mut host, false),
    ] {
        p.runtime.controlling = local;
        p.runtime.physics.locally_controlled = local;
        p.runtime.network_identity = Some(owner);
        p.objects.install_scene(owner, !local, [].into());
        p.install_skills(&pvf, &[[19, 1]])?;
        p.receive_state(&StateRequest {
            state: CharacterState::from_native(29),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        b.monsters[0].set_master(Some(11), 0);
    }
    let target = guest.monsters[0].identity();
    let bounds = CollisionBox::from_bounds([pos[0] - 5, pos[1] - 4, pos[2] + 20, 10, 8, 8]);
    let hit =
        crate::global::network::SendHitObjectPacketWithNoStuck(&mut source, owner, target, bounds);
    assert!(guest.monsters[0].receive_attack(
        &mut source,
        &hit,
        false,
        &guest.rules,
        &mut guest.effects,
        None
    )?);
    let packet = HitPacket::decode_body(&hit.encode_body())?;
    assert!(host.receive_hit(&mut replica, packet.clone())?);
    assert!(!host.receive_hit(&mut replica, packet.clone())?);
    assert!(source.objects.instances.is_empty() && replica.objects.instances.is_empty());
    let mut out = vec![];
    for _ in 0..2 {
        replica.objects.send_contact_children(
            11,
            passive_network(0),
            &mut allocator.objects,
            0,
            &mut out,
        )?;
    }
    assert_eq!(out.len(), 1);
    let wave = StationaryObjectPacket::<0>::decode_body(&out[0].body)?;
    assert_eq!(
        (wave.owner, wave.index, wave.parameter),
        (Some(owner), 21009, 325)
    );
    assert_eq!(wave.identity[0], passive_network(0));
    assert!(!source.objects.receive_body_contact(22, &wave, 0)?);
    assert!(source.objects.receive_body_contact(11, &wave, 0)?);
    assert!(!source.objects.receive_body_contact(11, &wave, 0)?);
    for p in [&source, &replica] {
        let o = &p.objects.instances[0];
        assert!(o.excludes_target(target));
        assert_eq!(o.network_identity(), Some(wave.identity));
        assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 325);
    }
    let hp = host.monsters[0].hp;
    assert!(!host.receive_hit(
        &mut replica,
        HitPacket {
            attacker: wave.identity,
            ..packet
        }
    )?);
    assert_eq!(host.monsters[0].hp, hp);
    let victim = host.monsters[0].instance_candidate();
    for (p, remote) in [(&mut source, false), (&mut replica, true)] {
        p.objects.install_scene(owner, remote, [victim].into());
        assert!(p.objects.instances[0].excludes_target(target));
        p.objects.install_scene(owner, remote, [].into());
        assert!(!p.objects.instances[0].excludes_target(target));
    }
    Ok(())
}
