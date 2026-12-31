//! 4F0D40、4F5FB0、882020。准星由本机角色控制，指向世界坐标，攻击对象自行同步最终落点。
use crate::global::animation::{IsEnd, ProcAnimation};
use crate::global::object::IsMyControlObject;
use super::{
    equipment_effects::object_in_range, movement::MovementDirection, runtime::CharacterRuntime,
};
use crate::{
    jobs::player::StationaryEffect,
    passive_object::EffectClip,
    physics::{MotionAxis, round_coordinate},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

#[derive(Default)]
pub(super) struct TargetCursor {
    clips: Vec<EffectClip>,
    gunner: bool,
    current: Option<Mark>,
}
struct Mark {
    axes: [MotionAxis; 2],
    speed: [i32; 2],
    radius: i32,
    scale: f32,
    enabled: bool,
    vanishing: bool,
    layers: Vec<StationaryEffect>,
}

impl Mark {
    /// 882280 换用当前明暗对应的消失动作，旧的移动和激活附层立即终止。
    fn body(&mut self, clip: &EffectClip, now: i32) -> Result<()> {
        self.layers.clear();
        self.attach(clip, now)
    }
    /// 882300 准星独立于人物朝向，所有附层共享同一坐标。
    fn attach(&mut self, clip: &EffectClip, now: i32) -> Result<()> {
        let [x, y] = self.position();
        self.layers.push(StationaryEffect {
            behind_body: false,
            slot: None,
            clip_ground: false,
            variation: [0; 2],
            path: clip.path.into(),
            animation: clip.start(now)?,
            mirrored: false,
            position: [x, y, 0],
        });
        Ok(())
    }
    /// 4E48A0 取整数坐标，物理实例保留亚像素位置。
    fn position(&self) -> [i32; 2] {
        self.axes.map(|a| round_coordinate(a.position))
    }
    /// 882090 先走上一帧速度再读新方向。882020 拒绝超出主人半径的整步，另一轴仍可移动。
    fn step(&mut self, elapsed: i32, owner: [i32; 3], input: [MovementDirection; 2]) -> Result<()> {
        for axis in 0..2 {
            let [x, y] = self.position();
            let mut point = [x, y, 0];
            let radius = self.radius;
            let mut pass = |n| {
                point[axis] = n;
                radius == 0 || object_in_range(owner, point, radius)
            };
            self.axes[axis].advance(elapsed, Some(&mut pass))?;
            let sign = match input[axis] {
                MovementDirection::Left | MovementDirection::Up => -1.,
                MovementDirection::Right | MovementDirection::Down => 1.,
                MovementDirection::Stopped => 0.,
            };
            let diagonal = if input[1 - axis] != MovementDirection::Stopped {
                0.8
            } else {
                1.
            };
            self.axes[axis].velocity = sign * self.speed[axis] as f32 * diagonal;
        }
        Ok(())
    }
}

impl CharacterRuntime {
    /// 4F6072、8826C4..882794 法师共用五个原动作，神枪手专用的另一路不在此登记。
    pub(crate) fn load_target_cursor(&mut self, a: &Archive) -> Result<()> {
        if self.target_cursor.clips.is_empty() {
            self.target_cursor.clips = [
                "common/commoneffect/animation/aimpointmark.ani",
                "common/commoneffect/animation/aimpointmarkdisable.ani",
                "common/commoneffect/animation/aimpointmarkvanish.ani",
                "common/commoneffect/animation/aimpointmarkdisablevanish.ani",
                "common/commoneffect/animation/aimpointmarkenable.ani",
            ]
            .into_iter()
            .map(|p| EffectClip::load(a, p))
            .collect::<Result<_>>()?;
        }
        Ok(())
    }
    /// 4F6022…4F605A 仅替换 CNGunner 的基本动作，保留公共禁用和消失动画。
    pub(crate) fn load_gunner_target_cursor(&mut self, a: &Archive) -> Result<()> {
        self.load_target_cursor(a)?;
        if !self.target_cursor.gunner {
            self.target_cursor.clips[0] = EffectClip::load(
                a, "common/commoneffect/animation/gunneraimpointmark.ani",
            )?;
            self.target_cursor.gunner = true;
        }
        Ok(())
    }
    /// 4F0D40 的五项实参按原顺序，观战与接收端只显示实际生成的攻击。
    /// A708 保留 60 的横纵独立速度。0627 少一个参数，未借其推定同速。
    #[allow(non_snake_case)]
    pub(crate) fn AddAimPointMark(
        &mut self,
        x: i32,
        y: i32,
        sx: i32,
        sy: i32,
        radius: i32,
    ) -> Result<()> {
        if !IsMyControlObject(self) {
            return Ok(());
        }
        ensure!(radius >= 0, "invalid aim radius");
        let mut mark = Mark {
            axes: [x, y].map(|v| MotionAxis {
                position: v as f32,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            }),
            speed: [sx, sy],
            radius,
            scale: 1.,
            enabled: true,
            vanishing: false,
            layers: Vec::new(),
        };
        mark.attach(
            self.target_cursor
                .clips
                .first()
                .context("aim mark not loaded")?,
            self.resources.now_ms,
        )?;
        // 4F6050 向主动画实例写入水平展开，同时覆盖当前帧缓存。
        if self.target_cursor.gunner {
            mark.layers[0].animation.set_flip_type(1);
        }
        self.target_cursor.current = Some(mark);
        Ok(())
    }
    /// 4E48A0 一次解析横纵坐标。先查 APC 存活目标，再取本地准星，最后用调用者给出的坐标。
    /// A710、A711 共用该结果。命中或中断后的撤销时机仍由技能状态决定。
    pub(crate) fn aim_point(
        &self,
        scene: &[crate::action::Candidate],
        apc: Option<&crate::action::Candidate>,
        fallback: [i32; 2],
    ) -> [i32; 2] {
        apc.and_then(|actor| actor.ai_target)
            .and_then(|key| scene.iter().find(|target| target.key == key && target.alive))
            .map(|target| [target.position[0], target.position[1]])
            .or_else(|| self.cursor_position())
            .unwrap_or(fallback)
    }

    /// 4E48A0 正在消失的标记不再参与选点。
    pub fn cursor_position(&self) -> Option<[i32; 2]> {
        self.target_cursor
            .current
            .as_ref()
            .filter(|m| !m.vanishing)
            .map(Mark::position)
    }
    /// 882450 以 150 像素对应原始直径。绘制参数为绝对比例，故不会重复乘上前一帧的缩放。
    pub(crate) fn set_target_cursor_size(&mut self, diameter: i32) -> Result<()> {
        ensure!(diameter >= 0, "invalid target diameter");
        if let Some(mark) = &mut self.target_cursor.current {
            mark.scale = diameter as f32 * (1. / 150.);
        }
        Ok(())
    }
    /// +1F4 的缩放同时作用于准星主体和全部附层。
    pub fn cursor_scale(&self) -> f32 {
        self.target_cursor.current.as_ref().map_or(1., |m| m.scale)
    }
    /// 882300 禁用只切换动作，光标仍会按 882090 移动。
    pub(crate) fn set_target_cursor_enabled(&mut self, enabled: bool) -> Result<()> {
        let Some(mark) = &mut self.target_cursor.current else {
            return Ok(());
        };
        if mark.vanishing || mark.enabled == enabled {
            return Ok(());
        }
        mark.enabled = enabled;
        let now = self.resources.now_ms;
        let clips = &self.target_cursor.clips;
        mark.body(&clips[usize::from(!enabled)], now)?;
        if enabled {
            if self.target_cursor.gunner {
                mark.layers[0].animation.set_flip_type(1);
            }
            // 882342、88236A、882392 三次传入同一个 ETC3 槽，实例只保留一个激活动画。
            mark.attach(&clips[4], now)?;
            self.resources.play("THUNDERC_TARGET");
        }
        Ok(())
    }
    /// 4E47E0 请求消失时即撤销选点，消失动作由下一帧正常进入，避免过图时再申请场景资源。
    #[allow(non_snake_case)]
    pub(crate) fn RemoveAimPointMark(&mut self) {
        if let Some(mark) = &mut self.target_cursor.current
            && !mark.vanishing
        {
            mark.vanishing = true;
            mark.layers.clear();
        }
    }
    /// 8820AE 只在消失动作结束后释放，独立短附层不能延长主体寿命。
    pub(crate) fn advance_target_cursor(&mut self, elapsed: i32) -> Result<()> {
        let owner = self.position();
        let now = self.resources.now_ms;
        let Some(mark) = &mut self.target_cursor.current else {
            return Ok(());
        };
        if mark.vanishing {
            if mark.layers.is_empty() {
                mark.body(
                    &self.target_cursor.clips[if mark.enabled { 2 } else { 3 }],
                    now,
                )?;
            }
        } else {
            mark.step(elapsed, owner, self.resources.input_directions)?;
        }
        let [x, y] = mark.position();
        for layer in &mut mark.layers {
            layer.position = [x, y, 0];
            ProcAnimation(&mut layer.animation, now)?;
        }
        if mark.vanishing && IsEnd(&mark.layers[0].animation) {
            self.target_cursor.current = None;
        } else if mark.layers.get(1).is_some_and(|e| IsEnd(&e.animation)) {
            mark.layers.truncate(1);
        }
        Ok(())
    }
    /// 准星与普通独立动画共享画面裁剪、帧缓存和局部重绘。
    pub fn cursor_effects(&self) -> impl Iterator<Item = &StationaryEffect> {
        self.target_cursor
            .current
            .iter()
            .flat_map(|mark| mark.layers.iter())
    }
    /// 地图切换时直接释放准星，防止消失图跨房间。
    pub(crate) fn drop_target_cursor(&mut self) {
        self.target_cursor.current = None;
    }
}


#[cfg(test)]
#[path = "target_cursor_test.rs"]
mod tests;
