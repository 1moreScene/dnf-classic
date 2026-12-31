//! 63E080 的对象专用数据、63DFE0 的延迟队列。角色和攻击副本各有独立寿命。
use crate::character::active_status::ActiveStatus;
use crate::global::attack::SetCurrentAttackDirection;
use super::*;
use crate::{collision::CollisionBox, passive_object::visibility::FrameBounds};
use dnf_protocol::peer::DualSwordHitPacket;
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
        let q=&mut self.dual_hits.get_or_insert_with(Default::default).pending;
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

    /// 63DFE0 每帧只查询到期队首。目标已离场时丢弃该条，命中时交由 13 消费。
    pub(crate) fn next_dual<T>(
        &mut self,
        now: i32,
        find: impl FnOnce(Identity) -> Option<T>,
    ) -> Option<(T, &Pending)> {
        let queue = &mut self.dual_hits.as_mut()?.pending;
        let event = queue.front()?;
        if now.wrapping_sub(event.due) < 0 {
            return None;
        }
        let Some(target) = find(event.packet.target) else {
            queue.pop_front();
            return None;
        };
        Some((target, queue.front()?))
    }

    /// 63DEE0 → +1A4 安装独立 ATK，只有已经排入的目标才可接受一次 13。
    pub(crate) fn install_dual(&mut self, target: Identity) -> bool {
        if self.definition.index != 20029 {
            return true;
        }
        let Some(hits) = &mut self.dual_hits else {
            return false;
        };
        if hits
            .pending
            .front()
            .is_none_or(|event| event.packet.target != target)
        {
            return false;
        }
        let Some(event) = hits.pending.pop_front() else {
            return false;
        };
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
