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

impl Mode {
    /// D2A768 每行依次为移动基数、跨度、停止基数、跨度，D2A948 是两轴舍弃概率。
    /// 7ABF12…7ABF29 在基类 513204 初始化后将 CNAIMonster 的三十项 Y 概率改为 50。
    pub(super) fn parameters(self, scripted: bool) -> ([i32; 4], [i32; 2]) {
        let mode = match self {
            Self::Approach => 4,
            Self::Pursue => 5,
            Self::Destination { .. } => 26,
            Self::Native(n) => n,
        };
        let times = match mode {
            0 | 2 | 3 => [1000; 4],
            1 => [300, 3000, 300, 3000],
            4 => [1000, 1000, 300, 3000],
            5..=7 | 29 => [400, 200, 1000, 1000],
            8 | 17 | 25 | 26 => [300; 4],
            9..=12 => [1000, 300, 800, 200],
            _ => [500, 1000, 300, 3000],
        };
        let y = match mode {
            _ if scripted => 50,
            1 | 4 => 30,
            13 => 50,
            _ => 0,
        };
        (times, [0, y])
    }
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
    /// +B8 已允许本次位移时直接沿指令轴行走，速度取对象当前值的百分比。
    Unobstructed { step: [i32; 2], percent: i32 },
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

    /// 5004F0 只改当前两轴，不重置 +2440。若本帧方向检查到期，50195D 会再提交普通方向。
    pub(super) fn redirect_walk(&mut self, step: [i32; 2]) {
        if let Some(heading) = &mut self.control.heading {
            heading.step = step;
        }
    }

    /// 501D15…501E21 先按两轴是否都停查 D2A768，再用 D2A948 的两列概率舍弃方向。
    pub(super) fn choose_walk(
        &mut self,
        mode: Mode,
        mut step: [i32; 2],
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Walk {
        let (times, thresholds) = mode.parameters(native_rtti::ai_monster(self.info.monster_index.into()));
        let offset = if step == [0; 2] { 2 } else { 0 };
        let [base, span] = [times[offset], times[offset + 1]];
        if native_rtti::evil_eye(self.info.monster_index) {
            // 7FF1D5、7FF24B 在裁轴前决定时间。7FF267 把横轴设为 4，7FF284
            // 的 setg 结果恒为 0 或 1，不能通过 7FF28E 的 30 比较。只抽取纵轴概率。
            let until = now.wrapping_add(if step == [0; 2] { 300 } else { 1000 });
            step[0] = 0;
            if roll() as i32 % 100 < thresholds[1] {
                step[1] = 0;
            }
            self.control.heading = Some(Heading { mode, until, step });
            return Walk::Direction(step);
        }
        // 7F166A 先判未裁轴的两轴，时长固定，不额外抽取时长或混乱方向。
        let spider = native_rtti::spider_jump(self.info.monster_index);
        let until = now.wrapping_add(if spider {
            if step == [0; 2] {300} else {1000}
        } else {
            base + roll() as i32 % span
        });
        for (axis, threshold) in step.iter_mut().zip(thresholds) {
            if roll() as i32 % 100 < threshold {
                *axis = 0;
            }
        }
        if !spider && self.confused() && roll() as i32 % 100 < 60 {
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
            let mut step = self.control.path.monster_direction(
                map, self.footprint(), goal, self.data.floating_height, &self.passage,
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
