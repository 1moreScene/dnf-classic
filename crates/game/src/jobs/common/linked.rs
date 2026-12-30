//! 角色持有的 CNChangeStatus 缓存和独立限时附加共用 4C5C50 的求值次序。
use super::{ChangeStatus, TimedEffect};

struct Link {
    key: i32,
    order: u64,
    changes: Vec<ChangeStatus>,
}

/// 键只标识角色自己缓存的实例。关联量通常只有一两份，使用紧凑的挂接列表。
#[derive(Default)]
pub(crate) struct LinkedChanges(Vec<Link>);

impl LinkedChanges {
    /// 578F57…578F66 先解除原实例，再经 57A020 → 57A640 将它放到当前列表末尾。
    pub(crate) fn insert(&mut self, key: i32, changes: Vec<ChangeStatus>) {
        self.remove(&key);
        self.0.push(Link {
            key,
            order: crate::character::appendage_order(),
            changes,
        });
    }

    /// 579DF3…579E2D 顺移后续项，不破坏仍生效的其它来源的相对位置。
    pub(crate) fn remove(&mut self, key: &i32) {
        if let Some(i) = self.0.iter().position(|v| v.key == *key) {
            self.0.remove(i);
        }
    }

    /// 与按时解除的技能附加先合并实例，待动作附加也按顺序插入后才展开能力行。
    pub(super) fn ordered<'a>(
        &'a self,
        effects: &'a [TimedEffect],
    ) -> impl Iterator<Item = (u64, &'a [ChangeStatus])> {
        crate::character::merge_status_changes(
            effects.iter().map(|v| (v.order, v.changes.as_slice())),
            self.0.iter().map(|v| (v.order, v.changes.as_slice())),
        )
    }

    /// 回归按缓存身份检查实际挂接的行，不假设其当前顺序。
    #[cfg(test)]
    pub(crate) fn get(&self, key: &i32) -> Option<&Vec<ChangeStatus>> {
        self.0.iter().find(|v| v.key == *key).map(|v| &v.changes)
    }

    /// 回归区分未挂接与已挂接但没有能力行。
    #[cfg(test)]
    pub(crate) fn contains_key(&self, key: &i32) -> bool {
        self.get(key).is_some()
    }
}

#[cfg(test)]
impl std::ops::Index<&i32> for LinkedChanges {
    type Output = Vec<ChangeStatus>;
    /// 与已有按技能号断言共用按身份查找的入口。
    fn index(&self, key: &i32) -> &Self::Output {
        self.get(key).expect("缺少对应的技能附加")
    }
}
