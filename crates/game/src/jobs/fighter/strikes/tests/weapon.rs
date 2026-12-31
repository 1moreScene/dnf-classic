//! 同一名格斗家换装后，沿用人物、武器追加层和原技能消费者。
use super::*;
use crate::character::equipment::EquipmentRules;
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{character::Document, equipment::Catalog};

/// 踢击和连击从实际角色取命中停顿、命中倍率及声音；武器动画沿主体同帧检查攻击框。
fn hit_info(a: &PlayerCharacter, wav: &str, pause: i32, scale: f32) {
    let r = &a.runtime;
    let attack = &r.resources.motions.attack;
    assert_eq!(attack.hit_wav, wav);
    assert_eq!(attack.hit_integer, pause);
    assert_eq!(attack.hit_scale, scale);
    assert_eq!(attack.hit_attack_type, 0);
    assert!(!attack.blood && attack.weapon_damage_apply);
    assert_eq!(
        r.movement.animation_rate,
        r.resources.attributes.attack_speed
    );
    let (key, clock) = r.resources.current_motion().unwrap();
    for i in 0..clock.clip.frames.len() {
        assert_eq!(r.resources.motions.weapon_attack_extent(key, i, false), 0);
    }
}

/// 空手和五类实物样本使用相同的 46EDF0 层装载、装备属性和武器表。拳套与 85 仅验证装载后的效果。
#[test]
fn fighter_strikes_equipped_weapon() -> Result<()> {
    let (pvf, report) = resources()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    let mut a = fighter(&pvf, 1, false)?;
    let mut times = Vec::new();
    for (slot, row) in report["weapons"].as_array().unwrap().iter().enumerate() {
        let id = row["id"].as_u64().unwrap() as u32;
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
        let mut equipment = rules.collect(
            &pvf,
            &catalog,
            1,
            if slot == 0 {
                &[]
            } else {
                std::slice::from_ref(&worn)
            },
        )?;
        assert_eq!(equipment.weapon_id, id);
        a.change_weapon(&pvf, &doc, equipment.weapon_index()?)?;
        assert_eq!(a.getWeaponSubType(), row["kind"].as_i64().unwrap() as i32);
        a.runtime.attributes = a.runtime.growth_attributes(&pvf, 60, 0)?;
        equipment.install_modifiers(&mut a.skill_environment.modifier);
        a.install_skills_with_equipment(
            &pvf,
            &[[6, 1], [17, 1], [84, 1], [85, 1], [86, 1]],
            &equipment.common.skills,
        )?;
        equipment.install_motion_layers(&pvf, &catalog, &mut a.runtime.resources)?;
        equipment.refresh_mastery(&mut a)?;
        equipment.install_attacks(&mut a.runtime.resources);
        equipment.apply(&mut a.runtime.attributes)?;
        a.on_attributes_changed(true, false)?;
        let speed = a.runtime.resources.attributes.attack_speed;
        let pause = row["pause"].as_i64().unwrap() as i32;
        let scale = row["scale"].as_f64().unwrap() as f32;
        let wav = row["wav"].as_str().unwrap();
        enter(
            &mut a,
            CharacterState::for_job(State::DamageLowKick),
            &[LOW],
        )?;
        hit_info(&a, "R_LOWKICK_HIT", pause, 1.2);
        enter(&mut a, CharacterState::Standing, &[])?;
        enter(&mut a, CharacterState::Jump, &[0, 0, 0])?;
        enter(&mut a, CharacterState::Jump, &[1, 0, 470])?;
        enter(&mut a, CharacterState::for_job(State::Stomp), &[])?;
        hit_info(&a, "R_AIRIAL_STAMP", 300, 1.5);
        enter(&mut a, CharacterState::Standing, &[])?;
        enter(&mut a, CharacterState::DashAttack, &[])?;
        for index in 0..4 {
            enter(
                &mut a,
                CharacterState::for_job(State::DashAfterDash),
                &[index],
            )?;
            let sounds = &report["84"]["1"][index as usize]["weapon_wav"];
            if index == 3 {
                assert_eq!(sounds.as_array().unwrap().len(), 0);
                hit_info(&a, "KICK_AX_HIT", pause, scale);
            } else {
                assert_eq!(sounds[0], 3);
                let (p, k) = if index == 1 {
                    (80, 2.5)
                } else {
                    (pause, scale)
                };
                hit_info(&a, wav, p, k);
            }
        }
        enter(&mut a, CharacterState::Standing, &[])?;
        enter(&mut a, CharacterState::for_job(State::EarthBreak), &[4])?;
        assert_eq!(a.runtime.movement.animation_rate, speed);
        let (key, clock) = a.runtime.resources.current_motion().unwrap();
        assert_eq!(key.index, 66);
        assert!(clock.clip.frames.iter().all(|f| f.attack_boxes.is_empty()));
        times.push((
            row["speed"].as_i64().unwrap(),
            speed,
            clock.GetFrameStartTime(4),
        ));
        enter(&mut a, CharacterState::Standing, &[])?;
    }
    for &(bonus, speed, time) in &times {
        for &(other, other_speed, other_time) in &times {
            assert_eq!(bonus.cmp(&other), speed.cmp(&other_speed), "{times:?}");
            assert_eq!(bonus.cmp(&other), other_time.cmp(&time), "{times:?}");
        }
    }
    Ok(())
}
