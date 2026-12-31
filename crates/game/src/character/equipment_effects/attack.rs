//! 4BBD4B、4BEB34 的装备虚函数先处理派生类，再由 58E3F0 分派普通条件。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::{job, mage, swordman};
use crate::global::object::{GetDirection, getJob};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
pub(crate) mod native;
mod quick_slots;
use super::*;
use crate::character::movement::MovementDirection;
use crate::jobs::player::PlayerCharacter;
use dnf_protocol::peer::WarningData;
use dnf_protocol::peer::{SummonCircleData, SummonOptions};
pub use native::{Activation, Combo};
use native::Native;

/// 72BAC0 在 DDBD48..DDBD84 逐项比较技能号，不能用技能名判断。
pub(crate) const SUMMON_SKILLS: [i32; 15] = [
    mage::SUMMON_SPIRIT_FIRE, mage::SUMMON_SPIRIT_WATER,
    mage::SUMMON_SPIRIT_DARK, mage::SUMMON_SPIRIT_LIGHT, mage::SUMMON_HODOR,
    mage::SUMMON_SANDOR, mage::SUMMON_AUXO, mage::SUMMON_LUIS, mage::SUMMON_ECHEVERRA,
    mage::SUMMON_SPIRIT_DARK_HIGHER, mage::SUMMON_SPIRIT_LIGHT_HIGHER,
    mage::SUMMON_SPIRIT_WATER_HIGHER, mage::SUMMON_SPIRIT_FIRE_HIGHER,
    mage::SUMMON_BABY_DRAGON, mage::SUMMON_CASILLAS,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    TauCaptainHorn,
    ApophisSword,
    TrackingIceWave,
    ThunderBolt,
    CoreOfMadness,
    HoleOfMecaTaus,
    SoulChaser,
    SelectionOfSoldoros,
    KingOfSwords,
    Native(Native),
}
impl Class {
    /// 5997B6 跳转表、59D446 构造分支分别安装 D41F1C 和 D4291C 的 +D0。
    fn factory(index: u32) -> Option<Self> {
        match index {
            // 59A30D → 59A32B → 5A9670，D4251C 的 +D8。
            27111 => Some(Self::TauCaptainHorn),
            // 59A30D → 59A450 → 5A3240，D3D384 的 +1E4。
            27095 => Some(Self::SelectionOfSoldoros),
            27564 => Some(Self::ApophisSword),
            22125 => Some(Self::TrackingIceWave),
            36266 => Some(Self::ThunderBolt),
            20134 => Some(Self::CoreOfMadness),
            20132 => Some(Self::HoleOfMecaTaus),
            // 599544 → 59926E → 5A3EC0，虚表 D3DF74。
            20143 => Some(Self::SoulChaser),
            27115 => Some(Self::KingOfSwords),
            _ => Native::factory(index).map(Self::Native),
        }
    }

    /// 591F30 创建两条 CNChangeStatus，5A404A 和 5A4086 提供耗材和时限。
    fn timed_status(self) -> Option<&'static TimedStatus> {
        match self {
            Self::SoulChaser => Some(const { &TimedStatus {
                material: 3187,
                amount: 1,
                duration: 60_000,
                interval: 1_000,
                changes: &[
                    crate::global::status::CreateChangeStatus(stat::PHYSICAL_ATTACK, true, 20.),
                    crate::global::status::CreateChangeStatus(stat::MAGICAL_ATTACK, true, 20.),
                ],
            } }),
            _ => None,
        }
    }
}

/// 4E9D52 的派生装备回调。后续 +1D0 的脚本条件走原有装备事件。
pub(crate) enum SkillUseEffect {
    WaveMark,
}

impl crate::skill::SkillModifierSlot {
    /// 5A96A0 在 58E580 之后从第一个实参取技能编号，不读取技能等级和命中结果。
    pub(crate) fn skill_use_effect(&self, skill: i32) -> Option<SkillUseEffect> {
        match (Class::factory(self.item_index?)?, skill) {
            (Class::TauCaptainHorn, swordman::GRAND_WAVE | swordman::VANE_SLASH) => Some(SkillUseEffect::WaveMark),
            _ => None,
        }
    }
}

/// 由装备实例持有的耗材和限时属性，独立于 EQU 条件的概率与冷却。
struct TimedStatus {
    material: u32,
    amount: u32,
    duration: i32,
    interval: i32,
    changes: &'static [ChangeStatus],
}

#[derive(Debug, Clone, Copy)]
struct StatusClock {
    checked: i32,
    started: Option<i32>,
    pending: Option<Payment>,
}

#[derive(Debug, Clone, Copy)]
enum Payment {
    /// 单人沿用 5A40C0 的先挂接后消耗。
    Provisional,
    /// 组队按频道确认时刻统一启用，不能让队友重放被拒绝的效果。
    AwaitingConfirmation,
}
#[derive(Debug)]
struct Instance {
    class: Class,
    item: u32,
    slot: u8,
    clock: StatusClock,
    data: Vec<i32>,
    cooltime: i32,
    last: i32,
    additional: u32,
    minimum_level: i32,
    level_delta: i32,
    lala_trigger: Option<i32>,
}
#[derive(Debug, Default)]
pub struct AttackInstances {
    instances: Vec<Instance>,
    quick_slots: Option<quick_slots::QuickSlots>,
    has_timers: bool,
    has_growth: bool,
    has_registrations: bool,
    has_material: bool,
    guard: Option<usize>,
    /// 拒付后等下一次库存或穿戴通知，避免每个渲染帧重发。
    guard_rejected: bool,
    conditional: bool,
}
#[derive(Debug, Clone, Copy)]
pub struct AttackWarning {
    pub header: WarningData,
    pub tracking: Option<[i32; 7]>,
}
impl Instance {
    /// 5A8735 和 5A9980 提供坐标与子对象参数，方向四继承预警朝向。
    fn warning(&self, target: [u16; 2], origin: [i32; 3], hit: [i32; 3]) -> Option<AttackWarning> {
        let (index, level, speed, [x, y, _], tracking) = match (self.class, self.data.as_slice()) {
            (Class::TrackingIceWave, [_, life, interval, reset, turn, speed, index, ..]) => (
                u16::try_from(*index).ok()?,
                0,
                80,
                origin,
                Some([
                    target[0].into(),
                    target[1].into(),
                    *life,
                    *speed,
                    *interval,
                    *reset,
                    *turn,
                ]),
            ),
            (Class::ThunderBolt, [_, ..]) => (10000, 10, 100, hit, None),
            _ => return None,
        };
        Some(AttackWarning {
            header: WarningData {
                index,
                level,
                speed,
                direction: 4,
                position: [x as i16, y as i16, 0],
            },
            tracking,
        })
    }
    /// 45A270 截止时刻仍在冷却内。5A872F 未抽中也经过 5A8886，5A997E 则直接返回。
    fn roll(&mut self, now: i32, random: &mut impl FnMut() -> u32) -> bool {
        if self.cooltime != -1 && self.last.wrapping_add(self.cooltime) >= now {
            return false;
        }
        let success = ((random() % 100) as i32) < self.data[0];
        if self.cooltime > 0 && (success || self.class == Class::TrackingIceWave) {
            self.last = now
        }
        success
    }
}
impl AttackInstances {
    /// 59A567 的跳转表经 59A5CA 安装 D4271C。5A97D1 只接受剑士的技能 76。
    pub(crate) fn skill_damage(job: u8, item: u32, data: &[i32]) -> Option<(i32, f32)> {
        match (i32::from(job), Class::factory(item)?, data) {
            (job::SWORDMAN, Class::ApophisSword, [rate, ..]) => Some((swordman::FRENZY, *rate as f32)),
            _ => None,
        }
    }
    /// 重复快照保留 +898，新建实例时 465628 将其初始化为 -1。
    pub fn install(&mut self, catalog: &Catalog, worn: &[EquippedItem], now: i32) -> Result<()> {
        let sets = super::super::equipment_sets::collect(catalog, worn)?;
        self.install_selected(catalog, worn, &sets, now)
    }

    /// 58E330、58E3F0 通过 +148 检查主件。复用实际穿戴已选中的整套，拆套立即撤销。
    pub fn install_selected(
        &mut self,
        catalog: &Catalog,
        worn: &[EquippedItem],
        sets: &[SetAbilitySelection],
        now: i32,
    ) -> Result<()> {
        let mut next = Vec::new();
        let mut quick = None;
        let mut ordered = worn.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|item| item.slot);
        for item in ordered {
            let Some(class) = Class::factory(item.id) else {
                continue;
            };
            let Some(p) = &catalog.get(item.id)?.parameters else {
                continue;
            };
            if Self::uses_quick_slots(item.id) {
                quick = Some(item);
                continue;
            }
            if matches!(class, Class::Native(_))
                && (!catalog.get(item.id)?.usable(item.durability)
                    || super::specific::requires_set(item.id)
                        && !sets.iter().any(|set| {
                            set.slot == item.slot && set.item == item.id && set.count == 0
                        }))
            {
                continue;
            }
            let previous = self.instances.iter().find(|o| {
                o.class == class
                    && o.slot == item.slot
                    && o.item == item.id
                    && o.additional == item.additional
            });
            next.push(Instance {
                class,
                item: item.id,
                slot: item.slot,
                additional: item.additional,
                minimum_level: catalog.get(item.id)?.minimum_level.unwrap_or_default() as i32,
                level_delta: previous.map_or(0, |o| o.level_delta),
                lala_trigger: previous.and_then(|o| o.lala_trigger),
                last: previous.map_or(-1, |o| o.last),
                clock: previous.map_or(
                    StatusClock {
                        checked: now,
                        started: None,
                        pending: None,
                    },
                    |o| o.clock,
                ),
                data: p.int_data.clone(),
                cooltime: p.hardcoding_cooltime.unwrap_or(-1),
            });
        }
        self.quick_slots =
            quick.map(|item| quick_slots::QuickSlots::install(self.quick_slots.take(), item, now));
        // 穿戴变化时一次确定要监听的事件，纯成长同套五件也不参与逐击抽取。
        self.has_timers = next.iter().any(|i| i.timed_status().is_some());
        self.has_material = next.iter().any(|i| i.class == Class::SoulChaser);
        self.has_growth = next
            .iter()
            .any(|i| matches!(i.class, Class::Native(Native::Growth(_))));
        self.has_registrations = next.iter().any(|i| {
            matches!(
                i.class,
                Class::Native(Native::Event(_) | Native::Lala | Native::ElementPair)
            )
        });
        self.guard_rejected = false;
        self.guard = next.iter().position(|i| i.item == 20115);
        self.conditional = next.iter().any(|i| matches!(i.class, Class::Native(Native::Conditional)));
        self.instances = next;
        Ok(())
    }

    /// 5A3FE0 仅在控制端攻击回调启动。组队将挂接与广播放在同一次频道确认内。
    pub fn start_status(
        &mut self,
        now: i32,
        party: bool,
        mut reserve: impl FnMut(u32, u32, i32) -> Result<bool>,
    ) -> Result<bool> {
        if !self.has_material {
            return Ok(false);
        }
        let mut changed = false;
        for item in &mut self.instances {
            let Some(status) = item.timed_status() else {
                continue;
            };
            let clock = &mut item.clock;
            if item.class == Class::SoulChaser && status.material != 0
                && clock.started.is_none()
                && clock.pending.is_none()
                && reserve(status.material, status.amount, status.duration)?
            {
                if party {
                    clock.pending = Some(Payment::AwaitingConfirmation);
                } else {
                    clock.started = Some(now);
                    clock.pending = Some(Payment::Provisional);
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    /// 4EE737 → 459DF0 按穿戴者时钟轮询，5A3F80 到期只关闭属性，不自行续费。
    pub fn advance_status(&mut self, now: i32) -> bool {
        if !self.has_timers {
            return false;
        }
        let mut changed = false;
        for item in &mut self.instances {
            let Some(status) = item.timed_status() else {
                continue;
            };
            let clock = &mut item.clock;
            if now.wrapping_sub(clock.checked) >= status.interval {
                clock.checked = now;
                if let Some(start) = item.lala_trigger.take()
                    && now.wrapping_sub(start) < status.duration
                {
                    clock.started = Some(start);
                    changed = true;
                }
                if clock
                    .started
                    .is_some_and(|start| now.wrapping_sub(start) >= status.duration)
                {
                    clock.started = None;
                    changed = true;
                }
            }
        }
        changed
    }

    /// 频道串行确认同一批耗材。拒绝时撤销预挂接，卸下再穿的实例不继承旧回执。
    pub fn settle_status(&mut self, ok: bool, now: i32) -> bool {
        let mut changed = false;
        for item in &mut self.instances {
            match (item.clock.pending.take(), ok) {
                (Some(Payment::Provisional), false) => {
                    changed |= item.clock.started.take().is_some();
                }
                (Some(Payment::AwaitingConfirmation), false) if item.class == Class::Native(Native::Guard) => {
                    self.guard_rejected = true;
                }
                (Some(Payment::AwaitingConfirmation), true) => {
                    item.clock.started = Some(now);
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    /// 路由恢复和换房时重发当前剩余量，不把已消耗的时间重新赠给副本。
    pub fn timed_states(&self, now: i32) -> impl Iterator<Item = (u8, u32, u32)> + '_ {
        self.instances.iter().filter_map(move |item| {
            let status = item.timed_status()?;
            let remaining = item.clock.started.map_or(0, |start| {
                (status.duration - now.wrapping_sub(start).max(0)).max(0) as u32
            });
            Some((item.slot, item.item, remaining))
        })
    }

    /// 接收端只恢复现有装备的时钟。重复快照可以缩短剩余时间，不能叠加或延长。
    pub fn receive_status(&mut self, slot: u8, id: u32, remaining: u32, now: i32) -> bool {
        let Some(item) = self
            .instances
            .iter_mut()
            .find(|i| i.slot == slot && i.item == id)
        else {
            return false;
        };
        let Some(status) = item.timed_status() else {
            return false;
        };
        if remaining > status.duration as u32 || item.clock.pending.is_some() {
            return false;
        }
        if remaining == 0 {
            return item.clock.started.take().is_some();
        }
        let elapsed = status.duration - remaining as i32;
        if item.class != Class::Native(Native::Lala)
            && item
                .clock
                .started
                .is_some_and(|old| now.wrapping_sub(old) >= elapsed)
        {
            return false;
        }
        item.clock.started = Some(now.wrapping_sub(elapsed));
        true
    }

    /// 只在穿脱、启动或失效时收集，交给角色共用的属性投影。
    pub fn status_changes(&self, weapon_physical: i32) -> Vec<ChangeStatus> {
        let mut changes = Vec::new();
        for item in &self.instances {
            item.collect_changes(&mut changes);
        }
        if let Some(v) = &self.quick_slots {
            v.changes(weapon_physical, &mut changes);
        }
        changes
    }
    /// 5A89B0 查询 571010 的实际人数，再由 5A8B90 分别安装施放和攻击速度。
    pub fn party_changes(&self, count: usize, changes: &mut Vec<ChangeStatus>) {
        for instance in &self.instances {
            if let (Class::CoreOfMadness, [operation, base, step, ..]) =
                (instance.class, instance.data.as_slice())
            {
                // 狂乱之核按说明单人取基础值，每多一人再加一份。原整数已是速度的千分值。
                let value = (*base + *step * count.saturating_sub(1) as i32) as f32;
                for kind in [stat::CAST_SPEED, stat::ATTACK_SPEED] {
                    changes.push(crate::global::status::CreateChangeStatus(
                        kind,
                        *operation == 1,
                        value,
                    ));
                }
            }
        }
    }
    /// 5A9A90 先抽取，5A9B20 再经 CNMage 的 72BAC0 检查 DDBD48 表。
    pub fn summon_skill(&self, job: u8, skill: i32, mut draw: impl FnMut() -> u32) -> bool {
        self.instances.iter().any(|o| {
            o.class == Class::HoleOfMecaTaus
                && o.data
                    .first()
                    .is_some_and(|chance| ((draw() % 100) as i32) < *chance)
        }) && i32::from(job) == job::MAGE
            && SUMMON_SKILLS.contains(&skill)
    }
    /// 5A9B20 从已装入的技能实例取当前等级、静态列和等级列。收包端只校验，不抽取。
    pub fn extra_summon(
        &self,
        player: &mut PlayerCharacter,
        id: Option<i32>,
        received: Option<SummonCircleData>,
    ) -> Option<(summon::SummonRequest, SummonOptions)> {
        if getJob(&player.skill_environment) != job::MAGE
            || !self
                .instances
                .iter()
                .any(|i| i.class == Class::HoleOfMecaTaus && !i.data.is_empty())
        {
            return None;
        }
        let r = &player.runtime;
        let owner = r.network_identity?;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let modifier = &mut player.skill_environment.modifier;
        for skill_id in SUMMON_SKILLS {
            if id.is_some_and(|n| n != skill_id) {
                continue;
            }
            let Some(s) = GetSkill(&r.skills, skill_id).filter(|s| s.level > 0) else {
                continue;
            };
            let index = u16::try_from(GetIntData(s, 2, Some(modifier))).ok()?;
            let level = u8::try_from(GetLevelData(s, 0, s.level, Some(modifier))).ok()?;
            let options = SummonOptions {
                flags: [
                    u8::from(GetIntData(s, 6, Some(modifier)) == 1),
                    2,
                    s.level.try_into().ok()?,
                ],
                duration: GetLevelData(s, 3, s.level, Some(modifier)),
            };
            if received.is_some_and(|v| {
                v != SummonCircleData {
                    index,
                    level,
                    team: 0,
                    options,
                }
            }) {
                continue;
            }
            let dx = match GetIntData(s, 0, Some(modifier)) {
                0 | 1 => 100,
                2 => GetIntData(s, 5, Some(modifier)),
                _ => continue,
            };
            let [x, y, _] = r.position();
            return Some((
                summon::SummonRequest {
                    owner,
                    kind: dnf_pvf::summon::Kind::Monster,
                    index: index.into(),
                    level: level.into(),
                    right,
                    target: [
                        if right {
                            x.wrapping_add(dx)
                        } else {
                            x.wrapping_sub(dx)
                        },
                        y,
                        0,
                    ],
                    limit: 0,
                    duration: options.duration,
                },
                options,
            ));
        }
        None
    }
    /// 无派生攻击时免去遍历地图对象的成本。
    pub fn has_attack(&self) -> bool {
        self.instances
            .iter()
            .any(|v| matches!(v.class, Class::TrackingIceWave | Class::ThunderBolt))
    }
    /// 攻击者控制端使用 92B830(0)，房间条件随机序号保持不变。
    pub fn attack(
        &mut self,
        target: [u16; 2],
        origin: [i32; 3],
        hit: [i32; 3],
        now: i32,
        damage_type: i16,
        mut random: impl FnMut() -> u32,
    ) -> Vec<AttackWarning> {
        self.instances
            .iter_mut()
            .filter_map(|o| {
                // 5A9948 先读 +49E 覆盖，缺省时调用 4A6C80 查询帧的 DAMAGE TYPE。
                if o.class == Class::ThunderBolt && damage_type != 1 {
                    return None;
                }
                let w = o.warning(target, origin, hit)?;
                o.roll(now, &mut random).then_some(w)
            })
            .collect()
    }
    /// 收包按已穿戴实例重建完整字节，不用收到的速度、时长和索引构造任意对象。
    pub fn verify(&self, data: &[u8], position: [i16; 3]) -> Option<AttackWarning> {
        let point = position.map(i32::from);
        let target = if data.len() == 52 {
            [
                i32::from_le_bytes(data[24..28].try_into().ok()?)
                    .try_into()
                    .ok()?,
                i32::from_le_bytes(data[28..32].try_into().ok()?)
                    .try_into()
                    .ok()?,
            ]
        } else {
            [0; 2]
        };
        self.instances
            .iter()
            .filter_map(|o| o.warning(target, point, point))
            .find(|w| {
                w.header.position == position
                    && match w.tracking {
                        Some(words) => data == w.header.with_tracking(words),
                        None => data == w.header.encode(),
                    }
            })
    }
}
