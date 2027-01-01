//! 51E202 → 51CF90。条件随怪物实例保留，时钟由本房对象管理器共用。
use dnf_pvf::equipment::change_status as stat;
use super::*;
use crate::character::active_status::ActiveStatus;
use dnf_protocol::{nudp::PeerMessage, peer::MonsterAICondition};

mod callbacks;

/// 500DD0 的两个虚调用都可以只改变部分选敌参数，攻击表按未压缩的 MOB 槽寻址。
#[derive(Clone, Copy)]
enum Change {
    Clear,
    Speed(bool),
    Warlike(i32),
    HalveLotus,
    DoubleLotus,
    Appendage(bool),
    Extreme(usize, i32),
    Primary(usize, i32),
    Status(ActiveStatus, bool),
    Element(usize, bool),
    Enable(usize, bool),
    Add(usize, f32),
    Multiply(usize, f32),
    Divide(usize, f32),
}

impl Monster {
    /// 84C225 和 84C2D9 成对修改原始技能槽零的概率。
    pub(super) fn kinol_rate(&mut self, entering: bool) {
        self.change_condition(&[if entering { Change::Multiply(0, 1.5) } else { Change::Divide(0, 1.5) }]);
        self.native_ai_mode.kinol_charge = entering;
    }

    /// +261C、+2620 构造时均为 -1。首个条件通知以前不提前进入任一分支。
    pub fn ai_condition(&self) -> Option<[u8; 2]> {
        self.condition
    }

    /// 832E5E 的牺牲要求第一项已经切到零。
    pub(super) fn low_health_condition(&self) -> bool {
        matches!(self.condition, Some([0, _]))
    }

    /// 50C3F0 先筛除自身、异队和死亡对象。501ED0 用对象距离和视野的 1.4 倍。
    pub(super) fn sees_ally(&self, other: &Monster) -> bool {
        if crate::global::object::isSameObject(self, other) || self.team() != other.team() {
            return false;
        }
        let sight = self.sight.unwrap_or(0);
        if sight == 0 {
            return true;
        }
        let distance = crate::global::motion::GetDistanceObject(self.position(), other.position(), false);
        if let Some(n) = &self.data.native {
            if n.keep_distance > 0 && f64::from(distance) <= f64::from(n.keep_distance) * 1.4 {
                return true;
            }
        } else if self.data.action.is_some() {
            // 7AB32B 在没有保持距离的情况下先按朝向过滤。
            let x = self.position()[0];
            let dx = other.position()[0] - x;
            if (self.right && dx < 0) || (!self.right && dx > 0) {
                return false;
            }
        }
        distance <= crate::numeric::truncate_i32(f64::from(sight) * 1.4)
    }

    /// 50ED70 只区分半血两侧。第二项将同队数与当前席位人数比较，多于时无需继续遍历。
    fn calculate_condition(&self, members: usize, living: &[&Monster]) -> [u8; 2] {
        let hp = if self.hp <= self.max_hp() / 2 { 0 } else { 2 };
        let nearby = living
            .iter()
            .filter(|m| self.sees_ally(m))
            .take(members + 1)
            .count();
        let allies = match nearby.cmp(&members) {
            std::cmp::Ordering::Less => 0,
            std::cmp::Ordering::Equal => 1,
            std::cmp::Ordering::Greater => 2,
        };
        [hp, allies]
    }

    /// 50B7C3 和派生类共用 +2610。按原槽定位，不能以压缩后的动作下标查表。
    pub(super) fn set_attack_enabled(&mut self, slot: usize, enabled: bool) {
        if let Some(i) = self.data.attack_slot(slot) {
            self.attack_timers[i].set_enabled(enabled);
        }
    }

    /// 870A13 查的是当前启用位。只观察该位，不在读取时推进或重置冷却。
    pub(super) fn attack_enabled(&self, slot: usize) -> bool {
        self.data.attack_slot(slot).is_some_and(|i| {
            matches!(self.attack_timers[i], AttackTimer::Ready | AttackTimer::Running(_))
        })
    }

    /// 505800 和普通怪物共用首列。空目标和陷阱的另两列不受 +8 的乘除影响。
    pub(super) fn condition_chance(&self, slot: usize, initial: f32) -> f32 {
        self.condition_rates.get(slot).copied().unwrap_or(initial)*self.behavior_bonus().2
    }

    /// 507B68、50BEBB 在进出模式 9、10 时共用条件回调修改的首列，不能重载原表或叠乘其他列。
    pub(super) fn alert_rates(&mut self, entering: bool) {
        self.condition_warlike = if entering { 50 } else { 0 };
        for i in 0..self.data.attack_kinds.len() {
            let op = if entering {Change::Multiply(i, 1.3)} else {Change::Divide(i, 1.3)};
            self.change_condition(&[op]);
        }
    }

    /// 8386F0 只在血腥反应切换时改变原始攻击槽一的概率。
    pub(super) fn zombie_bite_rate(&mut self, bleeding: bool) {
        self.change_condition(&[if bleeding { Change::Multiply(1, 1.3) } else { Change::Divide(1, 1.3) }]);
    }

    /// 46F2F0 对 +2610 同一原始攻击槽的首列作单精度加法，实例间不共享修改。
    pub(super) fn add_attack_chance(&mut self, slot:usize, amount:f32) {
        self.change_condition(&[Change::Add(slot,amount)]);
    }

    /// 4AE1F0、5151A0 依次乘除单精度值。每只怪物首次修改概率时才复制模板的首列。
    fn change_condition(&mut self, changes: &[Change]) {
        use Change::*;
        for &change in changes {
            match change {
                Clear => self.targeting = Default::default(),
                Warlike(v) => self.condition_warlike = v,
                HalveLotus | DoubleLotus => {
                    if let Some(data) = self.data.attack_motion.lotus {
                        let chance = self.lotus_chance.get_or_insert(data[2]);
                        *chance = if matches!(change, HalveLotus) { *chance / 2 } else { chance.wrapping_mul(2) };
                    }
                }
                Speed(v) => self.targeting.speed = v,
                Appendage(v) => self.targeting.appendage = v,
                Extreme(i, v) => self.targeting.extrema[i] = v,
                Primary(i, v) => self.targeting.primary[i] = v,
                Status(kind, v) => self.targeting.statuses[kind as usize] = v,
                Element(i, v) => self.targeting.elements[i] = v,
                Enable(slot, value) => self.set_attack_enabled(slot, value),
                Multiply(slot, factor) | Divide(slot, factor) | Add(slot,factor) => {
                    if self.condition_rates.is_empty() {
                        self.condition_rates = self.data.attack_kinds.iter()
                            .map(|kind| kind.parameters[0]).collect();
                    }
                    if let Some(p) = self.condition_rates.get_mut(slot) {
                        if matches!(change,Add(..)) {
                            *p += factor;
                        } else if matches!(change, Multiply(..)) {
                            *p *= factor;
                        } else {
                            *p /= factor;
                        }
                    }
                }
            }
        }
    }

    /// 46F2F0、46F410 仅在同一条件列进出零时加减该项。另一列的变化不能叠乘或重置装备倍率。
    pub(super) fn condition_multiplier(&mut self, kind: i32, delta: f32, old: i32, new: i32) {
        if (old == 0) != (new == 0) {
            let rate = self.native_multipliers.get(&kind).copied().unwrap_or(1.);
            self.set_native_attribute_multiplier(kind, if new == 0 { rate + delta } else { rate - delta });
        }
    }

    /// 51D1B1…51D1F6 对未变化的列同时传入两个 -2，500DD0 先撤销旧条件，再应用新条件。
    pub(super) fn apply_condition(&mut self, value: [u8; 2]) -> bool {
        if self.condition == Some(value) {
            return false;
        }
        let mut old = self.condition.map(|row| row.map(i32::from)).unwrap_or([-1; 2]);
        let mut new = value.map(i32::from);
        for i in 0..2 {
            if new[i] == old[i] {
                old[i] = -2;
                new[i] = -2;
            }
        }
        let mob = self.info.monster_index;
        self.change_condition(callbacks::leave(mob, old[0], old[1]));
        self.change_condition(callbacks::enter(mob, new[0], new[1]));
        // 84D730 只在两个原始实参同时为零时发出怒吼，单列变化的 -2 不命中。
        if mob == 7 && new == [0, 0] {
            self.request_etc_choice(2, 2, None, true);
            self.native.sounds.push("AURA_FURY");
        }
        if native_rtti::ai_mode_callback(mob) == 0x84C430 {
            let chance = self.native_ai_mode.kinol_command_chance.get_or_insert(10);
            if old == [0, 2] { *chance /= 2; }
            if new == [0, 2] { *chance *= 2; }
        }
        self.lord_condition(old,new);
        if self.hunter.is_some() {self.hunter_condition(old,new);}
        self.zealot_condition(new);
        // 81A719、81A606 在树精的低生命回调读写 +230。树魔的 81AD72、81AC8A 只改原槽一概率。
        if mob == 500 {
            self.condition_multiplier(stat::MOVE_SPEED, 1., old[0], new[0]);
        }
        // 84FA37 和 84FB8D 撤销和进入同伴列零时分别减、加 +240，不改变移动倍率。
        if native_rtti::sharedo(mob) {
            self.condition_multiplier(stat::ATTACK_SPEED, 0.2, old[1], new[1]);
        }
        self.condition = Some(value);
        true
    }
}

impl Monster {
    /// 84FB9D 只在第二列切入零时检查房间实例数，不能用视野内同伴数替换。
    fn apply_room_condition(&mut self, value: [u8; 2], instances: usize, now: i32) -> bool {
        let entering = value[1] == 0 && self.condition.is_none_or(|old| old[1] != 0);
        if !self.apply_condition(value) {
            return false;
        }
        if entering && instances <= 2 && native_rtti::sharedo(self.info.monster_index) {
            self.start_sharedo_chilling(now, false);
        }
        true
    }
}

impl Battle {
    /// 510BB4 构造计入，504688 在析构时移出。倒地或死亡演出仍占用这个位置。
    fn condition_instances(&self) -> usize {
        self.monsters.iter().filter(|m| !m.acknowledged).count()
    }

    /// 51E202、51D039 每秒在对象更新后检查本机控制且处于站立状态的怪物。单人同样生效。
    pub(super) fn update_conditions(&mut self, now: i32) {
        if now.wrapping_sub(self.condition_clock) < 1000 {
            return;
        }
        self.condition_clock = now;
        let members = self.roster.members.iter().flatten().count().max(1);
        let living: Vec<_> = self
            .monsters
            .iter()
            .filter(|m| m.active() && !m.acknowledged && m.hp > 0)
            .collect();
        let mut changes = Vec::new();
        for (i, m) in self.monsters.iter().enumerate() {
            if m.master() != Some(self.roster.local)
                || !m.active()
                || m.acknowledged
                || m.hp <= 0
                || !matches!(m.state, State::Waiting | State::Moving)
            {
                continue;
            }
            let next = m.calculate_condition(members, &living);
            if m.condition != Some(next) {
                changes.push((i, next));
            }
        }
        let instances = self.condition_instances();
        for (i, next) in changes {
            let m = &mut self.monsters[i];
            m.apply_room_condition(next, instances, now);
            m.publish_condition = members > 1;
        }
    }

    /// 51D077…51D105 仅提交本机负责的变化，交接后只由新控制者重新提供基准。
    pub(super) fn publish_conditions(&mut self, out: &mut Vec<PeerMessage>) {
        let mut rows = Vec::new();
        for m in &mut self.monsters {
            if std::mem::take(&mut m.publish_condition)
                && m.master() == Some(self.roster.local)
                && !m.acknowledged
                && m.hp > 0
                && let Some([hp, allies]) = m.condition
            {
                rows.push(MonsterAICondition {
                    object: m.identity(),
                    hp,
                    allies,
                });
            }
        }
        out.extend(MonsterAICondition::messages(&rows));
    }

    /// 9461A6 → 51D110 按完整身份逐行解析。与 05 一致，项目仅接受本房现控制者。
    pub fn receive_monster_ai_condition(
        &mut self,
        sender: u16,
        rows: &[MonsterAICondition],
    ) -> bool {
        if sender == self.roster.local || !self.roster.members.contains(&Some(sender)) {
            return false;
        }
        let instances = self.condition_instances();
        let mut changed = false;
        for row in rows {
            if matches!(row.hp, 0 | 2)
                && row.allies <= 2
                && let Some(m) = self.monsters.iter_mut().find(|m| {
                    m.identity() == row.object
                        && m.active()
                        && !m.acknowledged
                        && m.hp > 0
                        && m.master() == Some(sender)
                })
            {
                changed |= m.apply_room_condition([row.hp, row.allies], instances, m.last.unwrap_or(m.created));
            }
        }
        changed
    }
}
