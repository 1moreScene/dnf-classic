//! 63E080 的对象专用数据、63DFE0 的延迟队列。角色和攻击副本各有独立寿命。
use super::*;
use crate::collision::CollisionBox;
use dnf_protocol::peer::DualSwordHitPacket;
use std::collections::VecDeque;

struct Pending {
    packet: DualSwordHitPacket,
    due: i32,
    offset: [i32; 3],
    attack: AttackInfo,
    notify: bool,
}

#[derive(Default)]
pub(crate) struct DualHits {
    pending: VecDeque<Pending>,
}

impl PassiveObject {
    /// 63E101 在接收时复制主人的攻击。63E47A 默认相对目标保存接触中心。
    pub(crate) fn schedule_dual(
        &mut self,
        packet: DualSwordHitPacket,
        mut attack: AttackInfo,
        target: [i32; 3],
        now: i32,
        notify: bool,
    ) {
        attack.attack_direction = i32::from(packet.direction);
        attack.hit_attack_type = 1;
        attack.blood = true;
        // 63E24F 在延迟副本的首个空槽安装，首击和后续普攻不继承本次出血。
        if let Some((chance, level, duration, damage)) = packet.bleeding
            && let Some(slot) = attack.active_status.iter_mut().find(|slot| slot.status == 18)
        {
            *slot = crate::attack::AttackActiveStatus {
                status:11, probability:f32::from_bits(chance), level:i32::from(level),
                duration, parameters:vec![damage],
            };
        }
        let q=&mut self.dual_hits.get_or_insert_with(Default::default).pending;
        let due=now.wrapping_add(i32::from(packet.delay));
        let index=q.partition_point(|v|v.due.wrapping_sub(due)<=0);
        q.insert(index,Pending {
                due,
                offset: std::array::from_fn(|i| i32::from(packet.center[i]) - target[i]),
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

    /// 63D8D0 使用目标当下坐标，46FF80 构造零尺寸接触。失去目标时只移除该记录。
    pub(crate) fn next_dual(
        &mut self,
        now: i32,
        owner:[i32;3],
        position: impl FnOnce(Identity) -> Option<[i32; 3]>,
    ) -> Option<(Identity, CollisionBox)> {
        let q = &mut self.dual_hits.as_mut()?.pending;
        if now.wrapping_sub(q.front()?.due) < 0 {
            return None;
        }
        let target = q.front()?.packet.target;
        let Some(point) = position(target) else {
            q.pop_front();
            return None;
        };
        let point=if q.front()?.packet.follow_owner {owner}else{point};
        let offset = q.front()?.offset;
        Some((
            target,
            CollisionBox {
                origin: std::array::from_fn(|i| (point[i] + offset[i]) as f32),
                size: [0.; 3],
            },
        ))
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

    /// 发起命中之前使用同一份 ATK 计算 STUCK，直到实际回调才移出队首。
    pub(crate) fn dual_attack(&self) -> Option<&AttackInfo> {
        Some(&self.dual_hits.as_ref()?.pending.front()?.attack)
    }
}
