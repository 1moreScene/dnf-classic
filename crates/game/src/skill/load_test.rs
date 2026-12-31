//! 60 手雷库存、间隔和角色时钟边界。
use crate::character::runtime::skill_on::SkillEffects;
use crate::jobs::gunner::ordnance::GRENADE_SKILLS;

/// 其余槽、空仓、本跳额度和整项技能冷却不由单个库存联动。
#[test]
fn independent_grenade_intervals() {
    let mut effects = SkillEffects::default();
    let [first, second, last] = GRENADE_SKILLS;
    assert!(effects.getSkillLoad(first - 1).is_none());
    assert!(effects.getSkillLoad(last + 1).is_none());
    let load = &mut effects.grenades[0];
    load.setStartCool(i32::MAX, 2);
    assert!(!load.isCooling(i32::MAX));
    load.reload(2);
    assert!(!load.decreaseLoadCount());
    assert_eq!(load.getEndCoolTime(), i32::MIN + 1);
    assert!(load.isCooling(i32::MIN));
    assert!(!load.isCooling(i32::MIN + 1));
    assert!(load.decreaseLoadCount());
    assert!(!load.isCooling(i32::MIN));
    assert_eq!(effects.getSkillLoad(second).unwrap().getEndCoolTime(), 0);
}

/// 换房保留装填并重置期限，整场退出清仓。
#[test]
fn leaving_and_room_transition() {
    let mut effects = SkillEffects::default();
    effects.grenades[2].reload(3);
    effects.reset_grenades(i32::MIN, false);
    let load = effects.getSkillLoad(GRENADE_SKILLS[2]).unwrap();
    assert_eq!(load.getRemainLoadNumber(), 3);
    assert_eq!(load.getEndCoolTime(), i32::MIN.wrapping_sub(1000));
    assert!(!load.isCooling(i32::MIN));
    effects.reset_grenades(1000, true);
    assert!(effects.grenades.iter().all(|load| load.getRemainLoadNumber() == 0 && load.getEndCoolTime() == 0));
}
