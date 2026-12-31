//! 原 4EE9E0 的公共技能使用入口；数据计算、库存事务、附加效果和传输各由公共消费者提供。
use crate::jobs::constants::{common, fighter, job, swordman};
use crate::character::state::PauseKind;
use crate::{
    combat::mp::{MpEnvironment, MpState},
    skill::{CNRDSkill, SkillType},
};
use anyhow::Result;
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SkillUseOptions {
    pub show_alerts: bool,
    pub consume_mp: bool,
    pub consume_items: bool,
}

impl SkillUseOptions {
    /// 普通发动与三段斩每段都经过完整的使用检查。
    pub const STANDARD: Self = Self { show_alerts: true, consume_mp: true, consume_items: true };
    /// 猛龙断空斩移动后再发动只重新扣除 MP。
    pub const MP_ONLY: Self = Self { consume_items: false, ..Self::STANDARD };
    /// 关闭持续技能、波动眼替代技仍有冷却和次数检查。
    pub const NO_COST: Self = Self { consume_mp: false, ..Self::MP_ONLY };
}

/// 快捷栏预判区分 56B360 的按键查询和 4EE9E0 的技能使用，实际处理仍由角色逐帧执行。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillShortcut {
    Disabled,
    InputOnly,
    Use(SkillUseOptions),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub enum SkillUseFailure {
    LimitCount,
    CoolTime,
    Mp,
    MissingItem(i32),
    /// 740125 附带所缺待机炫纹数量。
    MissingChasers(i32),
    InventoryTransaction,
}
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SkillItemStack {
    pub slot: i32,
    pub quantity: u32,
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SkillUseNotification {
    pub skill: u8,
    pub level: u8,
    pub remaining_mp: i32,
    /// 原 +3C8 与角色 +3094 决定的指令附加处理标志，和自动冷却声明分开。
    pub run_skill_hooks: bool,
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SkillUseState {
    pub mp: MpState,
    pub pause_kind: PauseKind,
    /// 原角色 +2A0C 的按技能编号计数；不存在项读零。
    pub use_counts: BTreeMap<i32, i32>,
    pub has_inventory: bool,
    /// 原 +30C8，比较 +30A0 计时器已用时间。
    pub item_decrease_block_limit_ms: i32,
    /// 原 +3094，只阻止再次启动指令附加处理。
    pub skill_hooks_active: bool,
    /// 原 +2A54、+2A58、+2A5C，保留三者各自的写入条件。
    pub counted_skill_uses: i32,
    pub skill_use_mark: i32,
    pub skill_use_followup_count: i32,
}

pub trait SkillUseEnvironment: MpEnvironment {
    /// 原 440150，环境是否启用联赛禁用声明检查。
    fn league_restrictions_apply(&mut self) -> bool;
    /// 原对象虚接口 +34；每次读取保留入口的短路顺序。
    fn is_ai(&mut self) -> bool;
    /// 原保护模式编号，读取物品消耗门与 MP 引导条件。
    fn game_mode(&mut self) -> i32;
    /// 原模式四的场景子编号 +28。
    fn mode_four_submode(&mut self) -> i32;
    /// 原 DAT_010DC134 与当前对象比较，不等同于任意 AI 控制权。
    fn is_local_player(&mut self) -> bool;
    /// 原 +370 职业编号；公共统计保留原三个技能例外，职业执行仍在职业模块。
    fn job(&mut self) -> i32;
    /// 原 561440，实际实现必须读取技能实例冷却时钟。
    fn is_in_cool_time(&mut self, skill: &CNRDSkill) -> bool;
    /// 原 5631F0；检查和实际扣除各计算一次，不能缓存第一次结果。
    fn mp_cost(&mut self, skill: &CNRDSkill) -> Result<i32>;
    /// 原 BC3B70(this+30A0)，与 MP 减少保护的活动位判定不同。
    fn item_timer_started(&mut self) -> bool;
    /// 原 BC3B90(this+30A0)。
    fn item_timer_elapsed_ms(&mut self) -> i32;
    /// 原 5636D0，调用公共技能物品数值消费者，保留零项和重复项。
    fn item_requirements(&mut self, skill: &CNRDSkill) -> Result<Vec<(i32, i32)>>;
    /// 原 B081A0，脚本物品编号先解析为实际物品标识。
    fn resolve_item(&mut self, item: i32) -> Result<i32>;
    /// 原 486370 与库存槽位 +34，只查询原首个匹配槽，不合并多个栈。
    fn find_item(&mut self, item: i32) -> Option<SkillItemStack>;
    /// 原 487D50(...,2)，只在此前全部门允许后提交按顺序收集的槽位和数量。
    fn consume_item_stacks(&mut self, stacks: &[(i32, u32)]) -> Result<bool>;
    /// 原本地化提示消费者；文本和声音资源由 UI 层从原资源读取。
    fn show_failure_message(&mut self, failure: SkillUseFailure);
    /// 原 ALERT_1 播放，只有次数与冷却失败调用。
    fn play_alert(&mut self);
    /// 原 +68C。
    fn signal_cool_time_failure(&mut self);
    /// 原 +688。
    fn signal_mp_or_item_failure(&mut self);
    /// 原模式三的任务/引导对象 +274。
    fn low_mp_guide_stage(&mut self) -> i32;
    /// 原 A79980。
    fn show_low_mp_guide(&mut self);
    /// 原 4DB130，部分失败会启动对象的失败反馈计时器。
    #[allow(non_snake_case)]
    fn startCantUseSkillWarning(&mut self);
    /// 原 4D9BA0，非 AI 的实际 MP 消耗统计。
    fn record_mp_consumption(&mut self, cost: i32);
    /// 原 23 个槽位的 +1D0 事件三，参数向量为技能编号、调用入口时的等级。
    fn skill_use_event(&mut self, slot: usize, skill: i32, level: i32, state: &mut SkillUseState);
    /// 原 P2P 0x19：在全部槽位事件之后读取 MP，再通知；传输层补对象编号。
    fn send_skill_use(&mut self, notification: SkillUseNotification) -> Result<()>;
    /// 原 563460(DAT_010DC134,-1)，频道请求使用本地控制角色的倍率。
    fn local_skill_cool_time(&mut self, skill: &CNRDSkill) -> Result<i32>;
    /// 原 BD3C60 返回十五位随机数，频道正文写入两个字节。
    fn channel_time(&mut self) -> i32;
    /// 原频道 0x29，和对等通知是两条传输路径。
    fn send_channel_skill_use(&mut self, skill: u8, cool_time: u16, time: u16) -> Result<()>;
    /// 原发送后的日志再次读取冷却值，不能挪到发送之前。
    fn trace_channel_skill_use(&mut self, skill: i32, cool_time: i32);
}
/// 4EEC60 计时器拒绝和材料不足触发不同的反馈；预览仅借用结果。
pub(crate) enum MaterialCheck {
    Ready,
    Blocked,
    Missing(i32),
}

impl SkillUseState {
    /// 先查本地材料冷却，再按 SKL 原列序查首个匹配槽。预览不写库存，提交阶段另做整批复核。
    pub(crate) fn check_materials(
        &self,
        environment: &mut impl SkillUseEnvironment,
        skill: &CNRDSkill,
        check_items: bool,
        mut collect: impl FnMut(i32, u32),
    ) -> Result<MaterialCheck> {
        const DUEL: i32 = 4;
        const EXEMPT_SUBMODE: i32 = 8;
        if (environment.game_mode() == DUEL && environment.mode_four_submode() == EXEMPT_SUBMODE)
            || !environment.is_local_player()
        {
            return Ok(MaterialCheck::Ready);
        }
        if environment.item_timer_started()
            && environment.item_timer_elapsed_ms() < self.item_decrease_block_limit_ms
        {
            return Ok(MaterialCheck::Blocked);
        }
        if check_items {
            for (item, count) in environment.item_requirements(skill)? {
                if count == 0 {
                    continue;
                }
                let item = environment.resolve_item(item)?;
                if self.has_inventory {
                    let Some(stack) = environment.find_item(item).filter(|s| s.quantity >= count as u32) else {
                        return Ok(MaterialCheck::Missing(item));
                    };
                    collect(stack.slot, count as u32);
                }
            }
        }
        Ok(MaterialCheck::Ready)
    }

    /// 预览只检查正上限，正式执行在调用处保留 AI 豁免和原非零上限条件。
    pub(crate) fn reached_limit(&self, index: i32, limit: i32) -> bool {
        self.use_counts.get(&index).copied().unwrap_or_default() >= limit
    }


    /// 原次数/冷却/MP 提示共用非 AI 消息门，声音和虚接口仍由各自失败分支执行。
    fn message(environment: &mut impl SkillUseEnvironment, failure: SkillUseFailure) {
        if !environment.is_ai() {
            environment.show_failure_message(failure);
        }
    }
    /// 执行原完整入口的门控和提交顺序；失败不启动冷却，成功也不在此伪造自动冷却。
    pub fn try_use_skill(
        &mut self,
        index: i32,
        skill: Option<&CNRDSkill>,
        mut options: SkillUseOptions,
        environment: &mut impl SkillUseEnvironment,
    ) -> Result<bool> {
        if !environment.is_controlled() || self.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let Some(skill) = skill else { return Ok(false) };
        let level = skill.level;
        if level == 0 || (environment.league_restrictions_apply() && skill.data.league_ban == 1) {
            return Ok(false);
        }
        if environment.is_ai() {
            options.show_alerts = false;
        }
        let limit = skill.limit_count(-1)?;
        let mut allowed = true;
        if !environment.is_ai()
            && limit != 0
            && self.reached_limit(index, limit)
        {
            if options.show_alerts {
                Self::message(environment, SkillUseFailure::LimitCount);
                environment.play_alert();
            }
            allowed = false;
        }
        if environment.is_in_cool_time(skill) {
            if options.show_alerts {
                Self::message(environment, SkillUseFailure::CoolTime);
                environment.play_alert();
                environment.signal_cool_time_failure();
            }
            allowed = false;
        }
        if options.consume_mp && self.mp.getMp() < environment.mp_cost(skill)? {
            if options.show_alerts {
                Self::message(environment, SkillUseFailure::Mp);
                if environment.game_mode() == 3
                    && environment.is_local_player()
                    && environment.low_mp_guide_stage() == 0
                {
                    environment.show_low_mp_guide();
                }
                environment.signal_mp_or_item_failure();
            }
            allowed = false;
        }
        if options.consume_items {
            let mut stacks = Vec::new();
            match self.check_materials(environment, skill, true, |slot, count| stacks.push((slot, count)))? {
                MaterialCheck::Blocked => {
                    environment.signal_mp_or_item_failure();
                    environment.startCantUseSkillWarning();
                    return Ok(false);
                }
                MaterialCheck::Missing(item) => {
                    if options.show_alerts {
                        Self::message(environment, SkillUseFailure::MissingItem(item));
                        environment.signal_mp_or_item_failure();
                        environment.startCantUseSkillWarning();
                    }
                    return Ok(false);
                }
                MaterialCheck::Ready => {}
            }
            if self.has_inventory
                && allowed
                && !stacks.is_empty()
                && !environment.consume_item_stacks(&stacks)?
            {
                if options.show_alerts {
                    Self::message(environment, SkillUseFailure::InventoryTransaction);
                    environment.signal_mp_or_item_failure();
                }
                allowed = false;
            }
        }
        if !allowed {
            if options.show_alerts {
                environment.startCantUseSkillWarning();
            }
            return Ok(false);
        }
        if limit != 0 && skill.data.auto_limit_count_reduce != 0 {
            let count = self.use_counts.entry(index).or_default();
            *count = count.wrapping_add(1);
        }
        if (environment.job() != job::SWORDMAN || index != swordman::WEAPON_COMBO)
            && (environment.job() != job::FIGHTER || index != fighter::JUNK)
            && index != common::BACK_STEP
        {
            self.counted_skill_uses = self.counted_skill_uses.wrapping_add(1);
            self.skill_use_followup_count = 0;
        }
        self.skill_use_mark = 1;
        if options.consume_mp {
            let cost = environment.mp_cost(skill)?;
            self.mp
                .assign(self.mp.getMp().wrapping_sub(cost), true, environment);
            if !environment.is_ai() {
                environment.record_mp_consumption(cost);
            }
        }
        let run_skill_hooks =
            skill.command_advantage && !self.skill_hooks_active && !environment.is_ai();
        for slot in 0..23 {
            environment.skill_use_event(slot, index, level, self);
        }
        environment.send_skill_use(SkillUseNotification {
            skill: index as u8,
            level: level as u8,
            remaining_mp: if options.consume_mp { self.mp.getMp() } else { 0 },
            run_skill_hooks,
        })?;
        if !environment.is_ai() && skill.data.skill_type != SkillType::Passive {
            let cool_time = environment.local_skill_cool_time(skill)?;
            let time = environment.channel_time();
            environment.send_channel_skill_use(index as u8, cool_time as u16, time as u16)?;
            let cool_time = environment.local_skill_cool_time(skill)?;
            environment.trace_channel_skill_use(index, cool_time);
        }
        Ok(true)
    }
}
