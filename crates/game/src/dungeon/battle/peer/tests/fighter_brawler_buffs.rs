//! 挑衅的 1A 由施法席发送，持有受体的另一个席位同样按附加对象时限回收。
use super::*;
use crate::{
    action::{Key, Kind},
    character::{StateRequest, active_status::ActiveStatus, state::CharacterState},
};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillTargetPacket};

/// 同一只洛兰怪物分别走控制者、观察者的属性消费者，主动解除只计一个效果。
#[test]
fn fighter_brawler_provocation_monster_peer() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut guest = Battle::load(a, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    let source = [0x111, 11];
    let mut wire = std::collections::VecDeque::new();
    for (b, local) in [(&mut host, true), (&mut guest, false)] {
        let monster = &mut b.monsters[0];
        monster.set_master(Some(22), 0);
        monster.animation.advance(0)?;
        let victim = monster
            .object_candidate()
            .context("missing Lorien target")?;
        let mut caster = victim;
        caster.position[0] -= 50;
        caster.network = Some(source);
        caster.key = Key::Character(source);
        caster.kind = Kind::Character(1);
        caster.team = Some(0);
        let mut p =
            PlayerCharacter::load_job(a, 1, caster.position.map(|v| v as f32), 0, 0, 60, 3)?;
        p.install_skills(a, &[[44, 1]])?;
        p.runtime.network_identity = Some(source);
        p.runtime.controlling = local;
        p.runtime.physics.locally_controlled = local;
        p.objects
            .install_scene(source, !local, [caster, victim].into());
        p.update(0, &Default::default(), None)?;
        let base = monster.resistance(ActiveStatus::Poison);
        let miss = monster.attack_stuck_penalty();
        let identity = monster.identity();
        // 两次 05 完成后分别交付 1A。第二次应替换第一次的失误率、抗性子项和时限。
        for now in [0, 500] {
            p.runtime.resources.now_ms = now;
            for (state, arguments) in [
                (CharacterState::Buff, vec![44]),
                (CharacterState::Standing, vec![]),
            ] {
                p.receive_state(&StateRequest {
                    state,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
            let mut out = vec![];
            p.apply_state_notification(Some(&mut out))?;
            if local {
                let packet = out
                    .iter()
                    .find(|m| m.opcode == CHANGE_SKILL_EFFECT)
                    .context("missing 1A")?;
                let packet = SkillTargetPacket::decode_body(&packet.body)?;
                assert_eq!(packet.targets, [identity]);
                wire.push_back(packet);
            } else {
                assert!(out.iter().all(|m| m.opcode != CHANGE_SKILL_EFFECT));
                assert!(p.receive_skill_targets(wire.pop_front().unwrap())?);
            }
            b.deliver_area_changes(std::iter::once(&mut p))?;
        }
        let monster = &mut b.monsters[0];
        assert_eq!(monster.attack_stuck_penalty() - miss, 30.);
        assert_eq!(monster.resistance(ActiveStatus::Poison), base - 3);
        assert_eq!(monster.native_ai_mode.mode, 9);
        assert!(monster.sight.is_none());
        if local {
            monster.advance_equipment(10499, false)?;
            assert_eq!(monster.resistance(ActiveStatus::Poison), base - 3);
            monster.advance_equipment(10500, false)?;
        } else {
            assert!(monster.remove_one_dispellable());
            assert!(!monster.remove_one_dispellable());
        }
        monster.advance_doll_layers(if local { 10500 } else { 501 })?;
        assert_eq!(monster.sight, Some(1));
        assert_eq!(monster.resistance(ActiveStatus::Poison), base);
        assert_eq!(monster.attack_stuck_penalty(), miss);
    }
    Ok(())
}
