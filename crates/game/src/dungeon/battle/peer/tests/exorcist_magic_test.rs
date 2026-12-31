//! 6A7F7F 至 6A7FD5。怪物控制席的致死通知交给第二席的实际施放人。
use super::*;

/// 炼狱原僵尸 210。用有效 15、05、13、HP、1A 将击杀恢复与本次有效接触关联。
#[test]
fn exorcist_magic_party_kill() -> Result<()> {
    let (pvf, room, mut host, group) = purgatory::fixture(3401, 1, 32)?;
    let mut guest = Battle::load(pvf, purgatory::maps(), &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    let id = [0x111, 22];
    let make = |local| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(pvf, 4, [180., 60., 0.], 0, 0, 60, 3)?;
        p.runtime.network_identity = Some(id);
        p.runtime.controlling = local;
        p.runtime.damage.clock = || 0;
        p.skill_environment.controlling = local;
        p.skill_environment.network_identity = Some(id);
        p.objects.install_scene(id, !local, [].into());
        p.install_skills(pvf, &[[38, 1]])?;
        let magic = &mut p.priest_actions.exorcist.as_mut().unwrap().magic;
        magic.expect_nirvana(&mut p.runtime, &mut p.skill_environment)?;
        magic.nirvana(&mut p.runtime, &mut p.skill_environment, &mut p.objects)?;
        Ok(p)
    };
    let (mut owner, mut replica) = (make(true)?, make(false)?);
    let mut wire = vec![];
    owner.objects.publish_creations(1, &mut wire)?;
    assert!(replica.receive_exorcist_magic(&wire[0].body, 1, 0)?);
    let mut hit = None;
    for t in (10..4000).step_by(10) {
        for p in [&mut owner, &mut replica] {
            p.runtime.resources.now_ms = t;
            p.objects.advance(t, p.runtime.position(), true)?;
        }
        wire.clear();
        owner.objects.publish_creations(1, &mut wire)?;
        wire.extend(owner.objects.take_messages());
        for msg in &wire {
            if msg.opcode == SET_STATE {
                replica
                    .objects
                    .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, t)?;
            }
        }
        let o = &owner.objects.instances[0];
        if o.attack_enabled
            && o.received_state == Some(3)
            && let Some(&bounds) = o.attack_box_slice().first()
        {
            let attacker = o.network_identity().unwrap();
            let at = o.position();
            for battle in [&mut host, &mut guest] {
                let m = &mut battle.monsters[0];
                assert!(crate::combat::target_kind::is_undead_devil_or_spirit(
                    &m.display().categories
                ));
                m.set_master(Some(11), 0);
                m.position = at.map(|n| n as f32);
                m.hp = 1;
            }
            hit = Some(crate::global::network::SendHitObjectPacket(
                &mut owner,
                attacker,
                host.monsters[0].identity(),
                CollisionBox::from_bounds(bounds),
                false,
            ));
            break;
        }
    }
    let h = hit.context("missing 24009 contact")?;
    assert!(guest.receive_hit(&mut owner, h.clone())?);
    assert!(!guest.monsters[0].accept_nirvana_kill(11, id));
    assert!(host.receive_hit(&mut replica, HitPacket::decode_body(&h.encode_body())?)?);
    assert!(!host.receive_hit(&mut replica, h)?);
    assert!(owner.runtime.damage.delayed.is_empty());
    assert_eq!(host.monsters[0].hp, 0);
    assert_eq!(replica.runtime.damage.delayed.len(), 2);
    wire.clear();
    let m = &mut host.monsters[0];
    for report in m.take_damage_reports() {
        m.publish_damage_report(report, &mut wire);
    }
    m.collect(
        [0x111, 11],
        [0; 2],
        owner.runtime.resources.now_ms,
        &mut wire,
    )?;
    let mut accepted = 0;
    for msg in wire {
        match msg.opcode {
            HP_DAMAGE => {
                guest.receive_damage(
                    11,
                    HpDamagePacket::decode_body(&msg.body)?,
                    &room.collision,
                )?;
            }
            SET_HP => {
                guest.receive_object(
                    11,
                    ObjectMessage::Hp(HpPacket::decode_body(&msg.body)?),
                    &room.collision,
                )?;
            }
            CHANGE_SKILL_EFFECT => {
                let p = SkillEffectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!((p.identity, p.skill), (id, 38));
                let receiver = &mut guest.monsters[0];
                assert!(!receiver.accept_nirvana_kill(22, id));
                assert!(!receiver.accept_nirvana_kill(11, [0x111, 11]));
                assert!(receiver.accept_nirvana_kill(11, id));
                assert!(!receiver.accept_nirvana_kill(11, id));
                assert!(owner.nirvana_kill()?.is_some());
                accepted += 1;
            }
            _ => {}
        }
    }
    assert_eq!((accepted, owner.runtime.damage.delayed.len()), (1, 2));
    Ok(())
}
