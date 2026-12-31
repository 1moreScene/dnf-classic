//! 488CB8 拒绝新的武器操作，已通过的 487750 则可能在技能 53 的状态 8 内到达。
use super::*;

/// 两职业五枪型的 50 组更新，另检验卸下与同类手弩换穿。观察席在收到释放后才应用详情。
#[test]
fn gunner_switch_napalm_and_photon() -> Result<()> {
    use crate::character::{attributes::CharacterAttributes, equipment::EquipmentRules};
    use dnf_protocol::player::EquippedItem;
    let a = crate::test_archive()?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let weapons = [(31000, 0), (31301, 1), (31900, 2), (32200, 3), (31600, 4)];
    for job in [2, 5] {
        let (_, doc) = dnf_pvf::character::Document::for_job(&a, job)?;
        // 按正式换装顺序更新技能、属性、职业武器表与射击参数。
        let equip = |p: &mut PlayerCharacter, (id, kind): (u32, usize)| -> Result<()> {
            let worn = [EquippedItem {
                slot: 9,
                id,
                durability: 1,
                look: id,
                additional: 0,
                attribute: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            }];
            let worn = if id == 0 { &[][..] } else { &worn[..] };
            let mut gear = rules.collect(&a, &catalog, job, worn)?;
            if id == 0 {
                assert_eq!(gear.weapon_id, 31300);
            }
            assert_eq!(gear.weapon_index()?, kind);
            let mut attr = CharacterAttributes::from_level(&doc, 60, 4)?;
            gear.install_modifiers(&mut p.skill_environment.modifier);
            let skills: &[[u8; 2]] = if job == 2 {
                &[[53, 1]]
            } else {
                &[[53, 1], [57, 5], [99, 1]]
            };
            p.install_skills_with_equipment(&a, skills, &gear.common.skills)?;
            gear.refresh_mastery(p)?;
            gear.apply(&mut attr)?;
            p.change_weapon(&a, &doc, gear.weapon_index()?)?;
            EquipmentRules::install_worn_weapon_data(&catalog, worn, p)?;
            if id == 31708 {
                assert_eq!(p.gun_parameters().unwrap()[8], 65);
            }
            gear.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
            gear.install_attacks(&mut p.runtime.resources);
            p.runtime.attributes = attr;
            p.on_attributes_changed(true, false)?;
            Ok(())
        };
        for start in weapons {
            let same_type = (start.1 == 4).then_some((31708, 4));
            for kind in weapons.into_iter().chain([(0, 1)]).chain(same_type) {
                let actor = |remote| {
                    if job == 2 {
                        player(&a, 1, true, remote)
                    } else {
                        at_spitfire_photon::goddess(&a, remote, 1)
                    }
                };
                let (mut host, mut peer) = (actor(false)?, actor(true)?);
                equip(&mut host, start)?;
                equip(&mut peer, start)?;
                assert!(host.can_change_equipment(9));
                let mut keys = BindingInputContext::default();
                let (mut change, mut shots, mut release, mut spent) = (0, 0, 0, 0);
                for now in (10..=4000).step_by(10) {
                    sample(&mut host, &mut keys, now, change == 0 || now < change + 100)?;
                    peer.update(now, &Default::default(), None)?;
                    let mut out = vec![];
                    host.apply_notifications(Some(&mut out))?;
                    if let Some(items) = host.skill_environment.inventory.take_request() {
                        for item in items {
                            assert_eq!(item.id, 3037);
                            spent += item.amount;
                        }
                    }
                    if change == 0
                        && host
                            .skill_hold(53)
                            .is_some_and(|h| h.active && h.progress > 0.)
                    {
                        change = now;
                        assert!(!host.can_change_equipment(9));
                        assert!(host.can_change_equipment(10));
                        let progress = host.skill_hold(53).unwrap().progress;
                        equip(&mut host, kind)?;
                        assert!(host.skill_hold(53).unwrap().active);
                        assert_eq!(host.skill_hold(53).unwrap().progress, progress);
                    }
                    host.objects.publish_creations(0, &mut out)?;
                    host.objects.publish_removals(&mut out)?;
                    out.extend(host.objects.take_messages());
                    for msg in out {
                        if msg.opcode == SET_STATE {
                            let s = SetStatePacket::decode_body(&msg.body)?;
                            if Some([s.network_id, s.object_id]) == host.runtime.network_identity {
                                peer.receive_state(&StateRequest {
                                    state: CharacterState::from_native(s.state.into()),
                                    arguments: s.arguments,
                                    priority: 1,
                                    sent: true,
                                })?;
                            }
                        } else if msg.opcode == CHANGE_SKILL_EFFECT {
                            let packet = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                            assert_eq!(packet.skill, 53);
                            assert!(peer.receive_napalm_release(packet.clone())?);
                            // 在途详情不能清空已登记的 1Ah、再次授权释放或吞掉下一枚 15h。
                            equip(&mut peer, kind)?;
                            assert!(!peer.receive_napalm_release(packet)?);
                            release += 1;
                        } else if msg.opcode == CREATE_PASSIVE_OBJECT
                            && PassiveObjectHeader::decode(&msg.body)?.moving
                        {
                            let packet = Packet::decode_particle(&msg.body)?;
                            assert_eq!(packet.index, if job == 2 { BOMB } else { PHOTON });
                            assert!(peer.receive_napalm(packet.clone(), 0, now)?);
                            assert!(!peer.receive_napalm(packet, 0, now)?);
                            shots += 1;
                        }
                    }
                }
                assert!(change > 0);
                assert_eq!(
                    (spent, release, shots),
                    (2, 1, 1),
                    "{job} {start:?}→{kind:?}"
                );
                for actor in [&host, &peer] {
                    assert_eq!(
                        actor.runtime.action.state,
                        CharacterState::Standing,
                        "{job} {start:?}→{kind:?}"
                    );
                    assert!(actor.can_change_equipment(9));
                    assert!(actor.runtime.skill_effects.shooting_cast.is_none());
                    assert_eq!(actor.getWeaponSubType(), kind.1 as i32);
                }
            }
        }
    }
    Ok(())
}
