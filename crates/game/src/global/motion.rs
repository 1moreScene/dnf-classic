//! 世界坐标、地图通行及物理写入。强制位置和普通速度使用不同的控制门。
use crate::{
    character::{movement::MovementDirection, runtime::CharacterRuntime},
    numeric::truncate_i32,
    physics::control::PhysicsControlState,
    random::{interpolate_curve, interpolate_range},
    world::{CNRDMap, CollisionFootprint, PassiveObjectCollision},
};
use anyhow::Result;

/// A1017 返回相反的移动方向。左右互换，上下互换，停止时仍返回停止。
pub fn GetOppositeDirection(direction: MovementDirection) -> MovementDirection {
    direction.opposite()
}
/// A1021 返回从 X 坐标沿朝向移动指定距离后的横坐标。距离为负时向身后偏移。
pub fn GetDistancePos(x: i32, right: bool, distance: i32) -> i32 {
    if right {
        x.wrapping_add(distance)
    } else {
        x.wrapping_sub(distance)
    }
}
/// A1035 返回从起点匀速变化到终点时，给定时刻对应的整数值。达到总时长后返回终值。
pub fn GetUniformVelocity(first: f32, last: f32, elapsed: i32, duration: i32) -> i32 {
    truncate_i32(interpolate_range(first, last, elapsed, duration))
}
/// A1037 返回从起点变到终点时，给定时刻对应的整数值。`slow` 为真时先快后慢，为假时先慢后快。
pub fn GetAccel(first: f32, last: f32, elapsed: i32, duration: i32, slow: bool) -> i32 {
    truncate_i32(interpolate_curve(first, last, elapsed, duration, slow))
}
/// A1334 返回在两个端点间匀速往返的当前整数值。`half` 是单程时长，必须大于零。
pub fn GetShuttleValue(first: i32, last: i32, elapsed: u64, half: i32) -> Result<i32> {
    let phase = crate::animation::triangle_phase(elapsed, half.try_into()?)?;
    Ok(GetUniformVelocity(
        first as f32,
        last as f32,
        phase as i32,
        half,
    ))
}
/// A1034 直接设置对象在指定轴上的位置，不检查控制权或碰撞。轴号 0、1、2 分别对应 X、Y、Z。
pub fn setCurrentAxisPos(physics: &mut PhysicsControlState, axis: usize, value: i32) {
    physics.axes[axis].position = value as f32;
}
/// A1033 将对象直接移到指定的三维世界坐标，保留速度和加速度，不检查碰撞。
pub fn SetCurrentPos(physics: &mut PhysicsControlState, position: [i32; 3]) {
    for (axis, value) in position.into_iter().enumerate() {
        setCurrentAxisPos(physics, axis, value);
    }
}
/// A1165 返回对象在指定轴上的当前速度。轴号 0、1、2 分别对应 X、Y、Z。
pub fn GetVelocity(physics: &PhysicsControlState, axis: usize) -> f32 {
    physics.axes[axis].velocity
}
/// A1327 尝试设置对象在指定轴上的速度。仅本端控制且速度实际改变时返回真并标记需要同步。
pub fn SetVelocity(physics: &mut PhysicsControlState, axis: usize, value: f32) -> Result<bool> {
    physics.set_velocity(axis, value)
}
/// A1166 尝试设置对象的垂直速度，返回速度是否改变。原有重力保持不变。
pub fn SetZVelocity(physics: &mut PhysicsControlState, value: f32) -> Result<bool> {
    SetVelocity(physics, 2, value)
}
/// A1115 根据目标高度差和当前垂直加速度设置起跳速度，返回速度是否改变。高度差为负时向下运动。
pub fn SetZVelocityByHeight(physics: &mut PhysicsControlState, distance: i32) -> Result<bool> {
    physics.set_vertical_distance_velocity(distance)
}
/// A1036 返回角色沿指定轴向目标移动时能到达的最远坐标，不实际移动角色。未提供地图时返回目标坐标。
pub fn FindLastMovablePos(
    actor: &CharacterRuntime,
    axis: usize,
    target: i32,
    map: Option<&CNRDMap>,
    objects: &[PassiveObjectCollision],
) -> i32 {
    actor.reachable_axis(axis, target, map, objects)
}
/// A1200 判断角色能否放在指定位置，同时检查地图通行条件和房间内的阻挡物。
pub fn IsMovablePosCollisionObject(
    map: &CNRDMap,
    foot: &CollisionFootprint,
    height: i32,
    objects: &[PassiveObjectCollision],
) -> bool {
    map.can_place_character(foot, height, objects)
}

/// 返回两点在 XY 平面上的距离平方，供范围比较使用。`planar` 为假时修正纵深距离。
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

/// A1229 返回两个平面坐标之间的整数距离。`planar` 为真时两轴等比例，为假时按地图纵深比例修正 Y。
pub fn GetDistance(from: [i32; 2], to: [i32; 2], planar: bool) -> i32 {
    let sum = distance_squared([from[0], from[1], 0], [to[0], to[1], 0], planar);
    truncate_i32(f64::from(sum).sqrt())
}

/// A1214 返回两个对象在世界 XY 平面上的整数距离，忽略离地高度。`planar` 为假时修正纵深距离。
pub fn GetDistanceObject(from: [i32; 3], to: [i32; 3], planar: bool) -> i32 {
    use super::object::ObjectPosition;
    from.getDistance(&to, planar)
}

/// A1126 在目标位置附近寻找解除抓取后的可通行落点，返回三维坐标，调用方负责移动角色。
pub fn MoveToNearMovablePos(
    map: &CNRDMap,
    actor: CollisionFootprint,
    height: i32,
    origin: [i32; 3],
    limit: i32,
) -> [i32; 3] {
    map.release_position(actor, height, origin, limit)
}

/// A1245 判断平面坐标是否落在地图边界内，不检查该点能否通行。
pub fn IsinMapArea(map: &CNRDMap, position: [i32; 2]) -> bool {
    map.contains_position(position)
}

/// A1127 在给定范围内搜索满足 `valid` 的平面位置。找不到时返回 `None`，不会移动对象。
pub fn SimpleMoveToNearMovablePos(
    point: [i32; 2],
    limit: i32,
    valid: impl Fn(i32, i32) -> bool,
) -> Option<[i32; 2]> {
    CNRDMap::find_position(point, limit, valid)
}

/// A1065 建立跟随父对象移动的关系，保持绑定时的三轴偏移。父对象转身时偏移不翻转。
pub(crate) fn moveWithParent(
    position: [i32; 3],
    parent: [i32; 3],
) -> crate::physics::RelativePosition {
    crate::physics::RelativePosition::bind(position, parent)
}

/// A1132 创建以持有者为中心的牵引区域，可指定作用半径、两轴牵引速度和受影响目标的高度上限。
pub(crate) fn AttractToMe(
    radius: i32,
    speed: [i32; 2],
    maximum_z: i32,
) -> crate::character::pull::PullField {
    crate::character::pull::PullField::new(radius, speed, maximum_z)
}
/// A1133 让指定接触目标按两轴速度移向给定位置。再次指定同一目标会重置其牵引计时。
pub(crate) fn AtrractionForce(
    pulls: &mut crate::character::pull::ContactPulls,
    id: [u16; 2],
    target: [i32; 2],
    speed: [i32; 2],
    now: i32,
) {
    pulls.attach(id, target, speed, now);
}
/// A1053 将未暂停的角色转向左侧或右侧。暂停中或传入其他方向时保持原朝向。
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

/// A1330 判断当前异常状态是否允许移动输入。睡眠、束缚或可挣脱状态会阻止移动，地图通行需另行检查。
pub fn IsEnableMove(statuses: &crate::character::active_status::ActiveStatuses) -> bool {
    use crate::character::active_status::ActiveStatus;
    !statuses.has(ActiveStatus::Sleep)
        && !statuses.has(ActiveStatus::Hold)
        && !statuses.accepts_shake()
}
