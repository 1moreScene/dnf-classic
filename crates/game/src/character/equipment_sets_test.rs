/// 实装两代地灵，检查技能以外的命中修正和受击条件都随装备快照替换。
#[test]
fn gravity_set_damage() -> Result<()> {
    use super::equipment::EquipmentRules;
    use crate::attack::AttackInfo;
    use crate::combat::{character_hit::InitialEnvironment, damage::*};
    use crate::jobs::player::PlayerCharacter;
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut player = PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let r = &mut player.runtime;
    let a = &r.attributes;
    let input = DamageCalculationInput {
        attack: AttackInfo {
            damage: 1000.,
            ..Default::default()
        },
        attacker: AttackerDamageProperties::initial_character(a, 0x111, a.level)?,
        defender: DefenderDamageProperties::initial_character(a, 0x111, a.level)?,
        event: DamageEvent::initial_character(0, 100, false, false),
        rules: DamageRules::load(&pvf)?,
    };
    for ids in [
        [10917, 14907, 12912, 18910, 16902],
        [10889, 14880, 12889, 18886, 16879],
    ] {
        let worn = ids.map(|id| EquippedItem {
            id,
            slot: catalog.0[&id].slot,
            durability: 1,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        // 默认武器也提供命中。以四件为基准，腰带本身没有速度、回避和命中。
        let mut partial = a.clone();
        rules
            .collect(&pvf, &catalog, 0, &worn[..4])?
            .apply(&mut partial)?;
        for count in [4, 5, 5, 4, 5] {
            let bonus = rules.collect(&pvf, &catalog, 0, &worn[..count])?;
            bonus.install_attacks(&mut r.resources);
            let mut attack = AttackInfo::default();
            for source in &r.resources.equipment_attacks {
                source.install(&mut attack);
            }
            let mut attrs = a.clone();
            bonus.apply(&mut attrs)?;
            assert_eq!(attack.stuck, attrs.equipment_stuck);
            let gain = if count == 5 { 2. } else { 0. };
            assert_eq!(attack.stuck, partial.equipment_stuck - gain);
            assert_eq!(attrs.hit_rate, partial.hit_rate + gain);
            assert_eq!(
                attrs.integer("[stuck resistance]")? - partial.integer("[stuck resistance]")?,
                (gain * 10.) as i32
            );
            for tag in ["[attack speed]", "[move speed]"] {
                let delta = attrs.get(tag)?.multiplier - partial.get(tag)?.multiplier;
                assert!((delta - gain * 0.01).abs() < 1e-6);
            }
            for kind in [0, 1] {
                let mut hit = input.clone();
                hit.attack.attack_type = kind;
                let before = hit.calculate(&mut InitialEnvironment)?.damage;
                r.resources
                    .equipment_damage
                    .defend(&mut hit, 100, 3, || Ok(100))?;
                assert_eq!(
                    hit.defender.flat_reduction,
                    [if count == 5 { 10. } else { 0. }; 2]
                );
                let after = hit.calculate(&mut InitialEnvironment)?.damage;
                assert_eq!(after < before, count == 5);
            }
        }
    }
    Ok(())
}
