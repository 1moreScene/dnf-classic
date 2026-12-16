//! 46C030、463B20、46C270 的装备事件与 5E5770 的范围属性。计时属于实例，不写回 PVF。
mod aura;
pub mod buff;
pub mod summon;
use super::equipment_sets::SetAbilitySelection;
use crate::random::SeededRandom;
use anyhow::{Result, ensure};
pub use aura::*;
use dnf_protocol::{peer::EquipmentEffectPacket, player::EquippedItem};
use dnf_pvf::equipment::{
    Ability, Catalog, ChangeStatus, EquipmentCondition, EquipmentEffect as Effect,
    EquipmentTest as Test, ItemAura, JOBS,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct EffectSource {
    pub item: u32,
    pub slot: u8,
    pub set: Option<SetAbilitySelection>,
    pub aura: Option<ItemAura>,
    pub conditions: Vec<EquipmentCondition>,
}

impl EffectSource {
    /// 46C2A4 在消息中仅区分单件和套装，本机仍需保留实际计件档位。
    fn source(&self) -> u8 {
        u8::from(self.set.is_some())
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
            let mut add = |a: &Ability, set: Option<SetAbilitySelection>| {
                let aura = a.item_aura.clone().filter(|a| a.change.kind != 50);
                if aura.is_some() || !a.conditions.is_empty() {
                    sources.push(Self {
                        item: item.id,
                        slot: item.slot,
                        set,
                        aura,
                        conditions: a.conditions.clone(),
                    });
                }
            };
            for set in sets.iter().filter(|s| s.slot == item.slot) {
                add(&set.ability(catalog)?.ability, Some(set.clone()));
            }
            if let Some(p) = &equ.parameters {
                add(&p.ability, None);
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
                let aura = a.ability.item_aura.clone().filter(|a| a.change.kind != 50);
                if aura.is_some() || !conditions.is_empty() {
                    sources.push(Self {
                        item: item.id,
                        slot: item.slot,
                        set: None,
                        aura,
                        conditions,
                    });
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
    pub target: Option<[u16; 2]>,
    pub target_died: bool,
    pub critical: bool,
    pub counter: bool,
    pub back_attack: bool,
    pub magical: Option<bool>,
    pub elements: Vec<i32>,
    pub state: Option<&'static str>,
    pub target_type: Option<&'static str>,
    pub my_statuses: Vec<String>,
    pub target_statuses: Vec<String>,
    pub hp_mp: [(i32, i32); 2],
    pub skill: Option<(u8, i32)>,
    pub overkill: bool,
    pub damage: i32,
    pub distance: Option<i32>,
    pub attack_type: i32,
    pub attacker: Option<(&'static str, i32)>,
}

impl EventContext {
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
            Test::Cooltime(_) | Test::DisablePvp(_) => true,
            Test::Time(..) => matches!(event, EquipmentEvent::Timer),
            Test::Module(m) => m.iter().any(|t| t == "[dungeon]"),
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
            Test::TargetType(kind) => self.target_type == Some(kind.as_str()),
            Test::Attacker(name, id) => self
                .attacker
                .is_some_and(|(k, i)| name == k && (*id == -1 || i == *id)),
            Test::MyState(name) => self.state == Some(name.as_str()),
            Test::MyActiveStatus(name) => self.my_statuses.contains(name),
            Test::TargetActiveStatus(name) => self.target_statuses.contains(name),
            Test::Overkill(n) => *n != 0 && self.overkill,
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
            Test::Element(name) => ["fire", "water", "dark", "light"]
                .iter()
                .position(|s| *s == name)
                .is_some_and(|i| self.elements.contains(&(i as i32))),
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
    random_index: u32,
    room_seed: u32,
    now: i32,
    pub auras: Vec<CNRDAuraModule>,
    pub changes: Vec<(ChangeStatus, i32)>,
    pub buffs: buff::EquipmentBuffs,
}

#[derive(Debug, Clone)]
pub struct Activation {
    pub packet: EquipmentEffectPacket,
    pub effects: Vec<Effect>,
    item: u32,
    set: Option<SetAbilitySelection>,
}

/// 464392..464483 每次进入抽取分支使用房间基准与序号，93F9D0 再乘十并对 10000 取余。
pub fn probability_draw(room_seed: u32, index: u32) -> i32 {
    let seed = room_seed.wrapping_add(0x14a6c9au32.wrapping_add(index).wrapping_mul(10));
    (SeededRandom { seed }.next_value() % 10000) as i32
}

impl EquipmentEffects {
    /// 45FC40 入房时重置序号和冷却标志，撤销上一个场景的全部作用对象。
    pub fn enter(&mut self, room_seed: u32, now: i32, sources: &[EffectSource]) {
        *self = Self {
            room_seed,
            now,
            ..Self::default()
        };
        self.install(sources);
    }

    /// 同一物品和套装档位收到重复通知时保留计时，撤换来源仅移除其持有的常驻光环。
    pub fn install(&mut self, sources: &[EffectSource]) {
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
            for (index, condition) in source.conditions.iter().enumerate() {
                let cooldown = &mut state.deadlines[index];
                if cooldown.is_some_and(|t| t > now as u32) {
                    continue;
                }
                *cooldown = None;
                let draw = probability_draw(self.room_seed, self.random_index);
                self.random_index = self.random_index.wrapping_add(1);
                if !matches_event(condition, event.code())
                    || !condition.tests.iter().all(|t| ctx.matches(t, event))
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
                let mut costs = BTreeMap::<u32, u32>::new();
                for e in &condition.effects {
                    match e {
                        Effect::Probability(n) => probability = *n,
                        Effect::ConsumeItem(id, count) => {
                            let total = costs.entry(*id).or_default();
                            *total = total
                                .checked_add((*count).try_into()?)
                                .ok_or_else(|| anyhow::anyhow!("equipment cost overflow"))?;
                        }
                        _ => {}
                    }
                }
                if draw >= probability.wrapping_mul(100)
                    || costs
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
                let mut arguments = vec![0];
                if matches!(event, EquipmentEvent::AttackSuccess | EquipmentEvent::Hit) {
                    if ctx.target.is_none() {
                        arguments.extend([0, 0]);
                    } else {
                        arguments.extend([ctx.damage, ctx.elements.len().try_into()?]);
                        arguments.extend_from_slice(&ctx.elements);
                        arguments.push(ctx.attack_type);
                    }
                }
                results.push(Activation {
                    item: source.item,
                    set: source.set.clone(),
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
        })
    }

    /// 946492 按原穿戴部位查找本机目录，接收端不重抽概率、不重扣物品。
    pub fn receive(&self, packet: EquipmentEffectPacket) -> Result<Option<Activation>> {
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
        if !matches_event(condition, packet.event) {
            return Ok(None);
        }
        Ok(Some(Activation {
            item: source.item,
            set: source.set.clone(),
            packet,
            effects: condition.effects.clone(),
        }))
    }

    /// 46D624 与 46D68F 使用独立的持续时间，结束不受下一次冷却时间影响。
    pub fn apply_change(&mut self, effect: &Effect, duration: i32, now: i32) {
        let end = now.wrapping_add(duration);
        match effect {
            Effect::AuraActive(aura) if aura.change.kind != 50 => self
                .auras
                .push(CNRDAuraModule::new(aura.clone(), None, Some(end))),
            Effect::Stat(change) if change.kind != 50 => self.changes.push((change.clone(), end)),
            Effect::Buff(name) => self.buffs.apply(name, end),
            _ => {}
        }
    }

    /// 撤销到期对象后再进行本轮距离扫描，已离开房间的对象立即移除。
    pub fn advance(&mut self, now: i32, source: AuraActor, actors: &[AuraActor]) {
        self.now = now;
        self.auras
            .retain(|a| a.expires.is_none_or(|end| now.wrapping_sub(end) < 0));
        self.changes.retain(|(_, end)| now.wrapping_sub(*end) < 0);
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
