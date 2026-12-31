//! 5B5FC0 的登记条件和生命周期。头顶动画、技能冷却及属性重算不参与登记。
use super::{ChangeStatus, CharacterRuntime, CommonSkills, TimedEffect};

impl CharacterRuntime {
    /// 汇合受体持有的 ACT、职业技能和受击附加，场地和装备另由战斗场景提供。
    pub fn status_changes(
        &self,
        now: i32,
    ) -> impl Iterator<Item = (&ChangeStatus, Option<i32>, Option<i32>)> {
        self.appendages
            .status_changes(now)
            .map(|(change, left)| (change, left, None))
            .chain(self.common_skills.status_changes(now))
            .chain(self.damage.brawler.status_changes(now).map(|(change, left)| {
                (change, Some(left), None)
            }))
    }
}

/// 一份游戏效果可同时投影几种原附加，仅记录 CNChangeStatus 对应的行。
pub(super) struct RegisteredChanges {
    /// A56872 → A570E0 复制挂接时的属性，后续 +98 只改变游戏结算值。
    rows: Box<[ChangeStatus]>,
    skill: Option<i32>,
}

impl TimedEffect {
    /// 5790A1 将挂接分类写到 +5C，独立于头顶图像 +54 和构造参数 +84。
    pub(in crate::jobs) fn register_skill(&mut self, category: i32) {
        self.category = category;
        self.register_status(category, Some(self.skill), 0);
    }

    /// 5B6020..5B6061 只在挂接时检查属性表、期限和分类。外来技能不借用受体的技能名。
    pub(in crate::jobs) fn register_status(
        &mut self,
        category: i32,
        skill: Option<i32>,
        first: usize,
    ) {
        // D20144、DB9AEC、DCFEFC +40 均为 9A00B0，死亡回调不撤销属性。
        self.clear_on_death = false;
        let rows = &self.changes[first..];
        self.status = (!rows.is_empty() && (self.duration != 0 || category != 0)).then(|| {
            RegisteredChanges {
                rows: rows.into(),
                skill,
            }
        });
    }
}

impl CommonSkills {
    /// 578FFE..579054 数有效对象，达到上限时解除最早的一份。
    pub(super) fn make_category_room(&mut self, category: i32, limit: usize, now: i32) {
        if limit == 0 {
            return;
        }
        let mut same = self.active.iter().enumerate().filter(|(_, e)| {
            e.category == category && (e.duration == 0 || now.wrapping_sub(e.start) < e.duration)
        });
        if let Some((first, _)) = same.next()
            && same.count() + 1 >= limit
        {
            self.active.remove(first);
        }
    }

    /// 7864A1、786652 的同类上限由技能静态列提供，每一层有各自的解除序号。
    pub(in crate::jobs) fn capped_skill_change(
        &mut self,
        category: i32,
        limit: usize,
        skill: i32,
        now: i32,
        duration: i32,
        change: ChangeStatus,
    ) {
        self.make_category_room(category, limit, now);
        let effect = self.append_projection(skill, now, duration, vec![change]);
        effect.register_skill(category);
        effect.dispellable = true;
    }

    /// 7819B0、781B10 读取同类附加的层数和最后一层的时钟。
    pub(in crate::jobs) fn category_clocks(
        &self,
        category: i32,
    ) -> impl DoubleEndedIterator<Item = (i32, i32)> + '_ {
        self.active
            .iter()
            .filter(move |e| e.category == category)
            .map(|e| (e.start, e.duration))
    }

    /// 5B6429 → A56830 对应本机界面登记的属性、剩余毫秒和可确认的本职技能。
    /// 按现有附加读取，不另存计时器。5B6520 → 5B5E00 随解除、替换或驱散撤销。
    pub fn status_changes(
        &self,
        now: i32,
    ) -> impl Iterator<Item = (&ChangeStatus, Option<i32>, Option<i32>)> {
        self.active
            .iter()
            .filter_map(move |effect| {
                let status = effect.status.as_ref()?;
                let remaining = (effect.duration != 0).then(|| {
                    effect
                        .duration
                        .saturating_sub(now.wrapping_sub(effect.start))
                });
                if remaining.is_some_and(|time| time <= 0) {
                    return None;
                }
                Some(
                    status
                        .rows
                        .iter()
                        .map(move |change| (change, remaining, status.skill)),
                )
            })
            .flatten()
    }
}

#[cfg(test)]
#[path = "status_test.rs"]
mod tests;
