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
mod tests {
    use super::*;

    /// 距离、抽取边界、缩短次序和无落点时的方向继承。
    #[test]
    fn ai_far_reaction() {
        let mut reaction = Reaction::default();
        let p = [200, 200, 0];
        let mut seed = 1;
        let mut expected = seed;
        let roll = crate::random::next_15_bits(&mut expected) % 10000;
        reaction.hit(p, [349, 200, 0], 10000, &mut seed, 1);
        assert_eq!(seed, 1);
        reaction.hit(p, [350, 200, 0], roll, &mut seed, 2);
        assert_eq!(seed, expected);
        assert_eq!(reaction.started, None);
        seed = 1;
        reaction.hit(p, [350, 200, 0], roll + 1, &mut seed, 3);
        assert_eq!(reaction.started, Some(3));
        assert!(reaction.active(1002));
        assert!(!reaction.active(1003));
        for (y, lo, hi, old, dir) in [
            (199, 100, 300, 2, 3),
            (200, 100, 300, 3, 2),
            (199, 120, 290, 2, 3),
            (199, 110, 290, 3, 2),
            (198, 199, 201, 2, 2),
            (200, 200, 200, 3, 3),
        ] {
            assert_eq!(
                Reaction::choose(old, p, y, |[_, v, z]| z == 0 && (lo..=hi).contains(&v)),
                dir
            );
        }
    }
}
