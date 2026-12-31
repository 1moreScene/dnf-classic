//! 世界坐标、地图通行及物理写入。强制位置和普通速度使用不同的控制门。
use crate::{
    character::{movement::MovementDirection, runtime::CharacterRuntime},
    numeric::truncate_i32,
    physics::control::PhysicsControlState,
    random::{interpolate_curve, interpolate_range},
    world::{CNRDMap, CollisionFootprint, PassiveObjectCollision},
};
use anyhow::Result;

/// A1017 449870 保留垂直方向与停止态。
pub fn GetOppositeDirection(direction: MovementDirection) -> MovementDirection {
    direction.opposite()
}
/// A1021 4A701C 朝左减去距离，朝右加上距离，保留整数回绕。
pub fn GetDistancePos(x: i32, right: bool, distance: i32) -> i32 {
    if right {
        x.wrapping_add(distance)
    } else {
        x.wrapping_sub(distance)
    }
}
/// A1035 先按原单精度端点求值，再在整数消费者处截断。
pub fn GetUniformVelocity(first: f32, last: f32, elapsed: i32, duration: i32) -> i32 {
    truncate_i32(interpolate_range(first, last, elapsed, duration))
}
/// A1037 BC7430 保留末参的加减速方向。
pub fn GetAccel(first: f32, last: f32, elapsed: i32, duration: i32, slow: bool) -> i32 {
    truncate_i32(interpolate_curve(first, last, elapsed, duration, slow))
}
/// A1334 4A2510 只用于整数输出，单独消费相位的调用方继续使用 triangle_phase。
pub fn GetShuttleValue(first: i32, last: i32, elapsed: u64, half: i32) -> Result<i32> {
    let phase = crate::animation::triangle_phase(elapsed, half.try_into()?)?;
    Ok(GetUniformVelocity(
        first as f32,
        last as f32,
        phase as i32,
        half,
    ))
}
/// A1034 521C40 直接写当前轴位置，调用方先处理碰撞和控制权。
pub fn setCurrentAxisPos(physics: &mut PhysicsControlState, axis: usize, value: i32) {
    physics.axes[axis].position = value as f32;
}
/// A1033 4A5D00 依序写三轴，不改变速度或加速度。
pub fn SetCurrentPos(physics: &mut PhysicsControlState, position: [i32; 3]) {
    for (axis, value) in position.into_iter().enumerate() {
        setCurrentAxisPos(physics, axis, value);
    }
}
/// A1165 4A8EE0 读取单精度速度。
pub fn GetVelocity(physics: &PhysicsControlState, axis: usize) -> f32 {
    physics.axes[axis].velocity
}
/// A1327 共用角色的 522130 控制与同步检查，强制分支仍直接安装记录。
pub fn SetVelocity(physics: &mut PhysicsControlState, axis: usize, value: f32) -> Result<bool> {
    physics.set_velocity(axis, value)
}
/// A1166 指定 Z 轴初速，不覆盖原重力。
pub fn SetZVelocity(physics: &mut PhysicsControlState, value: f32) -> Result<bool> {
    SetVelocity(physics, 2, value)
}
/// A1115 522B60 从当前加速度和高度差求初速。
pub fn SetZVelocityByHeight(physics: &mut PhysicsControlState, distance: i32) -> Result<bool> {
    physics.set_vertical_distance_velocity(distance)
}
/// A1036 4F8320 只查可达边界，不提前移动角色。
pub fn FindLastMovablePos(
    actor: &CharacterRuntime,
    axis: usize,
    target: i32,
    map: Option<&CNRDMap>,
    objects: &[PassiveObjectCollision],
) -> i32 {
    actor.reachable_axis(axis, target, map, objects)
}
/// A1200 4F81E0 角色足迹同时检查地图和房间内其他阻挡物。
pub fn IsMovablePosCollisionObject(
    map: &CNRDMap,
    foot: &CollisionFootprint,
    height: i32,
    objects: &[PassiveObjectCollision],
) -> bool {
    map.can_place_character(foot, height, objects)
}

/// 4A6CE0 先修正纵轴，Z 高度由各技能单独判断。
pub(crate) fn distance_squared(from: [i32; 3], to: [i32; 3], planar: bool) -> i32 {
    let x = to[0].wrapping_sub(from[0]);
    let dy = to[1].wrapping_sub(from[1]);
    let y = if planar {
        dy
    } else {
        truncate_i32(f64::from(dy) / (29. * f64::from(0.01f32)))
    };
    x.wrapping_mul(x).wrapping_add(y.wrapping_mul(y))
}

/// A1229 4A6CE0 保留原纵轴修正、回绕和开方后的截断。
pub fn GetDistance(from: [i32; 2], to: [i32; 2], planar: bool) -> i32 {
    let sum = distance_squared([from[0], from[1], 0], [to[0], to[1], 0], planar);
    truncate_i32(f64::from(sum).sqrt())
}

/// A1214 408580 对已取出的世界坐标计算平面距离，Z 单独判断。
pub fn GetDistanceObject(from: [i32; 3], to: [i32; 3], planar: bool) -> i32 {
    use super::object::ObjectPosition;
    from.getDistance(&to, planar)
}

/// A1126 覆盖 4A6770 的方向零、步长三释放路径。返回实际落点，调用方负责写回受体。
pub fn MoveToNearMovablePos(
    map: &CNRDMap,
    actor: CollisionFootprint,
    height: i32,
    origin: [i32; 3],
    limit: i32,
) -> [i32; 3] {
    map.release_position(actor, height, origin, limit)
}

/// A1245 当前碰撞地图的坐标范围。通行、障碍与地图区域事件另行判定。
pub fn IsinMapArea(map: &CNRDMap, position: [i32; 2]) -> bool {
    map.contains_position(position)
}

/// A1127 5A3E27 方向负一、步长三。复用本版 4A61A0 等高搜索，失败处理和写回归对象自己的移动入口。
pub fn SimpleMoveToNearMovablePos(
    point: [i32; 2],
    limit: i32,
    valid: impl Fn(i32, i32) -> bool,
) -> Option<[i32; 2]> {
    CNRDMap::find_position(point, limit, valid)
}

/// A1065 521B70 按绑定时的两组三轴位置建立相对关系。偏移不随父对象翻转。
pub(crate) fn moveWithParent(
    position: [i32; 3],
    parent: [i32; 3],
) -> crate::physics::RelativePosition {
    crate::physics::RelativePosition::bind(position, parent)
}

/// A1132 5AC4A0 建立以持有者为中心的范围牵引，保留双轴速度与高度上限。
pub(crate) fn AttractToMe(
    radius: i32,
    speed: [i32; 2],
    maximum_z: i32,
) -> crate::character::pull::PullField {
    crate::character::pull::PullField::new(radius, speed, maximum_z)
}
/// A1133 对接触目标单独建牵引计时，实际位移与范围牵引共用 5AC180 的通行检查。
pub(crate) fn AtrractionForce(
    pulls: &mut crate::character::pull::ContactPulls,
    id: [u16; 2],
    target: [i32; 2],
    speed: [i32; 2],
    now: i32,
) {
    pulls.attach(id, target, speed, now);
}
/// A1053 4A5D90 只允许写入水平朝向。播放快照和强制绑定的恢复不经主动转向。
pub fn SetCurrentDirection(
    direction: MovementDirection,
    movement: &crate::character::movement_control::MovementControlState,
    facing: &mut MovementDirection,
) {
    if matches!(
        direction,
        MovementDirection::Left | MovementDirection::Right
    ) && super::state::GetPauseType(movement) == crate::character::state::PauseKind::None
    {
        *facing = direction;
    }
}

/// A1330 60 版移动输入受睡眠、束缚和挣脱控制。失明仍可移动，方向请求与地图通行另查。
pub fn IsEnableMove(statuses: &crate::character::active_status::ActiveStatuses) -> bool {
    use crate::character::active_status::ActiveStatus;
    !statuses.has(ActiveStatus::Sleep)
        && !statuses.has(ActiveStatus::Hold)
        && !statuses.accepts_shake()
}
