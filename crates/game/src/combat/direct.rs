//! 4FAF50 的定点直击资格。已绑定的目标用实际来源实例排队，不依赖后续的动画判交。
use crate::{collision::CollisionBox, passive_object::PassiveObject};
use dnf_protocol::peer::HitPacket;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, Weak},
};

type Identity = [u16; 2];

/// 接触点和 4FAF50 的开关属于同一次资格，观察席也要保留到回放时。
struct Contact {
    bounds: CollisionBox,
    flags: [bool; 2],
}

/// 每个来源各自保存可核销的接触。队列中的弱引用不延长来源与房间的寿命。
#[derive(Default)]
pub(crate) struct DirectContacts(Mutex<BTreeMap<Identity, VecDeque<Arc<Contact>>>>);

/// 同一目标允许连续触发。接触使用独立引用标识，旧指令不能操作同编号的新实例。
pub struct DirectRequest {
    source: Weak<DirectContacts>,
    target: Identity,
    contact: Arc<Contact>,
    cause: Option<HitPacket>,
}

impl DirectContacts {
    /// 受体两席都登记本次资格，只有控制席会把请求送到命中通知入口。
    pub(crate) fn add(
        self: &Arc<Self>,
        target: Identity,
        bounds: CollisionBox,
        flags: [bool; 2],
    ) -> DirectRequest {
        let contact = Arc::new(Contact { bounds, flags });
        self.0
            .lock()
            .unwrap()
            .entry(target)
            .or_default()
            .push_back(contact.clone());
        DirectRequest {
            source: Arc::downgrade(self),
            target,
            contact,
            cause: None,
        }
    }
    /// 附加对象失效时撤销本受体的尚未结算项。
    pub(crate) fn clear(&self, target: Identity) {
        self.0.lock().unwrap().remove(&target);
    }
    /// 保留最后一次有效接触直到 13h 核销。
    pub(crate) fn contains(&self, target: Identity) -> bool {
        self.0.lock().unwrap().contains_key(&target)
    }
}

impl DirectRequest {
    /// 4FAF50 末两参分别决定再次检查受击资格与抽取 STUCK。
    pub fn flags(&self) -> [bool; 2] {
        self.contact.flags
    }
    /// 由触发这次附加回调的原 13h 定位消息次序。
    pub fn cause(&self) -> Option<&HitPacket> {
        self.cause.as_ref()
    }
    /// 回调发生时记录的受体身份。
    pub fn target(&self) -> Identity {
        self.target
    }
    /// 原 5D321D 在触发时取的中心，排队期间不随目标移动。
    pub fn contact(&self) -> CollisionBox {
        self.contact.bounds
    }
    /// 来源销毁、受体离场或已经收过回送时，旧请求不能再次生效。
    pub fn valid(&self) -> bool {
        self.source.upgrade().is_some_and(|s| {
            s.0.lock()
                .unwrap()
                .get(&self.target)
                .is_some_and(|v| v.iter().any(|c| Arc::ptr_eq(c, &self.contact)))
        })
    }
    /// 同一物件对同一受体的多次请求在提交时都有效，接收时只能核销最早的那次。
    pub fn is_next(&self) -> bool {
        self.source.upgrade().is_some_and(|s| {
            s.0.lock()
                .unwrap()
                .get(&self.target)
                .and_then(|items| items.front())
                .is_some_and(|v| Arc::ptr_eq(v, &self.contact))
        })
    }
    /// 实例引用独立于网络号和释放者，允许另一席持有直击物件。
    pub fn matches(&self, o: &PassiveObject) -> bool {
        !o.dead
            && o.attack_enabled
            && o.direct_contacts
                .as_ref()
                .is_some_and(|s| self.source.ptr_eq(&Arc::downgrade(s)))
            && self.valid()
    }
    /// 无效控制者、失效的目标或取消施放只移除该次申请。
    pub fn cancel(&self) {
        let Some(s) = self.source.upgrade() else {
            return;
        };
        let mut pending = s.0.lock().unwrap();
        if let Some(v) = pending.get_mut(&self.target) {
            v.retain(|c| !Arc::ptr_eq(c, &self.contact));
            if v.is_empty() {
                pending.remove(&self.target);
            }
        }
    }
}

impl PassiveObject {
    /// 由受体回调发起的直击不能再走场地周期或动画重叠扫描。
    pub fn triggered_contact(&self) -> bool {
        self.direct_contacts.is_some()
    }
    /// 远端核对实际附加资格，不能单靠物件号触发攻击。
    pub(crate) fn triggered_data(&self, target: Identity) -> Option<(CollisionBox, [bool; 2])> {
        if self.dead || !self.attack_enabled {
            return None;
        }
        self.direct_contacts
            .as_ref()?
            .0
            .lock()
            .unwrap()
            .get(&target)?
            .front()
            .map(|v| (v.bounds, v.flags))
    }
    /// 13h 无论是否 STUCK 都核销一次，重传不得重复核销。
    pub(crate) fn consume_triggered_contact(&self, target: Identity) -> bool {
        let Some(source) = &self.direct_contacts else {
            return true;
        };
        let mut pending = source.0.lock().unwrap();
        let Some(items) = pending.get_mut(&target) else {
            return false;
        };
        let accepted = items.pop_front().is_some();
        if items.is_empty() {
            pending.remove(&target);
        }
        accepted
    }
}

impl crate::character::active_status::ActiveStatuses {
    /// 946CF0 的受体附加入口。判定资格与受体控制分开，观察席仍保留远端 13h 的核销依据。
    pub(crate) fn object_hit_effects(
        &mut self,
        packet: &HitPacket,
        index: u32,
        now: i32,
        position: [i32; 3],
        height: i32,
        controller: bool,
    ) {
        if packet.stuck {
            return;
        }
        let first = self.direct_requests.len();
        self.emp_object_hit(index, now, position, height);
        if controller {
            for item in &mut self.direct_requests[first..] {
                item.cause = Some(packet.clone());
            }
        } else {
            self.direct_requests.truncate(first);
        }
    }
    /// 只移交一次。来源退出后由实际对象引用和受体控制权复核存活。
    pub fn take_direct_requests(&mut self) -> Vec<DirectRequest> {
        std::mem::take(&mut self.direct_requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 相同坐标的两次触发不能互相冒领，清除受体和销毁来源都必须使旧引用失效。
    #[test]
    fn direct_dispatch_lifetime() {
        let source = Arc::new(DirectContacts::default());
        let bounds = CollisionBox::from_bounds([1, 2, 3, 0, 0, 0]);
        let target = [0x211, 7];
        let a = source.add(target, bounds, [false, true]);
        let b = source.add(target, bounds, [false, true]);
        assert!(a.is_next() && b.valid() && !b.is_next());
        a.cancel();
        a.cancel();
        assert!(b.is_next() && !a.valid());
        source.clear(target);
        assert!(!b.valid());
        let c = source.add(target, bounds, [true, false]);
        drop(source);
        assert!(!c.valid() && !c.is_next());
    }
}
