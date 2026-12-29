//! 真实角色资料和技能表，输出供 Python 逐项与原程序比较。
use super::*;
use crate::{attack::AttackInfo, jobs::player::PlayerCharacter};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{Archive, KeyMaterial, equipment::Catalog};
use serde_json::json;

/// 关闭装备本身的数值，只保留本次附加能力。倍率从零开始以便逐位比较。
fn fields(m: &EquipmentMastery, player: &PlayerCharacter) -> Result<Vec<i32>> {
    let mut a = player.runtime.attributes.clone();
    a.reset_values();
    let base = [
        "[hp max]",
        "[mp max]",
        "[physical attack]",
        "[physical defense]",
        "[magical attack]",
        "[magical defense]",
        "[hit recovery]",
    ];
    let rates = [
        "[mp max]",
        "[mp regen speed]",
        "[move speed]",
        "[attack speed]",
        "[cast speed]",
    ];
    for tag in rates {
        a.set_multiplier(tag, 0.)?;
    }
    m.apply(&mut a)?;
    let mut values = vec![];
    for tag in base {
        values.push(a.get(tag)?.base);
    }
    values.push(a.equipment_defense[0].base);
    for tag in rates {
        values.push(a.get(tag)?.multiplier.to_bits() as i32);
    }
    for n in [a.critical_hit[0], a.critical_hit[1], a.stuck_on_attack] {
        values.push(n.to_bits() as i32);
    }
    Ok(values)
}

/// 所有职业的通用、职业专属、重叠和未学习状态，单件、混穿、整套及耐久为零。
#[test]
fn equipment_mastery_tables() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let probe = std::env::var_os("DNF_MASTERY_COMPARE").is_some();
    for job in 0..6 {
        let mut player = PlayerCharacter::load_job(&pvf, job, [0.; 3], 0, 0, 60, 0)?;
        let mut all = vec![];
        for kind in 0..5 {
            for &id in candidates(job, kind) {
                all.push([id as u8, 1]);
            }
        }
        player.install_skills_with_equipment(&pvf, &all, &[])?;
        for kind in 0..5 {
            let ids = candidates(job, kind);
            for selected in std::iter::once(&[][..])
                .chain(ids.iter().map(std::slice::from_ref))
                .chain(std::iter::once(ids))
            {
                for s in player.runtime.skills.skills.values_mut() {
                    s.level = i32::from(selected.contains(&s.index));
                }
                for count in [1, 5, 0] {
                    let mut worn = vec![];
                    let mut m = EquipmentMastery::default();
                    for i in 0..5 {
                        let ty = if count == 0 { (kind + i) % 5 } else { kind };
                        let grade = 12 + 7 * i as i32;
                        let upgrade = 2 + i as u8;
                        let broken = count == 0 && i == 2;
                        if count != 0 && i >= count {
                            worn.push(None);
                            continue;
                        }
                        worn.push(Some((ty, grade, upgrade, broken)));
                        if !broken {
                            m.weights[ty].add(11 + i as u8, grade, upgrade);
                        }
                    }
                    m.refresh(
                        job,
                        None,
                        &player.runtime.skills,
                        &mut player.skill_environment.modifier,
                    )?;
                    assert!(!m.refresh(
                        job,
                        None,
                        &player.runtime.skills,
                        &mut player.skill_environment.modifier
                    )?);
                    let result = fields(&m, &player)?;
                    if selected.is_empty() && kind < 3 && count > 0 {
                        assert_eq!(result, [0; 16]);
                    }
                    if probe {
                        println!("armor {}", json!([job, selected, worn, result]));
                    }
                }
            }
        }
        use WeaponSubType::*;
        let weapons: &[(WeaponSubType, u8)] = match job {
            0 => &[
                (Swordman(SwordmanWeapon::ShortSword), 12),
                (Swordman(SwordmanWeapon::Katana), 13),
                (Swordman(SwordmanWeapon::Blunt), 15),
                (Swordman(SwordmanWeapon::GreatSword), 14),
                (Swordman(SwordmanWeapon::LightSword), 4),
            ],
            1 => &[(Fighter(FighterWeapon::Claw), 45)],
            2 | 5 => &[(Gunner(GunnerWeapon::HandCannon), 52)],
            3 => &[(Mage(MageWeapon::Spear), 35), (Mage(MageWeapon::Pole), 36)],
            4 => &[(Priest(PriestWeapon::Scythe), 82), (Priest(PriestWeapon::BattleAxe), 83)],
            _ => unreachable!(),
        };
        for &(weapon, id) in weapons {
            let kind = weapon.native_code();
            for level in [1, 5] {
                player.install_skills_with_equipment(&pvf, &[[id, level]], &[])?;
                let mut m = EquipmentMastery::default();
                m.refresh(
                    job,
                    Some(weapon),
                    &player.runtime.skills,
                    &mut player.skill_environment.modifier,
                )?;
                let w = m.weapon;
                let mut a = AttackInfo::default();
                w.install(&mut a);
                assert_eq!(
                    (a.stuck, a.critical_hit, a.active_status[0].status),
                    (0., 0., 18)
                );
                a.weapon_damage_apply = true;
                w.install(&mut a);
                let values = [
                    w.power[0],
                    w.power[1],
                    w.attack_speed,
                    a.critical_hit,
                    a.stuck,
                ]
                .map(|f| f.to_bits() as i32);
                if probe {
                    println!(
                        "weapon {}",
                        json!([
                            job,
                            kind,
                            id,
                            level,
                            values,
                            a.active_status.iter().find(|s| s.status != 18).map(|s| (
                                s.status,
                                s.probability.to_bits(),
                                s.level,
                                s.duration,
                                s.parameters[0]
                            ))
                        ])
                    );
                }
                if matches!(job, 2 | 5) {
                    use crate::skill::{SkillDataSource, SkillModification};
                    let modifier = &mut player.skill_environment.modifier;
                    let rate = w.draw_rate.unwrap();
                    modifier.slots[9].equipment.push(SkillModification {
                        job: job.into(),
                        skill: 52,
                        index: 0,
                        operation: 0,
                        amount: 100,
                        source: SkillDataSource::LevelInfo,
                        mode: 14,
                    });
                    m.refresh(job, Some(weapon), &player.runtime.skills, modifier)?;
                    assert!((m.weapon.draw_rate.unwrap() - rate - 0.1).abs() < f32::EPSILON);
                    assert_eq!(m.weapon.power, w.power);
                    modifier.slots[9].equipment.pop();
                }
                if job == 1 {
                    assert_eq!(a.active_status[0].status, 11);
                    let old = a.active_status[0].clone();
                    w.install(&mut a);
                    assert_eq!(a.active_status[0].probability, old.probability * 2.);
                    assert_eq!(a.active_status[0].parameters.len(), 1);
                }
                for other in [None, WeaponSubType::from_native(job, kind + 1)] {
                    m.refresh(
                        job,
                        other,
                        &player.runtime.skills,
                        &mut player.skill_environment.modifier,
                    )?;
                    assert_eq!(m.weapon, WeaponMastery::default());
                }
                m.broken_weapon = true;
                m.refresh(
                    job,
                    Some(weapon),
                    &player.runtime.skills,
                    &mut player.skill_environment.modifier,
                )?;
                assert_eq!(m.weapon, WeaponMastery::default());
            }
        }
    }
    Ok(())
}

/// 通过真实 EQU、强化位、角色初始技能及详情覆盖重算，旧装备不能残留。
#[test]
fn equipment_mastery_worn() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = super::super::equipment::EquipmentRules::load(&pvf)?;
    let mut player = PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let equ = catalog.get(13200)?;
    let mut piece = EquippedItem {
        slot: equ.slot,
        id: 13200,
        additional: 0,
        attribute: 3,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let collect = |items: &[EquippedItem]| rules.collect(&pvf, &catalog, 0, items);
    let mut bonuses = collect(std::slice::from_ref(&piece))?;
    let mut plain = player.runtime.attributes.clone();
    bonuses.apply(&mut plain)?;
    bonuses.refresh_mastery(&mut player)?;
    let mut mastered = player.runtime.attributes.clone();
    bonuses.apply(&mut mastered)?;
    assert_eq!(
        mastered.equipment_defense[0].base - plain.equipment_defense[0].base,
        10
    );
    player.install_skills_with_equipment(&pvf, &[], &[])?;
    bonuses.refresh_mastery(&mut player)?;
    let mut unlearned = player.runtime.attributes.clone();
    bonuses.apply(&mut unlearned)?;
    assert_eq!(
        unlearned.equipment_defense[0].base,
        plain.equipment_defense[0].base
    );
    assert!(unlearned.action_speed("[attack speed]")? < plain.action_speed("[attack speed]")?);
    piece.durability = 0;
    for worn in [&[piece][..], &[][..]] {
        let mut b = collect(worn)?;
        assert!(!b.refresh_mastery(&mut player)?);
    }
    player.install_skills_with_equipment(&pvf, &[[27, 1], [12, 1]], &[])?;
    assert_eq!(player.runtime.skills.skills[&12].level, 2);
    assert_eq!(player.runtime.skills.skills[&13].level, 0);
    Ok(())
}

/// 5BE366/5BE38E 的两次写入分别影响动作攻速与 ATK 命中停顿，重置返回原默认一。
#[test]
fn noirpera_fighter_armor_attack_pause_attribute()->Result<()> {
    let pvf=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&KeyMaterial::default())?;
    let player=PlayerCharacter::load_job(&pvf,1,[0.;3],0,0,60,0)?;
    let mut attributes=player.runtime.attributes.clone();
    attributes.reset_values();
    ArmorChange {attack:0.125,..Default::default()}.apply(&mut attributes)?;
    assert_eq!(attributes.get("[attack speed]")?.multiplier,1.125);
    assert_eq!(attributes.attack_hit_pause_attribute,1.125);
    attributes.reset_values();
    assert_eq!(attributes.attack_hit_pause_attribute,1.);
    Ok(())
}

/// 漫游皮甲优先于基础皮甲。改变静态列后，经部位权重、品级和强化进入最终角色属性。
#[test]
fn gunner_ranger_leather() -> Result<()> {
    let pvf = Archive::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"), &Default::default())?;
    for job in [2, 5] {
        let mut player = PlayerCharacter::load_job(&pvf, job, [0.; 3], 0, 0, 60, 1)?;
        player.install_skills(&pvf, &[[55, 1], [185, 1]])?;
        let mut weight = ArmorWeight::default();
        weight.add(13, 37, 9);
        for [attack, critical, strength, scale] in [[120, 80, 16, 10], [240, 120, 24, 20]] {
            let skills = &mut player.runtime.skills;
            let data = &mut skills.skills.get_mut(&55).unwrap().data.static_data;
            data[0] = attack;
            data[1] = critical;
            data[4] = strength;
            data[5] = scale;
            let effect = ArmorChange::read(job, 1, weight, skills)?;
            let mut actor = player.runtime.attributes.clone();
            let before = actor.critical_hit[0];
            let pause = actor.attack_hit_pause_attribute;
            effect.apply(&mut actor)?;
            assert_eq!(actor.critical_hit[0], before + critical as f32 / 40.);
            assert_eq!(actor.attack_hit_pause_attribute, pause + attack as f32 * 0.25 * 0.001);
            assert_eq!(effect.strength, strength / 4 + scale);
        }
    }
    Ok(())
}
