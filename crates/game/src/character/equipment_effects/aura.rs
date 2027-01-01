//! 组织 578430 的对象扫描、5E5090 的进入和 5E4C90 的离开通知。
use anyhow::Context;
use dnf_pvf::equipment::change_status as stat;
use crate::global::status::IsValidActiveStatus;
mod source;
pub(crate) use source::{SourceAuraGroup,SourceAuraGroups};
use super::*;
use crate::character::runtime::CharacterRuntime;
use crate::combat::relation::EnemyRelationContext;
use crate::jobs::player::PlayerCharacter;
use crate::{
    character::attributes::{AttributeValue, CharacterAttributes},
    numeric::truncate_i32,
};
use dnf_pvf::{
    character::{ATTRIBUTE_TAGS, STATUS_RESISTANCE_TAGS},
    equipment::ItemStats,
};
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
    first: ChangeStatus,
    rest: [Option<ChangeStatus>; 5],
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
    /// 6A2800 和 6AA850 对 +2268 的取值范围不同，只有 211h 的目标拥有模板号。
    pub(crate) monster_types: std::collections::BTreeMap<Id, (Option<u32>,u8)>,
    /// 只投影已通过同类比较的角色附加，范围和计时仍由来源维护。
    registered: Vec<(Id, ChangeStatus, Option<i32>)>,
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
    /// 578195 与 5DCA11 复用本帧已生效来源，受体无需再猜测自己的状态来自哪个队友。
    pub(crate) fn installed_source(&self, target: Id, kind: i32) -> Option<AuraSource> {
        self.installed.get(&(target, kind)).map(|entry| entry.source)
    }

    /// 已按父物件与强度筛选过的类别才创建其随附效果。
    pub(crate) fn has_installed(&self,target:Id,kind:i32)->bool{
        self.installed.contains_key(&(target,kind))
    }

    /// 每个房间保留上轮仍有效的附加。身份集合在同一帧的全部范围对象之间复用。
    pub(crate) fn begin(&mut self, actors: &[AuraActor]) {
        self.registered.clear();
        self.targets.clear();
        self.monster_types.clear();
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

    /// 7CBFB0 的角色判定与光环登记共用同一批角色和 APC，避免把普通召唤怪当成队员。
    pub(crate) fn has_character(&self, id: Id) -> bool {
        self.characters.contains_key(&id)
    }

    /// 4FB722 以施法者而非脚下的被动对象查询混乱及当前场景。
    pub(crate) fn source(&mut self, r: &CharacterRuntime, mode: i32) {
        self.owner = r.network_identity;
        self.mode = mode;
        self.confused =
            IsValidActiveStatus(r, crate::character::active_status::ActiveStatus::Confuse);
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

    /// 578030、5D4090 单项附加也保留旧来源。未扫描时只登记存活，不重新争夺同类附加。
    pub(crate) fn maintain_single_field(
        &mut self, source: AuraSource, kind: i32, members: &BTreeSet<Id>, scanned: bool,
        change: ChangeStatus, keep: impl Fn(f32) -> bool,
    ) {
        self.live.push((source, kind));
        if scanned {
            for &target in members {
                self.maintain(source, target, kind, &keep, |_| InstalledGroup {
                    source, first: change.clone(), rest: [None, None, None, None, None],
                });
            }
        }
    }

    /// 5D9070 与 69CE70 共享来源替换、扫描周期和退出逻辑，四项增益始终同时生效。
    pub(crate) fn maintain_changes(
        &mut self, source:AuraSource, target:Id, kind:i32, keep:impl Fn(f32)->bool,
        make:impl FnOnce(&Self)->([ChangeStatus;2],Option<ChangeStatus>,Option<ChangeStatus>),
    ) {
        self.maintain(source, target, kind, keep, |scene| {
            let ([first, second], third, fourth) = make(scene);
            InstalledGroup { source, first, rest: [Some(second), third, fourth, None, None] }
        });
    }

    /// 6A13C0…6A15EB 的六项能力共用一次来源判定，防止两处范围各取一部分。
    pub(crate) fn maintain_six(
        &mut self, source: AuraSource, target: Id, kind: i32, keep: impl Fn(f32) -> bool,
        make: impl FnOnce(&Self) -> [ChangeStatus; 6],
    ) {
        self.maintain(source, target, kind, keep, |scene| {
            let [first, b, c, d, e, f] = make(scene);
            InstalledGroup { source, first, rest: [b, c, d, e, f].map(Some) }
        });
    }

    /// 5DC7AD…5DC81A 仅原施法者能更新已安装的四行，不改变竞争结果和成员扫描时钟。
    pub(crate) fn refresh_four(
        &mut self, source: AuraSource, target: Id, kind: i32, rows: [ChangeStatus; 4],
    ) {
        if let Some(group) = self.installed.get_mut(&(target, kind)).filter(|g| g.source == source) {
            let [first, b, c, d] = rows;
            group.first = first;
            group.rest = [Some(b), Some(c), Some(d), None, None];
        }
    }

    /// 578195…5781E7 先查所有者，+18 比较第一项决定整组保留或替换。
    fn maintain(
        &mut self, source: AuraSource, target: Id, kind: i32, keep: impl Fn(f32) -> bool,
        make: impl FnOnce(&Self) -> InstalledGroup,
    ) {
        let key = (target, kind);
        if let Some(old) = self.installed.get(&key) {
            if old.source == source {
                return;
            }
            if keep(old.first.value) {
                // 578030 比较只适用于仍存在的来源。它尚未轮到时也保留无旧来源的比较结果。
                if !self.live.contains(&(old.source, kind))
                    && self
                        .alternatives
                        .get(&key)
                        .is_none_or(|a| !keep(a.first.value))
                {
                    self.alternatives.insert(key, make(self));
                }
                return;
            }
        }
        self.installed.insert(key, make(self));
    }

    /// 578260 离开范围时只撤销本来源。后续同帧扫描的其他来源可以立即接管。
    pub(crate) fn leave(&mut self, source: AuraSource, target: Id, kind: i32) {
        if self
            .installed
            .get(&(target, kind))
            .is_some_and(|s| s.source == source)
        {
            // 别的持有者可能在本帧先扫描过。原来源撤下时恢复这份整组候选，避免依赖席位顺序。
            let key = (target, kind);
            if let Some(next) = self.alternatives.remove(&key) {
                self.installed.insert(key, next);
            } else {
                self.installed.remove(&key);
            }
        }
    }

    /// 当前场景已无范围物件时撤销旧来源，避免随后复用相同席位。
    pub(crate) fn clear_installed(&mut self) {
        self.registered.clear();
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

    /// 6B3EA6 意念驱动、63FE33 罗刹与 5E522D 契约光环共用受体检查，期限取实际附加。
    pub(crate) fn register(&mut self, id: Id, change: &ChangeStatus, expires: Option<i32>) {
        if self.characters.contains_key(&id) {
            self.registered.push((id, change.clone(), expires));
        }
    }

    /// 只读本次实际结算的行。没有身份时不能回退到施法者或同队其他人。
    pub(crate) fn status_changes(&self, actor: Option<Id>, now: i32) -> impl Iterator<Item = (&ChangeStatus, i32)> {
        self.registered.iter().filter_map(move |(id, change, expires)| {
            if Some(*id) != actor {
                return None;
            }
            let left = expires.map(|end| end.wrapping_sub(now));
            left.is_none_or(|ms| ms > 0).then_some((change, left.unwrap_or_default()))
        })
    }

    /// 只向普通属性投影交付当前仍在范围内的最终变化。
    pub(crate) fn append_to(&mut self, result: &mut Vec<([u16; 2], ChangeStatus)>) {
        let first = result.len();
        for ((id, _), change) in std::mem::take(&mut self.singles) {
            result.push((id, change));
        }
        for ((id, _), pair) in std::mem::take(&mut self.groups) {
            result.extend(pair.map(|change| (id, change)));
        }
        for (id, change) in &result[first..] {
            self.register(*id, change, None);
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
            let first = result.len();
            result.push((id, old.first.clone()));
            result.extend(old.rest.iter().flatten().cloned().map(|change| (id, change)));
            // 640D0C → 641590 普戾蒙的 DBAA24+50 仅调用 578F40，不进入属性图标登记。
            if kind != 0x0e && self.characters.contains_key(&id) {
                self.registered.extend(result[first..].iter().map(|(_, change)| (id, change.clone(), None)));
            }
            true
        });
    }
}

impl CNRDAuraModule {
    /// 5E4340、578200 每次挂接父附加时都创建独立扫描时钟。旧实例按 5782C0 逐成员退出，
    /// 578195 此后仍按实际持有者比较来源。重装不能误删已经由其他持有者接管的同类附加。
    pub(crate) fn for_appendage<'a>(
        slot: &'a mut Option<(u64, Self)>, order: u64, source: AuraSource, kind: i32,
        changes: &mut AuraChanges, make: impl FnOnce() -> ItemAura,
    ) -> &'a mut Self {
        if let Some((_, old)) = slot.take_if(|(previous, _)| *previous != order) {
            for target in old.members {
                changes.leave(source, target, kind);
            }
        }
        &mut slot.get_or_insert_with(|| (order, Self::new(make(), None, None))).1
    }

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

    /// 578320 多个同类场地共用目标表，先判定本帧是否需要建表，此处不推进原计时器。
    pub(crate) fn will_scan(&self, now: i32, interval: i32) -> bool {
        let mut last = self.last_scan;
        scan_due(&mut last, now, interval)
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
        self.scan_field_members(now,interval,point,actors,enemy,Some((source,kind)),changes)
    }

    /// 6A36BE 跳过能力附加。仅需范围成员时仍执行同一套队伍、排除、距离和混乱判定。
    pub(crate) fn scan_field_members(
        &mut self, now:i32, interval:i32, point:AuraActor, actors:impl Iterator<Item=AuraActor>, enemy:bool,
        group:Option<(AuraSource,i32)>, changes:&mut AuraChanges,
    )->bool {
        if let Some(key)=group {changes.live.push(key);}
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
        if let Some((source,kind))=group {
            for id in remaining {
                changes.leave(source, id, kind);
            }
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
    crate::global::motion::GetDistanceObject(from, to, false)
}

/// 原距离向零截断后才比较上限，等价于平方小于下一整数的平方。保留 32 位回绕。
pub fn object_in_range(from: [i32; 3], to: [i32; 3], radius: i32) -> bool {
    let square = crate::global::motion::distance_squared(from, to, false);
    // 负平方的平方根是 NaN，经 C5C294 取低 32 位为 0。因此非负半径也包含该分支。
    radius >= 0 && i64::from(square) < (i64::from(radius) + 1).pow(2)
}

/// 5B5FC0 按能力选择图标，A562F0 的物品分支直接传入帧号。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StatusIconSource<'a> {
    Change(&'a ChangeStatus),
    Frame(i32),
}

impl EquipmentEffects {
    /// 5AAC50 在成功使用后登记复活资格，不提前改变 HP、MP 或扣减复活币。
    pub fn start_holy_blessing(&mut self, now: i32, duration: i32) {
        self.holy_blessing_end = Some(now.wrapping_add(duration));
    }

    /// 42B4F5 和 437F8F 分别在生死通知和等待超时时移除，冷却不受影响。
    pub fn clear_holy_blessing(&mut self) {
        self.holy_blessing_end = None;
    }

    /// 发送复活币请求和显示 60h 使用同一截止时刻，频道的通知 32 决定最终生死。
    pub fn holy_blessing_remaining(&self, now: i32) -> Option<i32> {
        self.holy_blessing_end
            .map(|end| end.wrapping_sub(now))
            .filter(|&ms| ms > 0)
    }

    /// 46D800 和 637870…638580 均给受体登记有期限的 CNChangeStatus。
    /// 普通光环由成员列表控制，未给受体登记期限或分类，不能把光环自身寿命当作受体期限。
    pub fn status_icons(&self, now: i32) -> impl Iterator<Item = (StatusIconSource<'_>, i32)> {
        self.changes
            .iter()
            .chain(&self.fairy_changes)
            .filter_map(move |(change, end)| {
                let remaining = end.wrapping_sub(now);
                (remaining > 0).then_some((StatusIconSource::Change(change), remaining))
            })
            .chain(self.holy_blessing_remaining(now).map(|ms| (StatusIconSource::Frame(0x60), ms)))
    }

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
    /// 5ACBB0 和 5DF790 分别写入异常抗性数组和角色上限，不通过能力编号换算。
    skill_resistances: Vec<(usize, i32)>,
    skill_maxima: Option<(u64, [i32; 2], bool)>,
    /// 580EA0 的队伍强化与职业上限附加同时生效，撤销其中之一时保留另一项。
    power_up: Option<[i32; 10]>,
    /// 4E3730 重建获胜方随机附加时覆盖上一组 5C0570 生成的能力。
    random_buff: Vec<ChangeStatus>,
    /// 场景持有当前难度。攻击与状态栏按现有穿戴取值，HP/MP 上限只在 4E8010 更新。
    dungeon: Option<(dnf_pvf::town::dungeon::Exorcism, u8, f32)>,
    training: [i32; 3],
    baseline: Option<CharacterAttributes>,
    installed: Vec<ChangeStatus>,
    /// 队伍、装备场地等由场景扫描的外部来源。角色重装技能时保留上次生效的外部能力。
    field: Vec<ChangeStatus>,
    timed: Vec<ChangeStatus>,
    items: Vec<(u32, ItemStats, i32)>,
}

impl StatusProjection {
    /// 5C05C0..5C0AB6 从势力表 +A8 取行，按等级选浮点值，经 CNChangeStatus +98 登记。
    pub fn sync_random_buff(
        &mut self,
        player: &mut PlayerCharacter,
        source: Option<(&dnf_pvf::power::PowerRules, dnf_protocol::guild::power::RandomBuff)>,
    ) -> Result<bool> {
        let mut next = Vec::new();
        if let Some((rules, buff)) = source {
            let row = rules.random_buffs.get(usize::from(buff.kind)).context("无效随机增益类型")?;
            let index = buff.grade.checked_sub(1).context("随机增益等级从一开始")?;
            let value = *row.amounts.get(usize::from(index)).context("无效随机增益等级")?;
            let kinds: &[i32] = match row.kind {
                0 => &[stat::COOL_TIME],
                1 => &[stat::STRENGTH, stat::INTELLIGENCE],
                2 => &[stat::PHYSICAL_CRITICAL, stat::MAGICAL_CRITICAL],
                3 => &[stat::ATTACK_SPEED, stat::CAST_SPEED, stat::MOVE_SPEED],
                4 => &[stat::ALL_ELEMENT_ATTACK],
                5 => &[stat::STUCK, stat::STUCK_RESISTANCE],
                6 => &[stat::ALL_ELEMENT_RESISTANCE],
                7 => &[stat::ALL_ACTIVE_STATUS_RESISTANCE],
                _ => anyhow::bail!("未定义随机增益类型"),
            };
            for &kind in kinds {
                // 5C0963 为命中修正单独乘 D46840 的 -0.1f。回避保留原数值。
                let amount = if kind == stat::STUCK { value * -0.1 } else { value };
                next.push(crate::global::status::CreateChangeStatus(kind, row.percent, amount));
            }
        }
        if next == self.random_buff {
            return Ok(false);
        }
        self.random_buff = next;
        self.rebuild(&mut player.runtime.attributes)?;
        player.on_attributes_changed(true, false)?;
        Ok(true)
    }

    /// 4263AE、B02332 共用一份强化。5DF3E0 和 5DF830 按受体控制权保持当前 HP、MP 比例。
    pub fn sync_power_up(
        &mut self,
        player: &mut PlayerCharacter,
        rules: Option<&dnf_pvf::power::PowerRules>,
    ) -> Result<bool> {
        let next = rules.map(|r| -> Result<[i32; 10]> {
            r.values.get("[power up bonus]").and_then(|v| v.get(..10))
                .and_then(|v| v.try_into().ok()).context("缺少强化队伍属性")
        }).transpose()?;
        if next == self.power_up {
            return Ok(false);
        }
        self.power_up = next;
        player.change_maximum_bonus(|a| self.rebuild(a).map(|_| ()))?;
        Ok(true)
    }

    /// 445397、42B89B 各调一次 4E8010。换房不重复按体力补血，换装由 rebase 重新求攻击倍率。
    pub fn enter_dungeon(
        &mut self,
        player: &mut crate::jobs::player::PlayerCharacter,
        entry: &crate::dungeon::DungeonEntry,
    ) -> Result<()> {
        let rule = (!entry.is_arena()).then(|| entry.script().exorcism()).flatten();
        self.set_exorcism(player, rule, entry.difficulty())
    }

    /// 493670 以该难度的非零门槛启用倍率。普通地下城和决斗场直接保留当前数值。
    fn set_exorcism(
        &mut self,
        player: &mut crate::jobs::player::PlayerCharacter,
        rule: Option<dnf_pvf::town::dungeon::Exorcism>,
        difficulty: u8,
    ) -> Result<()> {
        let attributes = &mut player.runtime.attributes;
        let active = rule.filter(|rule| rule.required(difficulty) != 0);
        if self.dungeon.is_none() && active.is_none() {
            return Ok(());
        }
        self.dungeon = active.map(|rule| (rule, difficulty, rule.multiplier(difficulty, attributes.exorcism)));
        self.rebuild(attributes)?;
        player.on_attributes_changed(true, false)?;
        if self.dungeon.is_some() {
            player.apply_stamina(true, true)?;
        }
        Ok(())
    }

    /// 仅取 578FFE 替换后仍在受体身上的药效。5AB558 的保护图标独立于装备、精灵的同名状态。
    pub fn status_icons(&self, now: i32) -> impl Iterator<Item = (StatusIconSource<'_>, i32)> {
        self.items.iter()
            .filter_map(move |(_, stats, end)| {
                let remaining = end.wrapping_sub(now);
                (remaining > 0).then_some((stats, remaining))
            })
            .flat_map(|(stats, remaining)| {
                let special = stats.buff.as_ref()
                    .filter(|(key, _)| key == "unbreakable")
                    .map(|_| (StatusIconSource::Frame(0x5f), remaining));
                stats.changes.iter()
                    .map(move |change| (StatusIconSource::Change(change), remaining))
                    .chain(special)
            })
    }

    /// 练习档位跟随当前角色的属性重算，换装、光环和药效到期都从同一份基础属性重新叠加。
    pub fn sync_training(&mut self, attributes: &mut CharacterAttributes, values: [i32; 3]) -> Result<bool> {
        if self.training == values {
            return Ok(false);
        }
        self.training = values;
        self.rebuild(attributes)
    }

    /// 返回当前实际参与计算的四维、所有属性强化和三速档位。
    pub fn training_bonuses(&self) -> [i32; 3] {
        self.training
    }

    /// 无变化来源时无需保留换装前的属性副本。
    fn empty(&self) -> bool {
        self.power_up.is_none() && self.random_buff.is_empty() && self.skill_resistances.is_empty() && self.skill_maxima.is_none() && self.dungeon.is_none() && self.training == [0; 3] && self.installed.is_empty() && self.field.is_empty() && self.timed.is_empty() && self.items.is_empty()
    }

    /// 47E6A0 普通物品重新计时，578F40 允许叠加的能力按次保留独立期限。
    pub fn use_stats(
        &mut self,
        attributes: &mut CharacterAttributes,
        id: u32,
        stats: &ItemStats,
        now: i32,
    ) -> Result<bool> {
        let end = now.wrapping_add(stats.duration_ms);
        let stackable = stats.changes.iter()
            .any(|c| ItemStats::category_limit(stats.change_category(c.kind)) > 1);
        self.items.retain(|row| row.2.wrapping_sub(now) > 0 && (stackable || row.0 != id));
        self.install_item(id, stats, end);
        self.rebuild(attributes)
    }

    /// 578F40 的替换也发生在重新选角恢复增益时。保留被替换物品的计时记录，避免下帧重新添加。
    fn install_item(&mut self, id: u32, stats: &ItemStats, end: i32) {
        // 578FFE..579054 按类别计数，达到上限才卸下最早的一项，不刷新同组其余计时。
        for change in &stats.changes {
            let category = stats.change_category(change.kind);
            let limit = ItemStats::category_limit(category);
            if limit == 0 {
                continue;
            }
            let mut count = 0;
            for (_, old, _) in self.items.iter_mut().rev() {
                for i in (0..old.changes.len()).rev() {
                    if old.change_category(old.changes[i].kind) == category {
                        count += 1;
                        if count >= limit {
                            old.changes.remove(i);
                        }
                    }
                }
            }
        }
        for (_, old, _) in &mut self.items {
            old.resistances.retain(|(index, _)| {
                !stats.resistances.iter().any(|(other, _)| other == index)
            });
        }
        self.items.retain(|(_, old, _)| old.maintenance[2] || old.buff.is_some()
            || !old.changes.is_empty() || !old.resistances.is_empty());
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
        if let Some((rule, difficulty, maxima)) = self.dungeon {
            // 4E8086、4E80B1 分别写入属性组 3 的 +10、+20。保留装备加数，避免反复乘上次结果。
            a.set_multiplier("[hp max]", maxima)?;
            a.set_multiplier("[mp max]", maxima)?;
            a.exorcism_multiplier = Some(rule.multiplier(difficulty, a.exorcism));
        }
        for &(index, value) in &self.skill_resistances {
            a.add_resistance_row(index, value)?;
        }
        if let Some(values) = self.power_up {
            // 580F38..58109D 的 B2 逐项调用 CNChangeStatus +98，不把首列当作属性。
            let kinds = [stat::STRENGTH, stat::PHYSICAL_DEFENSE, stat::INTELLIGENCE,
                stat::MAGICAL_DEFENSE, stat::ATTACK_SPEED, stat::CAST_SPEED, stat::MOVE_SPEED];
            for (kind, &value) in kinds.into_iter().zip(&values[1..8]) {
                apply_status(a, &crate::global::status::CreateChangeStatus(kind, false, value as f32))?;
            }
        }
        // 581117..581148 的 B3 与 581520 天籁之音使用同一个 5DF790 上限消费者。
        for (_, [hp, mp], reference) in self.skill_maxima.into_iter()
            .chain(self.power_up.map(|v| (0, [v[8], v[9]], false))) {
            if reference {
                a.add_flat_maximum("[hp max]", f64::from(hp))?;
            } else {
                a.add_base("[hp max]", truncate_i32(f64::from(hp as f32) * a.scaling(2)))?;
            }
            a.add_base("[mp max]", mp)?;
        }
        for change in self.random_buff.iter().chain(&self.installed).chain(&self.field).chain(
            self.timed
                .iter()
                .filter(|c| c.kind != stat::PHYSICAL_CRITICAL),
        ) {
            apply_status(a, change)?;
        }
        for (_, stats, _) in &self.items {
            for change in &stats.changes {
                apply_status(a, change)?;
            }
            for &(index, value) in &stats.resistances {
                a.add_base(STATUS_RESISTANCE_TAGS[index], value)?;
            }
        }
        // 5B0470 同一套能力编号。四维、四种属强加固定值，攻击、移动、施放速度加百分比。
        if self.training != [0; 3] {
            let [base, element, speed] = self.training;
            for (kinds, value, percent) in [
                (stat::STRENGTH..=stat::VITALITY, base, false),
                (stat::FIRE_ATTACK..=stat::LIGHT_ATTACK, element, false),
                (stat::ATTACK_SPEED..=stat::CAST_SPEED, speed, true),
            ] {
                if value != 0 {
                    for kind in kinds {
                        apply_status(a, &crate::global::status::CreateChangeStatus(
                            kind,
                            percent,
                            value as f32,
                        ))?;
                    }
                }
            }
        }
        // 29952 的限时登记为“变为”，普通装备、药品和光环的暴击率加法不变。
        if let Some(c)=self.timed.iter().find(|c|c.kind==stat::PHYSICAL_CRITICAL) {
            a.critical_hit[0]=c.value;
        }
        Ok(())
    }

    /// 换装或成长替换基础资料时先重放仍生效的变化，避免临时裸值提前钳制当前 HP、MP。
    pub fn rebase(&mut self, attributes: &mut CharacterAttributes) -> Result<()> {
        if self.empty() {
            return Ok(());
        }
        let mut next = attributes.clone();
        self.apply(&mut next)?;
        self.baseline = Some(std::mem::replace(attributes, next));
        Ok(())
    }

    /// 579DF9 先解除旧附加，5790BE 再启动新附加。每步都用当时的最终上限，保留其他来源。
    pub fn sync_maximum_bonus(&mut self, player: &mut PlayerCharacter) -> Result<bool> {
        let next = player.runtime.common_skills.maximum_bonus();
        if self.skill_maxima == next {
            return Ok(false);
        }
        if self.skill_maxima.take().is_some() {
            player.change_maximum_bonus(|a| self.rebuild(a).map(|_| ()))?;
        }
        if next.is_some() {
            self.skill_maxima = next;
            player.change_maximum_bonus(|a| self.rebuild(a).map(|_| ()))?;
        }
        Ok(true)
    }

    /// 先完成上限附加自己的重算和通知。返回值只表示其余能力是否还要刷新。
    pub fn sync_character(&mut self, player: &mut PlayerCharacter, changes: Vec<ChangeStatus>) -> Result<bool> {
        self.sync_maximum_bonus(player)?;
        let changed = self.installed != changes;
        if changed {
            self.installed = changes;
        }
        self.refresh_character(&mut player.runtime, changed)
    }

    /// 4BFE68 → 4C5C50 把当前角色的附加作用于组 3。穿脱和学习不等待下次场地扫描。
    /// 传入空表表示退出上一场景，未提供新场地时保留现存队友及物件来源。
    pub fn sync_actor_sources(
        &mut self,
        player: &mut PlayerCharacter,
        field: Option<Vec<ChangeStatus>>,
    ) -> Result<bool> {
        self.sync_maximum_bonus(player)?;
        let r = &mut player.runtime;
        let rows = || r.common_skills.actor_changes(&r.appendages);
        let mut changed = !self.installed.iter().eq(rows());
        if changed {
            self.installed.clear();
            self.installed.extend(rows().cloned());
        }
        if let Some(current) = field && self.field != current {
            self.field = current;
            changed = true;
        }
        self.refresh_character(r, changed)
    }

    /// 各类附加都归入同一次投影，避免逐行重算引起中间上限变化。
    fn refresh_character(&mut self, r: &mut CharacterRuntime, changed: bool) -> Result<bool> {
        if !changed && self.skill_resistances == r.common_skills.skill_resistances {
            return Ok(false);
        }
        self.skill_resistances.clone_from(&r.common_skills.skill_resistances);
        self.rebuild(&mut r.attributes)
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
        // 重力装备随库存通知增减无视防御攻击，重建 CNChangeStatus 时不能退回旧重量。
        next.armor_ignore_attack = attributes.armor_ignore_attack;
        next.status_modifiers = attributes.status_modifiers.clone();
        next.element_tolerances = attributes.element_tolerances.clone();
        next.elemental_weak.clone_from(&attributes.elemental_weak);
        self.apply(&mut next)?;
        *attributes = next;
        if self.empty() {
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
        if matches!(c.kind, stat::ATTACK_SPEED..=stat::CAST_SPEED) {
            // 5B0D33、5B0D9B、5B0DF4 先把速度增量写回单精度，46F2F0 再加到现有倍率。
            let increment = c.value * if c.percent { 0.01 } else { 0.001 };
            a.add_multiplier(name, increment, 1.)
        } else if c.percent {
            a.add_multiplier(name, c.value, 0.01)
        } else if matches!(c.kind, stat::HP_MAX | stat::MP_MAX) {
            a.add_flat_maximum(name, f64::from(c.value))
        } else {
            a.add_base(name, n)
        }
    };
    match c.kind {
        stat::STRENGTH => tag(a, "[physical attack]")?,
        stat::INTELLIGENCE => tag(a, "[magical attack]")?,
        stat::SPIRIT => tag(a, "[magical defense]")?,
        stat::VITALITY => tag(a, "[physical defense]")?,
        stat::PHYSICAL_ATTACK => field(&mut a.weapon_attack[0]),
        stat::PHYSICAL_DEFENSE => field(&mut a.equipment_defense[0]),
        // 5B078D、5B0890 只在运算标志非零时经 40FF90 累加整数百分数。
        stat::PHYSICAL_ATTACK_BONUS | stat::MAGICAL_ATTACK_BONUS if c.percent => {
            let v = &mut a.attack_bonus_percent[(c.kind - stat::PHYSICAL_ATTACK_BONUS) as usize];
            *v = v.wrapping_add(n);
        }
        stat::JUMP_POWER => tag(a, "[jump power]")?,
        stat::ATTACK_SPEED => tag(a, "[attack speed]")?,
        stat::MOVE_SPEED => tag(a, "[move speed]")?,
        stat::CAST_SPEED => tag(a, "[cast speed]")?,
        stat::HP_MAX => tag(a, "[hp max]")?,
        stat::HP_REGEN => tag(a, "[hp regen speed]")?,
        stat::PHYSICAL_CRITICAL | stat::MAGICAL_CRITICAL => a.critical_hit[(c.kind - stat::PHYSICAL_CRITICAL) as usize] += c.value,
        stat::FIRE_RESISTANCE..=stat::LIGHT_RESISTANCE => tag(a, ATTRIBUTE_TAGS[(c.kind - stat::FIRE_RESISTANCE + 6) as usize])?,
        stat::ALL_ELEMENT_RESISTANCE => {
            for name in &ATTRIBUTE_TAGS[6..10] {
                tag(a, name)?;
            }
        }
        stat::CANCEL_ELEMENT_RESISTANCE => {
            // 5B0610..5B068D 将四项基值和倍率各自抵消，忽略传入的百分比。
            for name in &ATTRIBUTE_TAGS[6..10] {
                a.set_base(name, 0)?;
                a.set_multiplier(name, 0.)?;
            }
        }
        stat::ALL_ACTIVE_STATUS_RESISTANCE => {
            // 5B0695 和 5C8AAB 共用 92ABC0，索引 12、13 返回 18 并跳过。
            for name in ActiveStatus::ALL.into_iter().filter_map(ActiveStatus::resistance_tag) {
                tag(a, name)?;
            }
        }
        stat::STUCK_RESISTANCE => tag(a, "[stuck resistance]")?,
        stat::BACK_STUCK if !c.percent => a.back_stuck += c.value,
        stat::MP_REGEN => tag(a, "[mp regen speed]")?,
        stat::EXTRA_SPEED_RATE => {
            // 5B10C2 保留 +358 的独立 f32。百分比基于当前原值，不能当成动作攻速。
            let added = if c.percent {
                (f64::from(a.attack_hit_pause_attribute) * f64::from(c.value)
                    * f64::from(0.01_f32)) as f32
            } else {
                c.value
            };
            a.attack_hit_pause_attribute += added;
        }
        stat::HIT_RECOVERY => tag(a, "[hit recovery]")?,
        stat::MAGICAL_ATTACK => field(&mut a.weapon_attack[1]),
        stat::MAGICAL_DEFENSE => field(&mut a.equipment_defense[1]),
        // 5B0A53..5B0A73 同一份数值加到 +338，从显示的 +340 扣除。
        stat::STUCK if !c.percent => {
            a.stuck_on_attack += c.value;
            a.hit_rate -= c.value;
        }
        stat::RIGIDITY => field(&mut a.hit_stun),
        stat::FIRE_ATTACK..=stat::LIGHT_ATTACK => field(&mut a.elemental_damage[(c.kind - stat::FIRE_ATTACK) as usize]),
        // 5B156F..5B15E8 从 +A8 开始对四个属性逐一累加，百分数与平值分开。
        stat::ALL_ELEMENT_ATTACK => {
            for element in &mut a.elemental_damage {
                field(element);
            }
        }
        stat::MP_MAX => tag(a, "[mp max]")?,
        // 5B15F0..5B1650 分别累加浮点百分比和截断后的整点，46F318 写回单精度。
        stat::COOL_TIME => a.cool_time_multiplier += if c.percent { c.value * 0.01 } else { n as f32 },
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
include!("aura_test.rs");
