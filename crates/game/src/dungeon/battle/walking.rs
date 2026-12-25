//! 501C80 只在方向检查到期或收到新命令时提交两轴方向。物理和动画逐帧消费速度。
use super::*;

/// 508706 的分派项。模式 5 和 7 共用 5090CD 及相同的时长与分轴概率。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Approach,
    Pursue,
    Native(i32),
    // 5010A0 在同一条脚本命令内保留起点和终点，思考槽改变也不覆盖它们。
    Destination { origin: [i32; 2], goal: [i32; 2] },
}

/// 5010A0 记录接令位置，508FBA 用它裁掉近轴，续走时不重新计算起点。
#[derive(Clone, Copy)]
pub(super) struct Heading {
    pub(super) mode: Mode,
    until: i32,
    step: [i32; 2],
}

/// 定点位移到达坐标即停，501E21 提交的方向只受新指令、状态和实地碰撞限制。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Walk {
    Point([i32; 3]),
    Direction([i32; 2]),
}

impl From<[i32; 3]> for Walk {
    /// 保留钟声和维修等定点移动的到达处理。
    fn from(point: [i32; 3]) -> Self {
        Self::Point(point)
    }
}

impl Monster {
    /// 50194F 未严格超过 +2440 时沿用上次的方向，包括明确选出的停步。
    pub(super) fn pending_walk(&self, now: i32) -> Option<Walk> {
        let heading = self.control.heading?;
        (now.wrapping_sub(heading.until) <= 0).then_some(Walk::Direction(heading.step))
    }

    /// 501D15…501E21 先按两轴是否都停查 D2A768，再用 D2A948 的两列概率舍弃方向。
    pub(super) fn choose_walk(
        &mut self,
        mode: Mode,
        mut step: [i32; 2],
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Walk {
        let (base, span, thresholds) = match (mode, step == [0; 2]) {
            (Mode::Approach, false) => (1000, 1000, [0, 30]),
            (Mode::Approach, true) => (300, 3000, [0, 30]),
            (Mode::Pursue, false) => (400, 200, [0, 0]),
            (Mode::Pursue, true) => (1000, 1000, [0, 0]),
            (Mode::Destination { .. } | Mode::Native(25), _) => (300, 300, [0, 0]),
            (Mode::Native(1), _) => (300,3000,[0,30]),
            (Mode::Native(0|2), _) => (1000, 1000, [0, 0]),
            (Mode::Native(9..=11), false) => (1000, 300, [0, 0]),
            (Mode::Native(9..=11), true) => (800, 200, [0, 0]),
            (Mode::Native(13), false) => (500, 1000, [0, 50]),
            (Mode::Native(13), true) => (300, 3000, [0, 50]),
            (Mode::Native(_), false) => (500, 1000, [0, 0]),
            (Mode::Native(_), true) => (300, 3000, [0, 0]),
        };
        let until = now.wrapping_add(base + (roll() % span) as i32);
        for (axis, threshold) in step.iter_mut().zip(thresholds) {
            if roll() % 100 < threshold {
                *axis = 0;
            }
        }
        if self.confused() && roll() % 100 < 60 {
            step = step.map(|v| -v);
        }
        self.control.heading = Some(Heading { mode, until, step });
        Walk::Direction(step)
    }

    /// 5090CD 和 508F76 都交给 501C80 调度，后者另有 545A60 的脚本目的地时钟。
    pub(super) fn tracking_walk(
        &mut self,
        map: &CNRDMap,
        goal: [i32; 3],
        now: i32,
        roll: impl FnMut() -> u32,
    ) -> Walk {
        // 没有移动主体或固定在地图上的对象不提交速度，也不消耗方向随机数。
        if self.data.walk.is_none() || self.fixed_position() {
            return Walk::Direction([0; 2]);
        }
        if let Some(walk) = self.pending_walk(now) {
            return walk;
        }
        let here = self.position();
        if self.data.action.is_some() {
            let (origin, goal) = match self.control.heading.map(|h| h.mode) {
                Some(Mode::Destination { origin, goal }) => (origin, goal),
                _ => ([here[0], here[1]], [goal[0], goal[1]]),
            };
            let mut step = self.control.path.direction(
                map,
                [here[0], here[1]],
                goal,
                self.data.floating_height > 0,
            );
            for axis in 0..2 {
                if origin[axis].abs_diff(goal[axis]) <= 10 {
                    step[axis] = 0;
                }
            }
            self.choose_walk(Mode::Destination { origin, goal }, step, now, roll)
        } else {
            let step = self.approach_direction(map, goal);
            self.choose_walk(Mode::Pursue, step, now, roll)
        }
    }
}
