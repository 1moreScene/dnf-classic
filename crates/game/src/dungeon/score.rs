//! 普通地下城 52CDC0 累加、52C5D0 归一化、42AF89 提交。不在房间切换时丢失个人计数。
use dnf_protocol::{dungeon::PlayResult, peer::ScorePacket};
use std::collections::BTreeMap;

/// 54E9E0 的计数与显示各有独立时钟，STUCK 只重启前者。
#[derive(Default)]
struct Chain {
    count: i32,
    last: Option<(u16, i32)>,
    display: Option<(i32, i32)>,
}

/// 目标 +274 改写状态前从攻击方 +268 取得的计分信息。
#[derive(Clone, Copy)]
pub struct ScoringHit {
    pub airborne: Option<bool>,
    pub back: bool,
    pub counter: bool,
}

#[derive(Default)]
pub struct Score {
    #[cfg(debug_assertions)]
    locks: [Option<u8>; 2],
    monsters: usize,
    counts: BTreeMap<u16, [i32; 7]>,
    chains: [Chain; 2],
    room_attacks: BTreeMap<u16, f32>,
    pub pending: Vec<ScorePacket>,
}

impl Score {
    /// Citris 客户端按本次地下城保留风格及技巧锁，换图时继续沿用。
    #[cfg(debug_assertions)]
    pub fn lock_score(&mut self, style: bool, value: u8) {
        self.locks[usize::from(!style)] = Some(value);
    }

    // 52C470 由高向低比较，0 是低于首个阈值时的档位。
    const GRADES: [u16; 9] = [0, 35, 40, 45, 55, 70, 85, 95, 105];

    /// 54D115 和 AA07D0 按同一档位选择不同的 IMG 帧。
    pub fn grade_index(grade: u16) -> i32 {
        Self::GRADES
            .iter()
            .position(|&n| n == grade)
            .unwrap_or_default() as i32
    }

    /// 4957CF 对新房间实际创建的怪物逐个累计，分母下限为一，重访旧房不加。
    pub fn spawn(&mut self, n: usize) {
        self.monsters += n;
    }

    /// 52D320 接收远端增量，不再次发往其他席位。
    pub fn receive(&mut self, p: ScorePacket) -> bool {
        // 52CEA7 的第七项为每个房间独立的浮点累计值，不参与 52C5D0 归一化。
        if p.category == 7 && p.amount > 0 {
            *self.room_attacks.entry(p.actor).or_default() += p.amount as f32;
            return true;
        }
        if !matches!(
            (p.category, p.amount),
            (0, 5..) | (2, 1..) | (3..=5, 1) | (6, -1)
        ) {
            return false;
        }
        let n = &mut self.counts.entry(p.actor).or_default()[usize::from(p.category)];
        *n = n.saturating_add(p.amount);
        true
    }

    /// 52D445 将已采样的增量发给同房队员。仅本地角色有此入口。
    pub fn record_room_attacks(&mut self, actor: u16, amount: i32) {
        if amount > 0 {
            self.add(actor, 7, amount);
        }
    }

    /// 4DB3BE→52C3B0 换房清空各席的 +54，保留连击和技巧。
    pub fn reset_room_attacks(&mut self) {
        self.room_attacks.clear();
    }

    /// 52C320 由 A17ADB 和 4900C5 共用。先向零截断，再写低十六位。
    pub(super) fn room_attacks(&self, actor: u16) -> u16 {
        crate::numeric::truncate_i32(f64::from(self.room_attacks.get(&actor).copied().unwrap_or_default())) as u16
    }

    /// 可靠类型二包含本地接收，远端发送在本帧末尾集中进行。
    pub(super) fn add(&mut self, actor: u16, category: u8, amount: i32) {
        let p = ScorePacket {
            actor,
            category,
            amount,
        };
        if self.receive(p) {
            self.pending.push(p);
        }
    }

    /// 4F952D..4F9539 非 STUCK 才经 +290 → 4FA2E0 分别处理背击和破招。
    pub fn attack(&mut self, actor: u16, now: i32, hit: ScoringHit, stuck: bool) {
        if let Some(airborne) = hit.airborne {
            self.contact(actor, now, airborne, stuck);
        }
        if !stuck && hit.back {
            self.add(actor, 5, 1);
        }
        if !stuck && hit.counter {
            self.add(actor, 4, 1);
        }
    }

    /// 4F941E..4F94C3 仅由最终归属本人的攻击方回调进入，状态和高度取目标受击前的值。
    fn contact(&mut self, actor: u16, now: i32, airborne: bool, stuck: bool) {
        self.tick(now);
        for i in 0..=usize::from(airborne && !stuck) {
            let chain = &mut self.chains[i];
            if !stuck {
                chain.count = chain.count.saturating_add(1);
                if chain.count >= [2, 1][i] {
                    chain.display = Some((chain.count, now));
                }
            }
            if chain.count > 0 {
                chain.last = Some((actor, now));
            }
        }
        // 54D8BA 普通连击已显示时清除空中数字，空中计数继续独立累积。
        if self.chains[0].display.is_some() {
            self.chains[1].display = None;
        }
    }

    /// 54D7EF..54D8AF 结束时按原始次数提交类别 0、2，分别至少五次、一次。
    pub(super) fn tick(&mut self, now: i32) {
        for (i, (category, minimum)) in [(0, 5), (2, 1)].into_iter().enumerate() {
            let chain = &mut self.chains[i];
            if chain
                .display
                .is_some_and(|(_, start)| now.wrapping_sub(start) >= 3000)
            {
                chain.display = None;
            }
            if let Some((actor, last)) = chain.last
                && now.wrapping_sub(last) >= 1500
            {
                chain.last = None;
                let count = std::mem::take(&mut chain.count);
                if count >= minimum {
                    self.add(actor, category, count);
                }
            }
        }
    }

    /// 54D8D6 当前数字及距最近一次刷新显示的毫秒数，计分结束后仍保留到三秒。
    pub fn display(&self, now: i32) -> Option<(i32, i32)> {
        self.chains.iter().find_map(|chain| {
            let (count, start) = chain.display?;
            let age = now.wrapping_sub(start);
            (age < 3000).then_some((count, age.max(0)))
        })
    }

    /// 读取本机尚未结算的普通、空中次数，供离屏回放核对。
    pub fn combo_counts(&self) -> [i32; 2] {
        self.chains.each_ref().map(|chain| chain.count)
    }

    /// 结算的被击数取各席位第七项原始次数，评分惩罚另按怪物数量归一化。
    pub fn hit_count(&self) -> i32 {
        self.counts
            .values()
            .fold(0_i32, |n, v| n.saturating_sub(v[6]))
    }

    /// CF8350 和 CF84E0 初始化普通权重及各项乘数。人数只影响六个明细和受击修正。
    pub fn report(&self, members: usize) -> PlayResult {
        self.scores(members).0
    }

    /// 552DCD..552E60 取受击次数的绝对值和未截断的操作、技巧分。52D252、52D268 的分母均为 70。
    pub fn quest_metrics(&self) -> [u32; 3] {
        self.scores(1).1
    }

    /// 52CEBF..52D11A 的原始分数同时供 49 的人均明细和任务条件使用。
    fn scores(&self, members: usize) -> (PlayResult, [u32; 3]) {
        let weights = [0.3_f32, 0.5, 0.5, 1.5, 1., 1.];
        let factor = [30., 10., 30., 30., 20., 20.];
        let n = self.monsters.max(1) as f64;
        let mut points = [0_f32; 6];
        let mut penalty = 0_f32;
        for values in self.counts.values() {
            for i in 0..6 {
                points[i] = (f64::from(points[i])
                    + f64::from(values[i]) / n * factor[i] * f64::from(weights[i]))
                    as f32;
            }
            let rate = if self.monsters <= 10 {
                30. * f64::from(1.0_f32 / 3.)
            } else {
                30.
            };
            penalty = (f64::from(penalty) + f64::from(values[6]) / n * rate) as f32;
        }
        let style = points[..3].iter().sum::<f32>();
        let technic = points[3..].iter().sum::<f32>();
        #[cfg(debug_assertions)]
        let [style, technic] = [
            self.locks[0].map_or(style, f32::from),
            self.locks[1].map_or(technic, f32::from),
        ];
        let total = style + technic + penalty;
        let grade = Self::GRADES
            .into_iter()
            .rev()
            .find(|&n| total >= f32::from(n))
            .unwrap_or_default();
        let share = 1. / members.max(1) as f32;
        let hits = self.counts.values().fold(0u32, |n, row| n.saturating_add(row[6].unsigned_abs()));
        let percent = |v: f32| (f64::from(v) / 70. * 100.) as u32;
        (PlayResult {
            categories: points.map(|v| (v * share) as u16),
            hit_adjustment: (penalty * share) as i32,
            style: style as u16,
            technic: technic as u16,
            grade,
            ..Default::default()
        }, [hits, percent(style), percent(technic)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 54EA47 的 STUCK 在重置普通计时后直接返回，不刷新空中计时。
    #[test]
    fn score_chain_clocks() {
        let mut score = Score::default();
        score.spawn(2);
        score.contact(11, 0, false, false);
        assert_eq!(score.display(0), None);
        score.contact(11, 100, true, false);
        assert_eq!(score.combo_counts(), [2, 1]);
        assert_eq!(score.display(101), Some((2, 1)));
        score.contact(11, 1100, false, true);
        assert_eq!(score.display(1100), Some((2, 1000)));
        score.tick(1600);
        assert_eq!(score.combo_counts(), [2, 0]);
        assert_eq!(
            score.pending,
            [ScorePacket {
                actor: 11,
                category: 2,
                amount: 1
            }]
        );
        assert_eq!(score.report(1).style, 7);
        score.tick(2600);
        assert_eq!(score.combo_counts(), [0, 0]);
        assert_eq!(score.display(3099), Some((2, 2999)));
        assert_eq!(score.display(3100), None);
        score.contact(11, 3200, true, false);
        assert_eq!(score.display(3200), Some((1, 0)));
        score.contact(11, 4200, true, true);
        score.tick(4700);
        assert_eq!(score.combo_counts(), [1, 0]);
        score.tick(5699);
        assert_eq!(score.combo_counts(), [1, 0]);
        score.tick(5700);
        assert_eq!(score.combo_counts(), [0, 0]);
        assert_eq!(score.pending.len(), 2);
    }

    /// 操作与技巧共用全队分项，只有明细取人均值。连击在计时结束时才生效。
    #[test]
    fn contributions() {
        let mut score = Score::default();
        score.spawn(10);
        for _ in 0..5 {
            score.contact(4, 0, false, false);
        }
        score.tick(1499);
        assert_eq!(score.report(2).style, 0);
        score.tick(1500);
        score.add(4, 3, 1);
        score.add(7, 4, 1);
        score.add(7, 5, 1);
        score.add(7, 6, -1);
        score.add(4, 6, -1);
        let result = score.report(2);
        // 两次受击，4.5 和 8.5 分分别换算成 6% 和 12%，不能用网络整数分数反推。
        assert_eq!(score.quest_metrics(), [2, 6, 12]);
        assert_eq!(
            (result.style, result.technic, result.hit_adjustment),
            (4, 8, -1)
        );
        assert_eq!(result.categories, [2, 0, 0, 2, 1, 1]);
        assert_eq!(PlayResult::score(&result.body()).unwrap(), 11);
    }
}

/// B47535 只累计攻击键按下沿。远端不重发，换房清空次数并保留原技巧。
#[test]
fn apc_tower_score_inputs() -> anyhow::Result<()> {
    use crate::{character::input::LogicalKey, command::CNCommandChecker};
    let attack = LogicalKey::Attack as i32;
    let jump = LogicalKey::Jump as i32;
    let mut checker = CNCommandChecker::new([attack, jump]);
    let mut score = Score::default();
    let mut peer = Score::default();
    checker.update(1, &[attack].into())?;
    checker.update(2, &[attack, jump].into())?;
    checker.update(3, &[jump].into())?;
    checker.update(4, &[attack].into())?;
    score.record_room_attacks(9, checker.take_attack_presses());
    score.record_room_attacks(9, checker.take_attack_presses());
    assert_eq!(score.pending.len(), 1);
    let packet = score.pending[0].message();
    assert!(peer.receive(ScorePacket::parse(&packet.body)?));
    assert!(!peer.receive(ScorePacket { actor: 9, category: 7, amount: -1 }));
    assert!(peer.pending.is_empty());
    assert_eq!(peer.room_attacks(9), 2);
    assert_eq!(peer.room_attacks(10), 0);
    peer.add(9, 5, 1);
    peer.reset_room_attacks();
    assert_eq!(peer.room_attacks(9), 0);
    assert_eq!(peer.counts[&9][5], 1);
    Ok(())
}
