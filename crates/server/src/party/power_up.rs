//! 势力战强化队伍。通知 9 模式 5 按队伍发布，233 和 234 按频道发布。
//! 资格和分配按本项目确认的规则。战绩只跟随本场存在的队伍，不用个人击杀次数替代。
use super::{PARTY_INFO, Party, PartyRegistry, notification, power_war::rule};
use crate::Store;
use anyhow::{Context, Result, ensure};
use dnf_protocol::guild::power::{POWER_WAR_POWER_UP_INFO, POWER_WAR_POWER_UP_TIME};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Default)]
struct Results {
    played: u32,
    won: u32,
}

#[derive(Default)]
pub(super) struct Distribution {
    last: Option<i64>,
    results: BTreeMap<(u16, u8), Results>,
    enabled: BTreeSet<u16>,
}

impl Distribution {
    /// 队伍解散时同步销毁战绩和强化。通知 9 模式 3 已负责客户端清理。
    pub(super) fn forget(&mut self, party: u16) {
        self.results.remove(&(party, 1));
        self.results.remove(&(party, 2));
        self.enabled.remove(&party);
    }

    /// 每局按阵营内实际参战队伍去重。同一队多人参战只算一局，平局和中断不增加胜负。
    fn record(&mut self, winner: u8, teams: BTreeSet<(u16, u8)>) {
        if !matches!(winner, 1 | 2) {
            return;
        }
        for key in teams {
            let entry = self.results.entry(key).or_default();
            entry.played += 1;
            entry.won += u32::from(key.1 == winner);
        }
    }

    /// 按本阵营全部参战队伍数取整，符合资格时至少一队。交叉相乘比较胜率，同率按队伍编号。
    fn select(
        &self,
        teams: &[(u16, u8)],
        ratio: u32,
        minimum: u32,
        maximum: u32,
    ) -> (BTreeSet<u16>, [u32; 2]) {
        let mut selected = BTreeSet::new();
        let mut counts = [0u32; 2];
        for side in [1, 2] {
            let mut total = 0;
            let mut qualified = vec![];
            for &(party, faction) in teams {
                if faction != side {
                    continue;
                }
                total += 1;
                let Some(&score) = self.results.get(&(party, side)) else {
                    continue;
                };
                if score.played >= minimum
                    && u64::from(score.won) * 100 <= u64::from(score.played) * u64::from(maximum)
                {
                    qualified.push((party, score));
                }
            }
            qualified.sort_unstable_by(|(a, lhs), (b, rhs)| {
                (u64::from(lhs.won) * u64::from(rhs.played))
                    .cmp(&(u64::from(rhs.won) * u64::from(lhs.played)))
                    .then(a.cmp(b))
            });
            let n = (total * ratio / 100).max(1).min(qualified.len() as u32);
            selected.extend(
                qualified
                    .into_iter()
                    .take(n as usize)
                    .map(|(party, _)| party),
            );
            counts[usize::from(side - 1)] = n;
        }
        (selected, counts)
    }

    /// 以开战秒为原点。锁等待越过通知时刻时用当前剩余秒数补一次，不回放过期消息或重复分配。
    fn advance(
        &mut self,
        elapsed: i64,
        duration: i64,
        period: i64,
        notices: &[i32],
    ) -> (bool, Option<u32>) {
        let previous = self.last.unwrap_or(0);
        if elapsed <= previous {
            return (false, None);
        }
        self.last = Some(elapsed);
        let start = elapsed / period * period;
        let next = start + period;
        let due = start > previous;
        let seconds = next - elapsed;
        let notice = (next < duration
            && notices.iter().any(|&t| {
                let t = i64::from(t);
                t > 0 && t < period && previous.max(start) < next - t && t >= seconds
            }))
        .then_some(seconds as u32);
        (due, notice)
    }
}

impl PartyRegistry {
    /// 选角快照先发队伍基础记录，再给晚进入本频道的角色补发强化标志。
    pub(super) fn power_up_enabled(&self, team: Party) -> bool {
        self.power_ups
            .get(&self.online[&team.host()].channel)
            .is_some_and(|state| state.enabled.contains(&team.id))
    }

    /// 突袭按频道已验证的席位还原阵营。没有实际队伍编号的单人不产生虚拟队伍。
    pub(super) fn record_assault(
        &mut self,
        channel: u8,
        winner: u8,
        seats: impl Iterator<Item = (u16, u8)>,
    ) {
        let teams = seats
            .filter_map(|(actor, side)| Some((self.find(actor)?.id, side)))
            .collect();
        self.power_ups
            .entry(channel)
            .or_default()
            .record(winner, teams);
    }

    /// 只给有变动的队伍发 9，连续两轮选中的队伍不得叠加属性和动画。
    fn publish_power_up(&self, channel: u8, previous: &BTreeSet<u16>, current: &BTreeSet<u16>) {
        for id in previous.symmetric_difference(current) {
            if let Some(party) = self.parties.get(id) {
                self.broadcast_channel(
                    channel,
                    &notification(PARTY_INFO, party.power_up_body(current.contains(id))),
                );
            }
        }
    }

    /// 停战撤销所有未解散队伍的强化，清空当前场次的资格和时钟。
    pub(super) fn clear_power_up(&mut self, channel: u8) {
        if let Some(state) = self.power_ups.remove(&channel) {
            self.publish_power_up(channel, &state.enabled, &BTreeSet::new());
        }
    }
}

impl Store {
    /// 在频道锁内按场次时间生成剩余秒数和双方数量。资格取分配时仍整队参战、阵营一致的队伍。
    pub(super) fn tick_power_up(&mut self, c: u8, start: i64, end: i64, at: i64) -> Result<()> {
        let period = i64::from(rule(self, "[power up generate period]")?) * 60;
        ensure!(period > 0, "无效的强化队伍周期");
        let notices = self
            .power_rules
            .values
            .get("[power up noti time]")
            .context("缺少强化队伍通知时间")?;
        let (due, notice) = self.parties.power_ups.entry(c).or_default().advance(
            at - start,
            end - start,
            period,
            notices,
        );
        if due {
            let ratio = rule(self, "[power up ratio]")?;
            let minimum = rule(self, "[power up assault count]")?;
            let maximum = rule(self, "[power up assault victory ratio]")?;
            ensure!(
                matches!(ratio, 1..=100) && maximum <= 100,
                "无效的强化队伍比例"
            );
            let fighters = self.world.fighters.lock().unwrap();
            let mut teams = Vec::new();
            for party in self.parties.parties.values() {
                let side = |actor| {
                    let m = self.parties.online.get(&actor)?;
                    let f = fighters.get(&m.row.id)?;
                    (m.channel == c && f.channel == c).then_some(f.side)
                };
                if let Some(s) = side(party.host())
                    && party.actors().all(|a| side(a) == Some(s))
                {
                    teams.push((party.id, s));
                }
            }
            drop(fighters);
            let state = self.parties.power_ups.get_mut(&c).unwrap();
            let (current, counts) = state.select(&teams, ratio, minimum, maximum);
            let previous = std::mem::replace(&mut state.enabled, current.clone());
            self.parties.publish_power_up(c, &previous, &current);
            let body = counts.into_iter().flat_map(u32::to_le_bytes).collect();
            self.parties
                .broadcast_channel(c, &notification(POWER_WAR_POWER_UP_INFO, body));
        }
        if let Some(seconds) = notice {
            self.parties.broadcast_channel(
                c,
                &notification(POWER_WAR_POWER_UP_TIME, seconds.to_le_bytes().to_vec()),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 任一方的名额只看本阵营总队数。检查胜率边界、最低局数、同率排序和下轮替换。
    #[test]
    fn power_up_selection() {
        let mut state = Distribution::default();
        let teams = (1..=40)
            .map(|id| (id, 1))
            .chain([(41, 2), (42, 2)])
            .collect::<Vec<_>>();
        state.results.insert(
            (1, 1),
            Results {
                played: 100,
                won: 49,
            },
        );
        state.results.insert((2, 1), Results { played: 2, won: 1 });
        state.results.insert((3, 1), Results { played: 1, won: 0 });
        state.results.insert(
            (4, 1),
            Results {
                played: 1000,
                won: 491,
            },
        );
        state.results.insert((5, 1), Results { played: 7, won: 3 });
        for _ in 0..2 {
            state.record(1, BTreeSet::from([(41, 2), (41, 2)]));
        }
        state.record(0xff, BTreeSet::from([(41, 2)]));
        assert_eq!(state.results[&(41, 2)].played, 2);
        assert_eq!(
            state.select(&teams, 5, 2, 49),
            (BTreeSet::from([1, 5, 41]), [2, 1])
        );
        for _ in 0..2 {
            state.record(
                2,
                BTreeSet::from([(1, 1), (5, 1), (6, 1), (7, 1), (8, 1), (41, 2)]),
            );
        }
        state.enabled.insert(6);
        assert_eq!(
            state.select(&teams, 5, 2, 49),
            (BTreeSet::from([6, 7]), [2, 0])
        );
        state.forget(6);
        assert!(state.enabled.is_empty());
        assert_eq!(
            state.select(&teams, 5, 2, 49),
            (BTreeSet::from([7, 8]), [2, 0])
        );
    }

    /// 频道线程跨过通知秒、同一秒多次请求、系统时钟回拨、末轮不足七分钟。
    #[test]
    fn power_up_clock() {
        let mut state = Distribution::default();
        let mut tick = |now| state.advance(now, 900, 420, &[300, 240, 180, 120, 60, 30, 10, 5]);
        assert_eq!(tick(0), (false, None));
        assert_eq!(tick(119), (false, None));
        assert_eq!(tick(120), (false, Some(300)));
        assert_eq!(tick(120), (false, None));
        assert_eq!(tick(182), (false, Some(238)));
        assert_eq!(tick(180), (false, None));
        assert_eq!(tick(415), (false, Some(5)));
        assert_eq!(tick(420), (true, None));
        assert_eq!(tick(421), (false, None));
        assert_eq!(tick(540), (false, Some(300)));
        assert_eq!(tick(841), (true, None));
        assert_eq!(tick(870), (false, None));
    }
}
