//! 活动对象的恢复适配，HP 与技能 MP 均引用已有的同一份实际状态。
use crate::global::object::{GetObjectTime, IsMyControlObject};
use super::{
    player_skill_environment::PlayerSkillEnvironment, regeneration::RegenerationEnvironment,
    runtime::CharacterRuntime,
};
use crate::combat::mp::MpState;
use anyhow::Result;

/// 原场景所有者提供的恢复资料；模式并不能代替独立的 PVP 场景判断。
#[derive(Clone, Copy, Debug)]
pub struct RegenerationScene {
    pub pvp_elapsed_ms: Option<i32>,
    pub is_ai: bool,
    pub hp_scale: f64,
}
impl RegenerationScene {
    /// 原 44ABC0 → B18980 无场景配置时返回 D16E78 的一；未创建 PVP 场景。
    pub fn without_scene() -> Self {
        Self {
            pvp_elapsed_ms: None,
            is_ai: false,
            hp_scale: 1.0,
        }
    }
}
impl CharacterRuntime {
    /// 5AEC8E…5AED06 在 CNChangeHp 首次更新按受体场景列 2 调整正数，5AEECB 在累计插值前截断。
    pub(crate) fn positive_hp_change(&self, amount: i32) -> i32 {
        crate::numeric::truncate_i32(f64::from(amount as f32 * self.regeneration_scene.hp_scale as f32))
    }

    /// 原公共帧更新在 HP/MP 延迟同步之前执行恢复；职业仅提供其已有 MP 所有者。
    pub fn update_regeneration(
        &mut self,
        mp: &mut MpState,
        mp_environment: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        mp_environment.now_ms = self.resources.now_ms;
        mp_environment.actor_elapsed_ms = GetObjectTime(self);
        mp_environment.network_identity = self.network_identity;
        mp_environment.controlling = IsMyControlObject(self);
        mp_environment.maximum_mp = self.attributes.integer("[mp max]")?;
        mp_environment.dead = self.hp.dead;
        let elapsed_ms = crate::global::state::GetObjectWorldTime(&mut self.regeneration_clock, self.resources.now_ms)?;
        let mut state = self.regeneration;
        let result = state.update(&mut RuntimeRegeneration {
            runtime: self,
            mp,
            mp_environment,
            elapsed_ms,
        });
        self.regeneration = state;
        mp_environment.dead = self.hp.dead;
        result
    }
}
struct RuntimeRegeneration<'a> {
    runtime: &'a mut CharacterRuntime,
    mp: &'a mut MpState,
    mp_environment: &'a mut PlayerSkillEnvironment,
    elapsed_ms: i32,
}
impl RegenerationEnvironment for RuntimeRegeneration<'_> {
    /// 圣愈光剑的两项说明均为每分钟二十点，仍通过公共余额和控制权请求恢复。
    fn per_minute(&self)->[i32;2] {
        if self.runtime.resources.worn_ids[9]==28251 {[20,20]}else{[0,0]}
    }
    /// 当前真实场景有比赛时钟才进入 PVP 限制。
    fn is_pvp(&mut self) -> bool {
        crate::global::stage::isPVPMode(&self.runtime.regeneration_scene)
    }
    /// AI 身份由对象所有者提供。
    fn is_ai(&mut self) -> bool {
        self.runtime.regeneration_scene.is_ai
    }
    /// 非 PVP 路径不会查询此时钟。
    fn match_elapsed_ms(&mut self) -> i32 {
        self.runtime
            .regeneration_scene
            .pvp_elapsed_ms
            .expect("PVP scene clock")
    }
    /// 当前帧两次读取指向同一真实恢复时钟；没有另造固定秒计时器。
    fn recovery_elapsed_ms(&mut self) -> i32 {
        self.elapsed_ms
    }
    /// 直接查询角色自身求值结果，成长与运行时倍率立即生效。
    fn hp_regeneration(&mut self) -> Result<i32> {
        self.runtime.attributes.integer("[hp regen speed]")
    }
    /// 技能与恢复共用当前模式。
    fn game_mode(&mut self) -> i32 {
        crate::global::stage::GetCurrentModuleType(&self.mp_environment.modifier)
    }
    /// 场景配置的类别二恢复缩放；未创建场景时使用已核实的无配置返回值。
    fn hp_scale(&mut self) -> Result<f64> {
        Ok(self.runtime.regeneration_scene.hp_scale)
    }
    /// 公共 HP 当前值。
    fn hp(&mut self) -> i32 {
        self.runtime.hp.value
    }
    /// 未注册场景身份的对象不能生成 HP 通知；有身份后复用完整原控制端请求。
    fn request_hp(&mut self, value: i32) -> Result<()> {
        if self.runtime.network_identity.is_some() {
            self.runtime.request_hp(value, false)?;
        }
        Ok(())
    }
    /// HP 请求后再读取同一属性所有者。
    fn mp_regeneration(&mut self) -> Result<i32> {
        self.runtime.attributes.integer("[mp regen speed]")
    }
    /// 与技能消耗共享 MP 实例。
    fn mp(&mut self) -> i32 {
        self.mp.value
    }
    /// HP 恢复可致死；MP 必须读取请求后的真实死亡标记，不能沿用本帧早先快照。
    fn request_mp(&mut self, value: i32) -> Result<()> {
        self.mp_environment.dead = self.runtime.hp.dead;
        self.mp.sendSetMpPacket(value, false, self.mp_environment)?;
        Ok(())
    }
}
