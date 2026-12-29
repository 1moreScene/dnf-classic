//! 7079C0 和 679BFB。一次创建的实体可定向分派数次 4FAF50，后继攻击只计已成功命中次数。
use super::{Identity, NativeHit, PassiveObject};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub(crate) struct ContactHistory(Arc<Mutex<BTreeMap<Identity, i32>>>);

impl ContactHistory {
    /// 707AC7 读取上轮同一目标的实际命中次数。
    pub(crate) fn count(&self, target: Identity) -> i32 {
        self.0
            .lock()
            .unwrap()
            .get(&target)
            .copied()
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub(super) struct MultipleContacts {
    pub(super) updated: bool,
    history: Option<ContactHistory>,
}

impl PassiveObject {
    /// 与 678454 的单次直接判定一样，双方均关闭 ANI 的普通碰撞分派。
    pub(crate) fn begin_multiple_contacts(&mut self) {
        self.multiple_contacts = Some(Box::default());
        self.pending_contact = !self.remote;
    }

    /// 控制端在子弹创建后绑定本次候选。观察端等待 13 与 17。
    pub(crate) fn bind_multiple_contacts(&mut self, hits: Vec<NativeHit>, history: ContactHistory) {
        if !self.remote
            && let Some(batch) = self.multiple_contacts.as_mut()
        {
            self.native_hits = hits;
            batch.history = Some(history);
        }
    }

    /// 7079C0 在一个瞬时物件上顺次调用 4FAF50，普通跟踪弹仍沿用各自的更新点。
    pub(crate) fn ordered_contacts(&self) -> bool {
        self.multiple_contacts.is_some() && self.pending_contact && !self.dead && !self.remote
    }

    /// 679BFB 成功命中回调才递增，闪避或目标消失不改变后续选敌次序。
    pub(super) fn record_multiple_contact(&self, id: Option<Identity>) {
        if let Some(id) = id
            && let Some(h) = self
                .multiple_contacts
                .as_ref()
                .and_then(|b| b.history.as_ref())
        {
            *h.0.lock().unwrap().entry(id).or_default() += 1;
        }
    }
}
