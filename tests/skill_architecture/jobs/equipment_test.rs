//! 疾影手读取同一角色当下的有效等级及武器装备资料。
use crate::{
    global::skill::{GetLevelData, GetSkill},
    jobs::player::PlayerCharacter,
};
use anyhow::{Context, Result};
use dnf_pvf::{Archive, equipment::Catalog};

/// 77D3C0 在武器上只算一次当前等级倍率，非武器和未学习时仍用 EQU 冷却。
#[test]
fn fast_equip_current_level_and_slot() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let catalog = Catalog::load_runtime(&a)?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 1)?;
    let weapon = catalog
        .0
        .values()
        .find(|e| {
            e.slot == 9
                && e.parameters
                    .as_ref()
                    .and_then(|v| v.cool_time)
                    .is_some_and(|v| v > 0)
        })
        .context("weapon cool time")?;
    let duration = weapon.parameters.as_ref().unwrap().cool_time.unwrap();
    p.install_skills(&a, &[])?;
    assert_eq!(p.equipment_cool_time(weapon), duration);
    p.install_skills(&a, &[[37, 1]])?;
    let skill = GetSkill(&p.runtime.skills, 37).context("fast equip")?;
    assert!(skill.level > 0);
    let percent = GetLevelData(skill, 0, skill.level, Some(&mut p.skill_environment));
    let expected = duration.wrapping_mul(percent) / 100;
    assert_ne!(duration, expected);
    for _ in 0..2 {
        assert_eq!(p.equipment_cool_time(weapon), expected);
    }
    let other = catalog
        .0
        .values()
        .find(|e| {
            e.slot != 9
                && e.parameters
                    .as_ref()
                    .and_then(|v| v.cool_time)
                    .is_some_and(|v| v > 0)
        })
        .context("non-weapon cool time")?;
    assert_eq!(
        p.equipment_cool_time(other),
        other.parameters.as_ref().unwrap().cool_time.unwrap()
    );
    Ok(())
}
