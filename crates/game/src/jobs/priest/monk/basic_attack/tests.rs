//! 7799D2 的七个动作与 7579A0 的第五击门槛都由原声明和当前修正共同决定。
use super::*;
use crate::{
    jobs::player::PlayerCharacter,
    skill::{SkillDataSource, SkillModification},
};

/// 反复进入相同动作、升降有效等级、换装、撤去附加后检查全帧，不允许多次扩框或误改受击框。
#[test]
fn monk_driver_mastery() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 4, [300., 300., 0.], 2, 0, 60, 2)?;
    p.install_skills(&a, &[[13, 1], [15, 1], [17, 1]])?;
    let m = &mut p.skill_environment.modifier;
    let r = &mut p.runtime;
    let rule = |skill, source, amount| SkillModification {
        job: 4,
        skill,
        index: 0,
        operation: 0,
        amount,
        source,
        mode: 14,
    };
    assert_eq!(table(r, m, 0).combo.0, COMBO);
    m.slots[9]
        .equipment
        .push(rule(17, SkillDataSource::StaticData, 1));
    assert_eq!(table(r, m, 0).combo.0, &COMBO[..3]);
    r.skills.skills.get_mut(&17).unwrap().level += 1;
    assert_eq!(table(r, m, 0).combo.0, COMBO);
    for motion in [41, 42, 43, 44, 20, 48, 49] {
        let body = r.resources.motions.load_extra(&a, motion, 0)?;
        r.resources.motions.setCurrentAnimation(Some(body))?;
        let original = r.resources.motions.getCurrentAnimation().unwrap().1.clip.clone();
        assert!(original.frames.iter().any(|f| !f.attack_boxes.is_empty()));
        let (threshold, column) = match motion {
            20 => (1, 4),
            48 | 49 => (2, 6),
            _ => (0, 0),
        };
        let required = r.skills.skills[&AURA].static_data(threshold, None);
        for (level, modified) in [
            (required - 1, false),
            (required, true),
            (required, true),
            (10, false),
            (0, false),
        ] {
            r.skills.skills.get_mut(&AURA).unwrap().level = level;
            m.slots[9].appendage.clear();
            if modified {
                m.slots[9]
                    .appendage
                    .push(rule(15, SkillDataSource::LevelInfo, 11));
            }
            battle_aura(r, m, motion)?;
            let current = &r.resources.motions.getCurrentAnimation().unwrap().1.clip;
            if level < required {
                assert!(std::sync::Arc::ptr_eq(&original, current));
                continue;
            }
            let value = |i| r.skills.skills[&AURA].level_data(i, level, None);
            for (before, after) in original.frames.iter().zip(&current.frames) {
                assert_eq!(before.damage_boxes, after.damage_boxes);
                assert_eq!(before.attack_boxes.len(), after.attack_boxes.len());
                for (&[x, y, z, w, d, h], &expanded) in
                    before.attack_boxes.iter().zip(&after.attack_boxes)
                {
                    let side = value(column + 1);
                    let bottom = if motion == 44 { value(3) } else { 0 };
                    let top = if motion == 43 { value(2) } else { 0 };
                    let right = value(column) + if modified && column == 0 { 11 } else { 0 };
                    assert_eq!(
                        expanded,
                        [
                            x,
                            y - side,
                            z - bottom,
                            w + right,
                            d + 2 * side,
                            h + top + bottom
                        ]
                    );
                }
            }
        }
    }
    Ok(())
}
