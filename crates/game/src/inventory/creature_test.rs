//! 同一份运行目录验证 7 号背包、出战状态与 532330 的两轮装备修正。
use super::*;
use crate::character::{attributes::CharacterAttributes, equipment::EquipmentRules};
use crate::inventory::*;
use dnf_protocol::avatar::{Cell, Command};
use dnf_protocol::inventory::{ARTIFACT_SLOTS, CREATURE_CONSUMABLE_SLOTS, CREATURE_SLOTS};

/// 详情行的 additional 在宠物本体上是实例号，不能按普通装备品质使用。
fn worn(slot: u8, id: u32) -> EquippedItem {
    EquippedItem {
        slot,
        id,
        additional: 1234,
        attribute: 0,
        durability: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    }
}

/// 19 号命令双向穿脱与三个分栏的同栏移动均按原始槽号收发。
#[test]
fn creature_inventory_move_packet() -> Result<()> {
    for (slot, target, id) in [
        (139, 19, 63000),
        (140, 20, 63501),
        (141, 21, 64000),
        (188, 22, 64501),
    ] {
        for equip in [true, false] {
            let cmd = Command::Move {
                bag: Cell {
                    slot,
                    id: if equip { id } else { 0 },
                },
                equipped: Cell {
                    slot: target,
                    id: if equip { 0 } else { id },
                },
            };
            let (opcode, body) = cmd.packet(42)?;
            assert!(cmd.creature_inventory());
            assert_eq!((opcode, body[0], body[11]), (19, 7, 3));
            assert_eq!(Command::parse(opcode, &body)?, (cmd, Some(42)));
        }
    }
    for (slot, target) in [(140, 19), (139, 20), (189, 22), (0, 23)] {
        let cmd = Command::Move {
            bag: Cell { slot, id: 63000 },
            equipped: Cell {
                slot: target,
                id: 0,
            },
        };
        assert!(cmd.packet(0).is_err());
    }
    for (slot, other, valid) in [
        (0, 139, true),
        (139, 140, false),
        (140, 188, true),
        (188, 189, false),
        (189, 237, true),
        (237, 238, false),
    ] {
        let cmd = Command::Swap {
            space: 7,
            source: Cell { slot, id: 1 },
            destination: Cell { slot: other, id: 0 },
        };
        assert_eq!(cmd.packet(11).is_ok(), valid);
    }
    Ok(())
}

/// 全部注册的宠物、蛋、胶囊、红蓝绿装备都必须走真实物品发放，跨栏空位不能借用。
#[test]
fn creature_inventory_catalog_and_stats() -> Result<()> {
    let archive = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&archive)?;
    let rules = EquipmentRules::load(&archive)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&archive, 0)?;
    let attributes = CharacterAttributes::from_level(&doc, 60, 0)?;
    let mut counts = [0; 6];
    for (&id, equ) in catalog.0.iter().filter(|(_, e)| e.slot >= 19) {
        let d = destination(&catalog, &archive, id)?;
        assert_eq!(
            d.claim_category(id, &Default::default()),
            Some(ClaimCategory::Creature)
        );
        let (space, item) = template(&catalog, &archive, id, 1234, 0)?;
        assert_eq!((space, d.space, d.stackable), (7, 7, false));
        let p = equ.parameters.as_ref().unwrap();
        if equ.slot == 19 {
            let kind = p.sub_type.unwrap();
            counts[kind as usize] += 1;
            assert_eq!(d.slots, CREATURE_SLOTS);
            assert_eq!(item.additional, 1);
            assert_eq!(cargo_item(&catalog, &archive, id).is_some(), kind != 0);
            if kind == 0 {
                let equip = [worn(19, id)];
                let stats = |alive| -> Result<_> {
                    let mut result = attributes.clone();
                    rules
                        .collect_with_creature(&archive, &catalog, 0, &equip, alive)?
                        .apply(&mut result)?;
                    Ok(result)
                };
                let live = stats(true)?;
                let dead = stats(false)?;
                assert!(
                    live.integer("[mp max]")? > dead.integer("[mp max]")?,
                    "pet {id}"
                );
                if id == 63025 {
                    assert_eq!(
                        live.integer("[inventory limit]")? - dead.integer("[inventory limit]")?,
                        10000
                    );
                }
            }
        } else {
            counts[usize::from(equ.slot) - 17] += 1;
            assert_eq!(d.slots, ARTIFACT_SLOTS);
            assert_eq!(item.additional, 1234);
            assert!(p.creature.is_some());
        }
    }
    assert_eq!(counts, [40, 29, 2, 27, 20, 5]);
    for id in [24, 25, 26] {
        let d = destination(&catalog, &archive, id)?;
        assert_eq!(
            (d.space, &d.slots, d.stackable),
            (7, &CREATURE_CONSUMABLE_SLOTS, true)
        );
        assert_eq!(
            d.claim_category(id, &Default::default()),
            Some(ClaimCategory::CreatureConsumable)
        );
    }
    for id in [63006, 63501] {
        let d = destination(&catalog, &archive, id)?;
        let (_, item) = template(&catalog, &archive, id, 100, 0)?;
        let count = d.slots.len() as u32;
        assert_eq!(
            plan(&d, &item, count, &Default::default())?.len(),
            count as usize
        );
        assert_eq!(try_plan(&d, &item, count + 1, &Default::default())?, None);
    }
    let booster = booster_info(&catalog, &archive, 160, unix_seconds())?;
    assert_eq!(booster.groups.iter().flat_map(|g| &g.choices).count(), 12);

    let faras = CreatureSkillInfo::load(&archive, 1)?.unwrap();
    let pentabas = CreatureSkillInfo::load(&archive, 2)?.unwrap();
    let phoenix = CreatureSkillInfo::load(&archive, 3)?.unwrap();
    assert!(!allows_artifact(&catalog, &archive, &faras, 4, 63501)?);
    assert!(allows_artifact(&catalog, &archive, &faras, 5, 63501)?);
    assert!(!allows_artifact(&catalog, &archive, &faras, 20, 64501)?);
    assert!(!allows_artifact(&catalog, &archive, &phoenix, 40, 63501)?);
    assert!(allows_artifact(&catalog, &archive, &pentabas, 20, 64501)?);
    let equipped = [
        worn(19, 63001),
        worn(22, 64500),
        worn(20, 63500),
        worn(21, 64000),
    ];
    let sum = |kind, level| ArtifactBonuses::collect(&catalog, &archive, kind, level, &equipped);
    assert_eq!(sum(&faras, 9)?, ArtifactBonuses::default());
    assert_eq!(sum(&faras, 10)?.physical_attack, 20);
    let staff = ArtifactBonuses::collect_slots(
        &catalog, &archive, &faras, 5, [(9, 33380), (20, 63501), (22, 64500)],
    )?;
    assert_eq!((staff.physical_attack, staff.magical_attack), (29, 150));
    assert_eq!(staff.skill_charge_time_rate, -4.9);
    let bonus = sum(&pentabas, 20)?;
    assert_eq!((bonus.physical_attack, bonus.magical_attack), (30, 30));
    assert_eq!(bonus.experience_amount_rate, 30.);
    assert_eq!(
        (bonus.physical_critical_hit, bonus.magical_critical_hit),
        (15., 15.)
    );
    assert_eq!(bonus.stuck, -6.);
    for value in [
        bonus.skill_consume_mp_rate,
        bonus.skill_charge_time_rate,
        bonus.skill_over_charge_time_rate,
    ] {
        assert!((value + 29.7).abs() < 0.00001, "{value}");
    }
    Ok(())
}
