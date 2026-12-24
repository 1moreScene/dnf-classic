//! 502080 的旧式怪物选敌计分。实际属性、极值候选和附加容器由对象消费者提供。
use crate::{numeric::truncate_i32, random::interpolate_range};

#[derive(Clone, Default)]
pub struct Targeting {
    /// +2594/+2598/+259C，零关闭，一取低值对象，二取高值对象。
    pub extrema: [i32; 3],
    /// +25A0..+25AC，依次为力量、体力、智力、精神的比较模式。
    pub primary: [i32; 4],
    pub speed: bool,
    pub downed: bool,
    pub elements: [bool; 4],
    pub statuses: [bool; 18],
    /// +258D；579A00 查询受体 +3E8 内父对象为受体且 +74（基类 +52）非零的附加对象。
    pub appendage: bool,
}

pub struct TargetingInput {
    pub distance: i32,
    pub sight: i32,
    pub source_x: i32,
    pub target_x: i32,
    pub right: bool,
    pub y_distance: i32,
    pub last_attacker: bool,
    pub damage_from_target: i32,
    pub extrema: [bool; 6],
    pub primary: [i32; 4],
    pub target_primary: [i32; 4],
    pub speed: i32,
    pub target_speed: i32,
    pub elements: [i32; 4],
    pub state: i32,
    pub statuses: u32,
    pub has_appendage: bool,
}

/// 50EAE0 的活动接口、敌我、隐藏、视野、派生排除和 +400 输入，与分数生产分别保存。
pub struct TargetingCandidate {
    pub active: bool,
    pub enemy: bool,
    pub hidden: bool,
    pub visible: bool,
    pub out_of_targetting: bool,
    pub excluded: bool,
    pub score: i32,
}

impl TargetingCandidate {
    /// 三个极值生产者使用同样的前四项，最终选择额外检查派生排除和 +400。
    pub fn participates(&self) -> bool {
        self.active && self.enemy && !self.hidden && self.visible
    }
}

pub struct TargetSelection {
    pub index: Option<usize>,
    /// 原提前返回不调用 +654，其余分支即使目标未变也更新时间和 +670。
    pub assigned: bool,
    pub changed: bool,
}

/// 50EAE0 的模式保留和严格较大计分；分数可以为负，第一项不受零初值阻挡。
pub fn select_candidate(
    mode: i32,
    allowed: bool,
    current: Option<usize>,
    candidates: &[TargetingCandidate],
) -> TargetSelection {
    if !allowed {return TargetSelection {index: current, assigned: false, changed: false};}
    let previous = current.filter(|&i| candidates.get(i).is_some_and(|c|c.active));
    if matches!(mode, 9..=11) && previous.is_some_and(|i| candidates[i].visible) {
        return TargetSelection {index: previous, assigned: true, changed: false};
    }
    let mut selected: Option<usize> = None;
    for (index, candidate) in candidates.iter().enumerate() {
        if candidate.participates() && !candidate.out_of_targetting && !candidate.excluded
            && selected.is_none_or(|previous| candidates[previous].score < candidate.score) {
            selected = Some(index);
        }
    }
    TargetSelection {index: selected, assigned: true, changed: previous != selected}
}

/// D263B8 的 binary64 乘数经 x87 计算后截断；保留 10/500 等输入的边界。
pub fn vision_limit(sight: i32) -> i32 {
    (i128::from(sight) * 3_152_519_739_159_347 / 2_251_799_813_685_248) as i32
}

/// 501842…5018D5 先处理失效目标，再检查独立重选间隔；无目标的一秒分支不阻止更短的声明间隔。
pub fn needs_reselection(
    present: bool,
    registered: bool,
    visible: bool,
    now: i32,
    last: i32,
    term: i32,
) -> bool {
    (!present && now >= last.wrapping_add(1000))
        || (present && (!registered || !visible))
        || (term != 0 && now >= last.wrapping_add(term))
}

/// 506BC0/506D90/50C140 对已过滤且保持世界顺序的等级、当前 HP、同队选中数各取极值；相等覆盖为后项。
pub fn extrema_indices(values: &[[i32; 3]]) -> [[Option<usize>; 2]; 3] {
    let mut result: [[Option<usize>; 2]; 3] = [[None; 2]; 3];
    for (index, value) in values.iter().enumerate() {
        for axis in 0..3 {
            if result[axis][0].is_none_or(|previous| value[axis] <= values[previous][axis]) {
                result[axis][0] = Some(index);
            }
            if result[axis][1].is_none_or(|previous| value[axis] >= values[previous][axis]) {
                result[axis][1] = Some(index);
            }
        }
    }
    result
}

/// 50220E…5026E0 使用源值的一半和两倍作有限插值，向零截断必须在累加前完成。
fn primary_bonus(source: i32, target: i32, mode: i32) -> i32 {
    let half = source / 2;
    let count = source.wrapping_mul(2).wrapping_sub(half);
    let value = target.wrapping_sub(half);
    match mode {
        1 => truncate_i32(interpolate_range(100., 1., value, count)),
        2 => truncate_i32(interpolate_range(1., 100., value, count)),
        _ => 0,
    }
}

impl Targeting {
    /// 原函数只求分数；候选过滤和同分顺序由 50EAE0 及对应极值生产者保留。
    pub fn score(&self, input: &TargetingInput) -> i32 {
        let mut score = if input.last_attacker { 100i32 } else { 0 };
        let sight = if input.sight == 0 { 640 } else { input.sight };
        score = score.wrapping_add(truncate_i32(interpolate_range(
            100.,
            0.,
            input.distance,
            vision_limit(sight),
        )));
        if (!input.right && input.target_x < input.source_x)
            || (input.right && input.target_x > input.source_x)
        {
            score = score.wrapping_add(truncate_i32(interpolate_range(
                100.,
                50.,
                input.y_distance,
                300,
            )));
        }
        score = score.wrapping_add(input.damage_from_target);
        for (i, mode) in self.extrema.iter().copied().enumerate() {
            if (mode == 1 && input.extrema[i * 2]) || (mode == 2 && input.extrema[i * 2 + 1]) {
                score = score.wrapping_add(100);
            }
        }
        for i in 0..4 {
            score = score.wrapping_add(primary_bonus(
                input.primary[i],
                input.target_primary[i],
                self.primary[i],
            ));
        }
        if self.speed {
            score = score.wrapping_add(primary_bonus(input.speed, input.target_speed, 1));
        }
        if self.downed {
            score = score.wrapping_add(if input.state == 4 { 100 } else { 1 });
        }
        for i in 0..4 {
            if self.elements[i] {
                score = score.wrapping_add(truncate_i32(interpolate_range(
                    100.,
                    1.,
                    input.elements[i].clamp(-100, 100),
                    100,
                )));
            }
        }
        for i in 0..18 {
            if self.statuses[i] && input.statuses & (1 << i) != 0 {
                score = score.wrapping_add(100);
            }
        }
        if self.appendage && input.has_appendage {
            score = score.wrapping_add(100);
        }
        score
    }
}

#[cfg(test)]
mod tests;
