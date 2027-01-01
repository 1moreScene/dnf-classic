//! 46C030、463B20、46C270 的装备事件与 5E5770 的范围属性。计时属于实例，不写回 PVF。
use dnf_pvf::equipment::change_status as stat;
use crate::character::active_status::ActiveStatus;
use crate::global::attack::GetAttackType;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{IsMyControlObject, getJob};
mod aura;
pub mod attack;
pub mod specific;
pub mod buff;
pub(crate) mod damage;
pub mod summon;
#[cfg(test)]
#[path = "equipment_effects/equipment_effects_test.rs"]
mod tests;
use super::equipment_sets::SetAbilitySelection;
use crate::random::room_random;
use anyhow::{Result, ensure};
pub use aura::*;
use dnf_protocol::{
    peer::{EquipmentEffectPacket, HitPacket, HpDamagePacket},
    player::EquippedItem,
};
use dnf_pvf::equipment::{
    Ability, Catalog, ChangeStatus, EquipmentCondition, EquipmentEffect as Effect,
    EquipmentTest as Test, ItemAura, JOBS,
};
use std::collections::BTreeMap;

/// 46C2EB 和 46C366 区分实例附魔与原孔号。编号只用于本地生命周期，不追加到 2D。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnchantSource {
    Card(u32),
    Socket { index: u8, jewel: u32 },
}

#[derive(Debug, Clone)]
pub struct EffectSource {
    pub enchant: Option<EnchantSource>,
    pub item: u32,
    pub slot: u8,
    pub set: Option<SetAbilitySelection>,
    pub aura: Option<ItemAura>,
    pub conditions: Vec<EquipmentCondition>,
}

impl EffectSource {
    /// 46467E 优先写入孔号加三，否则写能力 +574 的单件、套装或卡片类型。
    fn source(&self) -> u8 {
        match self.enchant {
            Some(EnchantSource::Card(_)) => 2,
            Some(EnchantSource::Socket { index, .. }) => 3 + index,
            None => u8::from(self.set.is_some()),
        }
    }
    /// 46C0FF 先查生效的套装键，46C127 再查实际物品 +170。套装的计数按原穿戴资料计算。
    pub fn collect(
        catalog: &Catalog,
        worn: &[EquippedItem],
        sets: &[SetAbilitySelection],
    ) -> Result<Vec<Self>> {
        let mut ordered = worn.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|i| i.slot);
        let mut sources = vec![];
        for item in ordered {
            let equ = catalog.get(item.id)?;
            let mut add = |a: &Ability, set: Option<SetAbilitySelection>, enchant: Option<EnchantSource>| {
                let aura = a.item_aura.clone().filter(|a| a.change.kind != stat::INVALID);
                let mut conditions=a.conditions.clone();
                if enchant.is_none() && equ.usable(item.durability) {
                    specific::complete_conditions(item.id,set.as_ref(),&mut conditions);
                }
                if aura.is_some() || !conditions.is_empty() {
                    sources.push(Self {
                        item: item.id,
                        slot: item.slot,
                        set,
                        enchant,
                        aura,
                        conditions,
                    });
                }
            };
            for set in sets.iter().filter(|s| s.slot == item.slot) {
                add(&set.ability(catalog)?.ability, Some(set.clone()), None);
            }
            if let Some(p) = &equ.parameters {
                add(&p.ability, None, None);
                if let Some(card) = catalog.1.enchanter.resolve(item.slot, item.enchant)?
                    && equ.usable(item.durability)
                {
                    add(card, None, Some(EnchantSource::Card(item.enchant)));
                }
            } else if let Some(a) = &equ.avatar {
                let mut conditions = a.ability.conditions.clone();
                for t in &a.triggers {
                    let trigger = if t.condition == "[casting]" {
                        Test::Casting(t.argument)
                    } else {
                        Test::AttackSuccess(t.argument)
                    };
                    let mut objects = vec![];
                    for &([id, x, y, z, level, mode], ref particle) in &t.passive_objects {
                        objects.push(dnf_pvf::equipment::PassiveObjectEffect {
                            index: id.try_into()?,
                            offset: [x, y, z],
                            level,
                            mode,
                            particle: particle.clone(),
                        });
                    }
                    conditions.push(EquipmentCondition {
                        tests: vec![
                            Test::Cooltime(t.cooltime),
                            Test::Module(vec![t.module.clone()]),
                            trigger,
                        ],
                        effects: vec![
                            Effect::Target(t.target.clone(), None),
                            Effect::PassiveObject(objects),
                            Effect::Probability(t.probability),
                        ],
                    });
                }
                let aura = a.ability.item_aura.clone().filter(|a| a.change.kind != stat::INVALID);
                if aura.is_some() || !conditions.is_empty() {
                    sources.push(Self {
                        item: item.id, slot: item.slot, set: None, enchant: None, aura, conditions,
                    });
                }
                // 46C1B0 按原孔顺序遍历，空孔不压缩。校验由同一装扮规则负责。
                let jewels = catalog.1.validate(a, item.durability, &item.avatar_sockets)?;
                let occupied = dnf_pvf::equipment::avatar_sockets(&item.avatar_sockets)?
                    .filter(|c| c.jewel != 0);
                for (cell, jewel) in occupied.zip(jewels) {
                    let ability = &jewel.enchant;
                    if !ability.conditions.is_empty() || ability.item_aura.is_some() {
                        sources.push(Self {
                            item: item.id,
                            slot: item.slot,
                            set: None,
                            enchant: Some(EnchantSource::Socket { index: cell.index, jewel: cell.jewel }),
                            aura: ability.item_aura.clone().filter(|a| a.change.kind != stat::INVALID),
                            conditions: ability.conditions.clone(),
                        });
                    }
                }
            }
        }
        Ok(sources)
    }
}

/// 463D30..463FDB 的事件号，发送端和接收端均以实际发生的事件筛选条件。
#[derive(Debug, Clone, Copy)]
pub enum EquipmentEvent {
    AttackSuccess,
    Hit,
    UseSkill { job: u8, id: i32, casting: bool },
    EventUseSkill { job: u8, id: i32 },
    CheckDamage,
    Death,
    StateChanged,
    Timer,
    EventAttackSuccess,
}

impl EquipmentEvent {
    /// 463E2C、463E55、463E7B、463ED0、463FAB、463FDB 的原分派顺序。
    pub fn code(self) -> u8 {
        match self {
            Self::AttackSuccess => 0,
            Self::Hit => 1,
            Self::UseSkill { .. } => 2,
            Self::EventUseSkill { .. } => 3,
            Self::EventAttackSuccess => 4,
            Self::CheckDamage => 6,
            Self::Death => 7,
            Self::StateChanged => 8,
            Self::Timer => 9,
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct EventContext {
    /// 装备事件入口遍历的槽数。42B850 复活只遍历前十九槽，普通帧保留完整穿戴表。
    pub slot_count: Option<u8>,
    pub status_probability: [i32; ActiveStatus::ALL.len()],
    pub mode: i32,
    pub target: Option<[u16; 2]>,
    /// 58ED00 在原判交点创建，队友回传伤害时目标可能已经位移。
    pub contact: Option<[i16; 6]>,
    /// 13 的实际攻击者与原始交点。物件可在 14 到达前注销，不能退回穿戴者身份匹配。
    pub hit: Option<HitPacket>,
    pub combo: Option<attack::Combo>,
    pub target_died: bool,
    pub critical: bool,
    pub counter: bool,
    pub back_attack: bool,
    pub magical: Option<bool>,
    pub elements: Vec<i32>,
    pub state: Option<&'static str>,
    /// 461832 → 470BD0 查询整个类别向量。
    pub categories: Vec<usize>,
    pub target_type: Option<&'static str>,
    pub my_statuses: Vec<ActiveStatus>,
    pub target_statuses: Vec<ActiveStatus>,
    pub hp_mp: [(i32, i32); 2],
    pub skill: Option<(u8, i32)>,
    pub overkill: bool,
    pub damage: i32,
    /// 即使为零也属于已计算的命中，不应等待另一条 14。
    pub damage_known: bool,
    pub distance: Option<i32>,
    pub attack_type: i32,
    pub attacker: Option<(&'static str, i32)>,
}

impl EventContext {
    /// 4BEAC0、4AA888 → 4AA967 由根角色的控制端派发。物件只提供自身攻击资料。
    pub fn from_attack_hit(
        player: &crate::jobs::player::PlayerCharacter,
        object: Option<&crate::passive_object::PassiveObject>,
        attack: &crate::attack::AttackInfo,
        packet: &HitPacket,
    ) -> Option<Self> {
        let r = &player.runtime;
        let owner = r.network_identity?;
        if !IsMyControlObject(r) || packet.stuck {
            return None;
        }
        if let Some(o) = object {
            if o.equipment_source
                || !attack.has_damage()
                || owner[0] != 0x111
                || o.local_identity() != packet.attacker
                || o.attack_root() != owner
            {
                return None;
            }
        } else if packet.attacker != owner {
            return None;
        }
        let mut ctx = Self {
            target: Some(packet.target),
            contact: Some(crate::combat::hit_receive::hit_contact(packet).temporary_contact()),
            hit: Some(packet.clone()),
            my_statuses: r.resources.statuses.active().map(|(kind, _)| kind).collect(),
            damage_known: !attack.reports_hit_damage(),
            ..Self::from_attack(attack)
        };
        if object.is_none() {
            ctx.record_character(
                getJob(&player.skill_environment),
                r.action.getCurrentSkillIndex(),
            );
        }
        Some(ctx)
    }

    /// 14 回写同一次接触的双身份与六个坐标。首坐标仍为浮点位模式，不能用 6BE920 的短整数比较。
    pub fn matches_report(&self, report: &HpDamagePacket) -> bool {
        self.hit.as_ref().is_some_and(|p| {
            p.attacker == report.attacker
                && p.target == report.target
                && p.contact_x_bits == report.contact_x_bits
                && p.contact_remaining == report.contact_remaining
        })
    }

    /// 461E2B 使用有符号小于。461DCE 独立比较最大 HP 的 30%，不读取死亡结算标志。
    pub fn record_attack(&mut self, hp: i32, maximum: i32, damage: i32, critical: bool) {
        self.damage = damage;
        self.damage_known = true;
        self.critical = critical;
        self.target_died = hp < damage;
        self.overkill =
            hp > 0 && f64::from(damage as f32) >= f64::from(maximum) * f64::from(0.3f32);
    }
    /// 461AA9 只有直接发动攻击的角色可以提供职业，物件不能借用发射者的职业和技能。
    pub fn record_character(&mut self, job: i32, skill: i32) {
        self.attacker = Some(("character", job));
        self.skill = (skill >= 0).then_some((job as u8, skill));
    }
    /// 4C1B48 在扣血之前检查受击条件，4C2570 另以实际伤害派发事件 6。
    pub fn hit_events(
        mut self,
        before: i32,
        after: i32,
        maximum: i32,
    ) -> impl Iterator<Item = (EquipmentEvent, Self)> {
        self.hp_mp[0] = (before, maximum);
        let check = (self.damage > 0).then(|| {
            let mut checked = self.clone();
            checked.hp_mp[0].0 = after;
            (EquipmentEvent::CheckDamage, checked)
        });
        std::iter::once((EquipmentEvent::Hit, self)).chain(check)
    }
    /// 4646E4 取碰撞源已安装的 ATK，保留元素树的顺序。
    pub fn from_attack(attack: &crate::attack::AttackInfo) -> Self {
        Self {
            elements: attack.elemental_properties.iter().copied().collect(),
            attack_type: GetAttackType(attack),
            magical: match GetAttackType(attack) {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            ..Default::default()
        }
    }

    /// 本机触发与 2D 接收均按当前场景判定，接收不回放其他事件条件。
    fn permits_mode(test: &Test, mode: i32) -> bool {
        match test {
            Test::DisablePvp(n) => *n == 0 || !matches!(mode, 4 | 6 | 7 | 9 | 10),
            Test::Module(m) => m.iter().any(|t| match t.as_str() {
                "[dungeon]" => matches!(mode, 0 | 3),
                "[pvp]" => mode == 4,
                "[dead tower]" => mode == 10,
                "[war room]" => mode == 6,
                "[assault]" => mode == 9,
                _ => false,
            }),
            _ => true,
        }
    }

    /// 461CDC 和 46299B 对非零攻击成功或被击参数返回真。未提供的事件数据不得视为已命中。
    fn matches(&self, test: &Test, event: EquipmentEvent) -> bool {
        let skill = |job: u8, id: i32, name: &str, index: i32| {
            index == id
                && (name == "common"
                    || JOBS
                        .get(usize::from(job))
                        .is_some_and(|s| s.trim_matches(['[', ']']) == name))
        };
        match test {
            Test::Cooltime(_) => true,
            Test::Module(_) | Test::DisablePvp(_) => Self::permits_mode(test, self.mode),
            Test::Time(..) => matches!(event, EquipmentEvent::Timer),
            Test::AttackSuccess(n) => matches!(event, EquipmentEvent::AttackSuccess) && *n != 0,
            Test::Hit(n) => matches!(event, EquipmentEvent::Hit) && *n != 0,
            // 461139..461184 的比较是严格大于，461450、4625CB 的近距离不含 150。
            Test::CheckDamage(unit, n) => {
                matches!(event, EquipmentEvent::CheckDamage)
                    && match unit.as_str() {
                        "%" => {
                            self.hp_mp[0].1 > 0
                                && self.damage > self.hp_mp[0].1.wrapping_mul(*n) / 100
                        }
                        "+" => self.damage > *n,
                        _ => false,
                    }
            }
            Test::Distance(range) => self.distance.is_some_and(|d| match range.as_str() {
                "near" => d < 150,
                "far" => d >= 150,
                _ => false,
            }),
            Test::Casting(_) => matches!(event, EquipmentEvent::UseSkill { casting: true, .. }),
            Test::UseSkill(name, index) => {
                matches!(event,EquipmentEvent::UseSkill{job,id,..} if skill(job,id,name,*index))
            }
            Test::EventUseSkill(name, index) => {
                matches!(event,EquipmentEvent::EventUseSkill{job,id} if skill(job,id,name,*index))
            }
            Test::EventAttackSuccess(n) => {
                matches!(event, EquipmentEvent::EventAttackSuccess) && *n != 0
            }
            Test::MyDeath(n) => matches!(event, EquipmentEvent::Death) && *n != 0,
            Test::TargetDeath(n) => {
                matches!(event, EquipmentEvent::AttackSuccess) && *n != 0 && self.target_died
            }
            Test::TargetType(kind) => {
                self.target_type == Some(kind.as_str())
                    || self.categories.iter().any(|&index| {
                        dnf_pvf::monster::MonsterDocument::CATEGORIES
                            .get(index)
                            .is_some_and(|name| name.trim_matches(['[', ']']) == kind)
                    })
            }
            Test::Attacker(name, id) => self
                .attacker
                .is_some_and(|(k, i)| name == k && (*id == -1 || i == *id)),
            Test::MyState(name) => self.state == Some(name.as_str()),
            Test::MyActiveStatus(name) => {
                ActiveStatus::from_equipment_name(name)
                    .is_some_and(|kind| self.my_statuses.contains(&kind))
            }
            Test::TargetActiveStatus(name) => {
                ActiveStatus::from_equipment_name(name)
                    .is_some_and(|kind| self.target_statuses.contains(&kind))
            }
            Test::Overkill(n) => {
                matches!(event, EquipmentEvent::AttackSuccess) && *n != 0 && self.overkill
            }
            Test::AttackCondition(name) => match name.as_str() {
                "critical" => self.critical,
                "counter" => self.counter,
                "back attack" => self.back_attack,
                _ => false,
            },
            Test::AttackType(name) => matches!(
                (name.as_str(), self.magical),
                ("physical", Some(false)) | ("magical", Some(true))
            ),
            Test::Element(name) => {
                let element = dnf_pvf::equipment::condition_element(name);
                (0..4).contains(&element) && self.elements.contains(&element)
            }
            Test::Skill(list) => self
                .skill
                .is_some_and(|(j, id)| list.iter().any(|(name, i)| skill(j, id, name, *i))),
            Test::StatChange(stat, op, unit, n) => {
                let (value, max) = match stat.as_str() {
                    "hp" => self.hp_mp[0],
                    "mp" => self.hp_mp[1],
                    _ => return false,
                };
                if max <= 0 {
                    return false;
                }
                let limit = if unit == "%" {
                    max.wrapping_mul(*n) / 100
                } else {
                    *n
                };
                match op.as_str() {
                    "<" => value < limit,
                    ">" => value > limit,
                    "=" => value == limit,
                    _ => false,
                }
            }
            Test::Unknown(_) => false,
        }
    }
}

#[derive(Debug)]
struct SourceState {
    source: EffectSource,
    deadlines: Vec<Option<u32>>,
    timer: Option<i32>,
}

#[derive(Default, Debug)]
pub struct EquipmentEffects {
    sources: Vec<SourceState>,
    /// 仅在需要原始伤害或暴击结果时等待受击端的 14。
    pub requires_damage_report: bool,
    random_index: u32,
    room_seed: u32,
    now: i32,
    pub auras: Vec<CNRDAuraModule>,
    pub changes: Vec<(ChangeStatus, i32)>,
    /// 生存战的 +5C 分类有独立的叠加上限。
    pub fairy_changes: Vec<(ChangeStatus, i32)>,
    /// CNHolyBlessing 只保留本次挑战的截止时刻，计时与实际的角色生死通知相互独立。
    holy_blessing_end: Option<i32>,
    pub buffs: buff::EquipmentBuffs,
    restores: Vec<Restore>,
    pub(super) fortune_coins: Vec<super::fortune::PendingCoin>,
}

#[derive(Debug, Clone)]
pub struct Activation {
    pub packet: EquipmentEffectPacket,
    pub effects: Vec<Effect>,
    item: u32,
    enchant: Option<EnchantSource>,
    set: Option<SetAbilitySelection>,
}

impl Activation {
    /// 不将本地装备编号放入 2D，收包时始终按有效的穿戴来源还原。
    pub fn native_item(&self)->Option<u32> { self.enchant.is_none().then_some(self.item) }

    /// 46D386..46D4BD 先做有符号乘除，再按 48081 输入的单精度临时变量向零取整。
    pub fn absolute_damage(&self, unit: &str, amount: i32) -> Option<i32> {
        let raw = match unit {
            "%" => self.packet.arguments.get(1)?.wrapping_mul(amount) / 100,
            "+" => amount,
            _ => return None,
        };
        let value = crate::numeric::truncate_i32(f64::from(raw as f32));
        (value > 0).then_some(value)
    }

    /// 46CE0E 只更新后续效果读取的持续时间，按文件顺序消费，不提前搜寻整个 then 段。
    pub fn timed_effects(&self) -> impl Iterator<Item = (&Effect, i32)> {
        timed_effects(&self.effects)
    }
}

/// 频道核对召唤声明与客户端执行 then 段共用的时长顺序。
pub fn timed_effects(effects: &[Effect]) -> impl Iterator<Item = (&Effect, i32)> {
        let mut duration = 0;
        effects.iter().filter_map(move |e| {
            if let Effect::Duration(ms) = e {
                duration = *ms;
                None
            } else {
                Some((e, duration))
            }
        })
}

/// 46C42F..46C435 的三个局部值在一次 then 分派中共享。切换目标不重置已经确定的时长。
#[derive(Default)]
pub struct EffectDuration {
    effective: i32,
    human_reduction: i32,
}

impl EffectDuration {
    /// 46CEA7..46CEDF 决斗场全体修正立即写入时长，人型护甲修正延迟到查询对象类别时使用。
    pub fn reduce(&mut self, mode: i32, tag: &str, rate: i32, duration: i32) {
        if mode != 4 || rate == 0 {
            return;
        }
        match tag {
            "[reduce duration at pvp module]" => {
                self.effective = adjust_duration(duration, rate, 0, false)
            }
            "[reduce duration to human armor at pvp module]" => self.human_reduction = rate,
            _ => {}
        }
    }

    /// 46D05B、46D79A、46DF48 只在已有结果为零时重新计算，未命中任何对象时不预读。
    pub fn resolve(&mut self, duration: i32, human: bool) -> i32 {
        if self.effective == 0 {
            self.effective = adjust_duration(duration, 0, self.human_reduction, human);
        }
        self.effective
    }
}

/// 464428..4645A4 先判整条记录，再用同一随机值决定是否排除人型护甲。未过整体概率不扣料。
fn probability_filter(draw: i32, probability: i32, reduction: i32, human: i32) -> Option<bool> {
    let limit = |rate| probability.wrapping_mul(100i32.wrapping_sub(rate));
    (draw < limit(reduction)).then(|| human != 0 && draw >= limit(human))
}

/// 46CE99、46D05B 按原整数运算修正时长，已有全体修正时不重复扣减。
pub fn adjust_duration(duration: i32, reduce: i32, human_reduce: i32, human: bool) -> i32 {
    let rate = if reduce == 0 && human {
        human_reduce
    } else {
        reduce
    };
    if rate == 0 {
        duration
    } else {
        duration.wrapping_mul(100i32.wrapping_sub(rate)) / 100
    }
}

/// 46CF01..46D0F2 先按名称或 any 选择种类，再用目标的类别和等级表构造一次异常请求。
pub fn status_request(
    effect: &Effect,
    selected: ActiveStatus,
    table: &dnf_pvf::active_status::ActiveStatusTable,
    flags: u32,
    duration: i32,
) -> Option<crate::attack::AttackActiveStatus> {
    let Effect::ActiveStatus(name, level, parameters) = effect else {
        return None;
    };
    if name == "any" {
        return Some(selected.parameters(table, *level, flags));
    }
    if parameters.len() != selected.parameter_count() {
        return None;
    }
    Some(crate::attack::AttackActiveStatus {
        status: selected as i32,
        level: *level,
        duration,
        parameters: parameters.clone(),
        ..Default::default()
    })
}

/// 464392..464483 每次进入抽取分支使用房间基准与序号，93F9D0 再乘十并对 10000 取余。
pub fn probability_draw(room_seed: u32, index: u32) -> i32 {
    room_random(room_seed, 0x14a6c9au32.wrapping_add(index), 10000) as i32
}

/// 5AEE75 持续型 HP 变化用每秒值乘累计时长，保存已交付整数避免帧率影响。
pub(crate) struct ContinuousHp {
    pub start: i32,
    pub per_second: f32,
    pub delivered: i32,
}

impl ContinuousHp {
    /// 5AEF03 先记交付进度，再由目标已有的 HP 请求入口判断控制权。
    pub fn advance(&mut self, now:i32) -> Option<Restore> {
        let elapsed=now.wrapping_sub(self.start);
        let value=crate::numeric::truncate_i32(f64::from(self.per_second)*f64::from(elapsed)*f64::from(0.001f32));
        let delta=value.wrapping_sub(self.delivered);
        self.delivered=value;
        (delta!=0).then(||Restore::new(true,false,delta,0,0,now))
    }
}

/// 5AEB50 写入 CNChangeHp +90。此处只声明由技能明确传入的两种角色附层。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChangeHpEffect {
    FastHeal = 2,
    SlowHeal = 5,
}

/// 5AEEC6、5AFBE0 按累计插值扣除已交付的整数，帧率不会改变总恢复量。
#[derive(Debug)]
pub(crate) struct Restore {
    pub(crate) hp: bool,
    /// CNChangeHp 与 CNChangeMp 的施法附加过门保留，退出副本时共同移除。
    pub(crate) attached: bool,
    /// 5AED06 第一次更新后清除此标记，后续帧只交付差额。
    pub(crate) pending_hp: Option<i32>,
    start: i32,
    duration: i32,
    total: i32,
    delivered: i32,
}

impl Restore {
    /// 4C1CB4..4C1D58 以负伤害建立独立的 HP 或 MP 实例；与装备恢复共用累计交付。
    pub(crate) fn from_hit(attack: &crate::attack::AttackInfo, damage: i32, now: i32) -> Option<Self> {
        let hp = attack.delayed_hit_hp()?;
        Some(Self::new(hp, false, damage.wrapping_neg(), 0, 1000, now))
    }

    /// 472690、472880 的正恢复行。只有正 HP 使用 5AEC8E 的受体场景修正，MP 保持原值。
    pub(crate) fn attached_recovery(hp: bool, amount: i32, duration: i32, start: i32) -> Self {
        let mut row = Self::new(hp, false, amount, 0, duration, start);
        row.attached = true;
        row.pending_hp = (hp && amount > 0).then_some(amount);
        row
    }

    /// 5AECFC 只回写当前实例，之后换装或控制权切换不再修正原总量。
    pub(crate) fn set_hp_total(&mut self, value: i32) {
        self.total = value;
        self.pending_hp = None;
    }

    /// 最后一帧先结算剩余差额，随后才回收。
    pub(crate) fn active(&self, now: i32) -> bool {
        now.wrapping_sub(self.start) < self.duration
    }
    /// 5AEF26、5AFC58 先保存累计交付量，未控制期间只推进实例，重新接管不会追扣。
    pub(crate) fn hit_change(&mut self, now: i32, controlled: bool) -> i32 {
        let change = self.tick(now);
        if controlled { change } else { 0 }
    }
    /// 46D851 的百分比在挂接时取上限，负量与正量都朝零截断。
    pub(crate) fn new(hp: bool, percent: bool, amount: i32, maximum: i32, duration: i32, start: i32) -> Self {
        let total = if percent {
            crate::numeric::truncate_i32(f64::from(
                (f64::from(maximum) * f64::from(amount) * f64::from(0.01_f32)) as f32,
            ))
        } else {
            amount
        };
        Self {
            hp,
            start,
            duration,
            total,
            attached: false,
            pending_hp: None,
            delivered: 0,
        }
    }
    /// 仅交付本帧尚未计入的部分，已经到期的记录可在提交后移除。
    pub(crate) fn tick(&mut self, now: i32) -> i32 {
        let elapsed = now.wrapping_sub(self.start);
        let value = GetUniformVelocity(0., self.total as f32, elapsed, self.duration);
        let delta = value.wrapping_sub(self.delivered);
        self.delivered = value;
        delta
    }
}

#[cfg(debug_assertions)]
thread_local! {
    static ITEM_EFFECT_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A5C6FE 在当前客户端切换概率覆盖，第二次输入恢复 EQU 概率。
#[cfg(debug_assertions)]
pub fn toggle_item_effect_test() {
    ITEM_EFFECT_TEST.set(!ITEM_EFFECT_TEST.get());
}

impl EquipmentEffects {
    /// 472690、472880 分别建立独立的 HP 与 MP 恢复实例。
    pub fn restore(
        &mut self,
        stat: &str,
        unit: &str,
        amount: i32,
        duration: i32,
        now: i32,
        player: &crate::jobs::player::PlayerCharacter,
    ) -> Result<()> {
        let hp = stat.eq_ignore_ascii_case("hp");
        if !hp && !stat.eq_ignore_ascii_case("mp") {
            return Ok(());
        }
        let maximum = if hp {
            player.runtime.attributes.integer("[hp max]")?
        } else {
            player.skill_environment.maximum_mp
        };
        self.restores.push(Restore::new(
            hp,
            unit == "%",
            amount,
            maximum,
            duration,
            now,
        ));
        Ok(())
    }
    /// 每次交付都经过原资源请求，保留独立效果的先后顺序和上限裁剪。
    pub fn advance_restores(
        &mut self,
        player: &mut crate::jobs::player::PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let r = &mut player.runtime;
        for row in &mut self.restores {
            if r.hp.dead {
                break;
            }
            // 副本只推进累计量，资源由 0C、0D 校准。接管时不能再交付之前已经过的部分。
            let delta = row.tick(now);
            if delta == 0 || !IsMyControlObject(r) {
                continue;
            }
            if row.hp {
                r.request_hp(r.hp.value.wrapping_add(delta), false)?;
            } else {
                let env = &mut player.skill_environment;
                env.dead = r.hp.dead;
                player
                    .usage
                    .mp
                    .sendSetMpPacket(player.usage.mp.value.wrapping_add(delta), false, env)?;
            }
        }
        self.restores
            .retain(|row| !r.hp.dead && row.active(now));
        Ok(())
    }

    /// 每条异常声明只选一次种类，多个目标共用同一抽取，具体参数按各自对象类型取值。
    pub fn equipment_status_kind(
        &mut self,
        name: &str,
    ) -> Option<ActiveStatus> {
        if name == "any" {
            return Some(self.random_status());
        }
        ActiveStatus::from_equipment_name(name)
    }

    /// 46CF63 的 any 与概率使用同一抽取序号。跳过加速与祝福两个下标。
    pub fn random_status(&mut self) -> ActiveStatus {
        let index = 0x14a6c9au32.wrapping_add(self.random_index);
        self.random_index = self.random_index.wrapping_add(1);
        let n = room_random(self.room_seed, index, ActiveStatus::ANY.len() as u32);
        ActiveStatus::ANY[n as usize]
    }
    /// 新副本从当前穿戴建立效果表，不继承上一次副本的作用对象。
    pub fn enter(&mut self, room_seed: u32, now: i32, sources: &[EffectSource]) {
        *self = Self {
            room_seed,
            now,
            ..Self::default()
        };
        self.install(sources);
    }

    /// 45FC40 重置房间抽取和触发记录。角色的限时效果仍使用原时钟，光环重新判定成员。
    pub fn change_room(&mut self, room_seed: u32, now: i32) {
        self.room_seed = room_seed;
        self.random_index = 0;
        self.now = now;
        for state in &mut self.sources {
            state.deadlines.fill(None);
            state.timer = Some(now);
        }
        self.expire_changes(now);
        for aura in &mut self.auras {
            aura.reset_members();
        }
    }

    /// 同一物品和套装档位收到重复通知时保留计时，撤换来源仅移除其持有的常驻光环。
    pub fn install(&mut self, sources: &[EffectSource]) {
        self.requires_damage_report = sources.iter().flat_map(|s| &s.conditions).any(|c| {
            matches_event(c, 0) && (c.tests.iter().any(|t| {
                matches!(t, Test::Overkill(_) | Test::TargetDeath(_))
                    || matches!(t, Test::AttackCondition(s) if s == "critical")
            }) || c.effects.iter().any(|e| matches!(e, Effect::AddAbsoluteDamage(_, unit, _) if unit == "%")))
        });
        let mut previous = std::mem::take(&mut self.sources);
        self.auras.retain(|a| {
            a.owner.is_none()
                || sources.iter().any(|s| {
                    a.owner == Some((s.slot, s.source(), s.item))
                        && s.aura.as_ref() == Some(&a.aura)
                })
        });
        for source in sources {
            if let Some(aura) = &source.aura {
                let key = Some((source.slot, source.source(), source.item));
                if !self.auras.iter().any(|a| a.owner == key) {
                    self.auras
                        .push(CNRDAuraModule::new(aura.clone(), key, None));
                }
            }
            let same = previous.iter().position(|s| {
                (s.source.item, s.source.slot, &s.source.set)
                    == (source.item, source.slot, &source.set)
                    && s.source.enchant == source.enchant
                    && s.deadlines.len() == source.conditions.len()
            });
            let (deadlines, timer) = same
                .map(|i| {
                    let old = previous.swap_remove(i);
                    (old.deadlines, old.timer)
                })
                .unwrap_or_else(|| (vec![None; source.conditions.len()], Some(self.now)));
            self.sources.push(SourceState {
                source: source.clone(),
                deadlines,
                timer,
            });
        }
    }

    /// 463CED 以无符号截止时间比较，失败也推进抽取序号，只有成功时才在该条记录上写入冷却。
    pub fn trigger(
        &mut self,
        owner: [u16; 2],
        event: EquipmentEvent,
        ctx: &EventContext,
        now: i32,
        inventory: &mut BTreeMap<u32, u32>,
    ) -> Result<Vec<Activation>> {
        let mut results = vec![];
        for state in &mut self.sources {
            let source = &state.source;
            if ctx.slot_count.is_some_and(|end| source.slot >= end) {
                continue;
            }
            for (index, condition) in source.conditions.iter().enumerate() {
                let jar=source.item==26033 && source.enchant.is_none() && source.set.is_none();
                if jar && index!=0 {continue;}
                let cooldown = &mut state.deadlines[index];
                if cooldown.is_some_and(|t| t > now as u32) {
                    continue;
                }
                *cooldown = None;
                let draw = probability_draw(self.room_seed, self.random_index);
                self.random_index = self.random_index.wrapping_add(1);
                if !matches_event(condition, event.code())
                    || !condition.tests.iter().all(|t| match t {
                        Test::CheckDamage(unit,n) if source.item==10142 && unit=="%" =>
                            ctx.hp_mp[0].1>0 && i64::from(ctx.damage)*100>=i64::from(ctx.hp_mp[0].1)*i64::from(*n),
                        _=>ctx.matches(t,event)
                    })
                {
                    continue;
                }
                // 46323C..463297 装备 +864 在条件为真时即停止或重启，不等到概率成功。
                if let Some((interval, repeat)) = condition.tests.iter().find_map(|t| match t {
                    Test::Time(n, r) => Some((*n, *r)),
                    _ => None,
                }) {
                    if !state
                        .timer
                        .is_some_and(|start| now.wrapping_sub(start) >= interval)
                    {
                        continue;
                    }
                    state.timer = (repeat != 0).then_some(now);
                }
                let mut probability = 100i32;
                let mut reduction = 0i32;
                let mut human_reduction = 0i32;
                let mut costs = BTreeMap::<u32, u32>::new();
                for e in &condition.effects {
                    match e {
                        Effect::Probability(n) => probability = *n,
                        // 464333..464374 将 any 和第 17 槽映射到第零项，修正当前概率。
                        Effect::ActiveStatus(name, ..) => {
                            let kind = match ActiveStatus::from_equipment_name(name) {
                                Some(ActiveStatus::ArmorBreak) => ActiveStatus::Slow,
                                Some(kind) => kind,
                                None if name == "any" => ActiveStatus::Slow,
                                None => continue,
                            };
                            probability = probability.wrapping_add(ctx.status_probability[kind as usize]);
                        }
                        Effect::ReduceProbability(tag, n) if ctx.mode == 4 => match tag.as_str() {
                            "[reduce probability to human armor at pvp module]" => {
                                human_reduction = *n
                            }
                            "[reduce probability at pvp module]" => reduction = *n,
                            _ => {}
                        },
                        Effect::ConsumeItem(id, count) => {
                            let total = costs.entry(*id).or_default();
                            *total = total
                                .checked_add((*count).try_into()?)
                                .ok_or_else(|| anyhow::anyhow!("equipment cost overflow"))?;
                        }
                        _ => {}
                    }
                }
                // 4641BB 直接跳到 464377，跳过概率修正。触发条件、材料和冷却继续校验。
                #[cfg(debug_assertions)]
                if ITEM_EFFECT_TEST.get() {
                    probability = 100;
                    reduction = 0;
                    human_reduction = 0;
                }
                // 464428..4645A4 同一次抽取决定整条效果和人型护甲过滤位。
                let Some(exclude_human) =
                    probability_filter(draw, probability, reduction, human_reduction)
                else {
                    continue;
                };
                if costs
                    .iter()
                    .any(|(id, n)| inventory.get(id).copied().unwrap_or(0) < *n)
                {
                    continue;
                }
                // 尚无消费者的增益不得提交扣料请求。
                if !costs.is_empty()
                    && condition.effects.iter().any(
                        |e| matches!(e,Effect::Buff(name) if !buff::EquipmentBuffs::supports(name)),
                    )
                {
                    continue;
                }
                for (id, n) in costs {
                    if let Some(value) = inventory.get_mut(&id) {
                        *value -= n;
                    }
                }
                for test in &condition.tests {
                    if let Test::Cooltime(ms) = test
                        && *ms >= 0
                    {
                        *cooldown = Some((now as u32).wrapping_add(*ms as u32));
                    }
                }
                let mut arguments = vec![i32::from(exclude_human)];
                if matches!(event, EquipmentEvent::AttackSuccess | EquipmentEvent::Hit) {
                    if ctx.target.is_none() {
                        arguments.extend([0, 0]);
                    } else {
                        arguments.extend([ctx.damage, ctx.elements.len().try_into()?]);
                        arguments.extend_from_slice(&ctx.elements);
                        arguments.push(ctx.attack_type);
                    }
                }
                let index=if jar {
                    let roll=probability_draw(self.room_seed,self.random_index);
                    self.random_index=self.random_index.wrapping_add(1);
                    match roll%8 {6=>3,7=>4,n=>(n/2) as usize}
                }else{index};
                let condition=&source.conditions[index];
                results.push(Activation {
                    item: source.item,
                    set: source.set.clone(),
                    enchant: source.enchant,
                    packet: EquipmentEffectPacket {
                        owner,
                        event: event.code(),
                        target: ctx.target,
                        slot: source.slot,
                        source: source.source(),
                        condition: index.try_into()?,
                        arguments,
                    },
                    effects: condition.effects.clone(),
                });
            }
        }
        Ok(results)
    }

    /// 等待频道扣料期间可能换装，不能仅按部位与相同序号执行旧物品的效果。
    pub fn still_equipped(&self, activation: &Activation) -> bool {
        self.sources.iter().any(|s| {
            s.source.slot == activation.packet.slot
                && s.source.item == activation.item
                && s.source.set == activation.set
                && s.source.enchant == activation.enchant
        })
    }

    /// 946492 按原穿戴部位查找本机目录，接收端不重抽概率、不重扣物品。
    pub fn receive(&self, packet: EquipmentEffectPacket, mode: i32) -> Result<Option<Activation>> {
        ensure!(packet.valid_arguments(), "invalid equipment event");
        let Some((source, condition)) = self
            .sources
            .iter()
            .find(|s| s.source.slot == packet.slot && s.source.source() == packet.source)
            .and_then(|s| {
                s.source
                    .conditions
                    .get(usize::from(packet.condition))
                    .map(|c| (&s.source, c))
            })
        else {
            return Ok(None);
        };
        // 重放只复查本场模式，命中时的概率、材料和冷却已由穿戴者结算。
        if !matches_event(condition, packet.event) || !condition.tests.iter().all(|t| EventContext::permits_mode(t, mode)) {
            return Ok(None);
        }
        Ok(Some(Activation {
            item: source.item,
            set: source.set.clone(),
            enchant: source.enchant,
            packet,
            effects: condition.effects.clone(),
        }))
    }

    /// 46D624 与 46D68F 使用独立的持续时间，结束不受下一次冷却时间影响。
    pub fn apply_change(&mut self, effect: &Effect, duration: i32, now: i32) {
        let end = now.wrapping_add(duration);
        match effect {
            Effect::AuraActive(aura) if aura.change.kind != stat::INVALID => self
                .auras
                .push(CNRDAuraModule::new(aura.clone(), None, Some(end))),
            Effect::Stat(change) if change.kind != stat::INVALID => self.changes.push((change.clone(), end)),
            Effect::Buff(name) => self.buffs.apply(name, now, duration),
            _ => {}
        }
    }

    /// 逐帧扫描与切房共用原截止时刻，过门不会重建限时属性或临时光环。
    fn expire_changes(&mut self, now: i32) {
        self.holy_blessing_end.take_if(|end| now.wrapping_sub(*end) >= 0);
        self.auras
            .retain(|a| a.expires.is_none_or(|end| now.wrapping_sub(end) < 0));
        self.changes.retain(|(_, end)| now.wrapping_sub(*end) < 0);
        self.fairy_changes.retain(|(_, end)| now.wrapping_sub(*end) < 0);
    }

    /// 撤销到期对象后再进行本轮距离扫描，已离开房间的对象立即移除。
    pub fn advance(&mut self, now: i32, source: AuraActor, actors: &[AuraActor]) {
        self.now = now;
        self.expire_changes(now);
        for a in &mut self.auras {
            a.advance(now, source, actors);
        }
    }
}

/// 463D30 的分支针对不同来源分别解释相同记录，轮询不得重复触发攻击和被击条件。
fn matches_event(c: &EquipmentCondition, event: u8) -> bool {
    let mut specific = None;
    for t in &c.tests {
        let code = match t {
            Test::AttackSuccess(_) | Test::TargetDeath(_) | Test::Overkill(_) => 0,
            Test::Hit(_) => 1,
            Test::Casting(_) | Test::UseSkill(..) => 2,
            Test::EventUseSkill(..) => 3,
            Test::CheckDamage(..) => 6,
            Test::MyDeath(_) => 7,
            Test::EventAttackSuccess(_) => 4,
            Test::Time(..) => 9,
            _ => continue,
        };
        if event != code {
            return false;
        }
        specific = Some(code);
    }
    !c.tests.is_empty() && specific.unwrap_or(8) == event
}
