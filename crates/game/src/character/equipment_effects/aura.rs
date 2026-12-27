//! 组织 578430 的对象扫描、5E5090 的进入和 5E4C90 的离开通知。
mod source;
pub(crate) use source::{SourceAuraGroup,SourceAuraGroups};
use super::*;
use crate::character::runtime::CharacterRuntime;
use crate::combat::relation::EnemyRelationContext;
use crate::{
    character::attributes::{AttributeValue, CharacterAttributes},
    numeric::truncate_i32,
};
use dnf_pvf::{character::ATTRIBUTE_TAGS, equipment::ItemStats};
use std::collections::BTreeSet;

type Id = [u16; 2];

/// 578195 先查附加来源，再决定是否比较。同一个施法者召的两个阵也属于不同来源。
#[derive(Copy, Clone, Eq, PartialEq)]
pub(crate) struct AuraSource {
    pub(crate) actor: Id,
    pub(crate) object: Option<(u32, i32)>,
}

struct InstalledGroup {
    source: AuraSource,
    changes: [ChangeStatus; 2],
    third: Option<ChangeStatus>,
    fourth: Option<ChangeStatus>,
}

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

/// 57817C..5781EA 同类附加效果整组保留或移除，变化的第二项不能来自另一角色。
#[derive(Default)]
pub(crate) struct AuraChanges {
    /// 同一帧所有场地共用目标的怪物类别和 12h 标签，普通角色无需重复登记。
    pub(crate) targets:
        std::collections::BTreeMap<[u16; 2], (crate::combat::target_kind::TargetKind, bool)>,
    singles: std::collections::BTreeMap<([u16; 2], i32), ChangeStatus>,
    groups: std::collections::BTreeMap<([u16; 2], i32), [ChangeStatus; 2]>,
    installed: std::collections::BTreeMap<(Id, i32), InstalledGroup>,
    /// 首次扫描先于旧来源的更新时，暂存旧来源已销毁这一情形下的候选。
    alternatives: std::collections::BTreeMap<(Id, i32), InstalledGroup>,
    live: Vec<(AuraSource, i32)>,
    active: Option<std::collections::HashSet<Id>>,
    characters: std::collections::BTreeMap<Id, Option<[f32; 13]>>,
    mode: i32,
    confused: bool,
    pub(crate) owner: Option<Id>,
}

impl AuraChanges {
    /// 每个房间保留上轮仍有效的附加。身份集合在同一帧的全部范围对象之间复用。
    pub(crate) fn begin(&mut self, actors: &[AuraActor]) {
        self.targets.clear();
        self.characters.clear();
        let active = self.active.get_or_insert_with(Default::default);
        active.clear();
        active.extend(actors.iter().map(|a| a.identity));
        self.live.clear();
        self.alternatives.clear();
    }

    /// 4FB742 以活动角色及 APC 的身份判断 111h 标志，未登记等级的对象仍保留角色类别。
    pub(crate) fn character(&mut self, id: Id, r: &CharacterRuntime) {
        self.characters.insert(id, r.attributes.pvp);
    }

    /// 4FB722 以施法者而非脚下的被动对象查询混乱及当前场景。
    pub(crate) fn source(&mut self, r: &CharacterRuntime, mode: i32) {
        self.owner = r.network_identity;
        self.mode = mode;
        self.confused = r.has_active_status(crate::character::active_status::ActiveStatus::Confuse);
    }

    /// 4FB700 的附加修改入口在卡赞、普戾蒙、恐惧光环的附加表上均为 5F0CD0 空实现。
    pub(crate) fn enemy(&self, owner: AuraActor, target: AuraActor) -> bool {
        let character = self.characters.contains_key(&target.identity);
        let source = self.owner.unwrap_or(owner.identity);
        !target.excluded
            && EnemyRelationContext::character(
                self.mode,
                owner.team.into(),
                target.team.into(),
                self.confused,
                source == target.identity,
                character,
            )
    }

    /// 44ABC0 查目标在进入范围时的场景登记值。
    pub(crate) fn scaling(&self, target: Id, column: usize) -> f64 {
        self.characters
            .get(&target)
            .and_then(Option::as_ref)
            .map_or(1., |row| f64::from(row[column]))
    }

    /// 578030 仅扫描帧能争夺同类附加。未触发时保留原来源的整组数值。
    pub(crate) fn maintain_pair(
        &mut self,
        source: AuraSource,
        target: Id,
        kind: i32,
        scanned: bool,
        keep: impl Fn(f32) -> bool,
        make: impl FnOnce(&Self) -> [ChangeStatus; 2],
    ) {
        self.maintain_group(source,target,kind,scanned,keep,|scene|(make(scene),None));
    }

    /// 69CE70 的第三项与前两项同时挂接或移除，不能与第二个来源的变化相混。
    pub(crate) fn maintain_group(
        &mut self, source:AuraSource, target:Id, kind:i32, scanned:bool,
        keep:impl Fn(f32)->bool, make:impl FnOnce(&Self)->([ChangeStatus;2],Option<ChangeStatus>),
    ) {
        if !scanned {return;}
        self.maintain_changes(source,target,kind,keep,|scene| {
            let (first,third)=make(scene);
            (first,third,None)
        });
    }

    /// 5D9070 与 69CE70 共享来源替换、扫描周期和退出逻辑，四项增益始终同时生效。
    pub(crate) fn maintain_changes(
        &mut self, source:AuraSource, target:Id, kind:i32, keep:impl Fn(f32)->bool,
        make:impl FnOnce(&Self)->([ChangeStatus;2],Option<ChangeStatus>,Option<ChangeStatus>),
    ) {
        let key = (target, kind);
        if let Some(old) = self.installed.get(&key) {
            if old.source == source {
                return;
            }
            if keep(old.changes[0].value) {
                // 578030 比较只适用于仍存在的来源。它尚未轮到时也保留无旧来源的比较结果。
                if !self.live.contains(&(old.source, kind))
                    && self
                        .alternatives
                        .get(&key)
                        .is_none_or(|a| !keep(a.changes[0].value))
                {
                    let (changes,third,fourth) = make(self);
                    self.alternatives
                        .insert(key, InstalledGroup { source, changes,third,fourth });
                }
                return;
            }
        }
        let (changes,third,fourth) = make(self);
        self.installed
            .insert(key, InstalledGroup { source, changes,third,fourth });
    }

    /// 578260 离开范围时只撤销本来源。后续同帧扫描的其他来源可以立即接管。
    pub(crate) fn leave(&mut self, source: AuraSource, target: Id, kind: i32) {
        if self
            .installed
            .get(&(target, kind))
            .is_some_and(|s| s.source == source)
        {
            self.installed.remove(&(target, kind));
            self.alternatives.remove(&(target, kind));
        }
    }

    /// 当前场景已无范围物件时撤销旧来源，避免随后复用相同席位。
    pub(crate) fn clear_installed(&mut self) {
        self.installed.clear();
    }

    /// 5C9070、5C9100 分开比较各自类别的单项变化，不同半径不能合并。
    pub(crate) fn insert_single(
        &mut self,
        target: [u16; 2],
        kind: i32,
        change: ChangeStatus,
        keep: impl FnOnce(f32, f32) -> bool,
    ) {
        let key = (target, kind);
        if self
            .singles
            .get(&key)
            .is_none_or(|old| !keep(old.value, change.value))
        {
            self.singles.insert(key, change);
        }
    }

    /// +18 返回真时保留已有记录，比较方法由附加效果提供。
    pub(crate) fn insert_pair(
        &mut self,
        target: [u16; 2],
        kind: i32,
        pair: [ChangeStatus; 2],
        keep: impl FnOnce(f32, f32) -> bool,
    ) {
        let key = (target, kind);
        if self
            .groups
            .get(&key)
            .is_none_or(|old| !keep(old[0].value, pair[0].value))
        {
            self.groups.insert(key, pair);
        }
    }

    /// 只向普通属性投影交付当前仍在范围内的最终变化。
    pub(crate) fn append_to(&mut self, result: &mut Vec<([u16; 2], ChangeStatus)>) {
        result.extend(
            std::mem::take(&mut self.singles)
                .into_iter()
                .map(|((target, _), change)| (target, change)),
        );
        for ((id, _), pair) in std::mem::take(&mut self.groups) {
            result.extend(pair.map(|change| (id, change)));
        }
        // 非扫描帧只在投影时检查一次身份，多个同类重叠阵无需逐阵遍历成员。
        self.installed.retain(|&(id, kind), old| {
            if self
                .active
                .as_ref()
                .is_some_and(|active| !active.contains(&id))
            {
                return false;
            }
            if !self.live.contains(&(old.source, kind)) {
                let Some(next) = self.alternatives.remove(&(id, kind)) else {
                    return false;
                };
                *old = next;
            }
            result.extend(old.changes.clone().map(|change| (id, change)));
            if let Some(change)=&old.third {result.push((id,change.clone()));}
            if let Some(change)=&old.fourth {result.push((id,change.clone()));}
            true
        });
    }
}

impl CNRDAuraModule {
    /// 旧房间的对象编号可以复用，新房首帧必须重新计算范围。
    pub(crate) fn reset_members(&mut self) {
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
        object_in_range(owner.position, target.position, self.aura.radius)
    }

    /// 578320 的 +0C 允许派生类按类别筛选，+10 仍使用原平面距离；只对本轮新成员发进入事件。
    pub(crate) fn scan_selected(&mut self, now:i32, source:[i32;3], actors:impl Iterator<Item=AuraActor>,
        interval:i32, mut entered:impl FnMut(AuraActor)) {
        if !scan_due(&mut self.last_scan,now,interval) {return}
        let old=std::mem::take(&mut self.members);
        for actor in actors {
            if !actor.excluded && object_in_range(source,actor.position,self.aura.radius)
                && self.members.insert(actor.identity) && !old.contains(&actor.identity) {
                entered(actor);
            }
        }
    }

    /// 578320 的进入、退出与同类比较共用一次扫描。间隔内只按房间身份集合清除退场对象。
    pub(crate) fn scan_field(
        &mut self,
        now: i32,
        interval: i32,
        point: AuraActor,
        actors: &[AuraActor],
        enemy: bool,
        kind: i32,
        source: AuraSource,
        changes: &mut AuraChanges,
    ) -> bool {
        self.scan_field_with(now,interval,point,actors,enemy,kind,source,changes,|_|true)
    }

    /// 578320 在扫描帧才调用范围类的目标条件，例如 69BEF0 要求敌人高度不大于零。
    pub(crate) fn scan_field_with(
        &mut self, now:i32, interval:i32, point:AuraActor, actors:&[AuraActor], enemy:bool,
        kind:i32, source:AuraSource, changes:&mut AuraChanges, accepts:impl Fn(AuraActor)->bool,
    )->bool {
        self.scan_field_iter(now,interval,point,actors.iter().copied().filter(|a|accepts(*a)),enemy,kind,source,changes)
    }

    /// 578320 允许 +0C 直接遍历满足对象类型的候选，未到扫描时间时不创建临时表。
    pub(crate) fn scan_field_iter(
        &mut self, now:i32, interval:i32, point:AuraActor, actors:impl Iterator<Item=AuraActor>, enemy:bool,
        kind:i32, source:AuraSource, changes:&mut AuraChanges,
    )->bool {
        changes.live.push((source, kind));
        if !scan_due(&mut self.last_scan, now, interval) {
            return false;
        }
        let mut remaining = std::mem::take(&mut self.members);
        for target in actors {
            if target.excluded
                || !object_in_range(point.position, target.position, self.aura.radius)
                || if enemy {
                    !changes.enemy(point, target)
                } else {
                    target.team != point.team
                }
            {
                continue;
            }
            self.members.insert(target.identity);
            remaining.remove(&target.identity);
        }
        for id in remaining {
            changes.leave(source, id, kind);
        }
        true
    }

    /// B2FAA0 第一次立即扫描，之后按本次检查的时间重新计时，销毁的对象不保留引用。
    pub fn advance(&mut self, now: i32, source: AuraActor, actors: &[AuraActor]) {
        self.scan(now, source, actors, 500);
    }

    /// 578430 的扫描间隔由各自的构造调用点传入，成员的销毁不等下一次距离检查。
    pub(crate) fn scan(
        &mut self,
        now: i32,
        source: AuraActor,
        actors: &[AuraActor],
        interval: i32,
    ) {
        self.scan_relation(now, source, actors, interval, false);
    }

    /// 同一个扫描器保留场地指定的阵营关系。
    pub(crate) fn scan_relation(
        &mut self,
        now: i32,
        source: AuraActor,
        actors: &[AuraActor],
        interval: i32,
        enemy: bool,
    ) -> bool {
        scan_members(&mut self.last_scan, &mut self.members, now, interval,
            self.aura.radius, source, actors, enemy)
    }
}

/// 578320 的公共成员表：扫描时比较队伍、死亡和原距离；对象注销不等待下一次范围计时。
pub(crate) fn scan_members(
    last: &mut Option<i32>, members: &mut BTreeSet<[u16;2]>, now:i32, interval:i32,
    radius:i32, source:AuraActor, actors:&[AuraActor], enemy:bool,
) -> bool {
    if !scan_due(last,now,interval) {
        members.retain(|id|actors.iter().any(|a|a.identity==*id));
        return false;
    }
    *members=actors.iter().filter(|a|!a.excluded && (a.team!=source.team)==enemy
        && object_in_range(source.position,a.position,radius)).map(|a|a.identity).collect();
    true
}

/// 577F55、7971C8 均以两个真值初始化 B2FA40。B2FAA0 首帧立即触发，后续从本次实际触发时刻重新计时。
pub(crate) fn scan_due(last: &mut Option<i32>, now: i32, interval: i32) -> bool {
    if last.is_some_and(|t| now.wrapping_sub(t) < interval) {
        return false;
    }
    *last = Some(now);
    true
}

/// 408580、4A6CE0 的对象距离。AFF6DE 与范围扫描都调用对象虚表 +8，第二参数为零。
pub fn object_distance(from: [i32; 3], to: [i32; 3]) -> i32 {
    truncate_i32(f64::from(distance_squared(from, to, false)).sqrt())
}

/// 408580 的末参为一时 4A6CEA 取 D16E78 的 1.0，不使用场景纵深倍率。
pub(crate) fn planar_distance(from:[i32;3], to:[i32;3])->i32 {
    truncate_i32(f64::from(distance_squared(from,to,true)).sqrt())
}

/// 原距离向零截断后才比较上限，等价于平方小于下一整数的平方。保留 32 位回绕。
pub fn object_in_range(from: [i32; 3], to: [i32; 3], radius: i32) -> bool {
    let square = distance_squared(from, to, false);
    // 负平方的平方根是 NaN，经 C5C294 取低 32 位为 0。因此非负半径也包含该分支。
    radius >= 0 && i64::from(square) < (i64::from(radius) + 1).pow(2)
}

/// 4A6CE0 先修正纵轴，Z 高度由各技能单独判断。
fn distance_squared(from: [i32; 3], to: [i32; 3], planar:bool) -> i32 {
    let x = to[0].wrapping_sub(from[0]);
    let dy=to[1].wrapping_sub(from[1]);
    let y = if planar {dy} else {truncate_i32(f64::from(dy) / (29. * f64::from(0.01f32)))};
    x.wrapping_mul(x).wrapping_add(y.wrapping_mul(y))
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
    items: Vec<(u32, ItemStats, i32)>,
}

impl StatusProjection {
    /// 47E6A0 同一物品重新计时。始终从原值叠加，换装不会永久写入临时能力。
    pub fn use_stats(
        &mut self,
        attributes: &mut CharacterAttributes,
        id: u32,
        stats: &ItemStats,
        now: i32,
    ) -> Result<bool> {
        let end = now.wrapping_add(stats.duration_ms);
        self.items.retain(|row| row.0 != id);
        self.install_item(id, stats, end);
        self.rebuild(attributes)
    }

    /// 578F40 的替换也发生在重新选角恢复增益时。保留被替换物品的计时记录，避免下帧重新添加。
    fn install_item(&mut self, id: u32, stats: &ItemStats, end: i32) {
        for (_, old, _) in &mut self.items {
            old.replace_categories(stats);
        }
        self.items.push((id, stats.clone(), end));
    }

    /// 47E3D9 按角色所在场景的时钟解绑，跨房间保留未到期项。
    pub fn expire_stats(&mut self, attributes: &mut CharacterAttributes, now: i32) -> Result<bool> {
        let count = self.items.len();
        self.items.retain(|r| r.2.wrapping_sub(now) > 0);
        if self.items.len() == count {
            return Ok(false);
        }
        self.rebuild(attributes)
    }

    /// 188 的剩余时间以会话时钟为准。切换场景时换算到当前角色的时钟，不重放恢复或音效。
    pub fn restore_stats(
        &mut self,
        attributes: &mut CharacterAttributes,
        catalog: &dnf_pvf::equipment::Catalog,
        active: &std::collections::BTreeMap<u32, i32>,
        session: i32,
        now: i32,
        dungeon: bool,
    ) -> Result<bool> {
        let before = self.items.len();
        self.items.retain(|(id, s, _)| {
            if s.maintenance[2] {
                active.contains_key(id)
            } else {
                dungeon
            }
        });
        let mut dirty = before != self.items.len();
        for (&id, &end) in active {
            let expires = now.wrapping_add(end.wrapping_sub(session));
            if let Some(row) = self.items.iter_mut().find(|r| r.0 == id) {
                row.2 = expires;
            } else if let Some(s) = catalog
                .1
                .stackables
                .get(&id)
                .and_then(|v| v.consumable.as_ref())
                .and_then(|c| c.stats.as_ref())
                .filter(|s| s.maintenance[2])
            {
                self.install_item(id, s, expires);
                dirty = true;
            }
        }
        if !dirty {
            return Ok(false);
        }
        self.rebuild(attributes)
    }

    /// 能力表和异常抗性表各走原来的下标，光环离开时保持当前道具效果。
    fn apply(&self, a: &mut CharacterAttributes) -> Result<()> {
        for change in self.installed.iter().chain(&self.timed) {
            apply_status(a, change)?;
        }
        for (_, stats, _) in &self.items {
            for change in &stats.changes {
                apply_status(a, change)?;
            }
            for &(index, value) in &stats.resistances {
                a.add_base(ATTRIBUTE_TAGS[19 + index], value)?;
            }
        }
        Ok(())
    }

    /// 换装或成长替换基础资料时先重放仍生效的变化，避免临时裸值提前钳制当前 HP、MP。
    pub fn rebase(&mut self, attributes: &mut CharacterAttributes) -> Result<()> {
        if self.installed.is_empty() && self.timed.is_empty() && self.items.is_empty() {
            return Ok(());
        }
        let mut next = attributes.clone();
        self.apply(&mut next)?;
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
        let mut next = self
            .baseline
            .get_or_insert_with(|| attributes.clone())
            .clone();
        next.status_modifiers = attributes.status_modifiers.clone();
        next.element_tolerances = attributes.element_tolerances.clone();
        next.elemental_weak.clone_from(&attributes.elemental_weak);
        self.apply(&mut next)?;
        *attributes = next;
        if self.installed.is_empty() && self.timed.is_empty() && self.items.is_empty() {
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
        28 if !c.percent => a.back_stuck += c.value,
        29 => tag(a, "[mp regen speed]")?,
        30 => {
            // 5B10C2 保留 +358 的独立 f32。百分比基于当前原值，不能当成动作攻速。
            let added = if c.percent {
                (f64::from(a.attack_hit_pause_attribute) * f64::from(c.value)
                    * f64::from(0.01_f32)) as f32
            } else {
                c.value
            };
            a.attack_hit_pause_attribute += added;
        }
        34 => tag(a, "[hit recovery]")?,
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
