//! 裂石破天在三套装备间复用相同的受击随机时钟，单独识别暴击与装备修正。
use super::*;
use crate::{
    combat::{character_hit::HitCharacter, hit_receive::HitCallback},
    random::INITIAL_GLOBAL_RANDOM_SEED,
};

/// 模拟同一帧的 timeGetTime，13h 通知内的 random_seed 仍按协议单独保留。
fn same_tick() -> u32 {
    0
}

/// 三次分别走真实 05、+264、+268 和 +274，除装备外保持攻击者与受体的时钟和初态一致。
#[test]
fn fighter_grappler_spike_same_clock() -> Result<()> {
    let a = archive()?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let damage = crate::combat::damage::DamageRules::load(&a)?;
    let death = [
        420505, 410505, 400505, 300095, 360095, 180095, 240095, 120095, 570030,
    ];
    let field = [
        420506, 410506, 400506, 300096, 360096, 180096, 240096, 120096, 570031,
    ];
    let ids = [TARGET, [0x111, 10003]];
    let bounds = CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]);
    let packet = dnf_protocol::peer::HitPacket {
        attacker: OWNER,
        target: ids[1],
        contact_x_bits: 410f32.to_bits(),
        contact_remaining: [300, 20, 1, 1, 1],
        stuck: false,
        random_seed: 123,
    };
    let mut losses = vec![];
    let mut criticals = vec![];
    for (items, direct, other) in [
        (&[][..], 570, 342),
        (&death[..], 740, 444),
        (&field[..], 513, 307),
    ] {
        let mut p = grappler(&a, 88, true)?;
        let mut target = grappler(&a, 88, true)?;
        target.runtime.network_identity = Some(ids[1]);
        let gear = rules.test_gear(&a, &catalog, 1, items)?;
        gear.install_modifiers(&mut p.skill_environment.modifier);
        targets(&mut p, &ids);
        for phase in [0, 1] {
            p.receive_state(&request(CharacterState::from_native(58), vec![phase]))?;
        }
        p.grab_resisted(
            TARGET,
            [410, 300, 0],
            MovementDirection::Right,
            false,
            bounds,
        )?;
        p.receive_state(&request(CharacterState::from_native(58), vec![2]))?;
        let s = &p.runtime.skills.skills[&22];
        let bonus = s.level_data(1, s.level, Some(&mut p.skill_environment.modifier));
        let area = other * (100 + bonus) / 100;
        for (id, expected) in [(ids[1], area), (TARGET, direct), (ids[1], area)] {
            p.body_hit_callback(
                HitCallback::AttackerBefore,
                id,
                [410, 300, 0],
                bounds,
                false,
                None,
                false,
            )?;
            assert_eq!(p.runtime.resources.motions.attack.damage, expected as f32);
        }
        for actor in [&mut p, &mut target] {
            actor.runtime.damage.clock = same_tick;
            actor.runtime.damage.random.borrow_mut().seed = INITIAL_GLOBAL_RANDOM_SEED;
        }
        let before = target.runtime.hp.value;
        let hit = crate::combat::character_hit::receive_initial_character_hit(
            &packet,
            &mut p,
            &mut target,
            &damage,
        )?;
        let loss = before - target.runtime.hp.value;
        let result = hit.damage.unwrap();
        assert!(hit.received && loss > 0);
        assert_eq!(result.damage, loss);
        losses.push(loss);
        criticals.push(result.critical);
    }
    eprintln!("裂石破天同帧三组扣血 {losses:?}，暴击 {criticals:?}");
    assert!(criticals.windows(2).all(|w| w[0] == w[1]), "{criticals:?}");
    assert!(losses[1] > losses[0] && losses[0] > losses[2], "{losses:?}");
    Ok(())
}
