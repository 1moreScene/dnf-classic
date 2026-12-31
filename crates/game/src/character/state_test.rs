//! 按原数值独立验证职业重号、未占用的编号及原参数编码。
use super::*;
use crate::character::{casting::Casting as CastingAction, damage::FallKind};
use crate::jobs::{
    fighter::FighterState, gunner::GunnerState, mage::MageState, priest::PriestState,
    swordman::state::SwordmanState,
};

/// 对已实现区间逐号往返，公共状态和职业表中的空位不能生成职业动作。
fn verify_job<J: JobState>(known: impl Fn(i32) -> bool) {
    for value in (-1..=255).chain([i32::MIN, i32::MAX]) {
        let state = CharacterState::from_native(value);
        assert_eq!(state.native_code(), value);
        assert_eq!(J::from_native(value).is_some(), known(value), "{value}");
        assert_eq!(state.job::<J>().is_some(), known(value), "{value}");
        if let Some(job) = state.job::<J>() {
            assert_eq!(CharacterState::for_job(job), state);
        }
    }
}

/// 两个枪手分用职业号并共用枪手状态。相同报文值进入不同职业有不同含义。
#[test]
fn native_job_state_ranges() {
    verify_job::<SwordmanState>(|n| matches!(n, 19..=54));
    verify_job::<FighterState>(|n| matches!(n, 19..=31 | 33..=61));
    verify_job::<GunnerState>(|n| matches!(n, 19..=55));
    verify_job::<MageState>(|n| matches!(n, 20..=37 | 39..=45));
    verify_job::<PriestState>(|n| matches!(n, 20..=53));
    let state = CharacterState::from_native(19);
    assert_eq!(state.job(), Some(SwordmanState::Guard));
    assert_eq!(state.job(), Some(GunnerState::Windmill));
    assert_eq!(state.job(), Some(FighterState::Crouch));
}

/// 原公共分派的顺序固定，无法识别的阶段和物品动作值必须原样保留。
#[test]
fn native_common_state_arguments() {
    use CharacterState::*;
    let states = [
        Standing,
        SittingMotion,
        SittingHold,
        Knockback,
        Damage,
        Dead,
        Jump,
        JumpAttack,
        NormalAttack,
        Down,
        Casting,
        Running,
        DashAttack,
        PickUp,
        Buff,
        QuickStanding,
    ];
    for (value, state) in states.into_iter().enumerate() {
        assert_eq!(CharacterState::from_native(value as i32), state);
    }
    for n in [-1, 99, i32::MAX] {
        assert_eq!(CastingStyle::from_native(n), CastingStyle::Unrecognized(n));
        assert_eq!(CastingStyle::from_native(n).native_code(), n);
        assert_eq!(FallKind::from_native(n).native_code(), n);
        assert_eq!(DamagePhase::from_native(n).native_code(), n);
    }
    assert_eq!(
        JumpPhase::Airborne.arguments(JumpMode::Alternate, 12),
        [1, 1, 12]
    );
    assert_eq!(FallKind::BouncePower.impact(-9, 36), [4, 0, 3, -9, 36]);
    assert_eq!(FallKind::Distance.recovery(), [4, 2, 0, 0, 0]);
    let item = CastingAction::item_arguments(CastingStyle::Set.native_code(), 123, 5, 6, 7);
    assert_eq!(&item[..6], &[0, 2, 123, 5, 6, 0]);
    assert_eq!(&item[8..], &[7, 7]);
}
