//! 组织 578430 的对象扫描、5E5090 的进入和 5E4C90 的离开通知。
use super::*;
use crate::{
    character::attributes::{AttributeValue, CharacterAttributes},
    numeric::truncate_i32,
};
use dnf_pvf::character::ATTRIBUTE_TAGS;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub struct AuraActor {
    pub identity: [u16; 2],
    pub position: [i32; 3],
    pub team: u16,
    pub excluded: bool,
}

#[derive(Debug)]
pub struct CNRDAuraModule {
    pub owner: Option<(u8, u8, u32)>,
    pub aura: ItemAura,
    pub expires: Option<i32>,
    pub members: BTreeSet<[u16; 2]>,
    last_scan: Option<i32>,
}

impl CNRDAuraModule {
    /// 旧房间的对象编号可以复用，新房首帧必须重新计算范围。
    pub(super) fn reset_members(&mut self) {
        self.members.clear();
        self.last_scan = None;
    }

    /// 45DD00 生成的常驻对象由穿戴部位持有，46D4FF 临时对象按结束时刻释放。
    pub fn new(aura: ItemAura, owner: Option<(u8, u8, u32)>, expires: Option<i32>) -> Self {
        Self {
            owner,
            aura,
            expires,
            members: BTreeSet::new(),
            last_scan: None,
        }
    }

    /// 577E00、4A6CE0 的平面距离先修正纵轴并截断，纵深与高度分开。
    pub fn contains(&self, owner: AuraActor, target: AuraActor) -> bool {
        self.contains_relation(owner, target, false)
    }

    /// 6403D0 区分友方和敌方场地，距离和排除条件保持相同。
    fn contains_relation(&self, owner: AuraActor, target: AuraActor, enemy: bool) -> bool {
        if target.excluded || (target.team != owner.team) != enemy {
            return false;
        }
        let distance = object_distance(owner.position, target.position);
        distance >= 0 && distance <= self.aura.radius
    }

    /// B2FAA0 第一次立即扫描，之后按本次检查的时间重新计时，销毁的对象不保留引用。
    pub fn advance(&mut self, now: i32, source: AuraActor, actors: &[AuraActor]) {
        self.scan(now, source, actors, 500);
    }

    /// 578430 的扫描间隔由各自的构造调用点传入，成员的销毁不等下一次距离检查。
    pub(crate) fn scan(&mut self, now: i32, source: AuraActor, actors: &[AuraActor], interval: i32) {
        self.scan_relation(now, source, actors, interval, false);
    }

    /// 同一个扫描器保留场地指定的阵营关系。
    pub(crate) fn scan_relation(&mut self, now: i32, source: AuraActor, actors: &[AuraActor], interval: i32, enemy: bool) {
        if self.last_scan.is_some_and(|t| now.wrapping_sub(t) < interval) {
            self.members
                .retain(|id| actors.iter().any(|a| a.identity == *id));
            return;
        }
        self.last_scan = Some(now);
        self.members = actors
            .iter()
            .filter(|a| self.contains_relation(source, **a, enemy))
            .map(|a| a.identity)
            .collect();
    }
}

/// 408580、4A6CE0 的对象距离。AFF6DE 与范围扫描都调用对象虚表 +8，第二参数为零。
pub fn object_distance(from: [i32; 3], to: [i32; 3]) -> i32 {
    let x = to[0].wrapping_sub(from[0]);
    let y = truncate_i32(f64::from(to[1].wrapping_sub(from[1])) / (29. * f64::from(0.01f32)));
    let squared = x.wrapping_mul(x).wrapping_add(y.wrapping_mul(y));
    truncate_i32(f64::from(squared).sqrt())
}

impl EquipmentEffects {
    /// 5B1820 仅合并同一来源、同样能力和运算值的范围变化。其他穿戴者独立进入。
    pub fn append_changes(&self, id: [u16; 2], changes: &mut Vec<ChangeStatus>) {
        let start = changes.len();
        for aura in &self.auras {
            if aura.members.contains(&id) && !changes[start..].contains(&aura.aura.change) {
                changes.push(aura.aura.change.clone());
            }
        }
    }
}

/// 记录穿戴和等级结算后的原值，避免浮点乘数反复撤销留下误差。
#[derive(Default)]
pub struct StatusProjection {
    baseline: Option<CharacterAttributes>,
    installed: Vec<ChangeStatus>,
    timed: Vec<ChangeStatus>,
}

impl StatusProjection {
    /// 换装或成长替换基础资料时先重放仍生效的变化，避免临时裸值提前钳制当前 HP、MP。
    pub fn rebase(&mut self, attributes: &mut CharacterAttributes) -> Result<()> {
        if self.installed.is_empty() && self.timed.is_empty() {
            return Ok(());
        }
        let mut next = attributes.clone();
        for change in self.installed.iter().chain(&self.timed) {
            apply_status(&mut next, change)?;
        }
        self.baseline = Some(std::mem::replace(attributes, next));
        Ok(())
    }

    /// 仅在实际来源变化时重算，异常状态由角色公共更新独立维护。
    pub fn sync(
        &mut self,
        attributes: &mut CharacterAttributes,
        changes: Vec<ChangeStatus>,
    ) -> Result<bool> {
        if self.installed == changes {
            return Ok(false);
        }
        self.installed = changes;
        self.rebuild(attributes)
    }

    /// 攻击触发时只替换装备实例持有的变化，保留当前光环且不再次推进场景。
    pub fn sync_timed(
        &mut self,
        attributes: &mut CharacterAttributes,
        changes: Vec<ChangeStatus>,
    ) -> Result<bool> {
        if self.timed == changes {
            return Ok(false);
        }
        self.timed = changes;
        self.rebuild(attributes)
    }

    /// 两类变化都从同一份裸值重新计算，撤销任意一类均不影响另一类。
    fn rebuild(&mut self, attributes: &mut CharacterAttributes) -> Result<bool> {
        let base = self.baseline.get_or_insert_with(|| attributes.clone());
        let mut next = base.clone();
        next.status_modifiers = attributes.status_modifiers.clone();
        for change in self.installed.iter().chain(&self.timed) {
            apply_status(&mut next, change)?;
        }
        *attributes = next;
        if self.installed.is_empty() && self.timed.is_empty() {
            self.baseline = None;
        }
        Ok(true)
    }
}

/// 5B0470 的能力分派，装备独立能力与角色能力分别写入原字段。
fn apply_status(a: &mut CharacterAttributes, c: &ChangeStatus) -> Result<()> {
    let n = truncate_i32(f64::from(c.value));
    let field = |v: &mut AttributeValue| {
        if c.percent {
            v.multiplier += c.value * 0.01;
        } else {
            v.add_base(n);
        }
    };
    let tag = |a: &mut CharacterAttributes, name: &str| -> Result<()> {
        if c.percent {
            a.add_multiplier(name, c.value, 0.01)
        } else if matches!(c.kind, 10..=12) {
            a.add_multiplier(name, c.value, 0.001)
        } else if matches!(c.kind, 13 | 48) {
            a.add_flat_maximum(name, f64::from(c.value))
        } else {
            a.add_base(name, n)
        }
    };
    match c.kind {
        0 => tag(a, "[physical attack]")?,
        1 => tag(a, "[magical attack]")?,
        2 => tag(a, "[magical defense]")?,
        3 => tag(a, "[physical defense]")?,
        4 => field(&mut a.weapon_attack[0]),
        5 => field(&mut a.equipment_defense[0]),
        // 5B078D、5B0890 只在运算标志非零时经 40FF90 累加整数百分数。
        6 | 7 if c.percent => {
            let v = &mut a.attack_bonus_percent[(c.kind - 6) as usize];
            *v = v.wrapping_add(n);
        }
        8 => tag(a, "[jump power]")?,
        10 => tag(a, "[attack speed]")?,
        11 => tag(a, "[move speed]")?,
        12 => tag(a, "[cast speed]")?,
        13 => tag(a, "[hp max]")?,
        14 => tag(a, "[hp regen speed]")?,
        15 | 16 => a.critical_hit[(c.kind - 15) as usize] += c.value,
        20..=23 => tag(a, ATTRIBUTE_TAGS[(c.kind - 20 + 6) as usize])?,
        24 => {
            for name in &ATTRIBUTE_TAGS[6..10] {
                tag(a, name)?;
            }
        }
        26 => {
            // 5B0695 和 5C8AAB 共用 92ABC0，索引 12、13 返回 18 并跳过。
            for name in ATTRIBUTE_TAGS[19..31].iter().chain(&ATTRIBUTE_TAGS[33..]) {
                tag(a, name)?;
            }
        }
        27 => tag(a, "[stuck resistance]")?,
        29 => tag(a, "[mp regen speed]")?,
        30 | 34 => tag(a, "[hit recovery]")?,
        31 => field(&mut a.weapon_attack[1]),
        32 => field(&mut a.equipment_defense[1]),
        // 5B0A53..5B0A73 同一份数值加到 +338，从显示的 +340 扣除。
        33 if !c.percent => {
            a.stuck_on_attack += c.value;
            a.hit_rate -= c.value;
        }
        41 => field(&mut a.hit_stun),
        42..=45 => field(&mut a.elemental_damage[(c.kind - 42) as usize]),
        48 => tag(a, "[mp max]")?,
        _ => {}
    }
    Ok(())
}
