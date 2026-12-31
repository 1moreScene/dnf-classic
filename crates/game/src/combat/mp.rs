//! 原 4BEC30 控制端 MP 请求及 4BF320 实际写入，P2P 接收与技能消耗共用同一状态。
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct MpState {
    pub value: i32,
    /// 原 +1E80；-1 表示尚无等待同步的修改，不能以零时间代替。
    pub synchronization_started_ms: i32,
    /// 原 +21C8；与 +21A0 的计时器已用时间比较，不能误用绝对系统时间。
    pub decrease_block_limit_ms: i32,
}
#[allow(non_snake_case)]
pub trait MpEnvironment {
    /// 原 4A8E70，非控制对象不能发起控制端请求。
    fn is_controlled(&mut self) -> bool;
    /// 原 +400，死亡对象不能在此发起 MP 请求。
    fn is_dead(&mut self) -> bool;
    /// 原 +420 的实际属性最大 MP；溢出分支会再读一次。
    fn getMpMax(&mut self) -> i32;
    /// 原 BC3B60(this+21A0) 的计时器活动位。
    fn decrease_timer_active(&mut self) -> bool;
    /// 原 BC3B90(this+21A0) 的已用时间。
    fn decrease_timer_elapsed_ms(&mut self) -> i32;
    /// 原 BC3B90(this+20)，首次待同步修改保存对象时钟的已用时间。
    fn actor_elapsed_ms(&mut self) -> i32;
    /// 原控制端立即通知 0x0D，在实际写入之前完成；同步标记随后设为 -1。
    fn send_mp(&mut self, value: i32) -> Result<()>;
}
#[allow(non_snake_case)]
impl MpState {
    /// A165 7A6DA0 只读当前值。接收端未钳制的位模式与控制端请求分开处理。
    pub fn getMp(&self) -> i32 {
        self.value
    }


    /// 原角色入场初始化使用当前最大 MP，和技能运行时共用同一组同步及减少保护初值。
    pub fn initialized(maximum_mp: i32) -> Self {
        Self {
            value: maximum_mp,
            synchronization_started_ms: -1,
            decrease_block_limit_ms: 0,
        }
    }
    /// 原两个入口都重复检查此门，阻止时间限制内的减少而允许相同值与增加。
    fn decrease_blocked(&self, value: i32, environment: &mut impl MpEnvironment) -> bool {
        environment.decrease_timer_active()
            && environment.decrease_timer_elapsed_ms() < self.decrease_block_limit_ms
            && value < self.getMp()
    }
    /// 原 4BF320 不执行最大/最小钳制，也不检查控制权；接收端必须保留原传入位模式。
    pub fn assign(
        &mut self,
        value: i32,
        reset_synchronization: bool,
        environment: &mut impl MpEnvironment,
    ) -> bool {
        if self.decrease_blocked(value, environment) {
            return false;
        }
        self.value = value;
        if reset_synchronization {
            self.synchronization_started_ms = -1;
        }
        true
    }
    /// 原完整 4BEC30：控制与死亡门、减少保护、钳制、立即/延迟通知，再调用公共实际写入。
    pub fn sendSetMpPacket(
        &mut self,
        value: i32,
        immediate: bool,
        environment: &mut impl MpEnvironment,
    ) -> Result<bool> {
        if !environment.is_controlled()
            || environment.is_dead()
            || self.decrease_blocked(value, environment)
        {
            return Ok(false);
        }
        let mut value = value.max(0);
        if environment.getMpMax() < value {
            value = environment.getMpMax();
        }
        if immediate {
            environment.send_mp(value)?;
            self.synchronization_started_ms = -1;
        } else if self.getMp() != value && self.synchronization_started_ms == -1 {
            self.synchronization_started_ms = environment.actor_elapsed_ms();
        }
        Ok(self.assign(value, false, environment))
    }
    /// 原 4CBD70 的 +1E80 检查：严格超过首次修改后一千毫秒，才经同一请求入口立即通知。
    pub fn flush(&mut self, environment: &mut impl MpEnvironment) -> Result<bool> {
        if self.synchronization_started_ms != -1
            && self.synchronization_started_ms.wrapping_add(1000) < environment.actor_elapsed_ms()
        {
            return self.sendSetMpPacket(self.getMp(), true, environment);
        }
        Ok(false)
    }
}
