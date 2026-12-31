//! DC0590 的 CNDrawFootprint。6 个初始化参数中，这里只接入距离、随方向旋转、倒序、顺序与随机取帧组合。
use crate::global::animation::{AnimationProc, IsEnd, SetfRotateAngle};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::character::action_effects::CNDrawTail;
use crate::random::{SeededRandom, next_time_random};

/// 每个轨迹保留自己的位置、动画时钟与视觉随机序列，不参与战斗抽样。
pub(in crate::passive_object) struct CNDrawFootprint {
    frames: Vec<WorldAnimation>,
    first_angle: f32,
    random: SeededRandom,
    cycle: Option<(usize, Vec<f32>)>,
}

impl CNDrawFootprint {
    /// 66DA50、87E1B0 的首次方向；后续方向随点的屏幕投影变化。
    pub(in crate::passive_object) fn new(first_angle: f32, random: SeededRandom) -> Self {
        Self {
            frames: Vec::new(),
            first_angle,
            random,
            cycle: None,
        }
    }

    /// 87E190 的索引从 -1 开始，87E1B0 的第一个参数为零时循环取样，角度保留每份模板的 AD8EB0 偏移。
    pub(in crate::passive_object) fn ordered(
        first_angle: f32,
        random: SeededRandom,
        rotations: Vec<f32>,
    ) -> Self {
        let mut result = Self::new(first_angle, random);
        result.cycle = Some((0, rotations));
        result
    }

    /// 87F570…87F925 距离严格大于间距才插入，BC7400 逐轴插值再向零截断，每次只新增一个点。
    fn sample(
        &mut self,
        point: [i32; 3],
        spacing: i32,
        now: i32,
        clips: &[EffectClip],
    ) -> Result<()> {
        let (position, angle) = if let Some(last) = self.frames.last() {
            let prev = last.position;
            let distance = CNDrawTail::distance(prev, point);
            if distance <= spacing {
                return Ok(());
            }
            let next = std::array::from_fn(|i| {
                GetUniformVelocity(prev[i] as f32, point[i] as f32, spacing, distance)
            });
            let y = (prev[1] - prev[2]) - (next[1] - next[2]);
            // D48D70 是单精度 3.14。
            let angle = (crate::global::math::Atan2(f64::from(y), f64::from(next[0] - prev[0]))
                + f64::from(f32::from_bits(0x4048_f5c3))) as f32;
            (next, angle)
        } else {
            (point, self.first_angle)
        };
        let (slot, offset) = if let Some((next, angles)) = &mut self.cycle {
            anyhow::ensure!(!clips.is_empty() && !angles.is_empty() && angles.len().is_multiple_of(clips.len()), "invalid footprint templates");
            let pair = (*next % clips.len(), angles[*next]);
            *next = (*next + 1) % angles.len();
            pair
        } else {
            (next_time_random(None, &mut self.random, &mut || now as u32) as usize % clips.len(), 0.)
        };
        let mut frame = clips[slot].CreatePooledObject(now, position, true)?;
        SetfRotateAngle(&mut frame.animation, angle + offset);
        self.frames.push(frame);
        Ok(())
    }

    /// 87E3B0 先回收已结束的节点，87E210 按标志零倒序绘制；分离后仅推进已留下的烟。
    pub(in crate::passive_object) fn draw(
        &mut self,
        point: Option<[i32; 3]>,
        spacing: i32,
        now: i32,
        clips: &[EffectClip],
        mut draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        if let Some(pos) = point {
            self.sample(pos, spacing, now, clips)?;
        }
        self.frames.retain(|f| !IsEnd(&f.animation));
        for (i, frame) in self.frames.iter_mut().enumerate().rev() {
            AnimationProc(&mut frame.animation, now)?;
            draw(i, frame)?;
        }
        Ok(())
    }
}
