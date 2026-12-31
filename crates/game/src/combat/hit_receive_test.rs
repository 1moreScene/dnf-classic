//! 通知分派保留 13h 接收路径的调用顺序及短路点。
use super::*;

/// 每阶段先来源后受体。两个归属重合也不得按接收者去重。
#[test]
fn owner_pairs_in_native_order() -> Result<()> {
    for target in [11, 22] {
        let mut trace = Vec::new();
        HitCallback::dispatch(11, target, |step, this, other| {
            trace.push((step.native_slot(), this, other));
            Ok(())
        })?;
        assert_eq!(
            trace,
            [
                (0x264, 11, target),
                (0x270, target, 11),
                (0x268, 11, target),
                (0x274, target, 11),
                (0x26c, 11, target),
                (0x278, target, 11),
            ]
        );
    }
    Ok(())
}

/// Rust 消费者返回错误时，停止在首个失败回调，不再执行后面的效果通知。
#[test]
fn failed_callback_stops_later_stages() {
    let mut calls = Vec::new();
    let result = HitCallback::dispatch(11, 22, |step, _, _| {
        calls.push(step);
        anyhow::ensure!(step != HitCallback::TargetBefore, "受体拒绝");
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(
        calls,
        [HitCallback::AttackerBefore, HitCallback::TargetBefore]
    );
}

/// 13h 三对回调中，只有攻击方的前置与后置阶段修改物件。双方身份相同也不影响选择。
#[test]
fn contact_modifier_phases() -> Result<()> {
    let mut phases = Vec::new();
    HitCallback::dispatch(7, 7, |stage, _, _| {
        if let Some(phase) = stage.attack_modifier_phase() {
            phases.push((stage.native_slot(), phase));
        }
        Ok(())
    })?;
    assert_eq!(phases, [
        (0x264, AttackModifierPhase::Before),
        (0x26c, AttackModifierPhase::After),
    ]);
    Ok(())
}
