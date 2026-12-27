//! 原 4FED50 的命中资格入口；共享历史、几何和通知消费者按原顺序连接。
use super::hit_history::CollisionHitHistories;
use crate::{attack::AttackInfo, collision::CollisionBox};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct AttackPermissions {
    pub attack_myself: bool,
    pub attack_friend: bool,
    pub attack_enemy: bool,
}
impl From<&AttackInfo> for AttackPermissions {
    /// 原攻击资料 +24/+2C/+34，安装后由本体 +258/+260/+268 读取。
    fn from(attack: &AttackInfo) -> Self {
        Self {
            attack_myself: attack.attack_myself,
            attack_friend: attack.attack_friend,
            attack_enemy: attack.attack_enemy,
        }
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct HitAttempt {
    pub attacker: u32,
    pub target: u32,
    /// 原 param_2，决定控制权检查、记入普通历史及实际通知；为假仍可能更新类型 2 的时钟。
    pub execute: bool,
    pub copy_contact: bool,
    pub collision_mode: i32,
    pub now_ms: i32,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct HitAttemptOutcome {
    pub hit: bool,
    pub contact: Option<CollisionBox>,
}

/// 真实对象/场景提供控制权、关系、几何和最终通知；不能由职业重复实现这些公共入口。
pub trait HitEnvironment {
    /// 原 4A8E70 通过 +16C 比较全局控制对象。
    fn is_controlled(&mut self, object: u32) -> Result<bool>;
    /// 原 +2B4 身份用于禁止自击，与普通命中历史使用的 +1D4 分开读取。
    fn attack_owner(&mut self, object: u32) -> Result<u32>;
    /// 原目标 +424 非零绕过本入口的友方过滤；完整字段原名尚未确认。
    fn bypass_friend_filter(&self, target: u32) -> Result<bool>;
    /// 原 4FB700，包含属性来源、模式、阵营和附加效果的关系修改；调用可能发生两次。
    fn is_enemy(&mut self, attacker: u32, target: u32) -> Result<bool>;
    /// 原 +24C → 4BDEA0 → 4FA010，包含当前主体及附加动画的实际几何。
    fn intersect_hit(&mut self, attacker: u32, target: u32) -> Result<Option<CollisionBox>>;
    /// 原 +32C，百分比初值为 100；本入口只以返回类型 3 拒绝此次命中。
    fn defense_response(
        &mut self,
        target: u32,
        attacker_collision_owner: u32,
        damage_percent: i32,
    ) -> Result<i32>;
    /// 原 4FAF50(attacker,target,contact,0,1)，在记录普通命中之后调用。
    fn dispatch_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: CollisionBox,
        require_target_control: bool,
        check_stuck: bool,
    ) -> Result<()>;
}

/// 4FEDBC…4FEE44 的归属、友方例外和敌方开关。接收端重验许可时不重新判交。
pub(crate) fn permits_target(
    permissions: AttackPermissions,
    attacker: u32,
    target: u32,
    environment: &mut impl HitEnvironment,
) -> Result<bool> {
    permissions.permits_relation(|check| match check {
        RelationQuery::SameOwner => {
            // 原先取目标 +2B4，再取攻击方；不要缓存到跨附加效果调用的快照里。
            let target_owner = environment.attack_owner(target)?;
            Ok(environment.attack_owner(attacker)? == target_owner)
        }
        RelationQuery::BypassFriend => environment.bypass_friend_filter(target),
        RelationQuery::Enemy => environment.is_enemy(attacker, target),
    })
}

pub(crate) enum RelationQuery {
    SameOwner,
    BypassFriend,
    Enemy,
}

impl AttackPermissions {
    /// 4FEDBC…4FEE44。物件间接触与完整 4FED50 共用开关顺序，敌我判定可在附加效果后再次查询。
    pub(crate) fn permits_relation(
        self,
        mut query: impl FnMut(RelationQuery) -> Result<bool>,
    ) -> Result<bool> {
        use RelationQuery::*;
        if !self.attack_myself && query(SameOwner)? {
            return Ok(false);
        }
        if !self.attack_friend && !query(BypassFriend)? && !query(Enemy)? && !query(SameOwner)? {
            return Ok(false);
        }
        Ok(self.attack_enemy || !query(Enemy)?)
    }
}

/// 完整原资格顺序；查询、冷却时钟、几何输出与实际通知不是同一个开关。
pub fn attempt_hit(
    permissions: AttackPermissions,
    request: HitAttempt,
    histories: &mut CollisionHitHistories,
    environment: &mut impl HitEnvironment,
) -> Result<HitAttemptOutcome> {
    let miss = HitAttemptOutcome {
        hit: false,
        contact: None,
    };
    if request.execute
        && !environment.is_controlled(request.attacker)?
        && !environment.is_controlled(request.target)?
    {
        return Ok(miss);
    }
    let already_hit = histories.contains(request.attacker, Some(request.target))?;
    if request.collision_mode != 2 && already_hit {
        return Ok(miss);
    }
    if !permits_target(permissions, request.attacker, request.target, environment)? {
        return Ok(miss);
    }
    let Some(contact) = environment.intersect_hit(request.attacker, request.target)? else {
        return Ok(miss);
    };
    if request.collision_mode == 2
        && histories.repeat_hit_blocked(
            request.attacker,
            request.target,
            already_hit,
            request.now_ms,
        )?
    {
        return Ok(miss);
    }
    let collision_owner = histories
        .objects
        .get(&request.attacker)
        .context("missing hit attacker")?
        .owner;
    if environment.defense_response(request.target, collision_owner, 100)? == 3 {
        return Ok(miss);
    }
    let outcome = HitAttemptOutcome {
        hit: true,
        contact: request.copy_contact.then_some(contact),
    };
    if request.execute {
        histories.record(request.attacker, Some(request.target))?;
        environment.dispatch_hit(request.attacker, request.target, contact, false, true)?;
    }
    Ok(outcome)
}
