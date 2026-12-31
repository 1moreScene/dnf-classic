//! 区分网络域、实例号和组合身份。数组下标、席位及本地碰撞编号另有各自的范围。
use crate::combat::hit_receive::HitReceiveEnvironment;
use anyhow::Result;

pub(crate) use crate::combat::peer::SendChangeSkillEffectPacket;

/// A1117 返回对象网络身份中的网络域编号。
pub const fn GetGroup(identity: [u16; 2]) -> u16 {
    identity[0]
}
/// A1118 返回对象在所属网络域内的实例编号。不同网络域可使用相同的实例编号。
pub const fn GetUniqueId(identity: [u16; 2]) -> u16 {
    identity[1]
}
/// A1239 返回可跨网络域区分对象的完整编号，高 16 位为网络域，低 16 位为实例编号。
pub const fn GetObjectId(identity: [u16; 2]) -> u32 {
    ((GetGroup(identity) as u32) << 16) | GetUniqueId(identity) as u32
}
/// A1108 按网络身份查找接收端对应的本地碰撞对象编号。当前场景中没有该对象时返回 `None`。
pub fn GetObject(
    environment: &mut impl HitReceiveEnvironment,
    identity: [u16; 2],
) -> Result<Option<u32>> {
    environment.find_collision_object(identity)
}

use crate::{
    character::damage::DamageRuntime, collision::CollisionBox,
    combat::hit_dispatch::quantize_hit_contact, jobs::player::PlayerCharacter,
    random::next_time_random,
};
use dnf_protocol::peer::HitPacket;

/// 为命中报文提供控制端的随机数和时钟。攻击者身份由调用方单独指定。
pub trait HitPacketSource {
    /// 取得发包方的随机状态和时钟。
    fn hit_random(&mut self) -> &mut DamageRuntime;
}
impl HitPacketSource for PlayerCharacter {
    /// 返回角色及其控制的被动对象共用的命中随机源。
    fn hit_random(&mut self) -> &mut DamageRuntime {
        &mut self.runtime.damage
    }
}
impl HitPacketSource for DamageRuntime {
    /// 返回房间机关使用的本机命中随机源。
    fn hit_random(&mut self) -> &mut DamageRuntime {
        self
    }
}

/// A1029 根据已有的 STUCK 结果和接触位置构造命中报文正文。会抽取本次命中的随机种子，报文由调用方投递。
pub fn SendHitObjectPacket(
    source: &mut impl HitPacketSource,
    attacker: [u16; 2],
    target: [u16; 2],
    bounds: CollisionBox,
    stuck: bool,
) -> HitPacket {
    let damage = source.hit_random();
    let (contact_x_bits, contact_remaining) = quantize_hit_contact(bounds);
    HitPacket {
        attacker,
        target,
        contact_x_bits,
        contact_remaining,
        stuck,
        random_seed: next_time_random(None, &mut damage.random.borrow_mut(), &mut damage.clock)
            as u16,
    }
}
/// A1030 为无需判定 STUCK 的攻击构造命中报文。仍会抽取随机种子，返回的正文由调用方投递。
pub fn SendHitObjectPacketWithNoStuck(
    source: &mut impl HitPacketSource,
    attacker: [u16; 2],
    target: [u16; 2],
    bounds: CollisionBox,
) -> HitPacket {
    SendHitObjectPacket(source, attacker, target, bounds, false)
}

/// A1143 根据本次攻击资料判定目标是否出现 STUCK，返回待投递的命中报文正文。
/// 仅由负责本次命中判定的控制端调用，接收端无需再次判定。
pub(crate) fn SendHitObjectPacketByAttackInfo(
    damage: &mut DamageRuntime,
    attacker: [u16; 2],
    target: [u16; 2],
    bounds: CollisionBox,
    attack: &crate::attack::AttackInfo,
    chance: impl FnOnce(&crate::attack::AttackInfo) -> f32,
) -> HitPacket {
    let rate = chance(attack);
    let stuck =
        crate::combat::hit_dispatch::StuckAttackValues::roll(rate, || damage.random_value());
    SendHitObjectPacket(damage, attacker, target, bounds, stuck)
}
