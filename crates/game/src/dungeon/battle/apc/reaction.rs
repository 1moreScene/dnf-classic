//! 4CD9A0 的独立方向输入。受击回调没有地图借用，记录受击时的脚下坐标，采样前检查地形。
use crate::global::motion::IsMovablePosCollisionObject;
use super::*;

pub(super) struct Reaction {
    direction: i32,
    started: Option<i32>,
    pending: Vec<([i32; 3], i32)>,
}

impl Default for Reaction {
    /// 4D226E 预置向下。两侧都不能站立时沿用上次方向。
    fn default() -> Self {
        Self {
            direction: 3,
            started: None,
            pending: Vec::new(),
        }
    }
}

impl Reaction {
    /// 4D141C 在受击脚本执行之后取攻击者本体。近距离不推进 BD3C60 随机序列。
    pub(super) fn hit(
        &mut self,
        from: [i32; 3],
        attacker: [i32; 3],
        rate: i32,
        seed: &mut u32,
        now: i32,
    ) {
        if crate::global::motion::GetDistanceObject(from, attacker, false) >= 150
            && crate::random::next_15_bits(seed) % 10000 < rate
        {
            self.pending.push((from, attacker[1]));
            self.started = Some(now);
        }
    }

    /// 4CDA00…4CDAE9 先尝试远离来源的一侧，缩短距离时总是先试上方。
    fn choose(
        previous: i32,
        [x, y, _]: [i32; 3],
        source_y: i32,
        valid: impl Fn([i32; 3]) -> bool,
    ) -> i32 {
        if y > source_y && valid([x, y + 100, 0]) {
            return 3;
        }
        for delta in (10..=100).rev().step_by(10) {
            if valid([x, y - delta, 0]) {
                return 2;
            }
            if valid([x, y + delta, 0]) {
                return 3;
            }
        }
        previous
    }

    /// 4D1054 在目标重选、脚本思考和流推进之前检查同一个计时器。
    pub(super) fn active(&self, now: i32) -> bool {
        self.started
            .is_some_and(|start| now.wrapping_sub(start) < 1000)
    }

    /// 4D106C 到期当帧恢复原流。只借用地图判定站位，实际位移仍由角色输入、碰撞处理。
    pub(super) fn sample(
        &mut self,
        now: i32,
        player: &PlayerCharacter,
        team: u16,
        map: &CNRDMap,
    ) -> Option<i32> {
        self.started?;
        if !self.pending.is_empty() {
            let r = &player.runtime;
            let mut foot = r.collision_footprint();
            foot.team = team.into();
            for (position, y) in self.pending.drain(..) {
                self.direction = Self::choose(self.direction, position, y, |position| {
                    IsMovablePosCollisionObject(
                        map,
                        &crate::world::CollisionFootprint { position, ..foot },
                        r.floating_height,
                        &[],
                    )
                });
            }
        }
        if !self.active(now) {
            self.started = None;
            return None;
        }
        Some(self.direction)
    }
}

#[cfg(test)]
#[path = "reaction_test.rs"]
mod tests;
