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

/// A1122 51F090 在首帧事件前安装等级、直接创建者、粒子运动与可选网络绑定。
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

/// A1073 4A5DD0 本地终止请求走原生命周期。已经收到 17h 的注销仍走不回送分支。
pub fn SendDestroyPacketPassiveObject(object: &mut PassiveObject) -> Result<()> {
    object.destroy_with_request(true)
}

/// A1224 4E43F0 从已经筛选过敌我的候选中按横距选取，返回原候选下标与两个角度增量。
pub(crate) fn FindShootingTarget(
    targets: &[AimTarget],
    cone: &AimCone,
) -> (Option<usize>, [i32; 2]) {
    crate::passive_object::aim(targets, cone)
}

/// A1241 4FA3A0 显式坐标已写入正文。控制端排入 15h，观察端沿用收到的身份且不回送。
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

/// A1240 4FA3A0 以已解析的父身份提交定点子对象，发送用控制席的网络域单独传入。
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

/// A1281 4FAA40、6CBF00 先安装预警标记。子对象资料留在标记上，由完成事件决定创建及发送时机。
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

/// 4E43F0 按当前角度求增量，先截断目标角度再限制偏转范围。
fn aim_delta(slope: f64, base: i32, limit: i32) -> i32 {
    let wanted = crate::numeric::truncate_i32(crate::global::math::ToDegree(slope.atan()));
    (wanted - base).clamp(-limit, limit)
}
/// A1225 5AE540 横向为零时无修正，纵深按本版世界轴比率换算。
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
/// A1226 5AE5F0 用目标静态身高的三分之二与离地高度，不取攻击框中心。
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

/// A1063 4FA8F0、4FA3A0 由各类物件读取创建参数，再由控制端按 15h 的原次序发布。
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
/// A1064 6BA2C3 销毁派生物使用创建者快照。父对象消失时沿用已选定的自身身份。
pub(crate) fn SendCreatePassiveObjectPacketFromPassive(
    world: &mut ObjectWorld,
    child: crate::passive_object::RemovalChild,
    now: i32,
) -> Result<()> {
    child.publish(world, now)
}
/// A1343 4FA848 单个运动物件的 15h 正文及报头。排队位置由原发射者决定，成组发射走 93BA69。
pub(crate) fn SendCreatePassiveObjectPacketParticleInfo(
    packet: &dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
) -> Result<dnf_protocol::nudp::PeerMessage> {
    Ok(dnf_protocol::nudp::PeerMessage {
        kind: 2,
        opcode: dnf_protocol::peer::CREATE_PASSIVE_OBJECT,
        body: packet.encode_particle()?,
    })
}
