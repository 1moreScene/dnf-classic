//! 75B280、75F505 在角色控制席创建追击，洛兰怪物控制席通过 13 接受指定目标命中。
use super::*;
use crate::{
    character::{StateRequest, active_status::ActiveStatus},
    collision::CollisionBox,
    combat::hit_dispatch::quantize_hit_contact,
    skill::{SkillDataSource, SkillModification},
};

/// 用真实 67 第一段及两份 CHR 武器资料。只在测试内通过附加槽将 L2 提至可重复触发。
#[test]
fn exorcist_mastery_two_seats() -> Result<()> {
    let (a, room, _, party) = fixture()?;
    let maps = MapCatalog::load(&a)?;
    let owner = [0x111, 22];
    for (weapon, passive) in [(3, 82), (4, 83)] {
        let mut guest = Battle::load(&a, &maps, &room, false, 0)?;
        let mut host = Battle::load(&a, &maps, &room, false, 0)?;
        guest.install_control(22, Some(party.clone()), 0);
        host.install_control(11, Some(party.clone()), 0);
        let mut local = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], weapon, 0, 60, 3)?;
        let mut remote = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], weapon, 0, 60, 3)?;
        for (b, p, controls) in [
            (&mut guest, &mut local, true),
            (&mut host, &mut remote, false),
        ] {
            p.runtime.network_identity = Some(owner);
            p.runtime.controlling = controls;
            p.runtime.physics.locally_controlled = controls;
            p.objects.install_scene(owner, !controls, [].into());
            p.install_skills(&a, &[[67, 1], [passive, 5]])?;
            p.runtime.damage.clock = || 0;
            p.update(0, &Default::default(), None)?;
            p.runtime.resources.facing = MovementDirection::Right;
            p.receive_state(&StateRequest {
                state: CharacterState::NormalAttack,
                arguments: vec![0],
                priority: 1,
                sent: true,
            })?;
            assert!(p.runtime.resources.motions.attack.weapon_damage_apply);
            assert_eq!(p.runtime.resources.motions.attack.hit_attack_type, 1);
            p.skill_environment.modifier.slots[9]
                .appendage
                .push(SkillModification {
                    job: 4,
                    skill: passive.into(),
                    index: 2,
                    operation: 0,
                    amount: 1000,
                    source: SkillDataSource::LevelInfo,
                    mode: 3,
                });
            let m = &mut b.monsters[0];
            m.animation.advance(0)?;
            assert_eq!(m.master(), Some(11));
        }
        let m = &mut guest.monsters[0];
        let target = m.identity();
        let [x, y, _] = m.position();
        let (contact_x_bits, contact_remaining) =
            quantize_hit_contact(CollisionBox::from_bounds([x, y, 20, 12, 2, 10]));
        let body = HitPacket {
            attacker: owner,
            target,
            contact_x_bits,
            contact_remaining,
            stuck: false,
            random_seed: 109,
        };
        let hp = m.hp;
        assert!(m.receive_attack(
            &mut local,
            &body,
            false,
            &guest.rules,
            &mut guest.effects,
            None
        )?);
        assert_eq!(m.hp, hp);
        if weapon == 3 {
            // 14 的暴击位由受击方给出，错席无效，重发不得再次抽 L2。
            assert!(local.objects.instances.is_empty());
            let report = HpDamagePacket {
                attacker: owner,
                target,
                contact_x_bits,
                contact_remaining,
                damage: 1,
                applied: 1,
                hp: hp - 1,
                critical: true,
                additional: 0,
                response: 0,
            };
            let p = HpDamagePacket::decode_body(&report.message().body)?;
            assert!(!guest.receive_monster_damage(
                22,
                p,
                &room.collision,
                std::iter::once(&mut local),
                0
            )?);
            assert!(local.objects.instances.is_empty());
            assert!(guest.receive_monster_damage(
                11,
                p,
                &room.collision,
                std::iter::once(&mut local),
                0
            )?);
            guest.receive_monster_damage(11, p, &room.collision, std::iter::once(&mut local), 0)?;
        }
        let mut sent = vec![];
        local.objects.publish_creations(1, &mut sent)?;
        assert_eq!(sent.len(), 1);
        if weapon == 3 {
            let packet = StationaryObjectPacket::<14>::decode_body(&sent[0].body)?;
            assert_eq!(packet.index, 24027);
            assert!(remote.receive_skill_object(packet, 1, 0)?);
        } else {
            let packet = StationaryObjectPacket::<6>::decode_body(&sent[0].body)?;
            assert_eq!(packet.index, 24028);
            assert!(remote.receive_skill_object(packet, 1, 0)?);
        }
        let obj = &mut local.objects.instances[0];
        let (bounds, flags) = obj
            .take_native_contact_for(crate::action::Key::Monster(target))
            .unwrap();
        assert_eq!(flags, [0, 1]);
        obj.finish_native_contact_attempt()?;
        assert!(!obj.dead);
        let (contact_x_bits, contact_remaining) = quantize_hit_contact(bounds);
        let packet = HitPacket {
            attacker: obj.local_identity(),
            target,
            contact_x_bits,
            contact_remaining,
            stuck: false,
            random_seed: 123,
        };
        let p = HitPacket::decode_body(&packet.encode_body())?;
        let m = &mut host.monsters[0];
        m.hp = 100000;
        assert!(host.receive_hit(&mut remote, p.clone())?);
        let hp = host.monsters[0].hp;
        if weapon == 3 {
            assert!(
                host.monsters[0]
                    .statuses
                    .as_ref()
                    .is_some_and(|v| v.has(ActiveStatus::Bleeding))
            );
        } else {
            assert!(hp < 100000);
        }
        assert!(!host.receive_hit(&mut remote, p)?);
        assert_eq!(host.monsters[0].hp, hp);
    }
    Ok(())
}
