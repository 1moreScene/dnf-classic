//! 被动对象的本地登记、控制端销毁请求和投射物自动瞄准。
use crate::{
    particle::ParticleMotion,
    passive_object::{
        AimCone, AimTarget, MAGIC_TARGET_WARNING, ObjectDefinition, ObjectSpawn, ObjectWorld,
        PassiveObject, Warning, WarningMarker,
    },
};
use anyhow::Result;
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::sync::Arc;

/// A1122 将被动对象加入当前场景，返回本地实例编号。首帧事件生效前已确定创建者、等级、运动参数和可选的网络身份。
pub(crate) fn AddObject(
    world: &mut ObjectWorld,
    spawn: ObjectSpawn,
    particle: Option<Arc<ParticleDocument>>,
    motion: ParticleMotion,
    bounded: bool,
    binding: Option<(u16, Option<u16>)>,
) -> Result<u32> {
    world.spawn_registered(spawn, particle, motion, bounded, binding)
}

/// A1073 请求销毁本地被动对象并通知对端。处理对端发来的销毁通知时不要调用，以免回送。
pub fn SendDestroyPacketPassiveObject(object: &mut PassiveObject) -> Result<()> {
    object.destroy_with_request(true)
}

/// A1224 在瞄准范围内选择横向距离最近的目标，返回候选下标和水平、垂直修正角（度）。无目标时返回 `(None, [0, 0])`。
pub(crate) fn FindShootingTarget(
    targets: &[AimTarget],
    cone: &AimCone,
) -> (Option<usize>, [i32; 2]) {
    crate::passive_object::aim(targets, cone)
}

/// A1241 在报文指定的位置创建被动对象，返回本地实例编号。控制端负责发布创建通知，接收端沿用报文身份。
pub(crate) fn SendCreatePassiveObjectPacketPos(
    world: &mut ObjectWorld,
    definition: Arc<crate::passive_object::ObjectDefinition>,
    packet: dnf_protocol::peer::StationaryObjectPacket<0>,
    data: Vec<u8>,
    now: i32,
    controlling: bool,
) -> Result<u32> {
    world.spawn_skill_stationary(definition, packet, data, now, controlling)
}

/// A1240 在指定位置为父对象创建子物件，将创建通知加入待发队列并返回子物件的本地编号。仅限控制端调用。
pub(crate) fn SendCreatePassiveObjectPacketFromPassivePos(
    world: &mut ObjectWorld,
    parent: [u16; 2],
    network: u16,
    spawn: ObjectSpawn,
    position: [i32; 3],
    direction: dnf_protocol::peer::ObjectDirection,
    now: i32,
) -> Result<u32> {
    world.send_child(parent, network, spawn, position, direction, now)
}

/// A1281 放置预警标记，待预警完成后再创建子物件。返回的是预警标记的本地编号。
pub(crate) fn CreatePassiveObjectAfterWarning(
    world: &mut ObjectWorld,
    archive: &Archive,
    child: Warning,
    marker: WarningMarker,
    now: i32,
) -> Result<u32> {
    world.install_warning_motion(
        Arc::new(ObjectDefinition::load(archive, MAGIC_TARGET_WARNING)?),
        child,
        marker,
        now,
        |o, motion| o.select_motion(archive, motion, now),
    )
}

/// 返回从当前角度转向目标斜率所需的修正角（度），偏转量不超过 `limit`。
fn aim_delta(slope: f64, base: i32, limit: i32) -> i32 {
    let wanted = crate::numeric::truncate_i32(crate::global::math::ToDegree(slope.atan()));
    (wanted - base).clamp(-limit, limit)
}
/// A1225 返回朝目标纵深位置瞄准所需的水平修正角（度），以 `limit` 为最大偏转量。横向距离为零时返回 0。
pub fn GetShootingHorizonAngle(y: i32, origin: i32, base: i32, limit: i32, distance: i32) -> i32 {
    if distance == 0 {
        return 0;
    }
    let dy = y.wrapping_sub(origin);
    aim_delta(
        f64::from(dy) * f64::from(crate::particle::SCALE[0])
            / f64::from(crate::particle::SCALE[1])
            / f64::from(distance),
        base,
        limit,
    )
}
/// A1226 返回瞄准目标身高三分之二处所需的垂直修正角（度），以 `limit` 为最大偏转量。横向距离为零时返回 0。
pub fn GetShootingVerticalAngle(
    z: i32,
    height: i32,
    origin: i32,
    base: i32,
    limit: i32,
    distance: i32,
) -> i32 {
    if distance == 0 {
        return 0;
    }
    let dz = height.wrapping_mul(2) / 3 + z.wrapping_sub(origin);
    aim_delta(f64::from(dz) / f64::from(distance), base, limit)
}

/// A1063 创建定点被动对象并用 `install` 应用专用参数，返回本地实例编号。只有控制端会安排发送创建通知。
pub(crate) fn SendCreatePassiveObjectPacket(
    world: &mut ObjectWorld,
    definition: Arc<ObjectDefinition>,
    packet: dnf_protocol::peer::StationaryObjectPacket<0>,
    data: Vec<u8>,
    now: i32,
    controlling: bool,
    install: impl FnOnce(&mut PassiveObject, &[u8]) -> Result<()>,
) -> Result<u32> {
    world.spawn_skill_stationary_with(definition, packet, data, now, controlling, install)
}
/// A1064 按父物件移除时记录的位置和朝向创建后继物件。缺少网络身份时只在本地创建。
pub(crate) fn SendCreatePassiveObjectPacketFromPassive(
    world: &mut ObjectWorld,
    child: crate::passive_object::RemovalChild,
    now: i32,
) -> Result<()> {
    child.publish(world, now)
}
/// A1343 构造单个运动被动对象的创建消息，包含粒子运动参数。返回完整消息，由调用方加入发送队列。
pub(crate) fn SendCreatePassiveObjectPacketParticleInfo(
    packet: &dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
) -> Result<dnf_protocol::nudp::PeerMessage> {
    Ok(dnf_protocol::nudp::PeerMessage {
        kind: 2,
        opcode: dnf_protocol::peer::CREATE_PASSIVE_OBJECT,
        body: packet.encode_particle()?,
    })
}
