//! 663070、5BA390/570 的定时帧快照生产；现有 5BA150 绘制器消费这些无碰撞实例。
use crate::global::animation::{GetAnimationFrameIndex, GetCurrentAnimation, SetAnimationFrameIndex};
use crate::global::object::GetDirection;
use super::{Afterimage,CharacterRuntime};
use anyhow::Result;
use std::collections::VecDeque;

/// 5B9FF0 的寿命、取样间隔、RGB 时长及颜色，和主体 ANI 时间轴分开保存。
#[derive(Clone,Copy)]
pub struct FrameAfterimageParameters {
    pub duration:i32,
    pub interval:i32,
    pub rgb_ms:i32,
    pub colors:[[u8;4];2],
}

/// F5 仅停止新增，已有样本按 5BA490 耗尽后才结束附加对象。
pub struct FrameAfterimages {
    parameters:FrameAfterimageParameters,
    frames:VecDeque<Afterimage>,
    stopped:bool,
    last_sample:Option<i32>,
}

impl FrameAfterimages {
    /// 初次手动取样对应状态入口 5BA390；F0 保持未取样，下一次更新仍允许立即取样。
    pub fn new(parameters:FrameAfterimageParameters)->Self {
        Self{parameters,frames:VecDeque::new(),stopped:false,last_sample:None}
    }

    /// 5BA050 仅比较动画身份、帧号、XYZ 和朝向，不以声音、伤害或计时重复生成判定。
    fn same(frame: &Afterimage, r: &CharacterRuntime) -> bool {
        GetCurrentAnimation(&r.resources.motions).is_some_and(|(motion, clock)| {
            frame.motion == motion
                && GetAnimationFrameIndex(&frame.clock) == GetAnimationFrameIndex(clock)
                && frame.position == r.position()
                && frame.mirrored
                    == (GetDirection(&r.resources)
                        == crate::character::movement::MovementDirection::Left)
        })
    }

    /// 5BA390 替换相同的尾样本并刷新其创建时间，主体动画和攻击历史保持不变。
    pub fn capture(&mut self,r:&CharacterRuntime,layers:Vec<(i32,String,[u32;2])>)->Result<()> {
        let Some((motion,source))=GetCurrentAnimation(&r.resources.motions) else{return Ok(())};
        let Some(frame)=GetAnimationFrameIndex(source) else{return Ok(())};
        if self.frames.back().is_some_and(|a|Self::same(a,r)) {self.frames.pop_back();}
        let mut clock=source.clone();
        // 记录原 ANI 实例的翻转、缩放及旋转覆盖，绘制时只固定帧号，不重建声明默认值。
        SetAnimationFrameIndex(&mut clock, frame)?;
        self.frames.push_back(Afterimage {
            motion,
            clock,
            position: r.position(),
            mirrored: GetDirection(&r.resources)
                == crate::character::movement::MovementDirection::Left,
            layers,
            start: r.resources.now_ms,
            duration: self.parameters.duration,
            rgb_ms: self.parameters.rgb_ms,
            colors: self.parameters.colors,
        });
        Ok(())
    }

    /// 5BA570 每次派生更新最多取样一次；长帧不凭空补出期间未出现过的动作帧。
    pub fn advance(&mut self,r:&CharacterRuntime,layers:Vec<(i32,String,[u32;2])>)->Result<()> {
        let now=r.resources.now_ms;
        if !self.stopped && self.parameters.interval!=0
            && self.last_sample.is_none_or(|old|now.wrapping_sub(old)>=self.parameters.interval) {
            self.capture(r,layers)?;self.last_sample=Some(now);
        }
        while self.frames.front().is_some_and(|a|now.wrapping_sub(a.start)>=self.parameters.duration) {
            self.frames.pop_front();
        }
        Ok(())
    }

    /// 原 5BA0E0 不清除存活快照，取消或受击后的旧帧仍自行淡出。
    #[allow(non_snake_case)]
    pub fn endCreateSpectrum(&mut self) {
        self.stopped = true;
    }

    /// 5BA120 在停止取样且样本耗尽后解除，不能把停止与立即销毁合并。
    pub fn finished(&self)->bool {self.stopped&&self.frames.is_empty()}

    /// 5BA610/5BA6D0 只抑制与当前主体完全相同的最后一张快照。
    pub fn visible<'a>(&'a self,r:&'a CharacterRuntime)->impl Iterator<Item=&'a Afterimage> {
        self.frames.iter().enumerate().filter_map(move |(i,a)| {
            (!(i+1==self.frames.len()&&Self::same(a,r))).then_some(a)
        })
    }
}

#[cfg(test)]
#[path = "frame_afterimages_test.rs"]
mod tests;
