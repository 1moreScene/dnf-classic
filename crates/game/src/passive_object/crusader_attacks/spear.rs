//! 6B21E0、6B2520 附加在受击生物上的胜利之矛拘束。来源消失后，实际受体由公共状态九释放。
use super::*;
use crate::character::grab::{HoldFoot, Suspension};
use dnf_protocol::peer::SkillEffectPacket;

pub(super) struct Binding {
    offset: [i32; 2],
    hold: Suspension,
    foot: Option<(crate::world::CollisionFootprint, i32)>,
}

impl Binding {
    /// 5E2590 的 X 轴沿箭尖方向，以受体脚点逐像素核实通行。Y 保持原值，Z 只允许往下落。
    pub(super) fn advance(
        &mut self,
        source: [i32; 3],
        right: bool,
        map: Option<&crate::world::CNRDMap>,
    ) -> bool {
        let x = source[0]
            + if right {
                self.offset[0]
            } else {
                -self.offset[0]
            };
        let mut pos = self.hold.position;
        if let (Some(map), Some((foot, h))) = (map, self.foot) {
            pos = crate::character::pull::translate(
                map,
                foot,
                h,
                [x - foot.position[0], 0],
                &[],
                &Default::default(),
            );
        } else {
            pos[0] = x;
        }
        pos[2] = pos[2].min((source[2] + self.offset[1]).max(0));
        self.hold.position = pos;
        (pos[0] - source[0]).abs() <= 160
    }
}

impl PassiveObject {
    /// 6B22A6 高度来自 +F0，偏移是负半高、20 度切线以及一次 92B830 的余数。
    fn spear_offset(height: i32, random: i32) -> [i32; 2] {
        let z = -(height / 2).min(50);
        [
            (z as f32 / crate::global::math::ToRadian(20f32).tan() + random as f32) as i32,
            z,
        ]
    }
    /// 两个控制端都使用同一个场景身份检索器，投出后不需要施法者继续保持动作。
    fn spear_target(&self, id: Identity) -> Option<([i32; 3], i32)> {
        let c = self
            .native_targets
            .iter()
            .find(|v| v.candidate.network == Some(id))?;
        let source = self.candidate();
        if !c.candidate.alive
            || c.candidate.hp == Some(0)
            || c.candidate.key == self.master?
            || !self
                .hold_targets
                .iter()
                .any(|h| h.key == c.candidate.key && h.hittable)
            || source.team.is_some() && source.team == c.candidate.team && !source.confused
        {
            return None;
        }
        Some((c.candidate.position, c.height))
    }
    /// 6B2520 接收 1A 后构造 6B2620。只接受符合本次高度和原随机范围的偏移。
    fn bind_spear(&mut self, id: Identity, offset: [i32; 2]) -> bool {
        let Some((origin, height)) = self.spear_target(id) else {
            return false;
        };
        if !(0..5).any(|n| Self::spear_offset(height, n) == offset) {
            return false;
        }
        let Some(Phase::Spear { targets, .. }) =
            self.crusader_attack.as_deref_mut().map(|s| &mut s.phase)
        else {
            return false;
        };
        if self.dead || targets.contains_key(&id) || targets.len() >= self.level.max(0) as usize {
            return false;
        }
        targets.insert(
            id,
            Binding {
                offset,
                foot: None,
                hold: Suspension {
                    origin,
                    position: origin,
                    facing: if self.motion.right {
                        MovementDirection::Left
                    } else {
                        MovementDirection::Right
                    },
                    impulse: Some([0, 0]),
                    shakeable: false,
                    protect_target: false,
                    attached_at: None,
                },
            },
        );
        true
    }
    /// 6B221F 对来源检查控制权，受体的 +310、+32C、4BA8B0 在原命中路径分别核验。
    pub(crate) fn spear_accepts_contact(&self, stuck: bool) -> bool {
        !stuck
            && !self.dead
            && !self.remote
            && matches!(
                self.crusader_attack.as_deref().map(|s| &s.phase),
                Some(Phase::Spear {
                    landed: false,
                    remaining: 1..,
                    ..
                })
            )
    }
    /// 6B2317 在胜利之矛物件的 1A 消息中以此编号绑定目标。
    pub(crate) const SPEAR_TARGET: u8 = 0;
    /// 胜利之矛绑定通知的附加区字节数，包括目标身份和有符号的 X、Z 偏移。
    pub(crate) const SPEAR_TARGET_SIZE: usize = size_of::<[u16; 4]>();

    /// 6B2317、6B2339 按身份、X 和 Z 两个有符号 WORD 组装 1A；未绑定时不送出空通知。
    pub(crate) fn pin_spear_target(&mut self, id: Identity) {
        let Some((_, height)) = self.spear_target(id) else {
            return;
        };
        let offset = Self::spear_offset(height, (self.random.next_value() % 5) as i32);
        if self.bind_spear(id, offset)
            && let Some(identity) = self.network_identity()
        {
            let mut data = [0; Self::SPEAR_TARGET_SIZE];
            for (dst, v) in
                data.chunks_exact_mut(2)
                    .zip([id[0], id[1], offset[0] as u16, offset[1] as u16])
            {
                dst.copy_from_slice(&v.to_le_bytes());
            }
            self.messages.push(
                SkillEffectPacket {
                    identity,
                    skill: Self::SPEAR_TARGET,
                    data,
                }
                .message(),
            );
        }
    }
    /// 接收端不重抽样或回发。拒绝不属于当前物件的身份和已绑定目标。
    pub fn receive_spear_target(&mut self, p: SkillEffectPacket<{ Self::SPEAR_TARGET_SIZE }>) -> bool {
        if !self.remote || p.skill != Self::SPEAR_TARGET || self.network_identity() != Some(p.identity) {
            return false;
        }
        let [a, b, x, z]: [u16; 4] =
            std::array::from_fn(|i| u16::from_le_bytes([p.data[2 * i], p.data[2 * i + 1]]));
        self.bind_spear([a, b], [x as i16 as i32, z as i16 as i32])
    }
    /// 5E26B0 来源注销时返回空，交由同一受体的状态九结束逻辑处理。
    pub(crate) fn spear_hold(&self, id: Identity) -> Option<Suspension> {
        if self.dead {
            return None;
        }
        let Phase::Spear { targets, .. } = &self.crusader_attack.as_deref()?.phase else {
            return None;
        };
        targets.get(&id).map(|v| v.hold)
    }
    /// 与其他运动抓取共用每帧一次的受体脚点采集。
    pub(in crate::passive_object) fn needs_spear_feet(&self) -> bool {
        !self.dead
            && matches!(self.crusader_attack.as_deref().map(|s|&s.phase),Some(Phase::Spear{targets,..}) if !targets.is_empty())
    }
    /// 当前物件仅持有实际命中过的生物的脚点。
    pub(in crate::passive_object) fn bind_spear_feet(&mut self, feet: &[HoldFoot]) {
        if let Some(Phase::Spear { targets, .. }) =
            self.crusader_attack.as_deref_mut().map(|s| &mut s.phase)
        {
            for (id, v) in targets {
                v.foot = feet.iter().find(|p| p.0 == *id).map(|p| (p.1, p.2));
            }
        }
    }
}
