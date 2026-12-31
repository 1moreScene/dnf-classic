//! 37 控制者发送 24008，怪物控制者通过同一 13 接收路径写入 HP。
use super::*;
use crate::{character::StateRequest, jobs::priest::PriestState};

/// 洛兰怪物共用同一角色、模板、随机种子和物理位置。只替换本次对象的运行时类别，确保看到受击端实际扣血。
#[test]
fn monk_apparition_hurricane_categories() -> Result<()> {
    let (a, room, mut owner_battle, party) = fixture()?;
    let maps = MapCatalog::load(&a)?;
    owner_battle.install_control(22, Some(party.clone()), 0);
    let owner = [0x111, 22];
    let mut local = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 2, 0, 60, 2)?;
    let mut observer = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 2, 0, 60, 2)?;
    for (p, controls) in [(&mut local, true), (&mut observer, false)] {
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = controls;
        p.runtime.physics.locally_controlled = controls;
        p.runtime.resources.facing = MovementDirection::Right;
        p.runtime.damage.clock = || 0;
        p.objects.install_scene(owner, !controls, [].into());
        p.install_skills(&a, &[[37, 1]])?;
        p.update(0, &Default::default(), None)?;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(PriestState::HurricaneOfJudgement),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
    }
    let mut now = 0;
    while local.objects.instances.is_empty() && now < 3000 {
        now += 10;
        for p in [&mut local, &mut observer] {
            p.update(now, &Default::default(), None)?;
        }
    }
    let mut out = vec![];
    local.objects.publish_creations(1, &mut out)?;
    assert_eq!(out.len(), 1);
    let obj = StationaryObjectPacket::<13>::decode_body(&out[0].body)?;
    assert_eq!(obj.index, 24008);
    assert!(observer.receive_monk_object(&out[0].body, 1, now)?);
    assert!(!observer.receive_monk_object(&out[0].body, 1, now)?);
    let s3 = local.runtime.skills.skills[&37]
        .static_data(3, Some(&mut local.skill_environment.modifier));
    assert_eq!(
        i32::from(u16::from_le_bytes(obj.data[6..8].try_into()?)),
        s3
    );
    let m = &mut owner_battle.monsters[0];
    m.set_master(Some(11), now);
    m.hp = 100000;
    m.animation.advance(now)?;
    let [x, y, _] = m.position();
    let (contact_x_bits, contact_remaining) = crate::combat::hit_dispatch::quantize_hit_contact(
        crate::collision::CollisionBox::from_bounds([x, y, 30, 2, 2, 2]),
    );
    let hit = HitPacket {
        attacker: obj.identity,
        target: m.identity(),
        contact_x_bits,
        contact_remaining,
        random_seed: 109,
        stuck: false,
    };
    assert!(m.receive_attack(
        &mut local,
        &hit,
        false,
        &owner_battle.rules,
        &mut owner_battle.effects,
        None
    )?);
    assert_eq!(m.hp, 100000);
    let initial = local.objects.instances[0]
        .attack
        .as_ref()
        .unwrap()
        .damage_rate_percent;
    let replay = HitPacket::decode_body(&hit.encode_body())?;
    let mut damage = |cats: &[usize], rate: f32| -> Result<i32> {
        let mut host = Battle::load(&a, &maps, &room, false, 0)?;
        host.install_control(11, Some(party.clone()), 0);
        let m = &mut host.monsters[0];
        m.set_master(Some(11), now);
        m.hp = 100000;
        m.animation.advance(now)?;
        let mut display = m.display().clone();
        display.categories = cats.to_vec();
        m.dynamic_display = Some(Box::new(display));
        let o = &mut observer.objects.instances[0];
        o.history.reset_for_attack();
        o.attack.as_mut().unwrap().damage_rate_percent = rate;
        assert!(host.receive_hit(&mut observer, replay.clone())?);
        let hp = host.monsters[0].hp;
        assert!(hp < 100000);
        assert!(!host.receive_hit(&mut observer, replay.clone())?);
        assert_eq!(hp, host.monsters[0].hp);
        assert_eq!(
            observer.objects.instances[0]
                .attack
                .as_ref()
                .unwrap()
                .damage_rate_percent,
            rate
        );
        Ok(100000 - hp)
    };
    let base = damage(&[], initial)?;
    let selected = damage(&[], initial * (s3 as f32 * 0.01))?;
    assert!(selected > base);
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../docs/pvf-script/evidence/monk-apparition.json"
    ))?;
    for row in fixture["categories"].as_array().unwrap() {
        let cats: Vec<usize> = serde_json::from_value(row[0].clone())?;
        let expected = if row[1] == 1 { selected } else { base };
        assert_eq!(damage(&cats, initial)?, expected, "{cats:?}");
    }
    Ok(())
}

/// 圣拳连击的同一受体，每段只触发一次 24025 和一次 24007，第三段后单独消费真实的追击 13。
#[test]
fn monk_apparition_corkscrew_combo() -> Result<()> {
    use crate::character::casting::Casting;
    let (a, room, mut client, party) = fixture()?;
    let maps = MapCatalog::load(&a)?;
    let mut host = Battle::load(&a, &maps, &room, false, 0)?;
    client.install_control(22, Some(party.clone()), 0);
    host.install_control(11, Some(party), 0);
    let owner = [0x111, 22];
    for b in [&mut client, &mut host] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.hp = 100000;
        m.animation.advance(0)?;
    }
    let target = client.monsters[0]
        .object_candidate()
        .context("inactive target")?;
    let [x, y, z] = target.position;
    let mut local = PlayerCharacter::load_job(&a, 4, [(x - 55) as f32, y as f32, 0.], 2, 0, 60, 2)?;
    let mut remote =
        PlayerCharacter::load_job(&a, 4, [(x - 55) as f32, y as f32, 0.], 2, 0, 60, 2)?;
    for (p, controls) in [(&mut local, true), (&mut remote, false)] {
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = controls;
        p.runtime.physics.locally_controlled = controls;
        p.runtime.resources.facing = MovementDirection::Right;
        p.runtime.damage.clock = || 0;
        p.objects.install_scene(owner, !controls, [target].into());
        p.install_skills(&a, &[[16, 10], [31, 1], [35, 5], [36, 1]])?;
        p.runtime.resources.motions.setCarryWeapon(false);
        let skill = &p.runtime.skills.skills[&35];
        let args = Casting::arguments(
            35,
            skill.casting_time(&mut p.skill_environment),
            skill.static_data(1, Some(&mut p.skill_environment)),
            3,
        );
        for (state, arguments) in [
            (CharacterState::Casting, args.to_vec()),
            (CharacterState::Casting, vec![1]),
            (
                CharacterState::for_job(PriestState::GorgeousCombination),
                vec![],
            ),
        ] {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
    }
    let (contact_x_bits, contact_remaining) = crate::combat::hit_dispatch::quantize_hit_contact(
        crate::collision::CollisionBox::from_bounds([x, y, z + 30, 8, 8, 8]),
    );
    let mut now = 0;
    let mut identities = std::collections::BTreeSet::new();
    let mut last = None;
    let target_id = target.network.unwrap();
    for (step, frame) in [1, 4, 9].into_iter().enumerate() {
        loop {
            now += 5;
            assert!(now < 2000);
            for p in [&mut local, &mut remote] {
                p.update(now, &Default::default(), None)?;
            }
            if local
                .runtime
                .resources
                .motions
                .motion_snapshot()
                .unwrap()
                .frame
                >= frame
            {
                break;
            }
        }
        let hit = HitPacket {
            attacker: owner,
            target: target_id,
            contact_x_bits,
            contact_remaining,
            random_seed: 109 + step as u16,
            stuck: true,
        };
        let m = &mut client.monsters[0];
        assert!(m.receive_attack(
            &mut local,
            &hit,
            false,
            &client.rules,
            &mut client.effects,
            None
        )?);
        assert!(!m.receive_attack(
            &mut local,
            &hit,
            false,
            &client.rules,
            &mut client.effects,
            None
        )?);
        assert!(host.receive_hit(&mut remote, hit.clone())?);
        assert!(!host.receive_hit(&mut remote, hit)?);
        let mut wire = vec![];
        local.objects.publish_creations(1, &mut wire)?;
        assert_eq!(wire.len(), 2);
        for (message, id) in wire.iter().zip([24025, 24007]) {
            let (obj, _) = StationaryObjectPacket::<0>::decode_stationary_data(&message.body)?;
            assert_eq!(obj.index, id);
            assert!(identities.insert(obj.identity));
            assert!(remote.receive_monk_object(&message.body, 1, now)?);
            assert!(!remote.receive_monk_object(&message.body, 1, now)?);
            if obj.index == 24025 {
                last = Some(obj.identity);
            }
        }
        let mut echo = vec![];
        remote.objects.publish_creations(0, &mut echo)?;
        assert!(echo.is_empty());
    }
    let id = last.unwrap();
    let delay = local.runtime.skills.skills[&16].static_data(6, None);
    for time in [now, now + delay] {
        local
            .objects
            .advance(time, local.runtime.position(), true)?;
    }
    let object = local
        .objects
        .instances
        .iter_mut()
        .find(|o| o.peer_id == Some(id))
        .unwrap();
    let (bounds, _) = object
        .take_native_contact_for(target.key)
        .context("missing corkscrew attack")?;
    let (contact_x_bits, contact_remaining) =
        crate::combat::hit_dispatch::quantize_hit_contact(bounds);
    let hit = HitPacket {
        attacker: id,
        target: target_id,
        contact_x_bits,
        contact_remaining,
        random_seed: 125,
        stuck: false,
    };
    let m = &mut client.monsters[0];
    assert!(m.receive_attack(
        &mut local,
        &hit,
        false,
        &client.rules,
        &mut client.effects,
        None
    )?);
    assert_eq!(m.hp, 100000);
    assert!(host.receive_hit(&mut remote, hit.clone())?);
    let hp = host.monsters[0].hp;
    assert!(hp < 100000);
    assert!(!host.receive_hit(&mut remote, hit)?);
    assert_eq!(host.monsters[0].hp, hp);
    let mut nested = vec![];
    local.objects.publish_creations(1, &mut nested)?;
    assert!(nested.is_empty());
    Ok(())
}
