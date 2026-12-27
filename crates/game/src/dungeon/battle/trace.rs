//! 810F80 与 861C01 的历史坐标供当前外观重画，不登记攻击、影子或独立动画。
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct History {
    samples: VecDeque<[i32; 3]>,
    next: i32,
}
impl History {
    /// 实例时钟从零启动，初次采样后，BC3BF0 才写入下一次间隔。
    pub(super) fn new(now: i32) -> Self {
        Self {
            next: now,
            ..Default::default()
        }
    }

    /// 810FD9 和 861C81 均调用 861DE0，在首节点前插入，满额先删除尾节点。长帧仅记录一次。
    pub(super) fn sample(&mut self, now: i32, position: [i32; 3], interval: i32, limit: usize) {
        if limit == 0 || now.wrapping_sub(self.next) < 0 {
            return;
        }
        self.next = now.wrapping_add(interval);
        self.samples.truncate(limit - 1);
        self.samples.push_front(position);
    }

    /// 80D700、861400 都按容量从 150 向下递减，伪装系数在转换到字节之前相乘。
    pub(super) fn layers(&self, limit: usize, fade: f32) -> Vec<([i32; 3], u8)> {
        self.samples
            .iter()
            .take(limit)
            .enumerate()
            .map_while(|(n, &pos)| {
                let alpha = (150. * (limit - n) as f32 / limit as f32 * fade) as u8;
                (alpha > 0).then_some((pos, alpha))
            })
            .collect()
    }
}
