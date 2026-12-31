//! 被动对象的尾迹和 663070、5BA390 单帧主体快照。每个被动对象只保留当前寿命内的 ANI 帧，不复制碰撞或攻击历史。
use crate::global::animation::{GetAnimationFrameIndex, SetAnimationFrameIndex};
use crate::global::object::GetYPos;
use super::*;
use crate::character::action_effects::FrameAfterimageParameters;
use std::collections::VecDeque;

pub(super) struct Snapshots {
    parameters: FrameAfterimageParameters,
    frames: VecDeque<Snapshot>,
}

struct Snapshot {
    path: String,
    clock: CNRDAnimation,
    position: [i32; 3],
    right: bool,
    started: i32,
}

impl Snapshot {
    /// 5BA050 不用声音和攻击资料作为同一帧的判断条件。
    fn same(&self, object: &PassiveObject) -> bool {
        self.position == object.position()
            && self.right == object.motion.right
            && self.path == object.animation_path()
            && object
                .animation
                .as_ref()
                .is_some_and(|clock| GetAnimationFrameIndex(clock) == GetAnimationFrameIndex(&self.clock))
    }
}

impl Snapshots {
    /// 5B9FF0 配置外部传入的寿命、颜色与取样周期。未取样时的第一帧立即生效。
    pub(super) fn new(parameters: FrameAfterimageParameters) -> Self {
        Self {
            parameters,
            frames: VecDeque::new(),
        }
    }

    /// 5BA570 每次最多记一帧，完全相同的末帧重设时钟；无效主体不记录。
    pub(super) fn advance(&mut self, object: &PassiveObject, now: i32) -> Result<()> {
        let p = self.parameters;
        while self
            .frames
            .front()
            .is_some_and(|snapshot| now.wrapping_sub(snapshot.started) >= p.duration)
        {
            self.frames.pop_front();
        }
        if p.interval == 0
            || self
                .frames
                .back()
                .is_some_and(|snapshot| now.wrapping_sub(snapshot.started) < p.interval)
        {
            return Ok(());
        }
        let Some(source) = &object.animation else {
            return Ok(());
        };
        let Some(frame) = GetAnimationFrameIndex(source) else {
            return Ok(());
        };
        if self
            .frames
            .back()
            .is_some_and(|snapshot| snapshot.same(object))
        {
            self.frames.pop_back();
        }
        let mut clock = source.clone();
        SetAnimationFrameIndex(&mut clock, frame)?;
        self.frames.push_back(Snapshot {
            path: object.animation_path().into(),
            clock,
            position: object.position(),
            right: object.motion.right,
            started: now,
        });
        Ok(())
    }
}
impl PassiveObject {
    /// 4A771B → 6A0B99、6A0BB9 的天启之珠落点只走地面回调。其余尾迹沿用物件绘制顺序，
    /// 各自维护采样、质量与时钟，直接交付原槽位，避免另一层重复采样或更改绘制顺序。
    pub fn visit_tails(
        &self,
        ground: bool,
        parent: [i32; 3],
        quality: usize,
        now: i32,
        mut visit: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        if ground {
            return self.draw_apocalypse_tails(now, visit);
        }
        self.draw_native_tail(quality, now, &mut visit)?;
        self.draw_g0_tail(quality, now, &mut visit)?;
        self.draw_piercing_trail(quality, now, &mut visit)?;
        self.draw_twin_footprint(now, &mut visit)?;
        self.draw_stinger_footprint(quality, now, &mut visit)?;
        self.draw_spiral_tail(parent, quality, now, visit)
    }

    /// 5BA6D0 第 2 模式按纵深分两遍，5BA313 第四项为零只用主体 ANI。快照的锚点不叠加主体抖动。
    pub fn visit_frame_afterimages(
        &self,
        front: bool,
        mut visit: impl FnMut(&str, &CNRDAnimation, [i32; 3], bool, [u8; 4]) -> Result<()>,
    ) -> Result<()> {
        let Some(samples) = self.object_afterimages() else {
            return Ok(());
        };
        let y = GetYPos(self);
        let mut sorted = Vec::new();
        for (i, sample) in samples.frames.iter().enumerate() {
            if (sample.position[1] > y) != front
                || i + 1 == samples.frames.len() && sample.same(self)
            {
                continue;
            }
            if let Some(color) = samples
                .parameters
                .color(self.last.wrapping_sub(sample.started))
            {
                sorted.push((sample, color));
            }
        }
        sorted.sort_by_key(|(sample, _)| sample.position[1]);
        for (sample, color) in sorted {
            visit(
                &sample.path,
                &sample.clock,
                sample.position,
                sample.right,
                color,
            )?;
        }
        Ok(())
    }
}
