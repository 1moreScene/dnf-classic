//! 63E080 的对象专用数据、63DFE0 的延迟队列。角色和攻击副本各有独立寿命。
use crate::character::active_status::ActiveStatus;
use crate::global::attack::SetCurrentAttackDirection;
use super::*;
use crate::{collision::CollisionBox, passive_object::visibility::FrameBounds};
use dnf_protocol::peer::{DualSwordHitPacket, HitPacket};
use std::collections::VecDeque;

pub(crate) struct Pending {
    packet: DualSwordHitPacket,
    due: i32,
    offset: [i32; 3],
    pub(crate) attack: AttackInfo,
    notify: bool,
}

#[derive(Default)]
pub(crate) struct DualHits {
    pending: VecDeque<Pending>,
    attempted_at: Option<i32>,
    // 观察席已经走过的队首仍可核对在途 13，但不再阻塞下一次判交。
    elapsed: usize,
    received: Vec<HitPacket>,
}

impl DualHits {
    /// 当前队首或尚未收到回报的到期登记。控制端的 elapsed 始终为零。
    fn contact_index(&self, target: Identity) -> Option<usize> {
        self.pending.iter().take(self.elapsed + 1).position(|p| p.packet.target == target)
    }
}

impl PassiveObject {
    /// 63E101 在接收时复制主人的攻击。63E47A 相对本次指定的主人或目标保存接触中心。
    pub(crate) fn schedule_dual(
        &mut self,
        packet: DualSwordHitPacket,
        mut attack: AttackInfo,
        reference: [i32; 3],
        now: i32,
        notify: bool,
    ) {
        SetCurrentAttackDirection(&mut attack, i32::from(packet.direction));
        attack.hit_attack_type = 1;
        attack.blood = true;
        // 63E24F 在延迟副本的首个空槽安装，首击和后续普攻不继承本次出血。
        if let Some((chance, level, duration, damage)) = packet.bleeding
            && let Some(slot) = attack.first_empty_status()
        {
            *slot = crate::attack::AttackActiveStatus {
                status: ActiveStatus::Bleeding as i32, probability:f32::from_bits(chance), level:i32::from(level),
                duration, parameters:vec![damage],
            };
        }
        let hits = self.dual_hits.get_or_insert_with(Default::default);
        // 观察席整批到期后的新登记重新开始。不能把上轮无敌留下的 ATK 交给新一轮。
        if hits.elapsed != 0 && hits.elapsed == hits.pending.len() {
            hits.pending.clear();
            hits.received.clear();
            hits.elapsed = 0;
        }
        let q = &mut hits.pending;
        let due=now.wrapping_add(i32::from(packet.delay));
        let index=q.partition_point(|v|v.due.wrapping_sub(due)<=0);
        q.insert(index,Pending {
                due,
                offset: std::array::from_fn(|i| i32::from(packet.center[i]).wrapping_sub(reference[i])),
                packet,
                attack,
                notify,
            });
    }

    /// 78131C 的 1A 需要紧随首次创建，之后沿用对象身份。每份数据只发送一次。
    pub(super) fn pending_dual_notifications(&self) -> bool {
        self.dual_hits.as_ref().is_some_and(|hits| hits.pending.iter().any(|event| event.notify))
    }

    /// 发送本次新登记的追击，保留已经发过的条目直到到期。
    pub(crate) fn publish_dual_hits(&mut self, out: &mut Vec<PeerMessage>) {
        if let (Some(id), Some(hits)) = (self.peer_id, &mut self.dual_hits) {
            for event in &mut hits.pending {
                if std::mem::take(&mut event.notify) {
                    event.packet.identity = id;
                    out.push(event.packet.message());
                }
            }
        }
    }

    /// 63DFE0 只检查队首。角色、APC 和怪物分开遍历时也只能取同一帧的一条。
    pub fn due_dual_target(&self, now: i32) -> Option<Identity> {
        Some(self.due_dual(now)?.packet.target)
    }

    /// 63D8F8 在非控制席直接返回，63E01E 仍推进一条。只保留同批回报的校验资料，不产生接触。
    pub(super) fn advance_remote_dual(&mut self, now: i32) {
        let Some(hits) = &mut self.dual_hits else { return };
        if self.remote && hits.attempted_at != Some(now)
            && hits.pending.get(hits.elapsed).is_some_and(|p| now.wrapping_sub(p.due) >= 0)
        {
            hits.attempted_at = Some(now);
            hits.elapsed += 1;
        }
    }

    /// 只读查询用于量取当前主体，不能抢在判交之前消费追击。
    pub(crate) fn due_dual(&self, now: i32) -> Option<&Pending> {
        let hits = self.dual_hits.as_ref()?;
        let first = hits.pending.front()?;
        (!self.dead && !self.remote && hits.attempted_at != Some(now)
            && now.wrapping_sub(first.due) >= 0).then_some(first)
    }

    /// 63D94A 只有参照施放者的分支读取目标主体图边。
    pub fn dual_body_target(&self, now: i32) -> Option<Identity> {
        let event = self.due_dual(now)?;
        (event.packet.follow_owner && event.packet.target[0] == dnf_protocol::peer::APC_NETWORK)
            .then_some(event.packet.target)
    }

    /// 63E179 的 IRDCollisionObject 可以是角色。按当帧姿态还原接触，交给 4FAF50 检查受击与 STUCK。
    pub fn prepare_dual_character(
        &mut self,
        owner: [i32; 3],
        target: &crate::character::runtime::CharacterRuntime,
        now: i32,
    ) -> Result<()> {
        use crate::character::movement::MovementDirection;
        let Some(id) = self.due_dual_target(now) else { return Ok(()) };
        if target.network_identity != Some(id) { return Ok(()); }
        let Some((_, event)) = self.next_dual(now, Some) else { return Ok(()) };
        let contact = event.contact(owner, target.position(),
            crate::global::object::GetDirection(&target.resources) == MovementDirection::Right,
            target.height, || {
                let motion = &target.resources.motions;
                Ok(motion.getCurrentAnimation().map(|_| motion.current_bounds().unwrap_or_default()))
            })?;
        if self.install_dual(id) {
            self.native_hits.push(super::vapor::NativeHit {
                target: Key::Character(id), contact, flags: [1, 1],
            });
        }
        Ok(())
    }

    /// 角色遍历结束后清掉离场、死亡或本帧不可选的队首。怪物目标留给怪物战斗表。
    pub fn finish_dual_characters(&mut self, now: i32) {
        if self.due_dual_target(now).is_some_and(|id| id[0] == dnf_protocol::peer::APC_NETWORK) {
            self.next_dual(now, |_| None::<()>);
        }
    }

    /// 63DEE0 的攻击副本只有在 1A 指定的 13 到达时才能安装，禁止普通动画再次判交。
    pub fn dual_object(&self) -> bool {
        self.definition.index == 20029
    }

    /// 63DFE0 每帧只查询到期队首。目标已离场时丢弃该条，命中时交由 13 消费。
    pub(crate) fn next_dual<T>(
        &mut self,
        now: i32,
        find: impl FnOnce(Identity) -> Option<T>,
    ) -> Option<(T, &Pending)> {
        let id = self.due_dual_target(now)?;
        let hits = self.dual_hits.as_mut()?;
        hits.attempted_at = Some(now);
        let queue = &mut hits.pending;
        let Some(target) = find(id) else {
            queue.pop_front();
            return None;
        };
        Some((target, queue.front()?))
    }

    /// 防具事件先读本次 13 对应的 ATK，校验来源和受体后再由指定接触入口实际消费。
    pub fn notified_attack(&self, target: Identity) -> Option<&AttackInfo> {
        if !self.dual_object() { return self.attack.as_ref(); }
        let hits = self.dual_hits.as_ref()?;
        Some(&hits.pending[hits.contact_index(target)?].attack)
    }

    /// 同一受体有多条 1A 尚未交付时，已收的 13 不能挪用下一段。最后一段后释放本批记录。
    pub(crate) fn accept_dual_hit(&mut self, packet: &HitPacket) -> bool {
        if !self.dual_object() { return true; }
        if packet.contact_remaining[2..] != [0; 3] || self.dual_hits.as_ref()
            .is_some_and(|hits| hits.received.contains(packet))
        {
            return false;
        }
        if !self.install_dual(packet.target) { return false; }
        if self.remote && let Some(hits) = &mut self.dual_hits {
            if hits.pending.iter().any(|event| event.packet.target == packet.target) {
                hits.received.push(packet.clone());
            } else {
                hits.received.retain(|hit| hit.target != packet.target);
            }
        }
        true
    }

    /// 63DEE0 → +1A4 安装独立 ATK，只有已经排入的目标才可接受一次 13。
    pub(crate) fn install_dual(&mut self, target: Identity) -> bool {
        if !self.dual_object() {
            return true;
        }
        let Some(hits) = &mut self.dual_hits else {
            return false;
        };
        let Some(index) = hits.contact_index(target) else { return false };
        // 已交付后一条 13 时，队首之前无回报的登记不能再用于补伤。
        let Some(event) = hits.pending.drain(..=index).next_back() else { return false };
        hits.elapsed = hits.elapsed.saturating_sub(index + 1);
        if index != 0 {
            hits.received.retain(|hit| hits.pending.iter().any(|p| p.packet.target == hit.target));
        }
        self.attack = Some(event.attack);
        self.history = Default::default();
        true
    }
}

impl Pending {
    /// 63D94A…63DCAB。以主人为参照的追击才按当前受体主体裁定 X 和 Z，Y 仍取原偏移。
    /// 以受体为参照的追击和无主体动画的分支直接进入 46FF80。
    pub(crate) fn contact(
        &self,
        owner: [i32; 3],
        target: [i32; 3],
        right: bool,
        height: i32,
        bounds: impl FnOnce() -> Result<Option<FrameBounds>>,
    ) -> Result<CollisionBox> {
        let base = if self.packet.follow_owner {
            owner
        } else {
            target
        };
        let mut point: [i32; 3] = std::array::from_fn(|i| base[i].wrapping_add(self.offset[i]));
        if self.packet.follow_owner
            && let Some(frame) = bounds()?
        {
            let (left, right) = if right {
                (frame.left, frame.right)
            } else {
                (frame.right, frame.left)
            };
            let [x, _, z] = target;
            point[0] = point[0]
                .min(x.wrapping_add(right))
                .max(x.wrapping_sub(left));
            point[2] = point[2].min(z.wrapping_add(height)).max(z);
        }
        Ok(CollisionBox {
            origin: point.map(|v| v as f32),
            size: [0.; 3],
        })
    }
}
