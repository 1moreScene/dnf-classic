//! 4AA733、4AA75A → 4ABA40 → 4A5DD0(0)。贯穿失败提交 17h，+1BC 防重。
//! 609D20 清 +158 后，51DE10 才从场景摘除实例。已在链上的 13h 仍按双标识查找。
use super::{Identity, ObjectWorld, PassiveObject};
use dnf_protocol::{nudp::PeerMessage, peer::DestroyObjectPacket};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Removal {
    #[default]
    Immediate,
    Receiving,
    Requested,
    Posted,
    Inactive,
}

/// 原 17h 只有双标识。本机另存实例号，避免复用网络号后交给别的物件。
pub struct SubmittedRemoval {
    id: u32,
    identity: Identity,
    registered: bool,
}

impl SubmittedRemoval {
    /// 未分配网络号的单人实例也按同一个本机时序注销。
    pub fn message(&self) -> Option<PeerMessage> {
        self.registered
            .then(|| DestroyObjectPacket(self.identity).message())
    }
}

impl PassiveObject {
    /// 只在由本机队列派发的一次碰撞中接管贯穿请求。重复进入不清 +1BC。
    pub(crate) fn begin_hit_dispatch(&mut self) {
        if self.removal == Removal::Immediate {
            self.removal = Removal::Receiving;
        }
    }

    /// 4A5DD0 先检查 +174。返回真时不允许调用方在提交处直接回收。
    pub(super) fn submit_stop(&mut self) -> bool {
        if self.removal == Removal::Receiving {
            self.removal = Removal::Requested;
        }
        if self.removal == Removal::Immediate {
            return false;
        }
        // 4ABC47、4ABC53 关闭 +49C 与 +49D。不再发起碰撞，已经提交的 13h 仍能找到实例。
        self.attack_enabled = false;
        self.damage_box_enabled = false;
        true
    }

    /// 17h 若留至下一轮，动作更新也不能再次开放待注销物件的碰撞框。
    pub(crate) fn stopping(&self) -> bool {
        matches!(
            self.removal,
            Removal::Requested | Removal::Posted | Removal::Inactive
        )
    }

    /// +268 没有请求销毁时恢复普通场景生命周期。
    pub(crate) fn end_hit_dispatch(&mut self) {
        if self.removal == Removal::Receiving {
            self.removal = Removal::Immediate;
        }
    }
}

impl ObjectWorld {
    /// 只在贯穿回调产生请求时领取一次，移除帧末重复发包的登记，保留实际双标识。
    pub fn take_hit_removal(&mut self, instance: u32) -> Option<SubmittedRemoval> {
        let o = self
            .instances
            .iter_mut()
            .find(|o| o.id == instance && o.removal == Removal::Requested)?;
        o.removal = Removal::Posted;
        let identity = o.local_identity();
        let registered = o.peer_id.is_some() && self.published.remove(&identity);
        Some(SubmittedRemoval {
            id: o.id,
            identity,
            registered,
        })
    }

    /// 9459A1 只改变已提交实例的活动位，场景回收在本轮网络收件之后。
    pub fn receive_hit_removal(&mut self, r: SubmittedRemoval) -> bool {
        let Some(o) = self.instances.iter_mut().find(|o| {
            o.id == r.id
                && o.local_identity() == r.identity
                && !o.dead
                && o.removal == Removal::Posted
        }) else {
            return false;
        };
        o.removal = Removal::Inactive;
        true
    }

    /// 观察席由已核实的物件表和席位进入。场景同轮仍可根据双标识找到该弹体。
    pub fn receive_projectile_removal(&mut self, seat: u8, id: Identity) -> Option<bool> {
        if !self.remote || id[0] != dnf_protocol::peer::passive_network(seat) {
            return None;
        }
        let o = self
            .instances
            .iter_mut()
            .find(|o| !o.dead && o.peer_id == Some(id) && o.is_projectile())?;
        if o.removal == Removal::Inactive {
            return Some(false);
        }
        o.removal = Removal::Inactive;
        self.received_removals += 1;
        Some(true)
    }
}
