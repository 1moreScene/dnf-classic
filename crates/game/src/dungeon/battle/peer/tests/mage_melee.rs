//! 真实房间中的 23029 登记、墙壁接触和生命周期。
use super::*;
use crate::{character::StateRequest, jobs::mage::MageState};
use dnf_protocol::peer::StationaryObjectPacket;

/// 两席分别从本次 05 的参数推算 15 附加区，不共享对象或命中历史。
#[test]
fn mage_melee_body_hit_peer() -> Result<()> {
    let (pvf, room, mut host, party) = placement_fixture(7106, 0, 60)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let mut local = PlayerCharacter::load_job(&pvf, 3, [320., 230., 0.], 4, 0, 60, 1)?;
    let mut remote = PlayerCharacter::load_job(&pvf, 3, [320., 230., 0.], 4, 0, 60, 1)?;
    let owner = [0x111, 11];
    for (b, p, controls) in [
        (&mut host, &mut local, true),
        (&mut guest, &mut remote, false),
    ] {
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = controls;
        p.objects.remote = !controls;
        p.install_skills(&pvf, &[[14, 1]])?;
        for arguments in [vec![0, 14], vec![1, 500]] {
            p.receive_state(&StateRequest {
                state: CharacterState::for_job(MageState::HandStrike),
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        let m = &mut b.monsters[0];
        m.begin_palm_flight(owner, p.palm_hit().context("missing palm hit")?);
        m.enter_reaction(State::Damage, vec![1, 0, 1, 400, 200], 100)?;
    }
    host.sync_body_hits(&mut local, true, 100)?;
    let msg = host.summons.created.last().context("missing 23029")?;
    let mut packet = StationaryObjectPacket::<27>::decode_body(&msg.body)?;
    assert_eq!(packet.index, 23029);
    assert_eq!(packet.data[23..], [50, 0, 246, 255]);
    packet.data[23] += 1;
    assert!(!guest.receive_palm_hit(&mut remote, 0, &packet.message().body, 100)?);
    assert!(guest.receive_palm_hit(&mut remote, 0, &msg.body, 100)?);
    assert!(!guest.receive_palm_hit(&mut remote, 0, &msg.body, 100)?);
    for (b, p) in [(&mut host, &mut local), (&mut guest, &mut remote)] {
        let m = &mut b.monsters[0];
        let o = p.objects.instances.last().unwrap();
        assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 50);
        assert!(o.history.objects.contains(&m.hit_key()));
        let rebound = m.body_rebound(0.).context("missing HandStrike rebound")?;
        assert_eq!(rebound[3..], [200, 500]);
        assert!(m.body_rebound(0.).is_none());
        b.sync_body_hits(p, true, 110)?;
        let o = p.objects.instances.last().unwrap();
        assert_eq!(o.attack.as_ref().unwrap().damage_bonus, -10);
        assert!(o.native_contact_only());
        assert!(o.attack_boxes().is_empty());
        b.monsters[0].switch(State::Waiting, 120)?;
        b.sync_body_hits(p, true, 120)?;
        assert!(p.objects.instances.iter().all(|o| o.dead));
    }
    // 736B01 的创建权随怪物控制者转移。另一席的角色仍拥有攻击资料与碰撞实例。
    for (b, p) in [(&mut host, &mut local), (&mut guest, &mut remote)] {
        let m = &mut b.monsters[0];
        m.set_master(Some(22), 125);
        m.begin_palm_flight(owner, p.palm_hit().unwrap());
        m.enter_reaction(State::Damage, vec![1, 0, 1, 400, 200], 130)?;
    }
    let count = host.summons.created.len();
    host.sync_body_hits(&mut local, true, 130)?;
    assert_eq!(host.summons.created.len(), count);
    let mut allocated = crate::passive_object::ObjectWorld::default();
    let mut out = Vec::new();
    let net = dnf_protocol::peer::passive_network(1);
    guest.send_palm_hits(&mut remote, &mut allocated, net, 130, &mut out)?;
    guest.send_palm_hits(&mut remote, &mut allocated, net, 130, &mut out)?;
    assert_eq!(out.len(), 1);
    let packet = StationaryObjectPacket::<27>::decode_body(&out[0].body)?;
    assert_eq!(packet.owner, Some(owner));
    assert_eq!(packet.identity[0], net);
    assert!(host.receive_palm_hit(&mut local, 1, &out[0].body, 130)?);
    assert_eq!(
        local.objects.instances.last().unwrap().network_identity(),
        Some(packet.identity)
    );
    Ok(())
}

/// 同队怪物属性、AI 和粒子共享三层上限，满层后先解除最早挂接的一份。
#[test]
fn mage_melee_whip_monster() -> Result<()> {
    let (pvf, _, mut b, _) = placement_fixture(7106, 0, 60)?;
    let mut p = PlayerCharacter::load_job(&pvf, 3, [320., 230., 0.], 4, 0, 60, 1)?;
    p.install_skills(&pvf, &[[20, 1]])?;
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(MageState::Swing),
        arguments: vec![20],
        priority: 1,
        sent: true,
    })?;
    let m = &mut b.monsters[0];
    for now in [10, 20, 30, 40] {
        m.attach_whip(p.whip_effect(true).unwrap(), now);
    }
    assert_eq!(m.changes.len(), 3);
    assert_eq!(m.equipment_value(0, 100), 109);
    assert_eq!(m.behavior_bonus().0, 9);
    assert_eq!(m.behavior_bonus().1, 30);
    assert_eq!(m.condition_chance(0, 1.), 1.03f32 * 1.03 * 1.03);
    assert!(m.remove_one_dispellable());
    assert_eq!(m.equipment_value(1, 100), 106);
    Ok(())
}
