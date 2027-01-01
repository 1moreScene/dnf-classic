//! 547560 过滤候选后用 546650 计算权重，偏好相同时保留先登记的对象。
use crate::jobs::constants::job;
use crate::global::object::{getGrowType, getJob};
use super::*;
use crate::character::{attributes::CharacterAttributes, grab::Grab};
use crate::random::interpolate_range;
use dnf_pvf::monster::ai::character::Targeting;

/// FEB618 的脚本状态表。这里的 [down] 是状态 4，和角色枚举中的 Down 不同。
const STATES: [&str; 15] = [
    "[stand]",
    "[sit]",
    "[sit forever]",
    "[damage]",
    "[down]",
    "[die]",
    "[jump]",
    "[jump attack]",
    "[attack]",
    "[hold]",
    "[throw]",
    "[dash]",
    "[dash attack]",
    "[get item]",
    "[buff]",
];

/// 5487F0…548870 累加武器或装备项与对应四维，不读取已乘四维的面板攻击。
fn stats(a: &CharacterAttributes) -> Result<[i32; 4]> {
    let [s, i, v, m] = a.primary_stats()?;
    let [p, q] = a.weapon_attack.map(|v| v.integer().max(-1500));
    let [d, e] = a.equipment_defense.map(|v| v.integer().max(-1500));
    Ok([
        s.wrapping_add(p),
        v.wrapping_add(d),
        i.wrapping_add(q),
        m.wrapping_add(e),
    ])
}

/// 5468EA 和 546A89 分别选择两种比较方向，较大值与较小值之比最高取二。
fn relative_bonus(first: i32, second: i32, weight: i32) -> i32 {
    if first <= second {
        return 0;
    }
    ((f64::from(first) / f64::from(second))
        .min(2.)
        .mul_add(1., -1.)
        * f64::from(weight)) as i32
}

impl Target<'_> {
    /// 同一网络号仍区分角色与地图怪物；不能从 UID 数值猜测对象所属域。
    pub(super) fn key(self)->Option<crate::action::Key> {
        match self {
            Self::Actor(p)=>p.runtime.network_identity.map(crate::action::Key::Character),
            Self::Monster(m)=>Some(crate::action::Key::Monster(m.identity())),
        }
    }
    /// 目标离场后只保存标识，不能保留上一帧的角色引用。
    pub(super) fn id(self) -> Option<[u16; 2]> {
        match self {
            Self::Actor(p) => p.runtime.network_identity,
            Self::Monster(m) => Some(m.identity()),
        }
    }
    /// 4DB4D0 按职业和转职取分类；怪物从 MOB 的同名属性读取。
    fn kind(self) -> i32 {
        match self {
            Self::Actor(p) => match getJob(&p.skill_environment) {
                job::GUNNER | job::AT_GUNNER => 1,
                job::MAGE => i32::from(getGrowType(&p.runtime.attributes) != job::mage::BATTLE_MAGE),
                _ => 0,
            },
            Self::Monster(m) => {
                let c = &m.display().categories;
                i32::from(!c.contains(&11) && c.contains(&12))
            }
        }
    }
    /// 54670D 取当前生命除以上限，先截断百分数再进入插值。
    fn hp_percent(self) -> Result<i32> {
        let (hp, max) = match self {
            Self::Actor(p) => {
                let value = MemberHp::get(p)?;
                (value.hp, value.max)
            }
            Self::Monster(m) => (m.hp, m.max_hp()),
        };
        Ok((f64::from(hp) / f64::from(max) * 100.) as i32)
    }
    /// 5468BC…546A96 只在八个比较权重之一非零时读取两侧属性。
    fn stats(self) -> Result<[i32; 4]> {
        match self {
            Self::Actor(p) => stats(&p.runtime.attributes),
            Self::Monster(m) => {
                let a = &m.data.attacker;
                let d = &m.data.defender;
                Ok([
                    a.strength as i32 + a.weapon_attack[0] as i32,
                    d.vitality as i32 + d.defense[0],
                    a.intelligence as i32 + a.weapon_attack[1] as i32,
                    d.spirit as i32 + d.defense[1],
                ])
            }
        }
    }
}

/// 5466CC、546787、5467BC 的近距离偏好，远于界限时归零。
fn near(weight: i32, distance: i32, limit: i32) -> i32 {
    interpolate_range(weight as f32, 0., distance, limit) as i32
}

impl Apc {
    /// 546650 的二十二列。索引 2 直接跳至公共尾部，18 查询霸体覆盖和当前主体。
    pub(super) fn score(&self, t: Target<'_>) -> Result<i32> {
        Target::Actor(&self.player).score(t, &self.ai.scripts.character.profile.targeting, self.last_attacker)
    }
}

impl Target<'_> {
    /// 54762D 共用 546650。4BB120 分别从怪物 +2434 和 APC 的 AI +2B4 取得最近攻击者。
    pub(in crate::dungeon::battle) fn score(
        self, t: Target<'_>, profile: &Targeting, last_attacker: Option<[u16; 2]>,
    ) -> Result<i32> {
        let Targeting {
            weights,
            states,
            statuses,
            ..
        } = profile;
        if weights[0] == -1 {
            return Ok(0);
        }
        let from = self.position();
        let to = t.position();
        let mut total = 0i32;
        let mut compared = None;
        for (i, &weight) in weights.iter().enumerate().filter(|(_, w)| **w != 0) {
            let bonus = match i {
                0 => near(weight, crate::global::motion::GetDistanceObject(from, to, false), 640),
                1 if last_attacker.is_some() && last_attacker == t.id() => weight,
                3 | 4 if t.kind() == i as i32 - 3 => weight,
                5..=12 => {
                    let (a, b) = if let Some(pair) = compared {
                        pair
                    } else {
                        let pair = (self.stats()?, t.stats()?);
                        compared = Some(pair);
                        pair
                    };
                    let n = (i - 5) / 2;
                    if i % 2 == 1 {
                        relative_bonus(a[n], b[n], weight)
                    } else {
                        relative_bonus(b[n], a[n], weight)
                    }
                }
                13 => near(weight, t.hp_percent()?, 100),
                14 => interpolate_range(0., weight as f32, t.hp_percent()?, 100) as i32,
                15 => near(weight, (from[0] - to[0]).abs(), 640),
                16 => near(weight, (from[1] - to[1]).abs(), 480),
                17 if match t {
                    Target::Actor(p) => Grab::eligible(&p.runtime),
                    Target::Monster(m) => {
                        m.data.damage[0].is_some()
                            && m.data.down.is_some()
                            && !m.statuses.as_ref().is_some_and(|s| s.frozen())
                    }
                } =>
                {
                    weight
                }
                18 if match t {
                    Target::Actor(p) => p.runtime.resources.motions.damage_type() == 1,
                    Target::Monster(m) => m.super_armor(),
                } =>
                {
                    weight
                }
                19 => interpolate_range(0., weight as f32, to[2], 480) as i32,
                20 if STATES
                    .get(t.state() as usize)
                    .is_some_and(|key| states.iter().any(|s| s == key)) =>
                {
                    weight
                }
                21 => statuses
                    .iter()
                    .filter_map(|s| ActiveStatus::ALL.iter().copied().find(|a| a.name() == s))
                    .filter(|s| t.has(*s))
                    .fold(0i32, |v, _| v.wrapping_add(weight)),
                _ => 0,
            };
            total = total.wrapping_add(bonus);
        }
        Ok(total)
    }
}
