//! 483F30、48BEE0 的物品冷却记录。装备按部位，STK 按组或物品编号。
use dnf_pvf::equipment::StackableCoolTime;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(super) struct ItemCoolTime(i32, i32);

impl ItemCoolTime {
    /// +98 写时长和绝对截止时间，保留原 32 位时钟回绕。
    pub(super) fn start(duration: i32, now: i32) -> Self {
        Self(duration, now.wrapping_add(duration))
    }

    /// 483D06 还要绘制结束动画，不能将到期后的负数截断为零。
    pub(super) fn time(self, now: i32) -> [i32; 2] {
        [self.0, self.1.wrapping_sub(now)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Item(u32),
    Group(i32),
}

/// 108E360 和 108E388 互不覆盖。使用当时的维持标志随记录保存。
#[derive(Clone, Debug, Default)]
pub struct StackableCoolTimes(BTreeMap<Key, (ItemCoolTime, [bool; 3])>);

impl StackableCoolTimes {
    /// 47E550、47E5B0 与 47FC20 共用相同键，换格、分堆不重新计时。
    fn key(id: u32, rule: StackableCoolTime) -> Key {
        rule.group.map_or(Key::Item(id), Key::Group)
    }

    /// 47F789 在使用结果已成立后调用。远端只接受同队并声明队伍冷却的物品。
    pub fn start(
        &mut self,
        id: u32,
        rule: StackableCoolTime,
        now: i32,
        local: bool,
        same_team: bool,
    ) {
        if local || (same_team && rule.party) {
            self.set(id, rule, rule.duration_ms, now);
        }
    }

    /// 4370FE 把秒转换成毫秒，+84 的 47FCF0 使用实际余量和声明时长中较大者绘制。
    pub fn restore(&mut self, id: u32, rule: StackableCoolTime, seconds: i32, now: i32) {
        self.set(id, rule, seconds.wrapping_mul(1000), now);
    }

    /// 写入原始使用时长及截止点，组内另一物品查询时不重算总时长。
    fn set(&mut self, id: u32, rule: StackableCoolTime, remaining: i32, now: i32) {
        let key = Self::key(id, rule);
        let mut time = ItemCoolTime::start(remaining, now);
        time.0 = time.0.max(rule.duration_ms);
        if time.0 == 0 {
            self.0.remove(&key);
        } else {
            self.0.insert(key, (time, rule.maintenance));
        }
    }

    /// 484CF0 只检查前两项；原因四清空两表，其余原因不改 STK。
    pub fn reset(&mut self, reason: i32) {
        match reason {
            1 | 2 => self.0.retain(|_, (_, flags)| flags[(reason - 1) as usize]),
            4 => self.0.clear(),
            _ => {}
        }
    }

    /// 提供给背包和快捷栏共用的 483A20 参数。
    pub fn time(&self, id: u32, rule: StackableCoolTime, now: i32) -> Option<[i32; 2]> {
        Some(self.0.get(&Self::key(id, rule))?.0.time(now))
    }

    /// 48BEC0 严格大于零时才拦截使用。
    pub fn cooling(&self, id: u32, rule: StackableCoolTime, now: i32) -> bool {
        self.time(id, rule, now).is_some_and(|[_, left]| left > 0)
    }
}
