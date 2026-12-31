//! 斗志之歌的周期检查与待交付的 16h 召唤资格独立于主动出拳动作。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    character::{
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_use::{SkillUseOptions, SkillUseState},
    },
    interval_timer::IntervalTimer,
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result};
use std::cell::Cell;
pub(crate) use crate::jobs::constants::gunner::FIGHTING_SPIRIT as SPIRIT;
pub(crate) const ROBOT: u16 = 60019;
const CHECK_MS: i32 = 50;
const HP_THRESHOLD_PERCENT: i32 = 0;

/// 6FDDBA 先读召唤等级，7CDF97 再从拥有者的技能实例读光环参数。
#[repr(i32)]
enum LevelColumn {
    RobotLevel = 0,
    LifetimeMs = 1,
    Diameter = 2,
    Strength = 3,
    Intelligence = 4,
}

pub(crate) struct Song {
    timer: IntervalTimer,
    summon: Cell<Option<FightingSpirit>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FightingSpirit {
    pub(crate) level: u8,
    pub(crate) position: [i32; 3],
    pub(crate) right: bool,
    pub(crate) data: [u8; 8],
}

impl FightingSpirit {
    /// 6FDDBA 召唤等级只取 L0，范围和持续时间留给召唤物初始化读取。
    fn read(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<Self> {
        let s = &r.skills.skills[&SPIRIT];
        Ok(Self {
            level: GetLevelData(s, LevelColumn::RobotLevel as i32, s.level, Some(m)).try_into()?,
            position: r.position(),
            right: GetDirection(&r.resources) == Direction::Right,
            data: [0; 8],
        })
    }

    /// 7CDF97…7CE0A1 在创建机器人时取拥有者当时的等级和修正，直径从 L2 换成半径。
    pub(crate) fn parameters(
        skills: &SkillCollection,
        modifier: &SkillModifierChain,
    ) -> Result<(i32, i32, [i32; 2])> {
        let s = GetSkill(skills, SPIRIT).context("missing FightingSpirit skill")?;
        let mut modifier = modifier.clone();
        let mut lv =
            |column: LevelColumn| GetLevelData(s, column as i32, s.level, Some(&mut modifier));
        Ok((
            lv(LevelColumn::LifetimeMs),
            lv(LevelColumn::Diameter) / 2,
            [lv(LevelColumn::Strength), lv(LevelColumn::Intelligence)],
        ))
    }

    /// 6FDD2E…6FDDB6 五次独立取样，位置范围与方向枚举分别按 WORD、BYTE 传递。
    fn draw(&mut self, r: &mut CharacterRuntime) {
        self.data = super::robots::launch_data(|| r.damage.random_value());
    }
}

impl Song {
    /// 7080A9 的常驻检查不随角色换动作重置。
    pub(super) fn new() -> Self {
        Self {
            timer: IntervalTimer::new(CHECK_MS, -1, true, true),
            summon: Cell::new(None),
        }
    }
    /// 收包校验失败不得消耗召唤资格。
    pub(crate) fn pending(&self) -> Option<FightingSpirit> {
        self.summon.get()
    }
    /// 本机发起召唤，或观察端成功安装后再清除资格。
    pub(crate) fn take(&self) -> Option<FightingSpirit> {
        self.summon.take()
    }
    /// 7080A9、71ACCC、6FDC40 从角色的周期计时器检查存活与血量，等于 S0 仍可发动。
    #[allow(non_snake_case)]
    pub(super) fn ProcPassiveSkill_FightingSpirit(
        &mut self,
        r: &mut CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<bool> {
        if !IsMyControlObject(r)
            || !self.timer.isOnEvent(r.resources.now_ms)
            || r.hp.dead
            || self.summon.get().is_some()
        {
            return Ok(false);
        }
        let Some(s) = GetSkill(&r.skills, SPIRIT).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        let max = r.attributes.integer("[hp max]")?;
        if max <= 0
            || r.hp.value as f32 * 100. / max as f32
                > GetIntData(s, HP_THRESHOLD_PERCENT, Some(&mut env.modifier)) as f32
        {
            return Ok(false);
        }
        if usage.try_use_skill(
            SPIRIT,
            Some(s),
            SkillUseOptions {
                show_alerts: false,
                ..SkillUseOptions::STANDARD
            },
            env,
        )? {
            let mut pending = FightingSpirit::read(r, &mut env.modifier)?;
            pending.draw(r);
            self.summon.set(Some(pending));
            return Ok(true);
        }
        Ok(false)
    }

    /// 观察席以已通过公共接收入口的技能通知登记一次召唤资格，随机数据随 16h 到达。
    pub(in crate::jobs) fn observe(
        &self,
        index: i32,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if index == SPIRIT && !IsMyControlObject(r) && r.skills.skills[&index].level > 0 {
            self.summon.set(Some(FightingSpirit::read(r, modifier)?));
        }
        Ok(())
    }
}
