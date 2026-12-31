//! 状态请求只参与本次仲裁。05h 的提交、接收和确认仍按原有顺序执行。
use crate::{
    character::{StateRequestQueue, state::CharacterState},
    jobs::JumpFrames,
};

/// A1011 为本端控制的活动对象请求切换状态。返回请求是否入队，入队时尚未切换状态。
pub fn AddSetStatePacketActiveObject(
    queue: &mut StateRequestQueue,
    state: CharacterState,
    arguments: Vec<i32>,
    priority: i32,
    controlling: bool,
) -> bool {
    AddSetStatePacketCollisionObject(queue, state, arguments, priority, controlling, false)
}

/// A1307 请求切换碰撞对象的状态，返回请求是否入队。`force` 可跳过控制权检查，仍受优先级和怪物待死亡状态限制。
pub fn AddSetStatePacketCollisionObject(
    queue: &mut StateRequestQueue,
    state: CharacterState,
    arguments: Vec<i32>,
    priority: i32,
    controlling: bool,
    force: bool,
) -> bool {
    queue.addSetStatePacket(state, arguments, priority, controlling, force)
}

/// A1162 返回该职业跳跃动作开始上升的帧号。
pub fn GetJumpUpStartFrame(frames: JumpFrames) -> i32 {
    frames.getJumpUpStartFrame()
}
/// A1163 返回该职业跳跃动作开始下落的帧号。
pub fn GetJumpDownStartFrame(frames: JumpFrames) -> i32 {
    frames.getJumpDownStartFrame()
}
/// A1164 返回该职业跳跃动作开始落地的帧号。
pub fn GetJumpLandStartFrame(frames: JumpFrames) -> i32 {
    frames.getJumpLandStartFrame()
}

/// A1013 返回角色当前的暂停类型。查询单个动画是否暂停请用 `IsPause`。
pub fn GetPauseType(
    movement: &crate::character::movement_control::MovementControlState,
) -> crate::character::state::PauseKind {
    movement.pause_kind
}

/// A1060 返回角色当前所处的受击或倒地阶段。
pub fn GetDownState(
    action: &crate::character::action_entry::CommonActionState,
) -> crate::character::state::DamagePhase {
    action.getDownState()
}

/// A1023 设置怪物是否允许普通抓取。允许后仍须满足本次攻击的其他抓取条件。
pub fn SetGrabable(grab_disabled: &mut bool, allowed: bool) {
    *grab_disabled = !allowed;
}

/// A1159 将对象的世界时钟推进到指定时刻，返回累计毫秒数。受击停顿期间仍计时，完全暂停期间停止计时。
pub fn GetObjectWorldTime(
    clock: &mut crate::character::regeneration::RegenerationClock,
    now: i32,
) -> anyhow::Result<i32> {
    clock.advance(now)
}
/// A1059 根据暂停类型暂停或恢复对象的世界时钟。只有完全暂停才会停表。
pub fn SetPause(
    clock: &mut crate::character::regeneration::RegenerationClock,
    kind: crate::character::state::PauseKind,
    now: i32,
) -> anyhow::Result<()> {
    clock.set_pause(kind, now)
}

/// A1138 返回应用延迟死亡效果后的 HP。本端控制的存活角色触发该效果后，HP 保持为 1，直到效果解除。
pub(crate) fn HoldAndDelayDie(
    actor: &mut crate::character::runtime::CharacterRuntime,
    value: i32,
) -> i32 {
    if super::object::IsMyControlObject(actor)
        && !actor.hp.dead
        && let Some(delay) = &mut actor.common_skills.deferred_death
    {
        delay.intercept(value)
    } else {
        value
    }
}
