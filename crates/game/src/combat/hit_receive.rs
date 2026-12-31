//! 原 942550 的 0x13 接收：恢复随机种子、查询碰撞归属，再执行同一接触框上的有序通知。
use crate::{collision::CollisionBox, numeric::truncate_i32};
use anyhow::Result;
use dnf_protocol::peer::HitPacket;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum HitCallback {
    AttackerBefore,
    TargetBefore,
    Attacker,
    Target,
    AttackerAfter,
    TargetAfter,
}

/// 仅攻击方 +264 和 +26C 可以成对修改及恢复本次命中的 ATK。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttackModifierPhase {
    Before,
    After,
}

impl HitCallback {
    /// 目标回调和攻击中段不重复应用倍率，也不提前恢复命中反应。
    pub(crate) fn attack_modifier_phase(self) -> Option<AttackModifierPhase> {
        match self {
            Self::AttackerBefore => Some(AttackModifierPhase::Before),
            Self::AttackerAfter => Some(AttackModifierPhase::After),
            Self::TargetBefore | Self::Attacker | Self::Target | Self::TargetAfter => None,
        }
    }

    /// 944648 之后按命中前、命中、命中后逐对通知。双方共用原接触框，STUCK 也走完三对。
    fn dispatch(
        attacker: u32,
        target: u32,
        mut notify: impl FnMut(Self, u32, u32) -> Result<()>,
    ) -> Result<()> {
        for (attack, damage) in [
            (Self::AttackerBefore, Self::TargetBefore),
            (Self::Attacker, Self::Target),
            (Self::AttackerAfter, Self::TargetAfter),
        ] {
            notify(attack, attacker, target)?;
            notify(damage, target, attacker)?;
        }
        Ok(())
    }

    /// 仅在原虚接口证据边界给出槽位，业务代码按具名回调分派。
    pub const fn native_slot(self) -> u32 {
        match self {
            Self::AttackerBefore => 0x264,
            Self::TargetBefore => 0x270,
            Self::Attacker => 0x268,
            Self::Target => 0x274,
            Self::AttackerAfter => 0x26c,
            Self::TargetAfter => 0x278,
        }
    }
}

pub trait HitReceiveEnvironment {
    /// 原 944648 在对象查找之前写入接收模块的随机种子；缺失对象也不能跳过。
    fn set_hit_seed(&mut self, seed: i32);
    /// 原 51CC50 按两个标识查找碰撞对象；攻击方和目标都查询后才决定缺失返回。
    fn find_collision_object(&mut self, identity: [u16; 2]) -> Result<Option<u32>>;
    /// 原双方 +1D4；接收通知使用碰撞归属对象，不能用攻击归属代替。
    fn collision_owner(&mut self, object: u32) -> Result<u32>;
    /// 原六个虚接口必须逐个调用；STUCK 仍向全部接口传递，不能在接收入口提前返回。
    fn hit_callback(
        &mut self,
        callback: HitCallback,
        receiver: u32,
        other: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()>;
    /// 原目标 +2C(0x11)；检查发生在六个回调完成以后。
    fn target_is_active(&mut self, target: u32) -> Result<bool>;
    /// 原目标 +3E8 → 946CF0 的效果容器通知。
    fn target_hit_effects(
        &mut self,
        _target: u32,
        _attacker: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 原攻击方 +2B8 的角色归属；存在时再次查询，不缓存第一次结果。
    fn attacker_character(&mut self, attacker: u32) -> Result<Option<u32>>;
    /// 原角色 +3E8 → 946C70 的攻击效果容器通知。
    fn character_hit_effects(
        &mut self,
        _character: u32,
        _attacker: u32,
        _target: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 原角色 +4D0，接在攻击效果通知之后。
    fn character_hit_finished(
        &mut self,
        _character: u32,
        _attacker: u32,
        _target: u32,
        _contact: &mut CollisionBox,
        _stuck: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// 原 470110/470160/470200(0)、4701B0(1) 的攻击资料临时修正重置。
    fn clear_attack_modifiers(&mut self, _character: u32) -> Result<()> {
        Ok(())
    }
}

/// 原 944608..94464D：坐标加法保留 x87 精度，种子乘法先发生 32 位有符号回绕。
pub fn hit_receive_seed(packet: &HitPacket) -> i32 {
    let factor = (i32::from(packet.attacker[0]) + 1).wrapping_mul(i32::from(packet.random_seed));
    truncate_i32(
        (f64::from(f32::from_bits(packet.contact_x_bits))
            + f64::from(packet.contact_remaining[0])
            + 1.0)
            * f64::from(factor)
            + f64::from(packet.target[1]),
    )
}

/// 原通知将接触框首坐标保留为浮点，其余五项按有符号短整数恢复。
pub fn hit_contact(packet: &HitPacket) -> CollisionBox {
    let values = packet.contact_remaining;
    CollisionBox {
        origin: [
            f32::from_bits(packet.contact_x_bits),
            f32::from(values[0]),
            f32::from(values[1]),
        ],
        size: [
            f32::from(values[2]),
            f32::from(values[3]),
            f32::from(values[4]),
        ],
    }
}

/// 完整公共通知顺序；伤害、防御、霸体、STUCK 和死亡由同一对象的实际回调消费。
pub fn receive_hit(
    packet: &HitPacket,
    environment: &mut impl HitReceiveEnvironment,
) -> Result<bool> {
    environment.set_hit_seed(hit_receive_seed(packet));
    let attacker = crate::global::network::GetObject(environment, packet.attacker)?;
    let target = crate::global::network::GetObject(environment, packet.target)?;
    let (Some(attacker), Some(target)) = (attacker, target) else {
        return Ok(false);
    };
    let attacker = environment.collision_owner(attacker)?;
    let target = environment.collision_owner(target)?;
    let mut contact = hit_contact(packet);
    HitCallback::dispatch(attacker, target, |callback, receiver, other| {
        environment.hit_callback(callback, receiver, other, &mut contact, packet.stuck)
    })?;
    if environment.target_is_active(target)? {
        environment.target_hit_effects(target, attacker, &mut contact, packet.stuck)?;
    }
    if environment.attacker_character(attacker)?.is_some() {
        let character = environment
            .attacker_character(attacker)?
            .expect("original repeated character lookup");
        environment.character_hit_effects(
            character,
            attacker,
            target,
            &mut contact,
            packet.stuck,
        )?;
        environment.character_hit_finished(
            character,
            attacker,
            target,
            &mut contact,
            packet.stuck,
        )?;
        environment.clear_attack_modifiers(character)?;
    }
    Ok(true)
}

#[cfg(test)]
#[path = "hit_receive_test.rs"]
mod members_test;
