//! 678454 和 68E780 都将指定目标交给 4FAF50，不重复加入普通动画判交。
use super::{Identity, Key, PassiveObject};
use crate::collision::CollisionBox;
use anyhow::Result;

pub(super) struct Contact {
    pub(super) target: Identity,
    pub(super) initial: bool,
    call: Option<(CollisionBox, [i32; 2])>,
    updated: bool,
    received: bool,
}

/// 51CC50 的组合标识可指向普通角色、APC 或场景怪物。召唤序号并非网络标识。
fn identity(key: Key) -> Option<Identity> {
    match key {
        Key::Character(id) | Key::Monster(id) => Some(id),
        _ => None,
    }
}

impl PassiveObject {
    /// 记录 4FAF50 前已有的通知位置。此前的状态选敌必须维持在本跳 13 之前。
    pub(crate) fn contact_message_cursor(&self) -> usize {
        self.messages.len()
    }

    /// 直接命中参数在发射时固定。接收副本只保留验证身份，由实际 13 决定命中。
    pub(crate) fn bind_single_contact(
        &mut self,
        target: Identity,
        point: CollisionBox,
        flags: [i32; 2],
    ) {
        self.single_contact = Some(Box::new(Contact {
            target,
            initial: false,
            call: (!self.remote).then_some((point, flags)),
            updated: false,
            received: false,
        }));
        self.pending_contact = !self.remote;
    }

    /// 05 先锁定接收端唯一可用的 13，仍按物件自身时钟飞行，观察席不提交接触。
    pub(super) fn bind_tracked_receiver(&mut self, target: Identity) {
        if self.remote {
            self.single_contact = Some(Box::new(Contact {
                target,
                initial: true,
                call: None,
                updated: false,
                received: false,
            }));
        }
    }

    /// 6BF1CA 在创建时先送一次指定接触，常规 ANI 仍能打到旁人，寿命也仍随动画。
    pub(crate) fn bind_initial_contact(
        &mut self,
        data: &super::CNTemporaryHitData,
        controlling: bool,
    ) {
        self.bind_initial_contact_flags(data, controlling, [1, 1]);
    }

    /// 6B9104 在固定首个开关之后传入尾部 BYTE，缺省值与 6BF1CA 相同。
    pub(super) fn bind_initial_contact_flags(
        &mut self,
        data: &super::CNTemporaryHitData,
        controlling: bool,
        flags: [i32; 2],
    ) {
        // 6BF1CA 的接触仅由创建者控制端发出。15 可能在安装首份房间快照之前收到。
        self.single_contact = Some(Box::new(Contact {
            target: data.target,
            initial: true,
            call: (controlling && !self.remote).then_some((data.contact, flags)),
            updated: false,
            received: false,
        }));
        self.pending_contact = false;
    }

    /// 只有替代动画判交的接触才需要屏蔽碰撞框、其他目标与通常的动画更新。
    pub(super) fn exclusive_contact(&self) -> bool {
        self.single_contact.as_ref().is_some_and(|s| !s.initial)
    }

    /// 发射帧留给公共碰撞分派。若目标已经离场，下一次更新回收未被消费的控制端对象。
    pub(super) fn advance_single_contact(&mut self) -> Result<()> {
        if !self.remote
            && self
                .single_contact
                .as_mut()
                .is_some_and(|s| std::mem::replace(&mut s.updated, true))
        {
            self.finish_native_contact_attempt()?;
        }
        Ok(())
    }

    /// 只分派当前单发直击，不把场景自动搜索的多次原生命中转给角色控制端。
    pub fn pending_single_contact(&self, target: Identity) -> bool {
        !self.dead
            && !self.remote
            && self
                .single_contact
                .as_ref()
                .is_some_and(|s| s.target == target && s.call.is_some())
    }

    /// 已通过发射或临时物件参数绑定单次接触，不能再按普通攻击物件回放。
    pub fn is_single_contact(&self) -> bool {
        self.single_contact.is_some()
    }

    /// 接收席只消费一次受体一致的 13。临时物件还必须匹配 15 携带的量化接触点。
    pub fn accept_single_contact(&mut self, p: &dnf_protocol::peer::HitPacket) -> bool {
        if self.temporary.is_some() {
            return self.accept_temporary_contact(p);
        }
        if !self.remote || self.dead || self.peer_id != Some(p.attacker) {
            return false;
        }
        self.single_contact
            .as_mut()
            .is_some_and(|s| s.target == p.target && !std::mem::replace(&mut s.received, true))
    }

    /// 直接调用和普通 ANI 判交只允许一种来源。
    pub fn native_contact_only(&self) -> bool {
        self.mage_enhanced.is_some()
            || self
                .mage_chaser
                .as_ref()
                .is_some_and(|s| s.phase != 4 || !s.bomb)
            || self.exclusive_contact()
    }

    /// 仅查当前仍排队的接触。已取走的目标不会再次命中。
    pub fn has_native_contact_for(&self, target: Key) -> bool {
        self.single_contact
            .as_ref()
            .is_some_and(|s| identity(target) == Some(s.target) && s.call.is_some())
            || self.native_hits.iter().any(|h| h.target == target)
    }

    /// 原生选敌保留对象种类，以便场景在离场时逐项丢弃。
    pub fn native_contact_targets(&self) -> impl Iterator<Item = Key> + '_ {
        self.native_hits.iter().map(|h| h.target)
    }

    /// 只有控制端能取走发射时排队的 4FAF50 调用。
    pub fn take_native_contact_for(&mut self, target: Key) -> Option<(CollisionBox, [i32; 2])> {
        if self.remote || self.dead {
            return None;
        }
        if self.single_contact.is_some() {
            return self.take_single_contact(identity(target)?);
        }
        let index = self.native_hits.iter().position(|h| h.target == target)?;
        let hit = self.native_hits.remove(index);
        Some((hit.contact, hit.flags))
    }

    /// 6BEA6E 以网络双标识查找 IRDCollisionObject，地图物件的本地 Key 不能作为网络编号。
    pub(crate) fn take_single_contact(
        &mut self,
        target: Identity,
    ) -> Option<(CollisionBox, [i32; 2])> {
        if !self.pending_single_contact(target) {
            return None;
        }
        self.single_contact.as_mut()?.call.take()
    }

    /// 67846B 和 68E780 在本次直接命中返回后回收，STUCK 或防御拒绝也会执行。
    pub fn finish_native_contact_attempt(&mut self) -> Result<()> {
        if self.mage_enhanced.is_some() {
            self.finish_enhanced_contact()?;
        }
        if self.native_contact_only() && self.pending_contact && !self.remote {
            self.pending_contact = false;
            if self.mage_chaser.is_some() {
                return self.return_chaser(self.last);
            }
            self.destroy()?;
        }
        Ok(())
    }

    /// 05 指定的目标才可消费随后 13，不能借另一身份绕过原逐跳选敌。
    pub fn accepts_native_contact(&self, target: Key) -> bool {
        self.single_contact
            .as_ref()
            .is_none_or(|s| s.initial || identity(target) == Some(s.target))
            && self.enhanced_accepts_contact(target)
            && self.chaser_accepts_contact(target)
    }
}

impl super::ObjectWorld {
    /// APC 的接触发生在本帧收取动作通知之前。只延后 4FAF50 内新产生的状态与注销，
    /// 让观察席先按旧目标和旧 ATK 消费 13。注销同时移出登记表，避免 17 重发。
    pub(crate) fn defer_contact_notifications(&mut self, source: usize, cursor: usize) {
        use dnf_protocol::peer::{DESTROY_OBJECT, SET_STATE};
        let object = &mut self.instances[source];
        let Some(id) = object.peer_id else { return };
        for msg in object.messages.extract_if(cursor.., |msg| {
            matches!(msg.opcode, SET_STATE | DESTROY_OBJECT)
        }) {
            if msg.opcode == DESTROY_OBJECT {
                self.published.remove(&id);
            }
            self.contact_messages.push(msg);
        }
    }
}
