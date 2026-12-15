//! 普通地下城 52CDC0 累加、52C5D0 归一化、42AF89 提交。不在房间切换时丢失个人计数。
use dnf_protocol::{dungeon::PlayResult, peer::ScorePacket};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Score {
    monsters: usize,
    counts: BTreeMap<u16, [i32; 7]>,
    combo: i32,
    last_hit: Option<(u16, i32)>,
    pub pending: Vec<ScorePacket>,
}

impl Score {
    /// 4957CF 对新房间实际创建的怪物逐个累计，分母下限为一，重访旧房不加。
    pub fn spawn(&mut self, n: usize) {
        self.monsters += n;
    }

    /// 52D320 接收远端增量，不再次发往其他席位。
    pub fn receive(&mut self, p: ScorePacket) -> bool {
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

    /// 4F94C3→54E9E0 启动普通连击窗口，54D7EF 超时才检查 D3113C 的最低次数。
    pub(super) fn contact(&mut self, actor: u16, now: i32, back: bool, counter: bool) {
        self.tick(now);
        self.combo = self.combo.saturating_add(1);
        self.last_hit = Some((actor, now));
        if counter {
            self.add(actor, 4, 1);
        }
        if back {
            self.add(actor, 5, 1);
        }
    }

    /// 54D8A8 只上报达标的连击，随后清空计数。
    pub(super) fn tick(&mut self, now: i32) {
        if let Some((actor, last)) = self.last_hit
            && now.wrapping_sub(last) >= 1500
        {
            if self.combo >= 5 {
                self.add(actor, 0, self.combo);
            }
            self.combo = 0;
            self.last_hit = None;
        }
    }

    /// 结算的被击数取各席位第七项原始次数，评分惩罚另按怪物数量归一化。
    pub fn hit_count(&self) -> i32 {
        self.counts
            .values()
            .fold(0_i32, |n, v| n.saturating_sub(v[6]))
    }

    /// CF8350 和 CF84E0 初始化普通权重及各项乘数。人数只影响六个明细和受击修正。
    pub fn report(&self, members: usize) -> PlayResult {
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
        let total = style + technic + penalty;
        let grade = [105, 95, 85, 70, 55, 45, 40, 35]
            .into_iter()
            .find(|&n| total >= f32::from(n))
            .unwrap_or_default();
        let share = 1. / members.max(1) as f32;
        PlayResult {
            categories: points.map(|v| (v * share) as u16),
            hit_adjustment: (penalty * share) as i32,
            style: style as u16,
            technic: technic as u16,
            grade,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(
            (result.style, result.technic, result.hit_adjustment),
            (4, 8, -1)
        );
        assert_eq!(result.categories, [2, 0, 0, 2, 1, 1]);
        assert_eq!(PlayResult::score(&result.body()).unwrap(), 11);
    }
}
