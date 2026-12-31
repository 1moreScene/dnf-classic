//! 角色场景表重读与技能学习使用不同的资源装配边界。
use crate::jobs::player::PlayerCharacter;
use anyhow::Result;
use dnf_pvf::{Archive, parameter::EtcParameterDocument};
use std::sync::Arc;

/// 场景切换补装双枪并保留技能实例，但不替角色详情装配 G 系或觉醒。重复刷新不得重置同一实例。
#[test]
fn phase6_gunner_scene_and_skill_load() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let table = Arc::new(
        EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?.pvp_equalization()?,
    );
    let mut p = PlayerCharacter::load_job(&a, 5, [300., 210., 0.], 0, 0, 60, 3)?;
    let rows = [[79, 1], [96, 1], [100, 1]];
    p.load_skill_instances(&a, rows.iter().map(|s| i32::from(s[0])))?;
    for [id, rank] in rows {
        p.runtime
            .skills
            .skills
            .get_mut(&i32::from(id))
            .unwrap()
            .set_learned_level(i32::from(rank));
    }
    assert!(p.gunner_actions.twin.is_none());
    assert!(p.gunner_actions.gseries.is_none());
    assert!(p.gunner_actions.at_mechanic.is_none());
    p.install_pvp_skills(&a, &table, &[])?;
    let twin = std::ptr::from_ref(p.gunner_actions.twin.as_deref().unwrap());
    assert!(p.gunner_actions.gseries.is_none());
    assert!(p.gunner_actions.at_mechanic.is_none());
    p.install_skills(&a, &rows)?;
    let series = std::ptr::from_ref(p.gunner_actions.gseries.as_deref().unwrap());
    let g0 = std::ptr::from_ref(p.gunner_actions.at_mechanic.as_deref().unwrap());
    let count = p.effects.animations.len();
    for _ in 0..2 {
        p.install_pvp_skills(&a, &table, &[])?;
        p.install_skills(&a, &rows)?;
        assert!(std::ptr::eq(
            twin,
            p.gunner_actions.twin.as_deref().unwrap()
        ));
        assert!(std::ptr::eq(
            series,
            p.gunner_actions.gseries.as_deref().unwrap()
        ));
        assert!(std::ptr::eq(
            g0,
            p.gunner_actions.at_mechanic.as_deref().unwrap()
        ));
        assert_eq!(p.effects.animations.len(), count);
    }
    Ok(())
}
