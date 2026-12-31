//! 使用同一角色连续换装，供 Python 与原角色虚表查询对照。
use super::*;
use crate::jobs::player::PlayerCharacter;
use std::collections::BTreeMap;

/// 遍历各职业有耐久的武器子类型，依次检查穿戴、损坏和卸下。
#[test]
fn weapon_sub_type_transitions() -> Result<()> {
    let empty = EquipmentBonuses::default();
    assert_eq!(empty.weapon_sub_type(), -1);
    assert_eq!(empty.weapon(), None);
    assert!(empty.weapon_index().is_err());
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    for job in 0..6 {
        let (_, doc) = Document::for_job(&pvf, job)?;
        let default = rules.collect(&pvf, &catalog, job, &[])?;
        let mut player =
            PlayerCharacter::load_job(&pvf, job, [0.; 3], default.weapon_index()?, 0, 60, 0)?;
        assert_eq!(player.getWeaponSubType(), default.weapon_sub_type());
        assert_eq!(Some(player.weapon()), default.weapon());
        let mut samples = BTreeMap::new();
        for (&id, equ) in &catalog.0 {
            if equ.slot == 9 && equ.allows_job(job) && !equ.usable(0) {
                let kind = equ
                    .parameters
                    .as_ref()
                    .and_then(|p| p.sub_type)
                    .context("weapon")?;
                samples.entry(kind).or_insert(id);
            }
        }
        assert!(!samples.is_empty());
        for (kind, id) in samples {
            for durability in [1, 0] {
                let worn = EquippedItem {
                    slot: 9,
                    id,
                    additional: 0,
                    attribute: 0,
                    durability,
                    look: default.weapon_id,
                    enchant: 0,
                    enhance_type: 0,
                    enhance_value: 0,
                    avatar_sockets: vec![],
                };
                let bonus = rules.collect(&pvf, &catalog, job, &[worn])?;
                player.change_weapon(&pvf, &doc, bonus.weapon_index()?)?;
                assert_eq!(bonus.weapon_sub_type(), kind);
                assert_eq!(player.getWeaponSubType(), kind);
                assert_eq!(Some(player.weapon()), bonus.weapon());
                assert_eq!(bonus.mastery.broken_weapon, durability == 0);
                if durability == 0 {
                    assert_eq!(bonus.weapon_id, default.weapon_id);
                    assert_eq!(bonus.weapon_kind, default.weapon_kind);
                }
                println!(
                    "weapon {:?}",
                    (
                        job,
                        id,
                        durability,
                        player.getWeaponSubType(),
                        bonus.weapon_id
                    )
                );
            }
        }
        let removed = rules.collect(&pvf, &catalog, job, &[])?;
        player.change_weapon(&pvf, &doc, removed.weapon_index()?)?;
        assert_eq!(player.getWeaponSubType(), default.weapon_sub_type());
        assert_eq!(Some(player.weapon()), removed.weapon());
        let before = player.weapon();
        assert!(player.change_weapon(&pvf, &doc, 256).is_err());
        assert_eq!(player.weapon(), before);
        println!(
            "weapon {:?}",
            (job, 0, 0, player.getWeaponSubType(), removed.weapon_id)
        );
    }
    Ok(())
}

/// 核对名称表的原下标、保留列和男女神枪手共表，尤其防止同编号跨职业命中。
#[test]
fn weapon_sub_type_codes() {
    use crate::character::weapon::*;
    use WeaponSubType::*;
    let rows: &[(u8, &[WeaponSubType])] = &[
        (
            0,
            &[
                Swordman(SwordmanWeapon::ShortSword),
                Swordman(SwordmanWeapon::Katana),
                Swordman(SwordmanWeapon::Blunt),
                Swordman(SwordmanWeapon::GreatSword),
                Swordman(SwordmanWeapon::Sword),
                Swordman(SwordmanWeapon::LightSword),
            ],
        ),
        (
            1,
            &[
                Fighter(FighterWeapon::Knuckle),
                Fighter(FighterWeapon::Gauntlet),
                Fighter(FighterWeapon::Claw),
                Fighter(FighterWeapon::BoxingGlove),
                Fighter(FighterWeapon::Blunt),
                Fighter(FighterWeapon::Tonfa),
            ],
        ),
        (
            2,
            &[
                Gunner(GunnerWeapon::Revolver),
                Gunner(GunnerWeapon::AutomaticPistol),
                Gunner(GunnerWeapon::Rifle),
                Gunner(GunnerWeapon::HandCannon),
                Gunner(GunnerWeapon::Bowgun),
            ],
        ),
        (
            3,
            &[
                Mage(MageWeapon::Spear),
                Mage(MageWeapon::Pole),
                Mage(MageWeapon::Wand),
                Mage(MageWeapon::Staff),
                Mage(MageWeapon::Broom),
            ],
        ),
        (
            4,
            &[
                Priest(PriestWeapon::Cross),
                Priest(PriestWeapon::Rosary),
                Priest(PriestWeapon::Totem),
                Priest(PriestWeapon::Scythe),
                Priest(PriestWeapon::BattleAxe),
            ],
        ),
    ];
    for &(job, row) in rows {
        for (index, &weapon) in row.iter().enumerate() {
            assert_eq!(WeaponSubType::from_native(job, index as i32), Some(weapon));
            assert_eq!(weapon.native_code(), index as i32);
            if let Gunner(_) = weapon {
                assert_eq!(WeaponSubType::from_native(5, index as i32), Some(weapon));
            }
        }
        for invalid in [-1, row.len() as i32, 256] {
            assert_eq!(WeaponSubType::from_native(job, invalid), None);
        }
    }
    assert_eq!(WeaponSubType::from_native(6, 0), None);
    assert_ne!(
        Swordman(SwordmanWeapon::Blunt),
        Fighter(FighterWeapon::Claw)
    );
}

/// 4DEB40 的实际武器与 46B821 的默认件分开，按原 EQU 穿齐碧玉重甲并切换骨戒。
#[test]
fn phase11_broken_weapon_and_set() -> Result<()> {
    use crate::combat::damage::*;
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut worn = [30227, 11253, 13253, 15250, 19251, 17250, 24081]
        .into_iter()
        .map(|id| -> Result<_> {
            Ok(EquippedItem {
                id, slot: catalog.get(id)?.slot, durability: 1, additional: 0,
                attribute: 0, look: 0, enchant: 0, enhance_type: 0, enhance_value: 0,
                avatar_sockets: vec![],
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let job = (0..6).find(|&j| catalog.0[&worn[0].id].allows_job(j)).unwrap();
    let intact = rules.collect(&pvf, &catalog, job, &worn)?;
    assert!(intact.weapon_physical > 0);
    worn[0].durability = 0;
    let broken = rules.collect(&pvf, &catalog, job, &worn)?;
    assert!(broken.mastery.broken_weapon);
    assert!(broken.sets.iter().any(|s| s.item == 11253 && s.count == 0));
    assert_eq!(broken.worn_ids[WEAPON_SLOT], 0);
    assert_eq!(broken.modifiers[WEAPON_SLOT].item_index, Some(30227));
    assert_eq!(broken.weapon_physical, intact.weapon_physical);
    assert_eq!(broken.weapon_strength, intact.weapon_strength);
    let empty = rules.collect(&pvf, &catalog, job, &worn[1..])?;
    assert_eq!(broken.weapon_id, empty.weapon_id);
    assert_eq!((empty.weapon_physical, empty.weapon_strength), (0, 0));
    let only_set = rules.collect(&pvf, &catalog, job, &worn[..worn.len() - 1])?;
    let mut player = PlayerCharacter::load_job(&pvf, job, [0.; 3], intact.weapon_index()?, 0, 60, 0)?;
    let r = &mut player.runtime;
    r.resources.statuses.mode = 3;
    let a = &r.attributes;
    let mut hit = DamageCalculationInput {
        attack: crate::attack::AttackInfo { damage: 1000., damage_reaction: 1, ..Default::default() },
        attacker: AttackerDamageProperties::initial_character(a, 0x111, a.level)?,
        defender: DefenderDamageProperties::initial_character(a, 0x111, a.level)?,
        event: DamageEvent::initial_character(0, 100, false, true),
        rules: DamageRules::load(&pvf)?,
    };
    hit.event.counter_attack = true;
    hit.event.target_rate_categories[0] = false;
    // 30227 的增量先写武器实例。破损时其余两件仍读取该值，本件不进主人面板。
    let base = [intact.weapon_physical, intact.weapon_strength];
    let own = base.map(|v| v / 5);
    let later = std::array::from_fn::<_, 2, _>(|i| (base[i] + own[i]) / 2);
    for (bonuses, applies_weapon, pieces) in [
        (&intact, true, 2), (&broken, false, 2), (&only_set, false, 1),
        (&empty, false, 0), (&intact, true, 2),
    ] {
        bonuses.install_attacks(&mut r.resources);
        let expected = std::array::from_fn::<_, 2, _>(|i| {
            pieces * later[i] + if applies_weapon { own[i] } else { 0 }
        });
        for body in [true, false, true] {
            let mut input = hit.clone();
            r.apply_equipment_hit(&mut input, [0; 3], body, !body, None);
            let actual = [
                input.attacker.weapon_attack[0] - hit.attacker.weapon_attack[0],
                input.attacker.strength - hit.attacker.strength,
            ];
            assert_eq!(actual, if body { expected.map(|v| v as f32) } else { [0.; 2] });
        }
    }
    Ok(())
}
