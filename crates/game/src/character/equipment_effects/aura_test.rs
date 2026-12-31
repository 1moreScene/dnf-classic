/// 异界使用入场上限和本击实际装备两份读数。普通地下城不改变现有 HP/MP。
#[test]
fn status_icon_exorcism_combat() -> Result<()> {
    use crate::{
        attack::AttackInfo,
        combat::{
            character_hit::InitialEnvironment,
            damage::{
                AttackerDamageProperties, DamageCalculationInput, DamageEvent, DamageRules,
                DefenderDamageProperties,
            },
        },
        jobs::player::PlayerCharacter,
    };
    use dnf_pvf::town::dungeon::DungeonScript;
    let pvf = crate::test_archive()?;
    let mut player = PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let base = player.runtime.attributes.clone();
    let rule = DungeonScript::load(&pvf, 62)?.exorcism();
    let mut projection = StatusProjection::default();
    let hp = base.get("[hp max]")?.base;
    let mp = base.get("[mp max]")?.base;
    player.runtime.attributes.exorcism = 40;
    projection.set_exorcism(&mut player, rule, 0)?;
    assert_eq!(player.runtime.attributes.integer("[hp max]")?, hp / 2);
    assert_eq!(player.skill_environment.maximum_mp, mp / 2);
    assert_eq!(player.runtime.hp.value, base.stamina_value(hp / 2));
    assert_eq!(player.usage.mp.value, base.stamina_value(mp / 2));
    let rules = DamageRules::load(&pvf)?;
    for total in [40, 80, 120, 160, 0] {
        let mut gear = base.clone();
        gear.exorcism = total;
        projection.rebase(&mut gear)?;
        player.runtime.attributes = gear;
        let r = &player.runtime;
        let expected = rule.unwrap().multiplier(0, total);
        assert_eq!(r.attributes.integer("[hp max]")?, hp / 2);
        let mut input = DamageCalculationInput {
            attack: AttackInfo { damage: 5000., ..Default::default() },
            attacker: AttackerDamageProperties::from_attack_source(r, None)?,
            defender: DefenderDamageProperties::initial_character(&base, 0x111, 60)?,
            event: DamageEvent::initial_character(0, 100, false, false),
            rules: rules.clone(),
        };
        assert_eq!(input.attacker.exorcism_multiplier, Some(expected));
        let hit = input.calculate(&mut InitialEnvironment)?;
        input.attacker.exorcism_multiplier = None;
        let normal = input.calculate(&mut InitialEnvironment)?;
        assert!(normal.damage > 0);
        if expected != 1. {
            assert_ne!(hit.damage, normal.damage);
        }
        input.event.stage_damage_multiplier = Some(expected);
        assert_eq!(input.calculate(&mut InitialEnvironment)?, hit);
    }
    projection.set_exorcism(&mut player, rule, 0)?;
    assert_eq!(player.runtime.attributes.get("[hp max]")?.multiplier, rule.unwrap().multiplier(0, 0));
    player.runtime.hp.value = 1;
    projection.set_exorcism(&mut player, None, 0)?;
    assert_eq!(player.runtime.hp.value, 1);
    assert_eq!(player.runtime.attributes.exorcism_multiplier, None);
    assert_eq!(player.runtime.attributes.integer("[hp max]")?, base.integer("[hp max]")?);
    Ok(())
}
