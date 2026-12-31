//! 状态请求只参与本次仲裁。05h 的提交、接收和确认仍按原有顺序执行。
use crate::{
    character::{StateRequestQueue, state::CharacterState},
    jobs::JumpFrames,
};

/// A1011 活动对象按当前控制权提交，不能绕开控制检查。
pub fn AddSetStatePacketActiveObject(
    queue: &mut StateRequestQueue,
    state: CharacterState,
    arguments: Vec<i32>,
    priority: i32,
    controlling: bool,
) -> bool {
    AddSetStatePacketCollisionObject(queue, state, arguments, priority, controlling, false)
}

/// A1307 4FC5B0 显式强制位只影响控制权，待死亡保护和优先级仍由队列检查。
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

/// A1162 7A6AC0 取本次职业帧表的起跳帧。
pub fn GetJumpUpStartFrame(frames: JumpFrames) -> i32 {
    frames.getJumpUpStartFrame()
}
/// A1163 7A6AD0 取下落首帧。
pub fn GetJumpDownStartFrame(frames: JumpFrames) -> i32 {
    frames.getJumpDownStartFrame()
}
/// A1164 7A6AE0 取落地首帧。
pub fn GetJumpLandStartFrame(frames: JumpFrames) -> i32 {
    frames.getJumpLandStartFrame()
}

/// A1013 408750 读取角色当前对象暂停类型，动画实例暂停独立查询。
pub fn GetPauseType(
    movement: &crate::character::movement_control::MovementControlState,
) -> crate::character::state::PauseKind {
    movement.pause_kind
}

/// A1060 7A6FA0 读取受击阶段。进入倒地状态与落地后的恢复计时分别处理。
pub fn GetDownState(
    action: &crate::character::action_entry::CommonActionState,
) -> crate::character::state::DamagePhase {
    action.getDownState()
}

/// A1023 7A70A0 写入怪物的可抓取开关。忽略开关的攻击和其他资格检查仍由受击方分别处理。
pub fn SetGrabable(grab_disabled: &mut bool, allowed: bool) {
    *grab_disabled = !allowed;
}

/// A1159 4A7BD9、4A7C3B 读取本版对象 +80 世界时间的样本。受击造成的第一层停顿仍计时。
pub fn GetObjectWorldTime(
    clock: &mut crate::character::regeneration::RegenerationClock,
    now: i32,
) -> anyhow::Result<i32> {
    clock.advance(now)
}
/// A1059 4A7960 对象世界时钟的暂停分支。原时钟先结算旧状态，再判断是否跨过第二层。
pub fn SetPause(
    clock: &mut crate::character::regeneration::RegenerationClock,
    kind: crate::character::state::PauseKind,
    now: i32,
) -> anyhow::Result<()> {
    clock.set_pause(kind, now)
}

/// A1138 5D7EA0、5D81FC 仅控制端存活且仍有延迟死亡附着时截获致死请求。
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
