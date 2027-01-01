//! 678454 和 68E780 都将指定目标交给 4FAF50，不重复加入普通动画判交。
use crate::global::attack::{AddHitObject, SetCurrentAttackPower};
use super::{Identity, Key, PassiveObject};
use crate::collision::CollisionBox;
use anyhow::Result;

/// 同一攻击物件、同一受体的多段 13h。复用双枪极舞刃的接触框和随机种子校验。
#[derive(Default)]
pub(super) struct Receipts(Vec<(u32, [i16; 5], u16)>);

impl Receipts {
    /// 原协议没有另附命中轮次。保留这一段已经处理过的接触，避免重复包占用下一次。
    pub(super) fn accept(&mut self, p: &dnf_protocol::peer::HitPacket, limit: usize, new_period: bool) -> bool {
        let signature = (p.contact_x_bits, p.contact_remaining, p.random_seed);
        if self.len() >= limit || (!new_period && self.0.contains(&signature)) {
            return false;
        }
        self.0.push(signature);
        true
    }

    /// 每个受体已经确认的次数，不包括其他受体。
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }
}

pub(super) struct ContactSeries {
    limit: usize,
    targets: std::collections::BTreeMap<Identity, Receipts>,
}

impl PassiveObject {
    /// 只在 15h 或 05h 已给出本段次数时登记。控制席继续由 B2FAA0 和命中历史决定发包。
    pub(super) fn begin_contact_series(&mut self, limit: usize) {
        if self.remote && limit > 0 {
            self.notified_contacts = Some(Box::new(ContactSeries {limit, targets: Default::default()}));
        }
    }

    /// 9446C3…944736 接收端按已安装的攻击资料处理。显示进度不能提前用掉或回退一轮判交。
    pub(crate) fn receive_series_contact(&mut self, key: u32, p: &dnf_protocol::peer::HitPacket) -> Option<bool> {
        if self.native_controls() || self.notified_contacts.is_none() {
            return None;
        }
        // 672BE1、67D4E0 每个到期周期都重开直接命中的历史。固定目标可能在下一轮
        // 产生内容相同的 13h。可靠包重传由 NUDPCore 按序号剔除，同轮仍按接触去重。
        let new_period = self.native_contact_only() && !self.history.objects.contains(&key);
        let series = self.notified_contacts.as_mut()?;
        let receipts = series.targets.entry(p.target).or_default();
        if !receipts.accept(p, series.limit, new_period) {
            return Some(false);
        }
        let count = receipts.len();
        if count > 1 && let Some(satellite) = &self.satellite
            && let Some(attack) = &mut self.attack {
            // 6812A9 的首次追踪已切到持续伤害，收件席可能还在播放初击动画。
            SetCurrentAttackPower(attack, satellite.sustained_damage());
        }
        self.lock_gaebolg_attack();
        self.received_drone_reaction(count);
        self.with_collision_history_mut(|h| AddHitObject(h, key));
        Some(true)
    }

    /// 9446C3 按已匹配的来源与受体回放角色或 APC 的 13h。发起判交仍须检查本地攻击框。
    pub fn accept_character_notification(&mut self, p: &dnf_protocol::peer::HitPacket) -> bool {
        if self.dead || self.local_identity() != p.attacker || !self.accepts_notified_attack()
            || self.excludes_target(p.target) || !f32::from_bits(p.contact_x_bits).is_finite()
            || p.contact_remaining[2..].iter().any(|&size| size < 0)
        {
            return false;
        }
        if self.native_contact_only() {
            return self.accept_character_contact(p);
        }
        let key = crate::combat::hit_history::HitHistory::party_target(p.target);
        self.receive_series_contact(key, p).unwrap_or(true)
    }
}

/// 6AE0B0 保存创建时的方向和接触点，命中历史仍只记录当前受体。
pub(super) struct AnimatedContact {
    pub(super) direction: crate::character::movement::MovementDirection,
    point: (u32, [i16; 5]),
}

pub(super) struct Contact {
    pub(super) target: Identity,
    pub(super) initial: bool,
    pub(super) animated: Option<AnimatedContact>,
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
            animated: None,
        }));
        self.pending_contact = !self.remote;
    }

    /// 6AE0B0 的直接接触只允许指定目标，方向取创建时缓存的 +338。动画仍按 OBJ 时钟播放到结束。
    pub(super) fn bind_animated_contact(
        &mut self, target: Identity, point: CollisionBox, flags: [i32; 2], controlling: bool,
        direction: crate::character::movement::MovementDirection,
    ) {
        self.bind_single_contact(target, point, flags);
        let contact = self.single_contact.as_mut().expect("已登记直接接触");
        contact.animated = Some(AnimatedContact {
            direction,
            point: crate::combat::hit_dispatch::quantize_hit_contact(point),
        });
        if !controlling { contact.call = None; }
        self.pending_contact = false;
    }

    /// 6AE145 的定点接触框由 15h 已确定，不接受 13h 替换受体、坐标或尺寸。
    fn matches_animated_contact(&self, packet: &dnf_protocol::peer::HitPacket) -> bool {
        self.single_contact.as_ref().is_none_or(|entry| entry.animated.as_ref().is_none_or(|a| {
            entry.target == packet.target && a.point == (packet.contact_x_bits, packet.contact_remaining)
        }))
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
                animated: None,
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
            animated: None,
        }));
        self.pending_contact = false;
    }

    /// 只有替代动画判交的接触才需要屏蔽碰撞框和其他目标。对象生命周期另查是否继续播放。
    pub(super) fn exclusive_contact(&self) -> bool {
        self.multiple_contacts.is_some() || self.single_contact.as_ref().is_some_and(|s| !s.initial)
    }

    /// 等待创建和接触两次回送时，已经交给应用链的单次接触不再被场景超时收回。
    pub(crate) fn hold_single_contact(&mut self) {
        self.pending_contact=false;
    }
    /// 已收 13h 或 15h 未解析到受体时，恢复 6BE880 的单次销毁请求。
    pub(crate) fn release_single_contact(&mut self)->Result<()> {
        if self.temporary_hit() && self.single_contact.is_some() && !self.dead {
            self.pending_contact=true;
            self.finish_native_contact_attempt()?;
        }
        Ok(())
    }

    /// 发射帧留给公共碰撞分派。若目标已经离场，下一次更新回收未被消费的控制端对象。
    pub(super) fn advance_single_contact(&mut self) -> Result<()> {
        if !self.remote && let Some(batch)=self.multiple_contacts.as_mut()
            && std::mem::replace(&mut batch.updated,true) {
            self.destroy()?;
            return Ok(());
        }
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

    /// 7079C0、672BE1 与 678454 共用 4FAF50。仅对象的控制席有队列，按目标双标识消费。
    pub fn pending_character_contact(&self, id: Identity) -> bool {
        let key = Key::Character(id);
        !self.dead && !self.remote && self.has_native_contact_for(key)
            && self.accepts_native_contact(key)
    }

    /// 944433 只回放物件控制席发出的 13。先核对指定目标或光环成员，再按受体消费对应次数。
    pub fn accept_character_contact(&mut self, p: &dnf_protocol::peer::HitPacket) -> bool {
        if self.is_single_contact() {
            return self.accept_single_contact(p);
        }
        if !self.remote || self.dead || self.peer_id != Some(p.attacker)
            || !self.native_contact_only() || !self.accepts_native_contact(Key::Character(p.target))
        {
            return false;
        }
        if self.dual_object() {
            return self.accepts_notified_attack() && !self.excludes_target(p.target)
                && self.accept_dual_hit(p);
        }
        if self.shadow.is_some() { return self.shadow_contact(p); }
        if self.multiple_contacts.is_some() || self.definition.index == super::mechanic_gseries::DRONE || self.additional.napalm.is_some() {
            let key = crate::combat::hit_history::HitHistory::party_target(p.target);
            return self.attack_enabled
                && self
                    .receive_series_contact(key, p)
                    .unwrap_or_else(|| AddHitObject(&mut self.history, key));
        }
        true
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
        if !self.remote || self.dead || self.peer_id != Some(p.attacker) || !self.matches_animated_contact(p) {
            return false;
        }
        self.single_contact
            .as_mut()
            .is_some_and(|s| s.target == p.target && !std::mem::replace(&mut s.received, true))
    }

    /// 4FEC00 的普通命中历史不能被追击清空。4FAF50 有独立限次时仍归同一来源和受体。
    pub(crate) fn register_monster_contact(&mut self, key:u32, p:&dnf_protocol::peer::HitPacket)->bool {
        if self.shadow.is_some() { return self.shadow_contact(p); }
        if !self.matches_animated_contact(p) { return false; }
        if self.triggered_contact(){return true}
        if !self.accepts_blade_phase(){return false}
        if let Some(accepted) = self.receive_series_contact(key, p) {
            return accepted;
        }
        if self.with_collision_history_mut(|h| AddHitObject(h, key)){return true}
        self.consume_direct_repeat(p)
    }

    /// 直接调用和普通 ANI 判交只允许一种来源。
    pub fn native_contact_only(&self) -> bool {
        self.dual_object() || self.shadow.is_some() || self.creature_direct() ||
        self.additional.napalm.is_some() || self.definition.index == super::mechanic_gseries::DRONE || self.mage_enhanced.is_some()
            || self
                .mage_chaser
                .as_ref()
                .is_some_and(|s| s.phase != super::CNChaser::HIT || !s.bomb)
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
        // 练习场单次直击已经交给延迟队列。后续帧的空扫描和超时均不能按未命中收回它。
        if self.single_contact.as_ref().is_some_and(|s| s.call.is_none())
            && self.queued_contacts.strong_count() != 0
        {
            return Ok(());
        }
        if self.additional.g0.is_some() && self.pending_contact && !self.remote { return self.finish_g0_contact(); }
        if self.mage_enhanced.is_some() {
            self.finish_enhanced_contact()?;
        }
        if self.native_contact_only() && self.pending_contact && !self.remote {
            if self.multiple_contacts.is_some() && !self.native_hits.is_empty() {return Ok(())}
            self.pending_contact = false;
            if self.mage_chaser.is_some() {
                return self.return_chaser(self.last);
            }
            if !self.submit_stop() {self.destroy()?;}
        }
        Ok(())
    }

    /// 05 指定的目标才可消费随后 13，不能借另一身份绕过原逐跳选敌。
    pub fn accepts_native_contact(&self, target: Key) -> bool {
        self.single_contact
            .as_ref()
            .is_none_or(|s| s.initial || identity(target) == Some(s.target))
            && self.creature_accepts(target)
            && self.shadow_target(target)
            && self.napalm_accepts(target)
            && self.g_accepts(target)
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
