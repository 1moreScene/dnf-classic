use super::*;
use crate::combat::{character_hit::HitCharacter, hit_receive::HitCallback};
use crate::jobs::player::PlayerCharacter;
use crate::random::SeededRandom;

/// 固定时钟，令 92B830 的下一次余数恰好落在被测边界。
fn seed_for(remainder: u32) -> u32 {
    (0..)
        .find(|&seed| SeededRandom { seed }.next_value() % 1000 == remainder)
        .unwrap()
}

/// 通过实际穿戴和本体回调验证 33 请求，含技能通知、耗尽、远端和临界抽样。
#[test]
fn equipment_wear_callbacks() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    let pvf = crate::test_archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 0)?;
    let item = |id, slot| EquippedItem {
        id,
        slot,
        durability: 2,
        additional: 0,
        attribute: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let mut items = [item(27675, 9), item(10442, 11)];
    let bonuses = rules.collect(&pvf, &catalog, 0, &items)?;
    let mut p = PlayerCharacter::load_job(&pvf, 0, [0.; 3], bonuses.weapon_index()?, 0, 1, 0)?;
    bonuses.install_wear(&mut p.runtime, &doc)?;
    let mut table = p.runtime.resources.statuses.wear;
    assert_eq!(table.slots, (1 << 9) | (1 << 11));
    assert_eq!([table.rate(9), table.rate(11)], [8, 20]);
    table.gunner = true;
    assert_eq!(table.rate(9), 7);
    table.adjustment = [0.2, -0.95];
    assert_eq!(table.skill_rate(20, WeaponEffectType::None), 12);
    assert_eq!(table.skill_rate(20, WeaponEffectType::Physical), 14);
    assert_eq!(table.skill_rate(20, WeaponEffectType::Magical), 0);
    p.runtime.damage.clock = || 0;
    p.runtime.controlling = true;
    p.runtime.resources.motions.attack.weapon_damage_apply = true;
    for (draw, stuck, control, count) in [
        (7, false, true, 1),
        (8, false, true, 0),
        (0, true, true, 0),
        (0, false, false, 0),
    ] {
        p.runtime.controlling = control;
        p.runtime.damage.random.borrow_mut().seed = seed_for(draw);
        p.hit_notification(HitCallback::Attacker, stuck)?;
        assert_eq!(
            std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
            vec![9; count]
        );
    }
    p.runtime.controlling = true;
    // 679D6A 在 STUCK 后也尝试枪手武器。装备物件使用相同回调但不能再扣一次武器。
    let def = crate::passive_object::ObjectDefinition::load(&pvf, 5000)?;
    p.objects
        .create_stationary(def.into(), [0; 3], true, 0, 0, (0xf000, Some(17)))?;
    let o = &mut p.objects.instances[0];
    o.piercing_power = None;
    p.runtime.resources.statuses.wear.gunner = true;
    for (bullet, draw, count) in [(false, 0, 0), (true, 6, 1), (true, 7, 0)] {
        o.gunner_bullet = bullet;
        p.runtime.damage.random.borrow_mut().seed = seed_for(draw);
        crate::combat::character_hit::passive_attacker_hit(&mut p.runtime, o, true, || Ok(0))?;
        assert_eq!(
            std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
            vec![9; count]
        );
    }
    p.runtime.resources.statuses.wear.gunner = false;
    p.runtime.damage.random.borrow_mut().seed = seed_for(19);
    let attack = p.runtime.resources.motions.attack.clone();
    let response = DefenseResponse {
        kind: 0,
        damage_percent: 100,
    };
    p.runtime.defense_wear(
        &attack,
        DefenseResponse {
            kind: 2,
            ..response
        },
        false,
    );
    p.runtime.defense_wear(&attack, response, true);
    p.runtime.defense_wear(&attack, response, false);
    assert_eq!(
        std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
        [11]
    );
    // 普通受击也会磨损破甲异常范围以外的腰带，频道和对等端必须接受同一槽。
    let belt = item(16000, 15);
    rules
        .collect(&pvf, &catalog, 0, &[belt])?
        .install_wear(&mut p.runtime, &doc)?;
    p.runtime.damage.random.borrow_mut().seed = seed_for(19);
    p.runtime.defense_wear(&attack, response, false);
    let slots = std::mem::take(&mut p.runtime.resources.statuses.durability_requests);
    assert_eq!(slots, [15]);
    assert!(slots.into_iter().all(dnf_protocol::inventory::equipment_wear_slot));
    bonuses.install_wear(&mut p.runtime, &doc)?;
    p.runtime.damage.random.borrow_mut().seed = seed_for(11);
    p.runtime.skill_wear(20, WeaponEffectType::None);
    assert_eq!(
        std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
        [9]
    );
    p.install_skills(&pvf, &[[5, 1]])?;
    let skill = crate::character::skill_use::SkillUseNotification {
        skill: 5,
        level: 1,
        remaining_mp: 0,
        run_skill_hooks: false,
    };
    let rate = p
        .runtime
        .resources
        .statuses
        .wear
        .skill_rate(20, WeaponEffectType::Magical);
    assert!(rate > 0);
    for (draw, count) in [(rate - 1, 1), (rate, 0)] {
        p.runtime.damage.random.borrow_mut().seed = seed_for(draw as u32);
        p.receive_skill_use(&skill)?;
        assert_eq!(
            std::mem::take(&mut p.runtime.resources.statuses.durability_requests),
            vec![9; count]
        );
    }
    items[0].durability = 0;
    rules
        .collect(&pvf, &catalog, 0, &items)?
        .install_wear(&mut p.runtime, &doc)?;
    p.runtime.damage.random.borrow_mut().seed = seed_for(0);
    p.hit_notification(HitCallback::Attacker, false)?;
    assert!(p.runtime.resources.statuses.durability_requests.is_empty());
    assert_eq!(p.runtime.damage.random.borrow().seed, seed_for(0));
    Ok(())
}
