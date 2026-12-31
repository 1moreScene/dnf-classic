//! 501820、50EAE0 的重选时钟和世界候选消费；与 APC 的 546650 权重表分开。
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetState, IsInCategory};
use crate::global::status::IsValidActiveStatus;
use super::*;
mod revenge;
pub(super) use revenge::Alert;
use crate::action::Key;
use crate::character::active_status::ActiveStatus;
use crate::combat::targeting::{Targeting, TargetingInput, TargetingCandidate, extrema_indices, needs_reselection};
use std::collections::{HashMap, HashSet};

/// 51F090/4FFC00 的活动对象尾插顺序；共享排名只在登记或离场时复制。
#[derive(Default)]
pub(super) struct Registry {
    keys: Vec<Key>,
    ranks: Arc<HashMap<Key, usize>>,
}

impl Registry {
    /// 51CC50 只认可仍登记的完整对象键，不由上帧候选生命值决定对象是否存在。
    pub(super) fn contains(&self,key:Key)->bool {self.ranks.contains_key(&key)}
    /// 已登记对象不挪到末尾；来源域和对象号共同确定一次世界登记。
    pub(super) fn register(&mut self, key: Key) {
        if self.ranks.contains_key(&key) {return;}
        Arc::make_mut(&mut self.ranks).insert(key, self.keys.len());
        self.keys.push(key);
    }

    /// 仅移除实际离场身份，剩余对象保持相对顺序，不能按 UID 重新排序。
    fn retain(&mut self, present: &HashSet<Key>) -> Vec<Key> {
        let removed = self.keys.iter().copied().filter(|key|!present.contains(key)).collect();
        let count = self.keys.len();
        self.keys.retain(|key|present.contains(key));
        if count != self.keys.len() {
            self.ranks = Arc::new(self.keys.iter().enumerate().map(|(i,key)|(*key,i)).collect());
        }
        removed
    }
}

pub(super) struct Parameters {
    term: i32,
    friendship: Option<revenge::Friendship>,
    goblin: Option<revenge::Range>,
    pub(super) warlike: i32,
    pub(super) score: Targeting,
}

impl Parameters {
    /// 559A2E、559ACC 给出一秒和五十的初值；904880…904AEA 保持重复声明的写入顺序。
    pub(super) fn load(doc: &Doc, info: &MapMonster) -> Result<Self> {
        let mut result = Self {
            term: 1000,
            friendship: revenge::Friendship::load(doc, info)?,
            goblin: revenge::Range::goblin(doc,info)?,
            warlike: 50,
            score: Targeting::default(),
        };
        // 7FD170 将目标评分的十八个状态槽全部打开。
        if info.monster_index == 50007 {result.score.statuses.fill(true);}
        for row in &doc.0 {
            match row.tag.as_str() {
                "[targeting time term]" => result.term = row.integer(0)?,
                "[warlike]" => result.warlike = row.integer(0)?,
                "[targeting high level]" if row.integer(0)? != 0 => result.score.extrema[0] = 2,
                "[targeting low level]" if row.integer(0)? != 0 => result.score.extrema[0] = 1,
                "[targeting high HP]" if row.integer(0)? != 0 => result.score.extrema[1] = 2,
                "[targeting low HP]" if row.integer(0)? != 0 => result.score.extrema[1] = 1,
                "[targeting low physical attack]" => result.score.primary[0] = i32::from(row.integer(0)? != 0),
                "[targeting low physical defense]" => result.score.primary[1] = i32::from(row.integer(0)? != 0),
                "[targeting low magical attack]" => result.score.primary[2] = i32::from(row.integer(0)? != 0),
                "[targeting low magical defense]" => result.score.primary[3] = i32::from(row.integer(0)? != 0),
                // 904ABD 写模板 +710，5116E9…5117AE 未将其复制到评分用的 +258E。
                _ => {}
            }
        }
        // CNHunter 的 +6EC 在 5116E9 复制模板后补写选敌参数，+6B4 仍跳到 50EAE0。
        if get_up::hunter(info.monster_index) {
            if native_rtti::alex(info.monster_index) {
                result.score.elements[2] = true; // 81DE7A，+2578
            } else if get_up::hunter_master(info.monster_index) {
                result.score.primary[0] = 2; // 81DD43，+25A0
            } else {
                result.score.primary[1] = 1; // 81DFAA、81E13D，+25A4
            }
        }
        Ok(result)
    }
}

#[derive(Clone, Copy)]
enum Target<'a> {
    Actor(&'a PlayerCharacter, u16),
    Monster(&'a Monster),
}

impl Target<'_> {
    /// 50C3F0 的敌方分支。半径 -1 经 +46C 检查视野，指定半径则用对象距离。
    fn enemy_in_range(self, source: &Monster, flags: u32, radius: Option<i32>, confused: bool) -> bool {
        let (team, kind, hidden) = match self {
            Self::Actor(p, team) => (team, 0x111, p.effects.camouflaged),
            Self::Monster(m) if m.active() => (m.team(), MONSTER, m.camouflaged()),
            Self::Monster(_) => return false,
        };
        kind & flags == flags && !hidden && self.alive() && !(200..=204).contains(&team)
            && source.reaction.runtime.enemy_relation(source.team(),team,
                crate::combat::relation::EnemyRelationContext::dungeon(
                    source.team().into(), team.into(), confused, false, kind))
            && radius.map_or_else(|| source.sees(self.position()),
                |r| crate::global::motion::GetDistanceObject(source.position(), self.position(), false) <= r)
    }

    /// 501F15、7AB2DF 的 +46C 同时用于复查旧目标与筛选新目标。敌方伪装立即失去可见性。
    fn visible_to(self, source: &Monster) -> bool {
        let (team, hidden) = match self {
            Self::Actor(p, team) => (team, p.effects.camouflaged),
            Self::Monster(m) => (m.team(), m.camouflaged()),
        };
        (!hidden || team == source.team()) && source.sees(self.position())
    }

    /// 来源的混乱、目标隐藏和真实 CNAIMonster 派生排除各自提供给公共 50EAE0 消费者。
    fn selection(self, source: &Monster) -> TargetingCandidate {
        let (team, flags, hidden, out_of_targetting) = match self {
            Self::Actor(p, team) => (team, 0x111, p.effects.camouflaged, false),
            Self::Monster(m) => (m.team(), MONSTER, m.camouflaged(), m.data.out_of_targetting
                && crate::passive_object::native_rtti::ai_monster(m.info.monster_index.into())),
        };
        TargetingCandidate {
            active: true,
            enemy: source.attacks_team(team,flags),
            hidden, visible: self.visible_to(source), out_of_targetting,
            excluded: !self.alive(), score: 0,
        }
    }
    /// 候选保存活动实例的完整域和双标识，不把 APC 当成控制角色。
    fn key(self) -> Option<Key> {
        match self {
            Self::Actor(p, _) => p.runtime.network_identity.map(Key::Character),
            Self::Monster(m) => Some(Key::Monster(m.identity())),
        }
    }
    /// 距离与视野读取当前物理坐标，不借用动作场景的上一帧快照。
    fn position(self) -> [i32; 3] {
        match self { Self::Actor(p, _) => p.runtime.position(), Self::Monster(m) => m.position() }
    }
    /// 死亡对象仍可登记在世界表；候选生命过滤与旧目标是否离场分别处理。
    fn alive(self) -> bool {
        match self { Self::Actor(p, _) => !p.runtime.hp.dead, Self::Monster(m) => m.hp > 0 }
    }
    /// 极值生产者读取等级和当前生命，不用生命比例替代。
    fn level_hp(self) -> [i32; 2] {
        match self {
            Self::Actor(p, _) => [p.runtime.level.into(), p.runtime.hp.value],
            Self::Monster(m) => [m.info.monster_level.into(), m.hp],
        }
    }
    /// 502080 使用力量、体力、智力、精神；不追加装备攻击或面板防御。
    fn primary(self) -> Result<[i32; 4]> {
        match self {
            Self::Actor(p, _) => {
                let [s, i, v, m] = p.runtime.attributes.primary_stats()?;
                Ok([s, v, i, m])
            }
            Self::Monster(m) => {
                let a = m.attack_values();
                let d = m.defense_values();
                Ok([a.strength, d.vitality, a.intelligence, d.spirit].map(|v| (v as i32).max(-1500)))
            }
        }
    }
    /// +240 的动作速度 getter 有一下界，角色和怪物复用各自的实际属性所有者。
    fn speed(self) -> Result<i32> {
        Ok(match self {
            Self::Actor(p, _) => p.runtime.attributes.action_speed("[attack speed]")?,
            Self::Monster(m) => m.modified("[attack speed]", m.data.attack_speed).max(1),
        })
    }
    /// 5027DA 使用当前元素耐性整数值；攻击者的元素强化不参与选敌。
    fn elements(self) -> Result<[i32; 4]> {
        match self {
            Self::Actor(p, _) => {
                let a = &p.runtime.attributes;
                Ok([a.integer("[fire resistance]")?, a.integer("[water resistance]")?,
                    a.integer("[dark resistance]")?, a.integer("[light resistance]")?])
            }
            Self::Monster(m) => Ok(m.defense_values().elemental_resistance),
        }
    }
    /// 状态编号与异常槽沿用公共原表，不把 Down 枚举名称当成原状态四。
    fn state_status(self) -> (i32, u32) {
        let state = match self {
            Self::Actor(p, _) => GetState(&p.runtime.action).native_code(),
            Self::Monster(m) => m.state_packet().state.into(),
        };
        let mut statuses = 0;
        for (index, kind) in ActiveStatus::ALL.into_iter().enumerate() {
            let has = match self {
                Self::Actor(p, _) => IsValidActiveStatus(&p.runtime, kind),
                Self::Monster(m) => m.statuses.as_ref().is_some_and(|s| s.has(kind)),
            };
            if has {
                statuses |= 1 << index;
            }
        }
        (state, statuses)
    }
}

impl Monster {
    /// 504B4F 与 50B6DC 都以 +1D0 的 0 至 11 队区分入场选敌和首次攻击检查。
    pub(super) fn in_player_team(&self) -> bool {
        self.team() <= 11
    }

    /// 504B43…504B7A 在世界登记时按 +1D0 设置首次选敌时钟。后续换队或换主不重置。
    pub(super) fn set_initial_team(&mut self, team: u16) {
        self.team = team;
        self.control.target_time = if self.in_player_team() { -1000 } else { 0 };
    }

    /// 4953C1…49545B 经 7AE9C0 修改 +2558 与 +25B0。重复装入始终以模板为准。
    pub(super) fn apply_map_party(&mut self, extra: i32) {
        self.sight = self.data.sight.map(|sight| sight.wrapping_add(50 * extra));
        self.warlike = self.data.targeting.warlike.wrapping_add(7 * extra);
    }

    /// 500E20 总是更新时间并运行 +670；只有控制端的 50EAE0 变化分支另调用 500840。
    pub(super) fn assign_ai_target(&mut self, target: Option<Key>, now: i32, notify: bool) {
        let changed = self.control.target != target;
        self.control.target = target;
        self.control.target_time = now.wrapping_sub(self.created);
        self.refresh_target_regeneration();
        if notify && changed && let Some(Key::Character(target) | Key::Monster(target)) = target {
            let identity = self.identity();
            self.sync.targets.push(dnf_protocol::peer::MonsterTargetPacket {identity, target});
        }
    }


    /// 501600 维护活动归属和最后有效角色两项，零来源只清前者，不覆盖原击杀角色。
    pub(super) fn record_active_attacker(&mut self, source: Option<[u16; 2]>) {
        self.control.recent_attacker = source.map(|id| if id[0] == 0x111 {Key::Character(id)} else {Key::Monster(id)});
        if let Some([0x111, actor]) = source { self.control.attacker = Some(actor); }
    }

    /// +2430 按完整身份读取现时坐标，目标已离场时跳过本次攻击。
    pub(super) fn live_target(&self, player: &PlayerCharacter, party: &PartyFrame<'_>, apcs: &[Apc]) -> Option<([u16; 2], [i32; 3])> {
        match self.control.target? {
            Key::Character(id) => std::iter::once(player).chain(party.others.iter().copied())
                .chain(apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| &a.player))
                .find(|p| !p.runtime.hp.dead && p.runtime.network_identity == Some(id))
                .map(|p| (id, p.runtime.position())),
            Key::Monster(id) => party.before.iter().chain(party.after)
                .find(|m| m.identity() == id && m.active() && !m.acknowledged && m.hp > 0)
                .map(|m| (id, m.position())),
            _ => None,
        }
    }

    /// 111h 的查询只遍历角色与 APC，保留各自队伍，避免每个发言者都扫描全房怪物。
    fn active_characters<'a>(player:&'a PlayerCharacter, party:&'a PartyFrame<'_>, apcs:&'a [Apc]) -> impl Iterator<Item=Target<'a>> + Clone {
        std::iter::once(Target::Actor(player, player.runtime.combat_team()))
            .chain(party.others.iter().map(|p| Target::Actor(p, p.runtime.combat_team())))
            .chain(apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| Target::Actor(&a.player, a.team)))
    }

    /// 共用世界候选表，保留 APC 队和角色域。
    fn active_targets<'a>(player:&'a PlayerCharacter, party:&'a PartyFrame<'_>, apcs:&'a [Apc]) -> impl Iterator<Item=Target<'a>> + Clone {
        Self::active_characters(player, party, apcs)
            .chain(party.before.iter().chain(party.after).filter(|m| !m.acknowledged).map(Target::Monster))
    }

    /// 837D30 → 8386F0 只读取有效目标的出血槽，空指针不取消之前的反应。
    pub(super) fn target_bleeding(&self, player: &PlayerCharacter, party: &PartyFrame<'_>, apcs: &[Apc]) -> Option<bool> {
        let key = self.control.target?;
        Self::active_targets(player, party, apcs)
            .find(|t| t.key() == Some(key))
            .map(|t| match t {
                Target::Actor(p, _) => IsValidActiveStatus(&p.runtime, ActiveStatus::Bleeding),
                Target::Monster(m) => m
                    .statuses
                    .as_ref()
                    .is_some_and(|s| s.has(ActiveStatus::Bleeding)),
            })
    }

    /// 50C3F0 的敌方计数。指定半径时跳过 +46C 的视野门，仍检查 4FB700、4F8DF0、伪装和死亡。
    pub(super) fn has_nearby_enemies(
        &self, player: &PlayerCharacter, party: &PartyFrame<'_>, apcs: &[Apc],
        flags: u32, radius: Option<i32>, required: usize,
    ) -> bool {
        let confused = self.confused();
        let eligible = |t: &Target<'_>| t.enemy_in_range(self, flags, radius, confused);
        if MONSTER & flags == flags {
            Self::active_targets(player, party, apcs).filter(eligible).take(required).count() == required
        } else {
            Self::active_characters(player, party, apcs).filter(eligible).take(required).count() == required
        }
    }

    /// 820498、820C8E 使用 50C3F0(11h,0,vector,-1)，按登记顺序保留活动对象身份和坐标。
    pub(super) fn visible_active_enemies(
        &self, player: &PlayerCharacter, party: &PartyFrame<'_>, apcs: &[Apc],
    ) -> Vec<([u16; 2], [i32; 3])> {
        self.visible_enemies_by_flags(player, party, apcs, 0x11)
    }

    /// 869A78 与 820C8E 分别用 111h、11h 调用 50C3F0。仅改类型掩码，保留同一视野和登记顺序。
    pub(super) fn visible_enemies_by_flags(
        &self, player: &PlayerCharacter, party: &PartyFrame<'_>, apcs: &[Apc], flags:u32,
    ) -> Vec<([u16; 2], [i32; 3])> {
        self.ordered_enemies(Self::active_targets(player,party,apcs),flags,None)
    }

    /// 83BC62 的半径由调用者指定。与 50C3F0 的视野分支保持相同的活动表过滤和登记顺序。
    fn ordered_enemies<'a>(&self, actors:impl Iterator<Item=Target<'a>>, flags:u32, radius:Option<i32>)
        -> Vec<([u16;2],[i32;3])>
    {
        let confused = self.confused();
        let mut targets: Vec<_> = actors
            .filter(|t| t.enemy_in_range(self, flags, radius, confused))
            .filter_map(|t| Some((t.key()?, t.position())))
            .collect();
        targets.sort_by_key(|(key, _)| self.target_order.get(key).copied().unwrap_or(usize::MAX));
        targets.into_iter().filter_map(|(key, position)| match key {
            Key::Character(id) | Key::Monster(id) => Some((id, position)),
            _ => None,
        }).collect()
    }

    /// 7FD480 只遍历仍在世界、可见的敌方活动对象，按原登记顺序抽取。
    pub(super) fn status_targets(&self, player:&PlayerCharacter, party:&PartyFrame<'_>, apcs:&[Apc]) -> Vec<([i32;3],u32)> {
        let mut targets = Self::active_targets(player, party, apcs)
            .filter(|t|t.selection(self).participates())
            .filter_map(|t| {
                let mask=t.state_status().1;
                (mask!=0).then_some((t.key(),t.position(),mask))
            }).collect::<Vec<_>>();
        targets.sort_by_key(|(key,_,_)|key.and_then(|k|self.target_order.get(&k).copied()).unwrap_or(usize::MAX));
        targets.into_iter().map(|(_,p,m)|(p,m)).collect()
    }

    /// 682B40、682C58 用工厂的两种半径和 +240 当前 HP。追踪已选身份时不排序、不消耗随机数。
    pub(super) fn sparrow_target(&self,player:&mut PlayerCharacter,party:&PartyFrame<'_>,apcs:&[Apc],
        existing:Option<i32>,factory:[i32;3],radius:i32,weight:i32)->Option<(i32,[i32;3],i32)> {
        let mut choices=Vec::new();
        for candidate in Self::active_targets(player,party,apcs) {
            let Some(key @ (Key::Character(id)|Key::Monster(id)))=candidate.key() else{continue};
            let packed=crate::passive_object::mechanic_gseries::packed(id);
            if existing.is_some_and(|v|v!=packed){continue;}
            if !candidate.enemy_in_range(self,0x11,Some(i32::MAX),self.confused())
                || crate::global::motion::GetDistanceObject(factory,candidate.position(), false)>radius {continue;}
            let height=match candidate{
                Target::Actor(a,_)=>a.runtime.height,
                Target::Monster(m) if m.info.monster_index!=60025 && m.object_candidate().is_some()=>m.hit_height(),
                _=>continue,
            };
            let info=(packed,candidate.position(),height);
            if existing.is_some(){return Some(info);}
            choices.push((candidate.level_hp()[1],self.target_order.get(&key).copied(),info));
        }
        if choices.is_empty(){return None;}
        // 同 HP 的新候选插到旧候选之前，682CE0 以 SD 首项到 100 线性插值并累加。
        choices.sort_unstable_by_key(|&(hp, rank, _)| std::cmp::Reverse((hp, rank)));
        let n = choices.len() as i32;
        let mut total = 0;
        for (i, row) in choices.iter_mut().enumerate() {
            total += GetUniformVelocity(weight as f32, 100., i as i32, n - 1);
            row.0 = total;
        }
        if total<=0{return None;}
        let pick=(player.runtime.damage.random_value()%total as u32) as i32;
        choices.into_iter().find(|r|r.0>pick).map(|v|v.2)
    }

    /// 50EAE0 在控制端保留对象表顺序，极值同值取后项，分数同值取首项。
    pub(super) fn update_targeting(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.hp <= 0 || self.acknowledged || self.data.doll.is_some() || nonblocking_monster(self.info.monster_index) { return Ok(()); }
        if self.air_healer() || self.info.monster_index==60025 || self.tracking_prey(party,now)? {return Ok(());}
        let actors = Self::active_targets(player, party, apcs);
        if let Some(key)=self.golem.as_ref().and_then(|g|g.focus) {
            if actors.clone().any(|t|t.key()==Some(key) && t.alive()) {
                if party.controller && self.control.target!=Some(key){self.assign_ai_target(Some(key),now,true);}
                return Ok(());
            }
            self.clear_platany_focus(now)?;
        }
        if !party.controller {return Ok(())}
        // 5D9A20 的标记半径由附加对象检查。仍需从本次活动表重查身份、阵营和伪装。
        if let Some(key) = self.summoner_mark(now)
            && actors.clone().any(|t| t.key()==Some(key) && t.enemy_in_range(self,0,Some(i32::MAX),self.confused())) {
            if self.control.target!=Some(key) {self.assign_ai_target(Some(key),now,true);}
            return Ok(());
        }
        // 未到重选时只需查找两个已有身份。按登记顺序排序仅影响实际评分和同值取舍。
        let old = self.control.target.and_then(|key| actors.clone().find(|t| t.key() == Some(key)));
        self.control.recent_attacker = self.control.recent_attacker.filter(|key| actors.clone().any(|t|t.key() == Some(*key)));
        if !needs_reselection(self.control.target.is_some(), old.is_some(), old.is_none_or(|t| t.visible_to(self)),
            now.wrapping_sub(self.created), self.control.target_time, self.data.targeting.term) {
            return Ok(());
        }
        let mut actors = actors.collect::<Vec<_>>();
        actors.sort_by_cached_key(|t|t.key().and_then(|key|self.target_order.get(&key).copied()).unwrap_or(usize::MAX));
        let current = self.control.target.and_then(|key| actors.iter().position(|t| t.key() == Some(key)));
        // 50EAE0 读取 +2568，MOB 好战性写到 +25B0，只影响寻路。
        let allowed = !IsInCategory(&self.display().categories, 25);
        let mut candidates = actors.iter().map(|t|t.selection(self)).collect::<Vec<_>>();
        if !allowed {return Ok(());}
        if matches!(self.native_ai_mode.mode, 9..=11) && old.is_some_and(|t| t.visible_to(self)) {
            let selected = crate::global::object::FindEnemyTarget(self.native_ai_mode.mode, allowed, current, &candidates);
            if selected.assigned {self.assign_ai_target(selected.index.and_then(|i|actors[i].key()), now, selected.changed);}
            return Ok(());
        }
        let focus = self.command_focus(now);
        let allies = party.before.iter().chain(party.after).filter(|m| !m.acknowledged && m.team() == self.team() && self.sees(m.position())).collect::<Vec<_>>();
        let indices = candidates.iter().enumerate().filter_map(|(i,c)|c.participates().then_some(i)).collect::<Vec<_>>();
        let values = indices.iter().map(|&i| {
            let t = actors[i];
            let [level, hp] = t.level_hp();
            [level, hp, allies.iter().filter(|m| m.control.target.is_some() && m.control.target == t.key()).count() as i32]
        }).collect::<Vec<_>>();
        let extrema = extrema_indices(&values).map(|pair|pair.map(|i|i.map(|i|indices[i])));
        let source = Target::Monster(self);
        let primary = source.primary()?;
        let speed = source.speed()?;
        let from = self.position();
        for (index, target) in actors.iter().copied().enumerate() {
            if !candidates[index].participates() || candidates[index].out_of_targetting {continue;}
            let to = target.position();
            let (state, statuses) = target.state_status();
            let key = target.key();
            let damage_from_target = key.map_or(0, |key| match key {Key::Character(id) | Key::Monster(id) =>
                self.damage_contribution(id), _=>0});
            let input = TargetingInput {
                distance: crate::global::motion::GetDistanceObject(from, to, false), sight: self.current_sight().unwrap_or(0), source_x: from[0],
                target_x: to[0], right: self.right, y_distance: crate::global::math::Abs(from[1].wrapping_sub(to[1])),
                last_attacker: key.is_some() && self.control.recent_attacker == key,
                damage_from_target, extrema: std::array::from_fn(|i| extrema[i/2][i%2] == Some(index)),
                primary, target_primary: target.primary()?, speed, target_speed: target.speed()?,
                elements: target.elements()?, state, statuses,
                // 502804 → 579A00 在受体自己的容器内检查挂接时的可驱散位。
                has_appendage: self.targeting.appendage && match target {
                    Target::Actor(p, _) => p.runtime.common_skills.has_dispellable(),
                    Target::Monster(m) => m.has_dispellable(),
                },
            };
            candidates[index].score = self.targeting.score(&input);
        }
        let mut selected = crate::global::object::FindEnemyTarget(self.native_ai_mode.mode, allowed, current, &candidates);
        if let Some(focus) = focus && let Some(index) = actors.iter().enumerate().find_map(|(i,t)| {
            let same = matches!(t.key(), Some(Key::Character(id) | Key::Monster(id)) if id == focus);
            (same && candidates[i].participates() && !candidates[i].excluded && !candidates[i].out_of_targetting).then_some(i)
        }) {selected.index=Some(index); selected.changed=current!=Some(index);}
        if selected.assigned {self.assign_ai_target(selected.index.and_then(|i|actors[i].key()), now, selected.changed);}
        Ok(())
    }
}

impl Battle {
    /// 83BBB0 发生在进入 5 或 13 时。包括本帧后续攻击造成的死亡，优先级早于本体 17h。
    pub(super) fn luis_departures(&mut self, player:&mut PlayerCharacter, others:&[&PlayerCharacter], seat:u8, now:i32)->Result<()> {
        for i in 0..self.monsters.len() {
            let m=&self.monsters[i];
            if m.info.monster_index!=902 || m.acknowledged || m.master()!=Some(self.roster.local)
                || m.native.departure_markers!=0 {continue}
            let Some(limit)=m.luis_departure_limit() else {continue};
            let actors=std::iter::once(&*player).chain(others.iter().copied())
                .map(|p|Target::Actor(p,p.runtime.combat_team()))
                .chain(self.apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a|Target::Actor(&a.player,a.team)))
                .chain(self.monsters.iter().filter(|m| !m.acknowledged).map(Target::Monster));
            let targets=m.ordered_enemies(actors,0x11,Some(300));
            let m=&mut self.monsters[i];
            // +3012 在空场也会关闭，后来的目标不能补领本次陨石。
            m.native.departure_markers=limit;
            for (_,[x,y,_]) in targets.into_iter().take(limit) {
                let id=[dnf_protocol::peer::passive_network(seat),summon::allocate(player,&Default::default())?];
                let message=m.install_meteor_warning(id,[x,y],m.position()[0]<x,m.right,now,None)?
                    .context("missing Luis meteor marker")?;
                m.objects.published.insert(id);
                self.summons.shots.insert(id);
                player.objects.summon_ids.insert(id[1]);
                if !others.is_empty() {self.summons.created.push(message);}
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 5504B0 在地图对象登记后按席位表迁入角色，后续 16h 创建在这些角色之后尾插。
    pub(super) fn register_party_targets(&mut self) {
        for actor in self.roster.members.into_iter().flatten() {
            self.target_registry.register(Key::Character([0x111, actor]));
        }
    }

    /// 场景快照共用同一份真实登记排名；兼顾外部夹具替换公开对象列表的情况。
    pub(super) fn refresh_target_order(&mut self) {
        let keys = self.monsters.iter().filter(|m|!m.acknowledged).map(|m|Key::Monster(m.identity()))
            .chain(self.apcs.iter().filter(|a|!a.acknowledged).map(|a|Key::Character(a.identity())))
            .chain(self.roster.members.iter().flatten().map(|id|Key::Character([0x111,*id])))
            .collect::<Vec<_>>();
        let present = keys.iter().copied().collect::<HashSet<_>>();
        let removed = self.target_registry.retain(&present);
        for key in keys {self.target_registry.register(key);}
        for &key in &removed {
            let candidate = self.monsters.iter().find(|m| Key::Monster(m.identity()) == key).map(Monster::instance_candidate);
            for m in &mut self.monsters {
                if m.acknowledged || !m.data.proc_action.as_ref().is_some_and(|d| d.program.observes_removal()) { continue; }
                let me = m.instance_candidate();
                if let Some(exec) = &mut m.proc_action {
                    exec.unregister(key, me, candidate, m.last.unwrap_or(m.created));
                }
            }
        }
        for m in &mut self.monsters {
            for key in &removed {
                if let Key::Character(id) | Key::Monster(id) = *key {m.forget_damage_source(id);}
            }
            // 505D10 的移除通知直接清引用，不调用 +654，不更改目标时钟或发布 20h。
            m.control.target = m.control.target.filter(|key|present.contains(key));
            m.control.recent_attacker = m.control.recent_attacker.filter(|key|present.contains(key));
            m.target_order = self.target_registry.ranks.clone();
        }
    }

    /// 4AAF80 等世界消费者与选敌共享 +90 的顺序，不使用渲染 Y 顺序。
    pub(super) fn sort_native_targets(&self, targets: &mut [crate::passive_object::NativeTarget]) {
        targets.sort_by_key(|t|self.target_registry.ranks.get(&t.candidate.key).copied().unwrap_or(usize::MAX));
    }

    /// 943037 仅对来源执行 IRDMonster 转换；目标查不到时照样以空指针调用 +654，接收端不重发。
    pub fn receive_monster_target(
        &mut self,
        sender: u16,
        packet: dnf_protocol::peer::MonsterTargetPacket,
        characters: &[&PlayerCharacter],
        now: i32,
    ) -> bool {
        if sender == self.roster.local || !self.roster.members.contains(&Some(sender)) {return false;}
        let target = if characters.iter().any(|p| p.runtime.network_identity == Some(packet.target))
            || self.apcs.iter().any(|a| !a.acknowledged && a.identity() == packet.target) {
            Some(Key::Character(packet.target))
        } else if self.monsters.iter().any(|m| !m.acknowledged && m.identity() == packet.target) {
            Some(Key::Monster(packet.target))
        } else {None};
        let Some(monster) = self.monsters.iter_mut().find(|m| m.identity() == packet.identity
            && !m.acknowledged && m.master() == Some(sender)) else {return false;};
        monster.assign_ai_target(target, now, false);
        true
    }
}
