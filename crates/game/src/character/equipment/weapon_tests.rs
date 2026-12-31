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
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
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
