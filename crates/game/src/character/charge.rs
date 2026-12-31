//! 原 56B360 记录发动键，B47150 复查整组按键，BC3B90 读取状态计时器。
//! 各技能自行决定达到上限时立即出手还是继续等待松键。
use crate::global::animation::{GetAniFrameNumber, ProcAnimation, Rewind};
use crate::global::motion::GetUniformVelocity;
use super::{
    player_skill_environment::PlayerSkillEnvironment, runtime_resources::CharacterResources,
    skill_control::PlayerSkillControl,
};
use crate::{
    animation::CNRDAnimation, input::KeyBinding,
};
use anyhow::{Result, ensure};
use std::{collections::BTreeSet, sync::Arc};

/// 需要持续按住发动键的技能。未进入对应阶段时只标记可长按，不提前推进蓄力。
#[derive(Clone, Copy, Default)]
pub struct SkillHold {
    pub active: bool,
    pub progress: f32,
}

impl SkillHold {
    /// 从技能实际使用的时钟和上限计算显示比例，持续防御等没有上限的动作不触发满蓄。
    pub(crate) fn active(elapsed: i32, limit: i32) -> Self {
        Self {
            active: true,
            progress: if limit > 0 {
                (elapsed as f32 / limit as f32).clamp(0., 1.)
            } else {
                0.
            },
        }
    }
}

/// 对应角色 +2EA0 的绑定组。每次匹配按本次的指令或快捷栏记录，不动态替换发动键。
#[derive(Default)]
pub(crate) struct ChargeInput {
    keys: Vec<KeyBinding>,
}

impl ChargeInput {
    /// 换房、动作离开或重新匹配时仅释放本次绑定，保留原有按键缓存。
    pub(crate) fn clear(&mut self) {
        self.keys.clear();
    }

    /// 78F96C、7908DB 将绑定组交给同一个技能管理器，失败时不保留上次的键。
    pub fn matched(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        skill: i32,
    ) -> Result<bool> {
        self.clear();
        Ok(input
            .input
            .match_skill(
                skill,
                input.skills,
                input.checker,
                Some(&mut self.keys),
                input.environment,
            )?
            .is_some())
    }
    /// 78FB11、78FC07、7909F9、790AAA 经 +75C、+38 读取实际发动键。
    pub fn held(
        &self,
        input: &PlayerSkillControl<'_, PlayerSkillEnvironment>,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> bool {
        self.isDownSkillLastKey(&input.environment.bindings, held, res)
    }

    /// 6FFA42 在物件更新期复查角色发动键组，不必重新匹配技能或借用消耗入口。
    #[allow(non_snake_case)]
    pub(crate) fn isDownSkillLastKey(
        &self,
        bindings: &super::input::CharacterInputBindings,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> bool {
        bindings.all_down(&self.keys, held, &res.shortcut_down)
    }
}

/// 保留技能声明的原始时长和按速度修正的本次上限。原版未将两者同时用于帧延迟。
#[derive(Clone, Copy, Default)]
pub(crate) struct ChargeTime {
    base_ms: i32,
    limit_ms: i32,
}

impl ChargeTime {
    /// 6F07A8 保存未经攻速换算的上限。起手帧另按 AD6F00 的实际速度扣除。
    pub fn fixed(ms: i32) -> Result<Self> {
        ensure!(ms > 0, "invalid charge duration");
        Ok(Self { base_ms: ms, limit_ms: ms })
    }
    /// 使用进入本段时按攻速结算的上限，和本帧松键判定读同一个时间。
    pub(crate) fn progress(self, res: &CharacterResources) -> SkillHold {
        SkillHold::active(Self::elapsed(res), self.limit_ms)
    }

    /// 788136、78AF7F 共用 4A2510 的往返插值。满蓄后再等 200 毫秒，只改变绿蓝通道。
    pub fn full_color(after_full_ms: i32) -> Result<Option<[u8; 4]>> {
        if after_full_ms < 200 {
            return Ok(None);
        }
        Self::pulse_color(after_full_ms - 200)
    }

    /// 766F1A、788136 共用 4A2510，实际起始时刻由各自的蓄力状态指定。
    pub(crate) fn pulse_color(elapsed_ms: i32) -> Result<Option<[u8; 4]>> {
        let value =
            crate::global::motion::GetShuttleValue(255, 220, elapsed_ms.max(0) as u64, 100)? as u8;
        Ok(Some([255, value, value, 255]))
    }

    /// 79A38D、79A420..79A436 使用 4C4570 的攻击速度整除，阶段内不随换装重算。
    pub fn by_attack_speed(base_ms: i32, attack_speed: i32) -> Result<Self> {
        ensure!(base_ms > 0 && attack_speed > 0, "invalid charge parameters");
        let limit_ms = base_ms.wrapping_mul(1000) / attack_speed;
        ensure!(limit_ms > 0, "invalid charge duration");
        Ok(Self { base_ms, limit_ms })
    }

    /// 79A3A2..79A3EA 每帧写入基础时长整除帧数，保留动画自身的播放倍率。
    pub fn prepare_effect(self, clock: &mut CNRDAnimation, now: i32) -> Result<()> {
        let delay = self.base_ms / GetAniFrameNumber(clock) as i32;
        for frame in &mut Arc::make_mut(&mut clock.clip).frames {
            crate::global::animation::SetFrameDelayTime(frame, delay);
        }
        Rewind(clock, now)?;
        ProcAnimation(clock, now)?;
        Ok(())
    }

    /// BC3B90 从状态计时器读取经过时间，命中停顿已经由角色公共入口扣除。
    pub fn elapsed(res: &CharacterResources) -> i32 {
        res.GetStateTimer().max(0)
    }

    /// 78FC0A..78FC66 松手或达到上限，发送实际时间，保留跨帧超出的部分。
    pub fn release_at_limit(self, res: &CharacterResources, down: bool) -> Option<i32> {
        let elapsed = Self::elapsed(res);
        (!down || elapsed >= self.limit_ms).then_some(elapsed)
    }

    /// 79A5D2..79A5FE 由收包时间参数计算 43F720 插值及满蓄标志，副本不查询本机输入。
    pub fn resolve(self, elapsed: i32, low: i32, high: i32) -> Result<(i32, bool)> {
        ensure!(self.limit_ms > 0, "missing charge time");
        Self::resolve_fixed(self.limit_ms, elapsed, low, high)
    }

    /// 43F720 → BC7406 先判断经过时间已达上限。固定上限经装备减至零时直接取右端点。
    pub(crate) fn resolve_fixed(limit: i32, elapsed: i32, low: i32, high: i32) -> Result<(i32, bool)> {
        ensure!(limit >= 0 && elapsed >= 0, "invalid charge time");
        Ok((
            GetUniformVelocity(low as f32, high as f32, elapsed, limit),
            elapsed >= limit,
        ))
    }
}
