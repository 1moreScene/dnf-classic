//! 原 523C10、523F20、524430 和 937F20..938F6A 的公共参数规则。
use crate::{
    attack::AttackActiveStatus,
    character::{attributes::CharacterAttributes, runtime::CharacterRuntime},
    numeric::truncate_i32,
};
use anyhow::{Context, Result};
use dnf_pvf::{
    active_status::{self, ActiveStatusTable},
    character::STATUS_RESISTANCE_TAGS,
};
use serde::Serialize;

/// 原客户端的槽号就是 FECD90 的顺序。变体、反查和名称表必须同步。
macro_rules! define_active_status {
    ($($kind:ident => ($tag:literal, $width:literal),)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
        #[repr(u8)]
        pub enum ActiveStatus {
            $(#[doc = $tag] $kind,)+
        }

        impl ActiveStatus {
            /// 只包含能实例化的异常，不含 ATK 空槽或查询条件。
            pub const ALL: [Self; active_status::COUNT] = [$(Self::$kind,)+];
        }
    };
}
dnf_pvf::active_status_table!(define_active_status);
const _: () = assert!(active_status::COUNT == dnf_protocol::peer::ACTIVE_STATUS_COUNT as usize);
const _: () = assert!(ActiveStatus::Bleeding as u8 == dnf_protocol::peer::DualSwordHitPacket::BLEEDING);
use ActiveStatus::*;

/// 45C53D..45C945 的三组逐槽加数和五个可改第一参数的槽。先在同一能力内覆盖，再按来源相加。
#[derive(Default, Debug, Clone, Copy)]
pub struct StatusControl {
    pub probability: [i32; active_status::COUNT],
    pub request: StatusRequestControl,
}

/// 4BFA57 只遍历 0..16，525215 的五项独立于该循环。随施加者取快照，不改变报文。
#[derive(Default, Debug, Clone, Copy)]
pub struct StatusRequestControl {
    level: [i32; ArmorBreak as usize],
    duration: [i32; ArmorBreak as usize],
    power: [i32; ActiveStatus::POWER.len()],
}

impl ActiveStatus {
    /// 8CFE40 的跳表次序，其他状态没有第一参数倍率。
    const POWER: [Self; 5] = [Poison, Lightning, Stone, Burn, Bleeding];

    /// 从实际异常槽取得独立的第一参数修正槽。
    fn power_index(self) -> Option<usize> {
        Self::POWER.iter().position(|&k| k == self)
    }
}

impl StatusControl {
    /// 8D7E66 的 all 只写三张表，any 不写。按原向量的反向顺序取各槽最后一次赋值。
    pub(in crate::character) fn append(
        &mut self,
        rows: &[dnf_pvf::equipment::ActiveStatusControl],
    ) {
        if rows.is_empty() {
            return;
        }
        for (i, kind) in ActiveStatus::ALL.into_iter().enumerate() {
            if let Some(row) = rows.iter().rev().find(|r| {
                r.status == i || r.status == active_status::ALL as usize
            }) {
                self.probability[i] = self.probability[i].wrapping_add(row.probability);
                if i < self.request.level.len() {
                    self.request.level[i] = self.request.level[i].wrapping_add(row.level);
                    self.request.duration[i] = self.request.duration[i].wrapping_add(row.duration);
                }
            }
            if let Some(index) = kind.power_index()
                && let Some(power) = rows
                    .iter()
                    .rev()
                    .find(|r| r.status == i)
                    .and_then(|r| r.power)
            {
                self.request.power[index] = self.request.power[index].wrapping_add(power);
            }
        }
    }
}

/// 525254..5252FA 的来源和归属可不同。来源离场后不保留对象指针。
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ActiveStatusSource {
    #[serde(skip)]
    pub control: StatusRequestControl,
    pub identity: Option<[u16; 2]>,
    pub parent: Option<[u16; 2]>,
    pub level: i32,
    pub intelligence: i32,
    pub user: bool,
}
impl ActiveStatusSource {
    /// 从伤害属性归属取得智力，独立攻击对象可以另传碰撞标识。
    pub fn character(actor: &CharacterRuntime) -> Result<Self> {
        Ok(Self {
            control: actor.attributes.status_control.request,
            identity: actor.network_identity,
            parent: None,
            level: i32::from(actor.level),
            intelligence: actor.attributes.primary_stats()?[1],
            user: true,
        })
    }

    /// 4BFA57..4BFAB4 发生在概率判定之后、524430 之前。独立物件自身没有穿戴属性。
    pub(crate) fn adjust_request(self, kind: ActiveStatus, slot: &mut AttackActiveStatus) {
        let i = kind as usize;
        if !self.user || self.parent.is_some() || i >= self.control.level.len() || slot.level <= 0 {
            return;
        }
        slot.level = slot.level.wrapping_add(self.control.level[i]);
        slot.duration = truncate_i32(
            (100. + f64::from(self.control.duration[i]))
                * f64::from(slot.duration)
                * f64::from(0.01_f32),
        );
    }

    /// 525189..525254 只改实例内的参数副本。0E 发送和接收均保留控制端的原参数。
    pub(super) fn adjust_power(self, kind: ActiveStatus, parameters: &mut [i32]) {
        if self.user
            && self.parent.is_none()
            && let Some(index) = kind.power_index()
            && let Some(first) = parameters.first_mut()
        {
            let factor =
                ((100. + f64::from(self.control.power[index])) * f64::from(0.01_f32)) as f32;
            *first = truncate_i32(f64::from(*first) * f64::from(factor));
        }
    }
}
impl ActiveStatus {
    /// 46CF63、53A600 的 any 按槽号跳过加速和祝福，仍然包括元素状态。
    pub(crate) const ANY: [Self; active_status::COUNT - 2] = {
        let mut entries = [Slow; active_status::COUNT - 2];
        let (mut i, mut n) = (0, 0);
        while i < Self::ALL.len() {
            let kind = Self::ALL[i];
            if !matches!(kind, Haste | Bless) {
                entries[n] = kind;
                n += 1;
            }
            i += 1;
        }
        assert!(n == entries.len());
        entries
    };
    /// 53A600 供 AI 自身和目标共用。18 跳过加速和祝福，19 检查全部，普通编号只查一个槽。
    pub(crate) fn ai_matches(id: i32, mut active: impl FnMut(Self) -> bool) -> Option<bool> {
        Some(match id {
            active_status::ANY => Self::ANY.into_iter().any(active),
            active_status::ALL => Self::ALL.into_iter().any(active),
            _ => active(*Self::ALL.get(usize::try_from(id).ok()?)?),
        })
    }
    /// 18 为空 ATK 槽，不作为可附加的对象。
    pub fn from_id(id: i32) -> Result<Self> {
        Self::ALL
            .get(usize::try_from(id)?)
            .copied()
            .context("unknown active status")
    }
    /// 装备脚本在反引号中省略外层方括号，沿用 FECD90 的实际槽序。
    pub fn from_equipment_name(name: &str) -> Option<Self> {
        Some(Self::ALL[active_status::equipment_index(name)?])
    }
    /// FECD90 的 PVF 名称，和中文编号表共享下标。
    pub fn name(self) -> &'static str {
        active_status::NAMES[self as usize]
    }
    /// 523C90 单独映射抗性表，跳过穿刺和回避两种非状态属性。
    pub fn resistance(self, attributes: &CharacterAttributes) -> Result<i32> {
        self.resistance_tag()
            .map_or(Ok(0), |tag| attributes.integer(tag))
    }
    /// 523C90 将 CHR 里的穿刺、回避两列跳过，后段比异常表少一项。
    pub(crate) fn resistance_index(self) -> Option<usize> {
        match self {
            Haste | Bless | Element => None,
            Confuse | Hold | ArmorBreak => Some(self as usize - 1),
            _ => Some(self as usize),
        }
    }
    /// 523C90 的属性表映射同时用于 MOB 声明。
    pub(crate) fn resistance_tag(self) -> Option<&'static str> {
        Some(STATUS_RESISTANCE_TAGS[self.resistance_index()?])
    }
    /// 938F70 的参数向量宽度，额外脚本参数仍在记录中保留。
    pub fn parameter_count(self) -> usize {
        active_status::PARAMETER_COUNTS[self as usize]
    }
    /// 原 92AF70 先判上界，再判下界，级数端点以一为起点。
    fn interpolate(table: &ActiveStatusTable, level: i32, [a, b]: [f32; 2]) -> f64 {
        crate::random::interpolate_range(a, b, level.saturating_sub(1), table.max_level - 1)
    }
    /// 937F20、937F70 共用相同等级插值。
    pub fn powers(self, t: &ActiveStatusTable, level: i32) -> [f64; 2] {
        [t.power_1[self as usize], t.power_2[self as usize]]
            .map(|pair| Self::interpolate(t, level, pair))
    }
    /// 938670 依据原选择表区分固定秒、等级插值秒和无公共持续时间。
    pub fn duration(self, t: &ActiveStatusTable, level: i32, target_flags: u32) -> i32 {
        let duration = match self {
            Freeze | Stun | Blind | Stone | Sleep | WeaponBreak | Confuse | Hold | ArmorBreak => {
                truncate_i32(self.powers(t, level)[0] * 1000.)
            }
            Element => 0,
            _ => t.duration[self as usize].saturating_mul(1000),
        };
        (if target_flags & 0x211 == 0x211 {
            duration - duration / 2
        } else {
            duration
        })
        .max(0)
    }
    /// 9388C0，脚本或技能可在调用后显式覆盖时长、概率和专有参数。
    pub fn parameters(
        self,
        t: &ActiveStatusTable,
        level: i32,
        target_flags: u32,
    ) -> AttackActiveStatus {
        let mut parameters = t.etc_parameters[self as usize][..self.parameter_count()]
            .iter()
            .map(|&pair| truncate_i32(Self::interpolate(t, level, pair)))
            .collect::<Vec<_>>();
        match self {
            Burn => {
                parameters[2] = 1;
                parameters[3] = 3000;
            }
            Confuse => parameters[0] = 1,
            _ => {}
        }
        AttackActiveStatus {
            status: self as i32,
            level,
            duration: self.duration(t, level, target_flags),
            parameters,
            ..Default::default()
        }
    }
    /// 4C02C6..4C0372 的 [human armor] 命中分支，4BFFB0 只修改参数副本。
    pub fn human_attack(self, slot: &AttackActiveStatus, rate: f32) -> AttackActiveStatus {
        let mut adjusted = slot.clone();
        let scale = |value: i32| truncate_i32(f64::from(value) * f64::from(rate));
        adjusted.probability = (f64::from(adjusted.probability) * f64::from(rate)) as f32;
        adjusted.duration = scale(adjusted.duration);
        let count = match self {
            Haste | Bless | Confuse => 0,
            Burn => {
                adjusted.parameters.truncate(4);
                2
            }
            _ => adjusted.parameters.len(),
        };
        for value in adjusted.parameters.iter_mut().take(count) {
            *value = scale(*value);
        }
        adjusted
    }
    /// 原 523F20 → 4BD1F0，等级差修正后加目标智力的百分之一，再乘状态抗性项。
    pub fn probability(
        self,
        t: &ActiveStatusTable,
        base: f32,
        delta: i32,
        attrs: &CharacterAttributes,
    ) -> Result<f64> {
        Ok(self.probability_for(
            t,
            base,
            delta,
            attrs.primary_stats()?[1],
            self.resistance(attrs)?,
        ))
    }
    /// 角色与怪物按相同的智力、等级差和对应抗性顺序换算。
    pub(crate) fn probability_for(
        self,
        t: &ActiveStatusTable,
        base: f32,
        delta: i32,
        intelligence: i32,
        resistance: i32,
    ) -> f64 {
        let mut chance = base;
        if !matches!(self, Haste | Bless) {
            chance = scaled(t, delta, chance);
            chance = (f64::from(chance) + f64::from(intelligence) * f64::from(0.01_f32)) as f32;
        }
        Self::after_resistance(chance, resistance)
    }
    /// 4BD1F0 的 +544 接口也可直接调用，调用者已提供最终基础概率。
    pub(crate) fn after_resistance(chance:f32, resistance:i32) -> f64 {
        let reduced = (f64::from(chance) * (100. - f64::from(resistance))) as f32;
        f64::from(reduced / 100.)
    }
    /// 52480C 只对指定类别的时长、前一项或前两项执行等级差换算。
    pub fn adjust(self, t: &ActiveStatusTable, delta: i32, status: &mut AttackActiveStatus) {
        let count = match self {
            Slow | Blind => 2,
            WeaponBreak | ArmorBreak => 1,
            Freeze | Stun | Stone | Sleep | Confuse | Hold => 0,
            _ => return,
        };
        status.duration = truncate_i32(scaled(t, delta, status.duration as f32).into()).max(0);
        for p in status.parameters.iter_mut().take(count) {
            *p = truncate_i32(scaled(t, delta, *p as f32).into());
        }
    }
    /// 对象声组由 52A2C5、52A4B3、52A845 和 52A151 写入，结束时只停本槽声音。
    pub fn sound_group(self) -> Option<(&'static str, i32)> {
        Some(match self {
            Poison => ("G_POISON_LOOP", 2),
            Burn => ("G_POISON_LOOP", 3),
            Lightning => ("CONDITION_LIGTHNING_LOOP", 4),
            Hold => ("ZIEG_NOVA_READY_LOOP", 0x9ca4),
            _ => return None,
        })
    }
    /// 529CB0 起始分派使用原音频标签，包括原文拼写。
    pub(super) fn sound(self) -> Option<&'static str> {
        Some(match self {
            Slow => "CONDITION_SLOW",
            Freeze => "FROZEN",
            Poison | Burn => "CONDITION_POSION",
            Curse => "CONDITION_CURSE",
            Blind => "CONDITION_BLIND",
            Lightning => "CONDTION_LIGHT",
            Stone => "CONDITION_STONE",
            Sleep => "CONDITION_SLEEP",
            Bleeding => "CONDITION_BLOODING",
            Haste => "CONDITION_HASTE",
            Bless => "CONDITION_BLESS",
            Confuse => "CONDITION_CONFUSE",
            _ => return None,
        })
    }
}

/// 523FB2、52450C 在相对修正后写回一次 f32，再加绝对修正。
fn scaled(t: &ActiveStatusTable, delta: i32, value: f32) -> f32 {
    let d = f64::from(delta);
    let relative = ((1. + f64::from(t.level_rate) * d) * f64::from(value)) as f32;
    (f64::from(relative) + f64::from(t.level_absolute_rate) * d) as f32
}
