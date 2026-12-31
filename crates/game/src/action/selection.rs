//! AFAAD7、AFDFE0、AFED70 对同一组对象依次重选、过滤、计数和截取。
use crate::global::attack::GetAttackType;
use super::*;
pub type Identity = [u16; 2];

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum Key {
    Character(Identity),
    Summon(u32),
    /// 地下城战斗表中的双标识与场景召唤序号分属不同空间。
    Monster(Identity),
    Passive(Option<Identity>, u32),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Kind {
    Character(u8),
    Monster(u32),
    Apc,
    Passive(u32),
}
#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    pub key: Key,
    pub network: Option<Identity>,
    pub kind: Kind,
    pub team: Option<i32>,
    pub position: [i32; 3],
    pub right: bool,
    pub level: i32,
    pub hp: Option<i32>,
    pub max: Option<i32>,
    pub mp: Option<i32>,
    pub alive: bool,
    /// 4FB732 查询来源的活动对象，控制者持有混乱状态。
    pub confused: bool,
    pub master: Option<Key>,
    /// AED3DF 仅读取召唤物自己的已有目标。空值保持原朝向。
    pub ai_target: Option<Key>,
    /// 来自 +1A8 当前攻击的类型与元素。缺失 ATK 和已知无属性是两种状态。
    pub attack: Option<DamageSource>,
    /// AFEF51 通过对象的运动控制器读取三个速度分量，无控制器时不伪造静止。
    pub velocity: Option<[f32; 3]>,
}

/// 4FB830 交给 AE5320 的攻击信息只读快照，不转移攻击者的命中历史。
#[derive(Clone, Copy, Debug)]
pub struct DamageSource {
    kind: i32,
    elements: [bool; 4],
}
impl From<&crate::attack::AttackInfo> for DamageSource {
    /// 472480 忽略属性 4，936650 以四项均为空判断无属性。
    fn from(a: &crate::attack::AttackInfo) -> Self {
        Self {
            kind: GetAttackType(a),
            elements: std::array::from_fn(|i| a.isValidElement(i as i32)),
        }
    }
}
#[cfg_attr(test, derive(Debug))]
pub(super) enum DamageCheck {
    Type(i32),
    Element(usize),
    None,
}
impl DamageCheck {
    /// AE55D8..AE574A 对空攻击者跳过条件，有攻击者但取不到 ATK 时不通过。
    fn matches(&self, s: &Subject) -> bool {
        let Some(k) = s.attacker else {
            return true;
        };
        let Some(a) = s.find(k).and_then(|o| o.attack) else {
            return false;
        };
        match *self {
            Self::Type(kind) => a.kind == kind,
            Self::Element(i) => a.elements[i],
            Self::None => !a.elements.into_iter().any(|v| v),
        }
    }
}
impl Candidate {
    /// 7AB3F0 和 4CD6B0 只从怪物或 AI 角色取已有目标。普通 OBJ 不把命中记录当作 AI 目标。
    fn target(&self) -> Option<Key> {
        match self.kind {
            Kind::Monster(_) | Kind::Apc => self.ai_target,
            _ => None,
        }
    }
    /// AI 角色也通过 IRDCharacter 的类型掩码，队伍和席位另行判断。
    fn character(&self) -> bool {
        matches!(self.kind, Kind::Character(_) | Kind::Apc)
    }
    /// 4931C0 只把 0..11 识别为角色队。
    fn character_team(&self) -> bool {
        matches!(self.team, Some(0..=11))
    }
    /// 目标缺少队伍时不推断敌我。
    fn same_team(&self, other: &Self) -> Option<bool> {
        Some(self.team? == other.team?)
    }
}
pub struct Subject<'a> {
    pub frame: i32,
    pub me: Candidate,
    pub objects: &'a [Candidate],
    pub master: Option<Key>,
    pub hit: Option<Key>,
    pub attacker: Option<Key>,
    /// AE5DBB 的删除参数单独保留，不能再参与普通 WHICH 枚举。
    pub removed: Option<&'a Candidate>,
}
impl Subject<'_> {
    /// 用当前帧的自身信息覆盖场景快照，保留其余对象的顺序。
    pub fn find(&self, key: Key) -> Option<&Candidate> {
        if key == self.me.key {
            Some(&self.me)
        } else {
            self.objects
                .iter()
                .find(|o| o.key == key)
                .or_else(|| self.removed.filter(|o| o.key == key))
        }
    }
    /// 43EE30 沿直接父对象查找活动对象。父对象缺失或异常循环时不能把网络控制者当作主人。
    fn active_owner(&self) -> Option<&Candidate> {
        let mut actor = &self.me;
        for _ in 0..=self.objects.len() {
            if !matches!(actor.kind, Kind::Passive(_)) {
                return Some(actor);
            }
            let master = if actor.key == self.me.key {
                self.master
            } else {
                actor.master
            };
            actor = self.find(master?)?;
        }
        None
    }

    /// 4AB0CB、4FB700 与 AFF621 共用活动对象、保留队伍和混乱检查，保留场景次序。
    pub(crate) fn enemies(&self) -> impl Iterator<Item = &Candidate> {
        self.active_targets(false)
    }
    /// 4EA3A1..4EA3E5 在敌对判定前可额外接纳自身及同队活动对象，保留房间顺序。
    pub(crate) fn active_targets(&self, include_allies: bool) -> impl Iterator<Item = &Candidate> {
        let controller = self.active_owner();
        self.objects.iter().filter(move |o| {
            if !o.alive || matches!(o.kind, Kind::Passive(_)) {
                return false;
            }
            if include_allies && (self.me.key == o.key || self.me.same_team(o) == Some(true)) {
                return true;
            }
            if matches!(o.team, Some(200..=204)) {return false;}
            let (Some(attacker_team), Some(target_team)) = (self.me.team, o.team) else {
                return controller
                    .is_some_and(|owner| owner.confused && owner.key != o.key && !o.character());
            };
            crate::combat::relation::EnemyRelationContext {
                target_present: true,
                attribute_source_present: controller.is_some(),
                attribute_source_is_target: controller.is_some_and(|owner| owner.key == o.key),
                attribute_source_confused: controller.is_some_and(|owner| owner.confused),
                target_flags: if o.character() { 0x111 } else { 0 },
                mode: 0,
                attacker_character_present: controller.is_some_and(Candidate::character),
                target_character_present: o.character(),
                mode6_relation_flag: false,
                attacker_team,
                target_team,
            }
            .is_enemy(|_| {})
        })
    }
    /// AFF621 只检查来源，不改变 WHICH 的候选集合。4FC970 比较平面两轴，不检查高度。
    fn nearby_enemy(&self, limits: [i32; 2]) -> bool {
        // 两个操作数均已解析。AFF626 读取第二项后未使用，AFF65E 和 AFF66A 均传下标零。
        let [extent, _] = limits;
        self.enemies().any(|o| {
            (0..2).all(|i| {
                crate::global::math::Abs(self.me.position[i]
                    .wrapping_sub(o.position[i]))
                    <= extent
            })
        })
    }

    /// AFE86C 从指定席位开始环绕查找，首选有效时只选该队员。
    fn party(&self, seat: i32, fallback: i32) -> Vec<&Candidate> {
        if !(0..4).contains(&seat) || fallback == -1 {
            return vec![];
        }
        let at = |i: i32| {
            self.objects
                .iter()
                .find(|o| o.alive && o.kind == Kind::Character((i % 4) as u8))
        };
        if let Some(o) = at(seat) {
            return vec![o];
        }
        if fallback == 0 {
            return vec![];
        }
        (seat + 1..=seat + 4).filter_map(at).collect()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Selector {
    Me,
    Load(i32),
    Master,
    Attacker,
    Hit,
    CharacterHit,
    Destroyed,
    Checked,
    Party(i32, i32),
    Team(bool),
    CharacterTeam,
    MonsterTeam,
    Characters,
    Monsters,
    Apc,
    Passive,
    Target,
}
impl Selector {
    /// WHICH 与 DO BEHAVIOR 是两张不同的选择表。
    pub(super) fn parse(d: &Declaration, which: bool) -> Result<Self> {
        Ok(match d.tag.as_str() {
            "[ME]" => Self::Me,
            "[LOAD TARGET]" => Self::Load(d.integer(0)?),
            "[SUMMON MASTER]" => Self::Master,
            "[LAST ATTACKER]" => Self::Attacker,
            "[LAST ATTACKSUCCESS]" => Self::Hit,
            "[CHARACTER ATTACKSUCCESS]" => Self::CharacterHit,
            "[DESTROY OBJECT]" if which => Self::Destroyed,
            "[CHECKUP OBJECT]" if !which => Self::Checked,
            "[TARGET]" => Self::Target,
            "[PARTY TARGET]" if which => Self::Party(d.integer(0)?, d.integer(1)?),
            "[ALL OUR TEAM]" if which => Self::Team(true),
            "[ALL ENEMY]" if which => Self::Team(false),
            "[ALL CHARACTER TEAM]" if which => Self::CharacterTeam,
            "[ALL MONSTER TEAM]" if which => Self::MonsterTeam,
            "[CHARACTER]" if which => Self::Characters,
            "[MONSTER]" if which => Self::Monsters,
            "[AI CHARACTER]" if which => Self::Apc,
            "[PASSIVE]" if which => Self::Passive,
            _ => bail!("{}: unsupported ACT selector {}", d.line, d.tag),
        })
    }
    /// 只查已存在的对象。缺席的主从、上次命中和受击对象产生空集合。
    fn select<'a>(&self, s: &'a Subject) -> Vec<&'a Candidate> {
        let one = |id: Option<Key>| id.and_then(|k| s.find(k)).into_iter().collect::<Vec<_>>();
        match *self {
            Self::Me => vec![&s.me],
            Self::Destroyed => vec![s.removed.unwrap_or(&s.me)],
            Self::Master => one(s.master),
            Self::Hit => one(s.hit),
            Self::Target => one(s.me.target()),
            Self::CharacterHit => one(s.hit).into_iter().filter(|o| o.character()).collect(),
            Self::Attacker => one(s.attacker),
            Self::Party(i, b) => s.party(i, b),
            _ => s
                .objects
                .iter()
                .filter(|o| o.key != s.me.key)
                .chain(std::iter::once(&s.me))
                .filter(|o| match *self {
                    Self::Team(t) => o.same_team(&s.me) == Some(t),
                    Self::CharacterTeam => o.character_team(),
                    Self::MonsterTeam => o.team == Some(100),
                    Self::Characters => o.character(),
                    Self::Monsters => matches!(o.kind, Kind::Monster(_)),
                    Self::Apc => o.kind == Kind::Apc,
                    Self::Passive => matches!(o.kind, Kind::Passive(_)),
                    _ => false,
                })
                .collect(),
        }
    }
    /// AFDB50 和 AFE990 以当前候选逐个查找 TARGET、SUMMON MASTER 或保存的槽位。
    /// LAST ATTACKER 和两类 ATTACKSUCCESS 直接读取来源 ACT 的记录。
    pub(super) fn destinations(
        &self,
        s: &Subject,
        checked: &[&Candidate],
        state: &State,
    ) -> Vec<Key> {
        if !matches!(
            self,
            Self::Checked | Self::Target | Self::Master | Self::Load(_)
        ) {
            return self.select(s).iter().map(|o| o.key).collect();
        }
        checked
            .iter()
            .filter_map(|o| {
                let key = match self {
                    Self::Checked => return Some(o.key),
                    Self::Target => o.target()?,
                    Self::Master if o.key == s.me.key => s.master?,
                    Self::Master if !matches!(o.kind, Kind::Character(_)) => o.master?,
                    Self::Load(slot) if o.key == s.me.key => *state.saved.get(slot)?,
                    Self::Load(slot) => *state.flags.room.saved.get(&o.key)?.get(slot)?,
                    _ => return None,
                };
                s.find(key).map(|c| c.key)
            })
            .collect()
    }
}
#[cfg_attr(test, derive(Debug))]
pub(super) enum Step {
    Behavior(Selector, Vec<usize>),
    Which(Selector),
    Save(Selector, i32),
    Count(String, i32),
    Filter(Check),
    Nearby([i32; 2]),
    Damage(DamageCheck),
    Trigger(TriggerSlot, bool),
    RequireCandidate,
    Take(usize, String, bool),
}
impl Step {
    /// 保留每个 CHECKED NO 所在位置，包括写在 CHECKUP 内部的计数。
    pub(super) fn parse(
        d: &Declaration,
        fields: &[Declaration],
        i: &mut usize,
        reader: Reader,
    ) -> Result<Self> {
        match d.tag.as_str() {
            "[IS PHYSICAL DAMAGE]" => Ok(Self::Damage(DamageCheck::Type(0))),
            "[IS MAGICAL DAMAGE]" => Ok(Self::Damage(DamageCheck::Type(1))),
            "[IS ABSOLUTE DAMAGE]" => Ok(Self::Damage(DamageCheck::Type(2))),
            "[IS FIRE DAMAGE]" => Ok(Self::Damage(DamageCheck::Element(0))),
            "[IS WATER DAMAGE]" => Ok(Self::Damage(DamageCheck::Element(1))),
            "[IS DARK DAMAGE]" => Ok(Self::Damage(DamageCheck::Element(2))),
            "[IS LIGHT DAMAGE]" => Ok(Self::Damage(DamageCheck::Element(3))),
            "[IS NONE DAMAGE]" => Ok(Self::Damage(DamageCheck::None)),
            "[TRIGGER CHECK]" => {
                let slot = TriggerSlot::parse(d, fields, i)?;
                Ok(Self::Trigger(slot, switch(next(fields, i)?)?))
            }
            "[CHECK DISTANCE]" => {
                ensure!(d.values.len() == 2, "invalid CHECK DISTANCE");
                Ok(Self::Nearby(d.numbers()?))
            }
            "[SAVE TARGET OBJECT]" => {
                // AFBEE7 未指定选择器时写入 6，与 CHECKUP OBJECT 共用首项规则。
                if !d.values.is_empty() {
                    let [slot] = d.numbers()?;
                    return Ok(Self::Save(Selector::Checked, slot));
                }
                let dst = next(fields, i)?;
                let selector = Selector::parse(dst, false)?;
                ensure!(
                    matches!(
                        selector,
                        Selector::Checked
                            | Selector::Target
                            | Selector::Master
                            | Selector::Attacker
                            | Selector::Hit
                            | Selector::CharacterHit
                    ),
                    "unsupported ACT save selector {}",
                    dst.tag
                );
                let [slot] = dst.numbers()?;
                Ok(Self::Save(selector, slot))
            }
            "[WHICH]" => Ok(Self::Which(Selector::parse(next(fields, i)?, true)?)),
            "[CHECKED NO]" => {
                let op = next(fields, i)?;
                Ok(Self::Count(op.tag.clone(), op.integer(0)?))
            }
            "[GET TARGET]" => {
                let field = next(fields, i)?.tag.clone();
                let high = match field.as_str() {
                    // AFB888 未识别排序字段仍提交 22h。B00086 检查非空，B00284 跳过排序和截取。
                    "[LAST ATTACKSUCCESS]" if reader == Reader::Playback => {
                        d.integer(0)?;
                        ensure!(matches!(next(fields, i)?.tag.as_str(), "[LOW]" | "[HIGH]"), "invalid GET TARGET order");
                        return Ok(Self::RequireCandidate);
                    }
                    "[RANDOM]" => false,
                    "[HP]" | "[MP]" | "[LEVEL]" | "[DISTANCE]" => {
                        match next(fields, i)?.tag.as_str() {
                            "[LOW]" => false,
                            "[HIGH]" => true,
                            _ => bail!("invalid GET TARGET order"),
                        }
                    }
                    _ => bail!("unsupported GET TARGET {}", field),
                };
                Ok(Self::Take(d.integer(0)?.try_into()?, field, high))
            }
            _ => Ok(Self::Filter(Check::parse(d, fields, i, reader)?)),
        }
    }
    /// 33 的接收端只检查本条行为之前的选择域。跨帧距离、随机截取和未同步的保存槽不重复求值。
    pub(super) fn accepts(
        steps: &[Self],
        dst: Selector,
        s: &Subject,
        targets: &[Key],
        state: &State,
    ) -> bool {
        let start = steps
            .iter()
            .rposition(|step| matches!(step, Self::Which(_)));
        let mut group = match start.map(|i| &steps[i]) {
            Some(Self::Which(Selector::Load(_))) => {
                // 控制端独有的槽位至多产生一个房间对象，接收端已核对网络身份。
                s.objects.iter().chain(std::iter::once(&s.me)).collect()
            }
            Some(Self::Which(sel)) => sel.select(s),
            _ => vec![&s.me],
        };
        let mut max = if matches!(
            start.map(|i| &steps[i]),
            Some(Self::Which(Selector::Load(_)))
        ) {
            1
        } else {
            group.len()
        };
        for step in &steps[start.unwrap_or(0)..] {
            match step {
                Self::Take(n, ..) => max = max.min(*n),
                Self::Filter(c @ (Check::Index(_) | Check::Team(_) | Check::Type(_))) => {
                    group.retain(|o| c.fixed(o, &s.me));
                }
                _ => {}
            }
        }
        if matches!(dst, Selector::Load(_)) {
            return targets.len() <= max.min(group.len());
        }
        let mut allowed = dst.destinations(s, &group, state);
        if matches!(dst, Selector::Checked | Selector::Target | Selector::Master) {
            targets.len() <= max
                && targets.iter().all(|k| {
                    if let Some(i) = allowed.iter().position(|v| v == k) {
                        allowed.swap_remove(i);
                        true
                    } else {
                        false
                    }
                })
        } else {
            allowed == targets
        }
    }
}
/// 保留同一触发器中每次 WHICH 产生的即时集合，后续重选不改变已执行行为。
pub(super) struct Selection<'a> {
    pub group: Vec<&'a Candidate>,
    pub allow_empty: bool,
}
impl<'a> Selection<'a> {
    /// AE509E 明确通过零计数时允许 ME 继续，不能补造 CHECKUP OBJECT。
    pub fn apply(
        &mut self,
        step: &Step,
        s: &'a Subject,
        rng: &mut SeededRandom,
        state: &mut State,
    ) -> bool {
        let group = &mut self.group;
        match step {
            Step::Behavior(..) => unreachable!(),
            Step::Trigger(slot, enabled) => {
                return slot.filter(*enabled, &state.flags, &state.timers, s.me.key, group);
            }
            Step::Damage(check) => return check.matches(s),
            Step::Nearby(limits) => return s.nearby_enemy(*limits),
            Step::Save(sel, slot) => {
                if let Some(&key) = sel.destinations(s, group, state).first() {
                    state.saved.insert(*slot, key);
                }
            }
            Step::Which(Selector::Load(slot)) => {
                *group = state
                    .saved
                    .get(slot)
                    .and_then(|&k| s.find(k))
                    .into_iter()
                    .collect()
            }
            Step::Which(sel) => *group = sel.select(s),
            Step::Count(op, n) => {
                if !compare(group.len() as i64, op, i64::from(*n)) {
                    return false;
                }
                self.allow_empty = group.is_empty();
            }
            Step::Filter(test) => group.retain(|o| test.test(o, &s.me, state)),
            Step::RequireCandidate => return !group.is_empty(),
            Step::Take(n, field, high) => {
                if field == "[RANDOM]" {
                    for i in 0..(*n).min(group.len()) {
                        let j = i + rng.next_value() as usize % (group.len() - i);
                        group.swap(i, j);
                    }
                } else {
                    let value = |o: &Candidate| match field.as_str() {
                        "[HP]" => o.hp,
                        "[MP]" => o.mp,
                        "[LEVEL]" => Some(o.level),
                        _ => Some(crate::global::motion::GetDistanceObject(s.me.position, o.position, false)),
                    };
                    group.retain(|o| value(o).is_some());
                    group.sort_by_key(|o| {
                        let v = i64::from(value(o).unwrap());
                        if *high { -v } else { v }
                    });
                }
                group.truncate(*n);
            }
        }
        true
    }
}
#[cfg_attr(test, derive(Debug))]
pub(super) enum Check {
    Grabbable(bool),
    Distance(String, i32),
    Z(String, i32),
    Speed(usize, String, i32),
    Hp(String, i32, bool),
    Index(Vec<i32>),
    BackPosition(bool),
    Type(Vec<String>),
    Team(Vec<String>),
}
impl Check {
    /// AFF849 的两个 dynamic_cast 分别是 IRDMonster 和 CNRDPassiveObject。
    fn test(&self, o: &Candidate, me: &Candidate, state:&State) -> bool {
        match self {
            // B00010 先排除没有活动对象接口的目标，再比较 +30C 的布尔结果。
            Self::Grabbable(want)=>state.grabbable.get(&o.key)==Some(want),
            Self::Distance(op, n) => compare(crate::global::motion::GetDistanceObject(me.position, o.position, false), op, *n),
            // AFF154 将速度和整数门槛分别写成单精度，不能先取整。
            Self::Speed(axis, op, n) => {
                o.velocity.is_some_and(|v| compare(v[*axis], op, *n as f32))
            }
            // AFF793 在结果与操作数相等时删除。408680 对同 X 返回零。
            Self::BackPosition(back) => {
                let behind = if me.right {
                    o.position[0] < me.position[0]
                } else {
                    o.position[0] > me.position[0]
                };
                behind != *back
            }
            Self::Z(op, n) => compare(o.position[2], op, *n),
            Self::Hp(op, n, pct) => match (o.hp, o.max) {
                (Some(hp), Some(max)) if *pct => {
                    compare(i64::from(hp) * 100, op, i64::from(max) * i64::from(*n))
                }
                (Some(hp), _) if !*pct => compare(hp, op, *n),
                _ => false,
            },
            _ => self.fixed(o, me),
        }
    }
    /// 无时钟和随机副作用的静态谓词也用于接收端查验。
    fn fixed(&self, o: &Candidate, me: &Candidate) -> bool {
        match self {
            Self::Index(list) => {
                matches!(o.kind,Kind::Passive(i)|Kind::Monster(i) if list.contains(&(i as i32)))
            }
            Self::Type(types) => types.iter().any(|t| match t.as_str() {
                "[CHARACTER]" => o.character(),
                "[MONSTER]" => matches!(o.kind, Kind::Monster(_)),
                "[AI CHARACTER]" => o.kind == Kind::Apc,
                "[PASSIVE OBJECT]" => matches!(o.kind, Kind::Passive(_)),
                _ => false,
            }),
            Self::Team(teams) => teams.iter().any(|t| match t.as_str() {
                "[MY TEAM]" => o.same_team(me) == Some(true),
                "[ENEMY TEAM]" => o.same_team(me) == Some(false),
                "[CHARCTER TEAM]" => o.character_team(),
                "[MONSTER TEAM]" => o.team == Some(100),
                _ => false,
            }),
            _ => false,
        }
    }
    /// 枚举列表保留原版 CHARCTER 拼写，拒绝未识别的条件。
    fn parse(
        d: &Declaration,
        fields: &[Declaration],
        i: &mut usize,
        reader: Reader,
    ) -> Result<Self> {
        Ok(match d.tag.as_str() {
            "[XSPEED]" | "[YSPEED]" | "[ZSPEED]" => {
                let axis = match d.tag.as_str() {
                    "[XSPEED]" => 0,
                    "[YSPEED]" => 1,
                    _ => 2,
                };
                let op = next(fields, i)?;
                ensure!(
                    matches!(
                        op.tag.as_str(),
                        "[=]"
                            | "[>]"
                            | "[<]"
                            | "[>=]"
                            | "[=>]"
                            | "[<=]"
                            | "[=<]"
                            | "[><]"
                            | "[<>]"
                            | "[!=]"
                            | "[=!]"
                    ),
                    "invalid ACT speed comparison"
                );
                let [n] = op.numbers()?;
                Self::Speed(axis, op.tag.clone(), n)
            }
            "[DISTANCE]" | "[ZPOS]" | "[HP]" => {
                let op = next(fields, i)?;
                let n = op.integer(0)?;
                match d.tag.as_str() {
                    "[DISTANCE]" => Self::Distance(op.tag.clone(), n),
                    "[ZPOS]" => Self::Z(op.tag.clone(), n),
                    _ => {
                        let pct = fields.get(*i).is_some_and(|x| x.tag == "[%]");
                        if pct {
                            *i += 1
                        }
                        Self::Hp(op.tag.clone(), n, pct)
                    }
                }
            }
            "[IS GRABABLE]" => Self::Grabbable(d.integer(0)? == 1),
            "[IS BACKPOS]" => Self::BackPosition(true),
            "[IS FRONTPOS]" => Self::BackPosition(false),
            "[IS INDEX]" => {
                let list = (0..d.values.len())
                    .map(|n| d.integer(n))
                    .collect::<Result<_>>()?;
                // AFB2A4 消耗首个非整数作为终止符，严格检查仍报告结束标记误写。
                let end = next(fields, i)?;
                ensure!(
                    reader == Reader::Playback || matches!(end.tag.as_str(), "[/IS INDEX]" | "[/INDEX]"),
                    "{}: missing index end before {}", end.line, end.tag
                );
                Self::Index(list)
            }
            "[IS OBJECT TYPE]" | "[IS TEAM]" => {
                let team = d.tag == "[IS TEAM]";
                let mut list = vec![];
                loop {
                    let tag = &next(fields, i)?.tag;
                    if (team && tag == "[/TEAM]")
                        || tag
                            == if team {
                                "[/IS TEAM]"
                            } else {
                                "[/IS OBJECT TYPE]"
                            }
                    {
                        break;
                    }
                    let member = if team {
                        matches!(
                            tag.as_str(),
                            "[MY TEAM]" | "[ENEMY TEAM]" | "[CHARCTER TEAM]" | "[MONSTER TEAM]"
                        )
                    } else {
                        matches!(
                            tag.as_str(),
                            "[CHARACTER]"
                                | "[AI CHARACTER]"
                                | "[PASSIVE OBJECT]"
                                | "[MONSTER]"
                                | "[TRAP]"
                                | "[BREAKABLE]"
                                | "[ACTIVE OBJECT]"
                                | "[COLLISION OBJECT]"
                        )
                    };
                    // 读取列表时，首个非成员已经被消费。余下的标签继续交给触发器读取。
                    if reader == Reader::Playback && !member {
                        break;
                    }
                    ensure!(member, "unsupported ACT filter {tag}");
                    list.push(tag.clone());
                }
                if team {
                    Self::Team(list)
                } else {
                    Self::Type(list)
                }
            }
            _ => bail!("{}: unsupported ACT check {}", d.line, d.tag),
        })
    }
}
