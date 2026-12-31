//! 本体命中后的受体借用。防御和受击资格必须在对应回调中按需查询，不能提前缓存到碰撞检测时。
use super::{
    character_hit::HitCharacter, defense_response::DefenseResponse, target_kind::TargetKind,
};
use crate::{
    attack::AttackInfo,
    character::{damage::DamageRuntime, movement::MovementDirection, state::CharacterState},
    global::object::{GetDirection, GetState},
};
use anyhow::Result;

/// 在同一次接触中借用真正目标的硬直记录，未登记身份仍可参加街霸命中处理。
pub(crate) struct BodyContact<'a> {
    pub identity: Option<[u16; 2]>,
    pub position: [i32; 3],
    pub height: i32,
    pub kind: TargetKind,
    pub armor: bool,
    pub fixture: bool,
    pub hit_enabled: bool,
    pub in_damage: bool,
    pub floating_height: i32,
    pub facing: MovementDirection,
    pub damage: &'a mut DamageRuntime,
}

impl BodyContact<'_> {
    /// 折颈按真实受击动作和浮空高度选择硬直分支。
    pub fn hurt(&self) -> bool {
        Self::hurt_at(self.in_damage, self.floating_height, self.position[2])
    }

    /// 受击判定在各自的命中回调中取当前值，不提前读取防御或恢复时间。
    pub(crate) fn hurt_at(in_damage: bool, floating_height: i32, z: i32) -> bool {
        in_damage || floating_height <= 0 && z > 0
    }
}

pub(crate) trait BodyContactTarget {
    /// 当前本体攻击的防御查询，保留角色附加效果和怪物特有保护。
    fn contact_defense(&mut self, attack: &AttackInfo) -> Result<DefenseResponse>;
    /// 读取当前受体。上一回调可能已经改变姿态或命中资格。
    fn body_contact(&mut self) -> BodyContact<'_>;
}

impl BodyContactTarget for dyn HitCharacter + '_ {
    /// 角色命中的本体碰撞槽与原 13h 接收入口一致。
    fn contact_defense(&mut self, attack: &AttackInfo) -> Result<DefenseResponse> {
        const ATTACKER: u32 = 1;
        self.defense_against(ATTACKER, attack)
    }

    /// APC 和玩家共同使用角色的保护、动作和受击框。
    fn body_contact(&mut self) -> BodyContact<'_> {
        let r = self.runtime_mut();
        BodyContact {
            identity: r.network_identity,
            position: r.position(),
            height: r.height,
            kind: TargetKind::HumanArmor,
            armor: true,
            fixture: false,
            hit_enabled: r.can_receive_checked_hit(),
            in_damage: GetState(&r.action) == CharacterState::Damage,
            floating_height: r.floating_height,
            facing: GetDirection(&r.resources),
            damage: &mut r.damage,
        }
    }
}
