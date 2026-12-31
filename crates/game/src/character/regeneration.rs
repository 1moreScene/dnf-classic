//! 原 4DA920 → 4BCA10 的公共 HP/MP 自动恢复；请求和实际赋值继续使用各自公共入口。
use crate::numeric::truncate_i32;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// 原角色 +1E60、+1E70、+1E68；整数计时样本与两种单精度余额分别保存。
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct RegenerationState {
    pub previous_ms: i32,
    pub hp_fraction: f32,
    pub mp_fraction: f32,
}

/// 模式、对象时钟与属性由所属场景提供；不能在职业代码中另写恢复公式。
pub trait RegenerationEnvironment {
    /// 原 43FBB0 的 PVP 场景判断。
    fn is_pvp(&mut self) -> bool;
    /// 原对象虚接口 +34，仅在 PVP 路径读取。
    fn is_ai(&mut self) -> bool;
    /// 原 PVP 场景 +4C 计时器，严格超过 120000 毫秒才停止玩家恢复。
    fn match_elapsed_ms(&mut self) -> i32;
    /// 原对象 +80 的已用时间；一次更新先后读取两次。
    fn recovery_elapsed_ms(&mut self) -> i32;
    /// 明确写作每分钟固定恢复的装备量，不把 HP 与 MP 的不同倍率当成相同单位。
    fn per_minute(&self) -> [i32;2] { [0;2] }
    /// 原属性 +208/+210 的整数 getter。
    fn hp_regeneration(&mut self) -> Result<i32>;
    /// 原 GameInfo +18 的模式，模式四跳过 HP 场景缩放。
    fn game_mode(&mut self) -> i32;
    /// 原 44ABC0(actor,2)，在单精度恢复量写回之后调用。
    fn hp_scale(&mut self) -> Result<f64>;
    /// 原 +384 返回的 HP 存储，在请求前读取当前值。
    fn hp(&mut self) -> i32;
    /// 原 +40C(value,0,0)，拒绝请求也不返还已消费的整数余额。
    fn request_hp(&mut self, value: i32) -> Result<()>;
    /// 原 +368(3) 在 HP 请求之后重新读取 MP 属性 +218/+220。
    fn mp_regeneration(&mut self) -> Result<i32>;
    /// 原 +384 返回的 MP 存储，不使用另一份技能 MP 副本。
    fn mp(&mut self) -> i32;
    /// 原 +414(value,0)，保留公共控制权、死亡、减少保护及同步门。
    fn request_mp(&mut self, value: i32) -> Result<()>;
}
impl RegenerationState {
    /// 原 4BDB60 的恢复重置：保存当前 +80 样本，清空两份余额；不回满 HP/MP。
    pub fn reset(&mut self, elapsed_ms: i32) {
        *self = Self {
            previous_ms: elapsed_ms,
            ..Self::default()
        };
    }
    /// 原完整自动恢复入口，保留原浮点写回、整数回绕、HP/MP 查询与请求顺序。
    pub fn update(&mut self, environment: &mut impl RegenerationEnvironment) -> Result<()> {
        if environment.is_pvp() && !environment.is_ai() && environment.match_elapsed_ms() > 120_000
        {
            return Ok(());
        }
        let elapsed = environment
            .recovery_elapsed_ms()
            .wrapping_sub(self.previous_ms) as f32;
        self.previous_ms = environment.recovery_elapsed_ms();
        let rate = environment.hp_regeneration()?;
        let scale = if environment.game_mode() != 4 {
            Some(environment.hp_scale()?)
        } else {
            None
        };
        let [hp,mp]=environment.per_minute();
        if hp!=0 || mp!=0 {
            let minutes=f64::from(elapsed)/60000.;
            self.hp_fraction+=(f64::from(hp)*minutes*scale.unwrap_or(1.)) as f32;
            self.mp_fraction+=(f64::from(mp)*minutes) as f32;
        }
        if let Some(integer) = self.accumulate_hp(rate, elapsed, scale) {
            let requested = environment.hp().wrapping_add(integer);
            environment.request_hp(requested)?;
            self.hp_fraction -= integer as f32;
        }
        if let Some(integer) = self.accumulate_mp(environment.mp_regeneration()?, elapsed) {
            let requested = environment.mp().wrapping_add(integer);
            environment.request_mp(requested)?;
            self.mp_fraction -= integer as f32;
        }
        Ok(())
    }

    /// 4BCA8B…4BCB2A 先将恢复量落单精度，再应用场景倍率。角色与怪物共享余额计算。
    pub(crate) fn accumulate_hp(
        &mut self,
        rate: i32,
        elapsed: f32,
        scale: Option<f64>,
    ) -> Option<i32> {
        let mut hp = amount(rate, elapsed, 0.01);
        if let Some(scale) = scale {
            hp = (scale * f64::from(hp)) as f32;
        }
        self.hp_fraction += hp;
        (self.hp_fraction.abs() >= 1.).then(|| truncate_i32(f64::from(self.hp_fraction)))
    }

    /// 4BCB99..4BCBDF 的小数余额，角色和怪物在实际请求前取相同的整数部分。
    pub(crate) fn accumulate_mp(&mut self, rate: i32, elapsed: f32) -> Option<i32> {
        self.mp_fraction += amount(rate, elapsed, 0.05);
        (self.mp_fraction.abs() >= 1.).then(|| truncate_i32(f64::from(self.mp_fraction)))
    }
}

/// 原 D255FC/D255F8 与 D161C0 均为 f32；不能改为数学上更简洁的每分钟除数。
fn amount(rate: i32, elapsed: f32, coefficient: f32) -> f32 {
    (f64::from(rate) * f64::from(elapsed) * f64::from(coefficient) * f64::from(0.001_f32)) as f32
}

/// 原对象 +80 活动计时器的恢复用途；只完全暂停会停止，部分受击暂停仍累计时间。
#[derive(Clone, Copy, Debug)]
pub struct RegenerationClock {
    last_ms: i32,
    timer: crate::timer::CNTimer,
}
impl RegenerationClock {
    /// 对象构造时从零开始计时，不把进程绝对时刻当作首次恢复量。
    pub fn new(now_ms: i32) -> Self {
        let mut timer = crate::timer::CNTimer::default();
        timer.SetEnable(true);
        timer.Start(0, 0, now_ms);
        Self { last_ms: now_ms, timer }
    }
    /// 按原计时器有符号整数回绕前进，完全暂停的时间不进入累计值。
    pub fn advance(&mut self, now_ms: i32) -> Result<i32> {
        let elapsed = now_ms.wrapping_sub(self.last_ms);
        ensure!(elapsed >= 0, "regeneration clock moved backwards");
        self.last_ms = now_ms;
        Ok(self.timer.Get(now_ms))
    }
    /// 原 4A7960 的第二层暂停门；先结算旧状态，跨越完全暂停边界时再停表或续表。
    pub fn set_pause(&mut self, kind: super::state::PauseKind, now_ms: i32) -> Result<()> {
        self.advance(now_ms)?;
        if kind.native_code() >= super::state::PauseKind::Full.native_code() {
            self.timer.Suspend(now_ms);
        } else {
            self.timer.resume(now_ms);
        }
        Ok(())
    }
}
