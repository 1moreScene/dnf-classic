//! 区分网络域、实例号和组合身份。数组下标、席位及本地碰撞编号另有各自的范围。
use crate::combat::hit_receive::HitReceiveEnvironment;
use anyhow::Result;

pub(crate) use crate::combat::peer::SendChangeSkillEffectPacket;

/// A1117 4083C0 返回对象所属网络域。
pub const fn GetGroup(identity: [u16; 2]) -> u16 {
    identity[0]
}
/// A1118 408880 取同一域内的实例号。
pub const fn GetUniqueId(identity: [u16; 2]) -> u16 {
    identity[1]
}
/// A1239 408890 两个无符号半字合成完整身份。
pub const fn GetObjectId(identity: [u16; 2]) -> u32 {
    ((GetGroup(identity) as u32) << 16) | GetUniqueId(identity) as u32
}
/// A1108 51CC50 由当前接收环境查找对象，命中归属在查找成功后另行解析。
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

/// 4FB215 只借用控制端的种子来源，不从它推导攻击身份。
pub trait HitPacketSource {
    /// 取得发包方的随机状态和时钟。
    fn hit_random(&mut self) -> &mut DamageRuntime;
}
impl HitPacketSource for PlayerCharacter {
    /// 角色与其控制的被动对象使用相同的抽取次序。
    fn hit_random(&mut self) -> &mut DamageRuntime {
        &mut self.runtime.damage
    }
}
impl HitPacketSource for DamageRuntime {
    /// 房间机关显式提供本机随机源。
    fn hit_random(&mut self) -> &mut DamageRuntime {
        self
    }
}

/// A1029 4FAF50 的 13h 提交阶段。资格和 STUCK 已由实际控制者决定，返回本次待投递正文。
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
/// A1030 已获准跳过 STUCK 的命中仍量化接触并抽取本次 13h 种子。
pub fn SendHitObjectPacketWithNoStuck(
    source: &mut impl HitPacketSource,
    attacker: [u16; 2],
    target: [u16; 2],
    bounds: CollisionBox,
) -> HitPacket {
    SendHitObjectPacket(source, attacker, target, bounds, false)
}

/// A1143 6BE920 指定本次攻击实例后先计算目标的 STUCK，再按 4FAF50 生成 13h 正文。
/// 接收端、跳过试探的致死攻击和没有主动发包权的受体均不在这里抽取。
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
