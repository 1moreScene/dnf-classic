//! 599544 的装备构造参数和 58E9A0 的事件登记。只在穿戴变化时解析一次。
use dnf_pvf::equipment::change_status as stat;
use crate::character::active_status::ActiveStatus;
use crate::global::object::{GetState, getJob};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Native {
    Growth([i32; 4]),
    Wear([(i32, i32); 2]),
    Event(&'static [Registration]),
    Lala,
    Conditional,
    Guard,
    ElementPair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trigger {
    Attack,
    Hit,
    Cast(i32),
    Inflict,
    NearHit,
    NearAttack,
    Combo(self::Combo),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combo {
    TripleSlash,
    PriestFinish,
    EarthQuake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    Timed,
    Restore(&'static str, i32),
    Object(u16, i32),
    Element(u16, i32),
    Status(ActiveStatus, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Registration(Trigger, u32, Activation);

use Activation::*;
use Native::*;
use Registration as R;
use Trigger::*;

const ELEMENT_PAIR: [Activation; 3] = [Element(42004, 30), Element(42003, 30), Element(42006, 30)];

impl Native {
    /// 既用于 15 的穿戴校验，也用于 13 对应的实际攻击检查。
    fn allows(self, effect: Activation) -> bool {
        match self {
            Event(rows) => rows.iter().any(|r| r.2 == effect),
            ElementPair => ELEMENT_PAIR.contains(&effect),
            _ => false,
        }
    }

    /// 599544 提供工厂类型与未显示参数。数值或条件冲突时采用 Citris-60 装备说明，详见 equipment-factory.md。
    pub(super) fn factory(id: u32) -> Option<Self> {
        Some(match id {
            10143 => Growth([0, 6, 0, 0]),
            10915 => Growth([0, 19, 0, 0]),
            12140 => Growth([0, 5, 0, 0]),
            12911 => Growth([0, 15, 0, 0]),
            14127 => Growth([0, 4, 0, 0]),
            14905 => Growth([0, 12, 0, 0]),
            16116 => Growth([0, 2, 0, 0]),
            16901 => Growth([0, 6, 0, 0]),
            18123 => Growth([0, 3, 0, 0]),
            18908 => Growth([0, 9, 0, 0]),
            27566 => Growth([3, 0, 0, 0]),
            33075 => Growth([3, 0, 2, 0]),
            33976 => Growth([3, 0, 0, 0]),
            35073 => Growth([2, 3, 2, 3]),

            10876 | 11259 | 14074 | 18909 | 24121 | 27555 | 35658 => Conditional,
            20115 => Guard,
            10065 => Event(&[R(Hit, 10, Object(48063, 1))]),
            10070 => Event(&[R(Hit, 10, Element(48066, 50))]),
            14069 => Event(&[R(Hit, 8, Element(48066, 50))]),
            10100 => Event(&[R(NearHit, 2, Restore("mp", 200))]),
            10457 => Event(&[R(Attack, 1, Timed)]),
            11274 => Event(&[R(NearAttack, 2, Timed), R(Hit, 2, Object(20011, 5))]),
            22069 => Event(&[R(Hit, 5, Object(48058, 10))]),
            27074 => Event(&[R(Attack, 3, Object(48032, 0))]),
            27500 => Event(&[R(Attack, 5, Element(42004, 40))]),
            27547 => Event(&[R(Attack, 5, Object(40008, 40))]),
            27715 => Event(&[R(Combo(self::Combo::TripleSlash), 100, Object(40008, 20))]),
            29695 => Event(&[R(Inflict, 100, Timed)]),
            31630 => Event(&[
                R(Attack, 1, Element(42004, 20)),
                R(Attack, 1, Element(42003, 20)),
            ]),
            33035 => Event(&[R(Cast(mage::SWING), 3, Timed)]),
            33635 | 33643 => Event(&[R(Cast(mage::VOID_SKILL), 3, Timed)]),
            33931 => Event(&[R(Cast(mage::SHIELD), 8, Timed)]),
            35038 => Event(&[R(Combo(self::Combo::PriestFinish), 100, Object(44002, 100))]),
            39378 => Event(&[R(NearAttack, 2, Restore("hp", 50))]),
            39396 => Event(&[R(Combo(self::Combo::EarthQuake), 100, Object(30054, 2))]),
            29076 => Wear([(0, 20), (3, 20)]),
            24064 => Lala,
            10476 | 10875 => Event(&[R(Hit, 2, Timed)]),
            29070 => Event(&[R(Attack, 2, Timed), R(Hit, 5, Status(ActiveStatus::Confuse, 10))]),
            29952 => Event(&[R(Attack, 1, Timed)]),
            33627 => Event(&[R(Cast(mage::SUN_BURST), 3, Timed)]),
            10087 => Event(&[R(Hit, 5, Object(20011, 6))]),
            24070 => Event(&[R(Hit, 5, Object(20011, 3))]),
            20117 => Event(&[R(Inflict, 20, Object(20013, 5))]),
            27080 | 39381 => Event(&[R(Attack, 3, Object(40002, 100))]),
            27965 => Event(&[R(Attack, 2, Object(40002, 50))]),
            29974 => Event(&[R(Attack, 2, Object(40002, 150))]),
            31365 => Event(&[R(Attack, 2, Object(40002, 20))]),
            31374 => Event(&[R(Attack, 2, Object(40002, 80))]),
            31965 => Event(&[R(Attack, 2, Object(40002, 30))]),
            27961 => Event(&[R(Hit, 10, Object(48058, 8))]),
            29057 => Event(&[R(Hit, 10, Object(48058, 6))]),
            27518 => Event(&[R(Attack, 2, Element(42004, 100))]),
            27674 => Event(&[R(Attack, 4, Element(42004, 100))]),
            29668 => ElementPair,
            31052 | 31957 => Event(&[R(Attack, 2, Element(42004, 20))]),
            31060 => Event(&[R(Attack, 5, Element(42005, 50))]),
            39364 => Event(&[
                R(Attack, 3, Element(42004, 20)),
                R(Attack, 2, Element(42003, 30)),
            ]),
            _ => return None,
        })
    }
}

/// 58EF50 的数值和百分比标志相互独立。
const fn change(kind: i32, percent: bool, value: f32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, percent, value)
}

/// 无耗材事件的属性从登记时的 CNChangeStatus 重建，收包不能指定数值。
const fn timer(duration: i32, interval: i32, changes: &'static [ChangeStatus]) -> TimedStatus {
    TimedStatus {
        material: 0,
        amount: 0,
        duration,
        interval,
        changes,
    }
}

impl Instance {
    /// 5A0850 使用独立的 500 毫秒检查，普通限时状态由属性对象自身计时。
    pub(super) fn timed_status(&self) -> Option<&'static TimedStatus> {
        const PYTHON: &[ChangeStatus] = &[
            change(stat::PHYSICAL_ATTACK, true, 40.),
            change(stat::MOVE_SPEED, true, 3.),
            change(stat::PHYSICAL_DEFENSE, true, -30.),
        ];
        const WRATH: &[ChangeStatus] = &[change(stat::STRENGTH, false, 30.), change(stat::VITALITY, false, 30.)];
        const BLOOD: &[ChangeStatus] = &[change(stat::ATTACK_SPEED, true, 5.)];
        const SPEAR: &[ChangeStatus] = &[change(stat::STRENGTH, false, 80.)];
        const BLACK_DRAGON: &[ChangeStatus] = &[change(stat::DARK_RESISTANCE, false, 15.), change(stat::INTELLIGENCE, false, 80.)];
        const SHIELD: &[ChangeStatus] = &[change(stat::PHYSICAL_DEFENSE, false, 600.)];
        const STORM: &[ChangeStatus] = &[change(stat::STRENGTH, false, 30.), change(stat::INTELLIGENCE, false, 20.)];
        const DRAGON: &[ChangeStatus] = &[change(stat::STRENGTH, false, 40.)];
        const LALA: &[ChangeStatus] = &[change(stat::INTELLIGENCE, true, 15.)];
        const DEMON: &[ChangeStatus] = &[change(stat::PHYSICAL_ATTACK, true, 30.)];
        const STICK: &[ChangeStatus] = &[change(stat::PHYSICAL_CRITICAL, false, 100.)];
        const MOON: &[ChangeStatus] = &[change(stat::INTELLIGENCE, false, 50.)];
        match self.item {
            10457 => Some(const { &timer(20000, 0, PYTHON) }),
            11274 => Some(const { &timer(30000, 0, WRATH) }),
            20115 => Some(
                const {
                    &TimedStatus {
                        material: 3036,
                        amount: 1,
                        duration: 60000,
                        interval: 0,
                        changes: &[],
                    }
                },
            ),
            29695 => Some(const { &timer(60000, 0, BLOOD) }),
            33035 => Some(const { &timer(30000, 0, SPEAR) }),
            33635 | 33643 => Some(const { &timer(30000, 0, BLACK_DRAGON) }),
            33931 => Some(const { &timer(45000, 0, SHIELD) }),
            10476 => Some(const { &timer(30000, 0, STORM) }),
            10875 => Some(const { &timer(30000, 0, DRAGON) }),
            24064 => Some(const { &timer(30000, 500, LALA) }),
            29070 => Some(const { &timer(30000, 0, DEMON) }),
            29952 => Some(const { &timer(3000, 0, STICK) }),
            33627 => Some(const { &timer(30000, 0, MOON) }),
            _ => self.class.timed_status(),
        }
    }

    /// 5A4980、5A3920、5A3CE0、5A4BCA 从原等级差重新计算，不累计上一次结果。
    pub(super) fn collect_changes(&self, out: &mut Vec<ChangeStatus>) {
        match self.class {
            Class::Native(Growth(rates)) => {
                for (kind, rate) in [4, 5, 31, 32].into_iter().zip(rates) {
                    let n = rate.wrapping_mul(self.level_delta);
                    if n != 0 {
                        out.push(change(kind, false, n as f32));
                    }
                }
            }
            Class::Native(Wear(values)) => {
                out.extend(values.map(|(kind, n)| change(kind, false, n as f32)))
            }
            _ => {}
        }
        if self.clock.started.is_some()
            && let Some(status) = self.timed_status()
        {
            out.extend_from_slice(status.changes);
        }
    }
}

impl AttackInstances {
    /// 459DF0 在检查边界才读取等级，接收端使用同一个穿戴和成长快照。
    pub fn advance_growth(&mut self, now: i32, level: i8) -> bool {
        if !self.has_growth {
            return false;
        }
        let mut changed = false;
        for item in &mut self.instances {
            if matches!(item.class, Class::Native(Growth(_)))
                && now.wrapping_sub(item.clock.checked) >= 1000
            {
                item.clock.checked = now;
                let next = i32::from(level) - item.minimum_level;
                changed |= std::mem::replace(&mut item.level_delta, next) != next;
            }
        }
        changed
    }

    /// 常春藤只有使敌人进入异常时才触发，未改变槽位的尝试和刷新均不能触发。
    pub fn inflict(&mut self, now: i32, mut draw: impl FnMut() -> u32) -> Option<Activation> {
        if !self.has_registrations {
            return None;
        }
        for item in &mut self.instances {
            if let Class::Native(Event(rows)) = item.class {
                for &R(trigger, chance, effect) in rows {
                    if item.item == 20117
                        && trigger == Inflict
                        && draw() % 100 < chance
                        && (item.cooltime == -1 || now.wrapping_sub(item.last) > item.cooltime)
                    {
                        item.last = now;
                        return Some(effect);
                    }
                }
            }
        }
        None
    }

    /// 5A6D50 的子弹防护不依赖攻击。消费只在穿戴者的频道回执后生效。
    pub fn reserve_guard(
        &mut self,
        mut pay: impl FnMut(u32, u32, i32) -> Result<bool>,
    ) -> Result<()> {
        let Some(i) = self.guard.filter(|_| !self.guard_rejected) else {
            return Ok(());
        };
        let item = &mut self.instances[i];
        if item.clock.started.is_none()
            && item.clock.pending.is_none()
            && let Some(status) = item.timed_status()
            && pay(status.material, status.amount, status.duration)?
        {
            item.clock.pending = Some(Payment::AwaitingConfirmation);
        }
        Ok(())
    }

    /// 远端也只读确认后的时钟，换装后下标由 install_selected 重建。
    pub fn guarding(&self) -> bool {
        self.guard
            .is_some_and(|i| self.instances[i].clock.started.is_some())
    }

    /// 只在实际进入出血时起算，出血续期不增加层数。
    pub fn entered_bleeding(&mut self, now: i32) -> bool {
        if !self.has_registrations {
            return false;
        }
        if let Some(i) = self
            .instances
            .iter_mut()
            .find(|i| i.item == 29695 && i.clock.started.is_none())
        {
            i.clock.started = Some(now);
            return true;
        }
        false
    }

    /// 59FD19 的人数不包括本人。生命、动作及武器直接使用本轮光环已有的快照。
    pub fn conditional_changes(
        &self,
        r: &crate::character::runtime::CharacterRuntime,
        weapon: Option<crate::character::weapon::WeaponSubType>,
        count: usize,
        out: &mut Vec<ChangeStatus>,
    ) -> Result<()> {
        if !self.conditional {
            return Ok(());
        }
        for item in &self.instances {
            match item.item {
                14074 if count > 1 => out.push(change(stat::PHYSICAL_DEFENSE, true, (count - 1) as f32 * 10.)),
                18909
                    if GetState(&r.action) == crate::character::state::CharacterState::Running =>
                {
                    out.push(change(stat::MOVE_SPEED, true, 5.))
                }
                24121 if super::super::specific::heavy_weapon(weapon) => {
                    out.push(change(stat::ATTACK_SPEED, true, 3.))
                }
                10876 | 11259 | 27555 | 35658 => super::super::specific::health_changes(
                    item.item,
                    r.hp.value,
                    r.attributes.integer("[hp max]")?,
                    out,
                ),
                _ => {}
            }
        }
        Ok(())
    }

    /// 接收端只允许穿戴者已登记的对象编号与原始参数组合。
    pub fn allows(&self, effect: Activation) -> bool {
        self.instances.iter().any(|item| match item.class {
            Class::Native(kind) => kind.allows(effect),
            _ => false,
        })
    }

    /// 58E330、58E3F0、58E580 各自派发一次。58DF90 的每个元素单独抽取。
    pub fn activate(
        &mut self,
        event: EquipmentEvent,
        ctx: &EventContext,
        now: i32,
        mut draw: impl FnMut() -> u32,
    ) -> Vec<Activation> {
        if !self.has_registrations {
            return Vec::new();
        }
        let mut result = Vec::new();
        for item in &mut self.instances {
            let rows = match item.class {
                Class::Native(ElementPair) => {
                    // 御灵之爪的说明是一笔概率，两种不同属性。随机排除三者中的一个。
                    if matches!(event, EquipmentEvent::AttackSuccess) && draw() % 100 < 5 {
                        let omit = (draw() % 3) as usize;
                        result.extend(
                            ELEMENT_PAIR
                                .iter()
                                .enumerate()
                                .filter_map(|(i, &v)| (i != omit).then_some(v)),
                        );
                    }
                    continue;
                }
                Class::Native(Lala) => {
                    if matches!(event, EquipmentEvent::AttackSuccess)
                        && ctx.attack_type == 0
                        && draw() % 100 < 3
                    {
                        if item.clock.started.is_some() {
                            item.clock.started = Some(now);
                            result.push(Timed);
                        } else {
                            item.lala_trigger = Some(now);
                        }
                    }
                    continue;
                }
                Class::Native(Event(rows)) => rows,
                _ => continue,
            };
            // 31630 只抽一次触发概率，命中后再在两个已登记模板间等概率选择。
            if item.item == 31630 {
                if matches!(event, EquipmentEvent::AttackSuccess) && draw() % 100 < rows[0].1 {
                    result.push(rows[draw() as usize % rows.len()].2);
                }
                continue;
            }
            for &R(trigger, chance, effect) in rows {
                let eligible = match (trigger, event) {
                    (Hit, EquipmentEvent::Hit) | (Attack, EquipmentEvent::AttackSuccess) => true,
                    (NearAttack, EquipmentEvent::AttackSuccess)
                    | (NearHit, EquipmentEvent::Hit) => ctx.distance.is_some_and(|d| d < 150),
                    (Combo(c), EquipmentEvent::AttackSuccess) => ctx.combo == Some(c),
                    (Cast(skill), EquipmentEvent::EventUseSkill { job, id }) => {
                        i32::from(job) == job::MAGE && skill == id
                    }
                    _ => false,
                };
                if !eligible
                    || (chance < 100 && draw() % 100 >= chance)
                    || (item.cooltime != -1 && item.last.wrapping_add(item.cooltime) >= now)
                {
                    continue;
                }
                if effect == Timed {
                    if item.clock.started.is_some() {
                        continue;
                    }
                    item.clock.started = Some(now);
                }
                result.push(effect);
                item.last = now;
            }
        }
        result
    }
}

/// 6BE920 校验角色实际穿戴的发射类型，怪物的同号反击另走其创建来源。
pub(crate) fn permits_element(weapon: u32, index: u16, parameter: i32) -> bool {
    Native::factory(weapon).is_some_and(|v| v.allows(Element(index, parameter)))
}

impl PlayerCharacter {
    /// 58ECC0 → 4FA3A0。两端在同一个创建点安装装备提供的等级，不要求角色学习鬼神。
    pub fn registered_object(
        &mut self,
        pvf: &dnf_pvf::Archive,
        index: u16,
        level: i32,
        position: [i32; 3],
        right: bool,
        now: i32,
        binding: Option<(u16, Option<u16>)>,
    ) -> Result<u32> {
        use crate::passive_object::ObjectDefinition;
        use anyhow::Context;
        let definition = ObjectDefinition::load(pvf, index.into())?.into();
        let id = self.objects.create_equipment_stationary(
            definition, position, right, level, now, binding,
        )?;
        let skill_id = match index {
            20011 => swordman::KHAZAN,
            20013 => swordman::BREMEN,
            _ => return Ok(id),
        };
        let r = &self.runtime;
        let own = getJob(&self.skill_environment) == job::SWORDMAN;
        let skill = if let Some(s) = GetSkill(&r.skills, skill_id).filter(|_| own) {
            s
        } else {
            self.equipment_skills.lookup(
                pvf,
                self.skill_environment.modifier.mode,
                job::SWORDMAN as u8,
                skill_id as u8,
            )?
        };
        let modifier = &mut self.skill_environment.modifier;
        let o = self
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing equipment ghost")?;
        o.install_khazan(
            GetIntData(skill, 1, Some(modifier)),
            GetLevelData(skill, 0, level, Some(modifier)),
            GetLevelData(skill, 2, level, Some(modifier)),
            GetLevelData(skill, 1, level, Some(modifier)),
            &r.attributes,
            modifier.mode,
        )?;
        Ok(id)
    }
}
