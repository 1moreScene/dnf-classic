//! 原 4FAF50 的完整命中通知分派；几何资格入口在前，HP 和受击消费在接收通知之后。
use crate::{collision::CollisionBox, numeric::truncate_i32, random::interpolate_range};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct HitDispatchRequest {
    pub attacker: Option<u32>,
    pub target: Option<u32>,
    pub contact: CollisionBox,
    pub require_target_control: bool,
    pub check_stuck: bool,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct HitDispatchOutcome {
    pub sent: bool,
    pub stuck: bool,
    pub stuck_rate: Option<f32>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct StuckAttackValues {
    pub rate: f32,
    pub increase_by_hits: bool,
}
impl From<&crate::attack::AttackInfo> for StuckAttackValues {
    /// 从本次碰撞源的已安装资料读取，独立对象不重复追加发射者的装备值。
    fn from(attack: &crate::attack::AttackInfo) -> Self {
        Self {
            rate: attack.stuck,
            increase_by_hits: attack.stuck_prob_increase,
        }
    }
}
impl StuckAttackValues {
    /// 4FAFCE..4FB15D，历史计数包括本次，所有加成在原单精度写回点舍入。
    pub(crate) fn chance(
        self,
        count: i32,
        recent_other: bool,
        back: bool,
        attacker: f32,
        target: f64,
        elapsed: Option<i32>,
    ) -> f32 {
        let mut rate = (f64::from(self.rate) + 3.) as f32;
        if self.increase_by_hits && count > 1 {
            let extra = count.wrapping_add(1).wrapping_mul(count) / 2;
            rate = (f64::from(extra.wrapping_sub(1)) + f64::from(rate)) as f32;
        }
        if recent_other {
            rate -= 5.;
        }
        if back {
            rate -= 5.;
        }
        let modifiers = f64::from((target + f64::from(attacker)) as f32);
        let modifier = match elapsed {
            Some(ms) if ms != -1 && ms < 10000 => interpolate_range(0., 1., ms, 10000) * modifiers,
            _ => modifiers,
        };
        (modifier + f64::from(rate)) as f32
    }

    /// 4FB19D..4FB1DE 只有正概率才消耗随机数，边界相等时命中。
    pub(crate) fn roll(rate: f32, random: impl FnOnce() -> u32) -> bool {
        rate > 0. && f64::from(random() % 10000) < f64::from(rate) * 100.
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct StuckRecoveryState {
    pub last_stuck_ms: i32,
}
impl StuckRecoveryState {
    /// 原 4FF160：未发生过 STUCK 的 -1 不参与恢复插值，时钟差保留原有符号回绕。
    pub fn elapsed(self, actor_elapsed_ms: i32) -> i32 {
        if self.last_stuck_ms == -1 {
            -1
        } else {
            actor_elapsed_ms.wrapping_sub(self.last_stuck_ms)
        }
    }
    /// 原 4FF260 保存本体 +80 计时器，不使用系统毫秒时钟或全局随机时钟代替。
    pub fn record(&mut self, actor_elapsed_ms: i32) {
        self.last_stuck_ms = actor_elapsed_ms;
    }
}
pub trait HitDispatchEnvironment {
    /// 原 +1D4；普通对象与其碰撞归属可以不同。
    fn collision_owner(&mut self, object: u32) -> Result<u32>;
    /// 原目标 +308(attacker)，仅在请求开启此控制门时调用。
    fn can_receive_hit(&mut self, target: u32, attacker: u32) -> Result<bool>;
    /// 原目标 +2C(0x11)，没有该对象类型时跳过 STUCK。
    fn target_checks_stuck(&mut self, target: u32) -> Result<bool>;
    /// 原攻击资料 +108/+110，不从职业重复推断。
    fn stuck_attack_values(&mut self, attacker: u32) -> Result<StuckAttackValues>;
    /// 原普通命中历史容器 +C 的实际计数；调用前资格入口已经记入本次对象。
    fn hit_history_count(&mut self, attacker: u32) -> Result<i32>;
    /// 原 43E500 的最近命中已用时间，不能误命名为目标等级。
    fn since_target_hit_ms(&mut self, target: u32) -> Result<i32>;
    /// 原 +2B8 的攻击角色所有者与目标 +31C 保存的上次攻击者是否相同。
    fn same_previous_attacker(&mut self, target: u32, attacker: u32) -> Result<bool>;
    /// 原 4F9880，公共方向和伤害存在条件另由共享消费者实现。
    fn is_back_attack(&mut self, target: u32, attacker: u32) -> Result<bool>;
    /// 原角色所有者属性 +338 或被动对象原型 532820；缺失所有者/原型返回零。
    fn attacker_stuck_modifier(&mut self, attacker: u32) -> Result<f32>;
    /// 原目标 +3EC 的 x87 返回值，保留与攻击方修正相加之前的精度。
    fn target_stuck_modifier(&mut self, target: u32, attacker: u32) -> Result<f64>;
    /// 原 441A70(-1) 或 43FBB0 的短路结果；开启后按 STUCK 后时间缩放双方修正之和。
    fn scale_stuck_modifiers(&mut self) -> bool;
    /// 原 4FF160 的本体 STUCK 已用时间。
    fn since_target_stuck_ms(&mut self, target: u32) -> Result<i32>;
    /// 原 92B830(0)，所有抽取必须共享同一全局状态并逐次取系统时钟。
    fn random_value(&mut self) -> u32;
    /// 原 4FF260，在判定 STUCK 后、前置通知前保存目标本体时钟。
    fn record_target_stuck(&mut self, target: u32) -> Result<()>;
    /// 原攻击方 +25C；可修改接触框，后续消费者必须看到同一份数据。
    fn before_attacker_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()>;
    /// 原目标 +260，在攻击方前置通知之后调用。
    fn before_target_hit(
        &mut self,
        target: u32,
        attacker: u32,
        contact: &mut CollisionBox,
        stuck: bool,
    ) -> Result<()>;
    /// 原通知 0x13；此时再读取对象标识并编码接触框，随机种子只传低十六位。
    fn send_hit(
        &mut self,
        attacker: u32,
        target: u32,
        contact: CollisionBox,
        stuck: bool,
        random_seed: u16,
    ) -> Result<()>;
}

/// 原完整顺序，STUCK 不直接取消通知，接收端六个命中接口仍会收到该标记。
pub fn dispatch_hit(
    request: HitDispatchRequest,
    environment: &mut impl HitDispatchEnvironment,
) -> Result<HitDispatchOutcome> {
    let no_send = HitDispatchOutcome {
        sent: false,
        stuck: false,
        stuck_rate: None,
    };
    let (Some(attacker), Some(target)) = (request.attacker, request.target) else {
        return Ok(no_send);
    };
    let attacker = environment.collision_owner(attacker)?;
    let target = environment.collision_owner(target)?;
    if request.require_target_control && !environment.can_receive_hit(target, attacker)? {
        return Ok(no_send);
    }
    let mut stuck = false;
    let mut stuck_rate = None;
    if request.check_stuck && environment.target_checks_stuck(target)? {
        let values = environment.stuck_attack_values(attacker)?;
        let count = if values.increase_by_hits {
            environment.hit_history_count(attacker)?
        } else {
            0
        };
        let recent_other = environment.since_target_hit_ms(target)? < 50
            && !environment.same_previous_attacker(target, attacker)?;
        let back = environment.is_back_attack(target, attacker)?;
        let attacker_modifier = environment.attacker_stuck_modifier(attacker)?;
        let target_modifier = environment.target_stuck_modifier(target, attacker)?;
        let elapsed = environment
            .scale_stuck_modifiers()
            .then(|| environment.since_target_stuck_ms(target))
            .transpose()?;
        let rate = values.chance(
            count,
            recent_other,
            back,
            attacker_modifier,
            target_modifier,
            elapsed,
        );
        stuck_rate = Some(rate);
        if StuckAttackValues::roll(rate, || environment.random_value()) {
            environment.record_target_stuck(target)?;
            stuck = true;
        }
    }
    let mut contact = request.contact;
    environment.before_attacker_hit(attacker, target, &mut contact, stuck)?;
    environment.before_target_hit(target, attacker, &mut contact, stuck)?;
    let random_seed = environment.random_value() as u16;
    environment.send_hit(attacker, target, contact, stuck, random_seed)?;
    Ok(HitDispatchOutcome {
        sent: true,
        stuck,
        stuck_rate,
    })
}

/// 原接触框编码前的共同截断；第一项直接保留 f32，其它值按 CRT 转 i32 后取低十六位。
pub fn quantize_hit_contact(contact: CollisionBox) -> (u32, [i16; 5]) {
    (
        contact.origin[0].to_bits(),
        [
            contact.origin[1],
            contact.origin[2],
            contact.size[0],
            contact.size[1],
            contact.size[2],
        ]
        .map(|value| truncate_i32(f64::from(value)) as i16),
    )
}
