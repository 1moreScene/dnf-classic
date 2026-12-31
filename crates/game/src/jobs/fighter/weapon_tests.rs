//! 同一角色替换实际装备，核对 CHR 的武器声音、缺省命中、倍率和 EQU 对技能等级的修正。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{Archive, character::Document, equipment::Catalog};

/// bglove_illstepper 需要拳套掌握，作为转职后使用相同通用技能的样本，未改装备许可。
#[test]
fn fighter_weapon_tables_and_bonus_skills() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
    let base = p.runtime.attributes.clone();
    let learned = [[2, 1], [5, 1], [7, 1], [8, 1], [46, 1]];
    for (id, sub, hit, pause, scale, bonus, mp, cool) in [
        (0, 0, "R_KNUCKLEB_HIT", 85, 1., None, 2, 2699),
        (29018, 0, "R_KNUCKLEB_HIT", 85, 1., Some((7, 2)), 2, 2699),
        (29320, 1, "R_GUNTLETB_HIT", 120, 1.4, Some((46, 3)), 3, 3300),
        (29640, 2, "R_CLAWB_HIT", 70, 1., Some((2, 2)), 3, 3000),
        (29938, 5, "R_TONFAB_HIT", 90, 1.07, Some((5, 3)), 2, 3000),
        (0, 0, "R_KNUCKLEB_HIT", 85, 1., None, 2, 2699),
        (30212, 3, "R_KNUCKLEB_HIT", 80, 1., Some((8, 2)), 3, 2699),
    ] {
        if sub == 3 {
            p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 2)?;
        }
        let worn = EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut b = rules.collect(
            &pvf,
            &catalog,
            1,
            if id == 0 {
                &[]
            } else {
                std::slice::from_ref(&worn)
            },
        )?;
        if id == 0 {
            assert_eq!(b.weapon_id, 29000);
        }
        b.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&pvf, &learned, &b.common.skills)?;
        b.refresh_mastery(&mut p)?;
        let mut a = base.clone();
        b.apply(&mut a)?;
        p.change_weapon(&pvf, &doc, b.weapon_index()?)?;
        b.install_attacks(&mut p.runtime.resources);
        b.install_wear(&mut p.runtime, &doc)?;
        p.apply_growth_attributes(a)?;
        assert_eq!(p.getWeaponSubType(), sub);
        for [skill, _] in learned {
            let level = bonus
                .filter(|(n, _)| *n == skill)
                .map_or(1, |(_, level)| level);
            assert_eq!(
                p.runtime.skills.skills[&i32::from(skill)].level,
                level,
                "{id} {skill}"
            );
        }
        let s = &p.runtime.skills.skills[&2];
        assert_eq!(
            s.mp_cost(-1, Some(&mut p.skill_environment.owner()))?,
            mp,
            "{id}"
        );
        assert_eq!(
            s.cool_time(-1, Some(&mut p.skill_environment.owner()))?,
            cool,
            "{id}"
        );
        let s = &p.runtime.skills.skills[&8];
        assert_eq!(
            s.cool_time(-1, Some(&mut p.skill_environment.owner()))?,
            15000
        );
        assert_eq!(
            p.runtime.common_skills.passive[0].value,
            if id == 29018 { 400. } else { 200. }
        );
        for state in [
            FighterState::LiftUpper,
            FighterState::SingleKick,
            FighterState::Crouch,
            FighterState::CrouchAttack,
        ] {
            p.receive_state(&StateRequest {
                state: CharacterState::for_job(state),
                arguments: vec![],
                priority: 1,
                sent: false,
            })?;
            let r = &p.runtime;
            let atk = &r.resources.motions.attack;
            match state {
                FighterState::LiftUpper => {
                    assert_eq!(atk.hit_wav, hit);
                    assert_eq!(atk.hit_integer, 110);
                    assert_eq!(atk.blood, sub == 2);
                    assert_eq!(atk.hit_scale, scale);
                    assert_eq!(atk.lift_up, if id == 29938 { 387 } else { 350 });
                }
                FighterState::SingleKick => {
                    assert_eq!(atk.hit_wav, "KICK_AX_HIT");
                    assert_eq!(atk.hit_integer, pause);
                    assert_eq!(atk.hit_scale, scale);
                    assert!(!atk.blood);
                    assert_eq!(atk.push_aside, if id == 29320 { 420 } else { 400 });
                    assert_eq!(
                        r.movement.animation_rate,
                        r.resources.attributes.attack_speed
                    );
                }
                FighterState::CrouchAttack => {
                    assert_eq!(atk.damage_bonus, if id == 29640 { 111 } else { 100 });
                    assert_eq!(
                        r.movement.animation_rate,
                        r.resources.attributes.attack_speed
                    );
                }
                _ => {}
            }
        }
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: false,
        })?;
    }
    Ok(())
}
