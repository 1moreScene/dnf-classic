//! 动画只借用现有剪辑和实例。逻辑推进返回帧事件，纯表现推进不构造帧向量。
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    character::{
        action_entry::ActionMotion,
        lifecycle::MotionSnapshot,
        motion_player::{BodyMotion, CharacterMotionPlayer},
    },
    passive_object::{AttachedAnimation, WorldAnimation},
};
use anyhow::Result;
use std::sync::Arc;

/// A1119 已经解出的 ANI 可共享剪辑，每次创建仍分配独立播放状态。
pub fn CreateAnimation(clip: Arc<AnimationClip>, now: i32) -> Result<CNRDAnimation> {
    CNRDAnimation::new(clip, now)
}
/// A1012 保留主体动作标识，以便同一次查询也能定位装备层。
pub fn GetCurrentAnimation(player: &CharacterMotionPlayer) -> Option<(BodyMotion, &CNRDAnimation)> {
    player.getCurrentAnimation()
}
/// A1014 只查 CHR 额外动作表，空槽维持空值。
pub fn GetCustomAni(player: &CharacterMotionPlayer, index: usize) -> Option<BodyMotion> {
    player.body_motion(ActionMotion::Extra, index)
}
/// A1089 选择已有额外动作。重启、攻速与攻击资料仍在各自的原时点安装。
pub fn setCurrentAnimationFromCutomIndex(
    player: &mut CharacterMotionPlayer,
    index: usize,
) -> Result<()> {
    let body = GetCustomAni(player, index).ok_or_else(|| anyhow::anyhow!("job motion missing"))?;
    player.setCurrentAnimation(Some(body))
}
/// A1015 主体的完成链快照中，尚未选帧时为负一。
pub fn GetCurrentFrameIndex(body: &MotionSnapshot) -> i32 {
    body.frame
}
/// A1044 实例以空值表示尚未选帧，第一帧的编号为零。
pub fn GetAnimationFrameIndex(clock: &CNRDAnimation) -> Option<usize> {
    clock.GetCurrentFrameIndex()
}
/// A1237 读取本实例实际剪辑的帧数。
pub fn GetAniFrameNumber(clock: &CNRDAnimation) -> usize {
    clock.clip.frames.len()
}
/// A1038 AD8720 时长使用当前速度，保留局部重复。
pub fn GetDelaySum(clock: &CNRDAnimation) -> i32 {
    clock.scaled_duration_ms()
}
/// A1039 4D9A80 取实例累计经过时间，不以当前帧的起点作零点。
pub fn GetCurrentTime(clock: &CNRDAnimation) -> i32 {
    clock.elapsed_time()
}
/// A1040 AD6F00 累计指定帧之前的延迟并按速度换算。
pub fn GetFrameStartTime(clock: &CNRDAnimation, frame: i32) -> i32 {
    clock.GetFrameStartTime(frame)
}
/// A1045 ADA280 直接换帧，同帧不重复触发。
pub fn SetAnimationFrameIndex(clock: &mut CNRDAnimation, frame: usize) -> Result<()> {
    clock.setCurrentFrame(frame)
}
/// A1046 4C9620 按帧起点定位单个实例的时钟，附层由持有者决定如何同步。
pub fn SetAnimationCurrentTimeByFrame(
    clock: &mut CNRDAnimation,
    frame: i32,
    now: i32,
) -> Result<Vec<usize>> {
    clock.seek_to_frame(frame, now)
}
/// A1061 ADAF80 暂停时先推进，恢复不重置局部重复。
pub fn AnimationSetPause(clock: &mut CNRDAnimation, paused: bool, now: i32) -> Result<Vec<usize>> {
    clock.SetPause(paused, now)
}
/// A1062 查询实际时间轴的暂停位。
pub fn IsPause(clock: &CNRDAnimation) -> bool {
    clock.IsPause()
}
/// A1071 仅查询结束标志，不消费帧事件。
pub fn IsEnd(clock: &CNRDAnimation) -> bool {
    clock.IsEnd()
}
/// A1346 AD9BC0 只回绕本实例，保留翻转、阴影和速度。
pub fn Rewind(clock: &mut CNRDAnimation, now: i32) -> Result<()> {
    clock.restart(now)
}
/// A1043 ADABE0 逻辑调用方消费经过的全部帧，保留时钟倒退检查。
pub fn ProcAnimation(clock: &mut CNRDAnimation, now: i32) -> Result<Vec<usize>> {
    clock.advance(now)
}
/// A1024 主体的换帧由动作播放器同步声音和判定资料。
pub fn CurrentAnimationProc(player: &mut CharacterMotionPlayer, now: i32) -> Result<Vec<usize>> {
    player.advance(now)
}
/// A1154 纯显示实例不消费逻辑帧事件，仍使用同一时间轴。
pub fn AnimationProc(clock: &mut CNRDAnimation, now: i32) -> Result<()> {
    clock.advance_visual(now)
}
/// A1234 只改变当前实例的旋转增量，单位为弧度。
pub fn AddfRotateAngle(clock: &mut CNRDAnimation, radians: f32) {
    clock.setCurrentRotate(clock.rotation + radians);
}
/// A1235 AD7AA0 设置单个动画的弧度增量。
pub fn SetfRotateAngle(clock: &mut CNRDAnimation, radians: f32) {
    clock.setCurrentRotate(radians);
}
/// A1236 读取实例的增量，不包含 ANI 当前帧的固有角度。
pub fn GetAnifRotateAngle(clock: &CNRDAnimation) -> f32 {
    clock.rotation
}
/// A1050 对角色主体设置旋转，未选动作时沿用播放器处理。
pub fn SetCustomRotate(player: &mut CharacterMotionPlayer, radians: f32) {
    player.set_rotation(radians);
}
/// A1056 按持有者给出的有效附层视图计数。
pub fn AniLayerListSize(layers: &[AttachedAnimation]) -> usize {
    layers.len()
}
/// A1057 按现有附层顺序查询，越界不回退到主体。
pub fn getAniLayerListObject(
    layers: &[AttachedAnimation],
    index: usize,
) -> Option<&AttachedAnimation> {
    layers.get(index)
}
/// A1219 写入场景物件的绘制层，附层优先级独立。
pub fn SetEnumDrawLayer(object: &mut WorldAnimation, layer: dnf_pvf::town::Layer) {
    object.set_map_layer(layer);
}

/// A1041 调用者先选择实例帧，写入毫秒数，保留原来重启和同步其他层的时点。
pub fn SetFrameDelayTime(frame: &mut crate::animation::AnimationFrame, delay_ms: i32) {
    frame.delay_ms = delay_ms;
}

/// A1179 5A4E40 对应 4ED1BF 的实例比较。相同路径、共用剪辑或相同帧号都不能代替实例。
pub fn IsSameAni(first: &CNRDAnimation, second: &CNRDAnimation) -> bool {
    crate::global::object::isSameObject(first, second)
}

/// A1217 调整现有攻击框的三轴原点和尺寸。60 版 ADDBEB 对同轴两项采用相同的单精度取整。
pub fn SetAttackBoundingBoxSizeRate(boxes: &mut [[i32; 6]], scale: [f32; 3]) {
    for bounds in boxes {
        for (n, v) in bounds.iter_mut().enumerate() {
            *v = crate::physics::round_coordinate(*v as f32 * scale[n % 3]);
        }
    }
}

/// A1054 AD61F0 实际图像在当前帧的四侧距离。逻辑与客户端共用同一组修剪边、倍率和翻转规则。
pub fn GetAniRealImageSize(
    position: [i32; 2],
    trim: [i32; 2],
    size: [i32; 2],
    scale: [f32; 2],
    flip: i16,
) -> crate::passive_object::visibility::FrameBounds {
    crate::passive_object::visibility::FrameBounds::new(position, trim, size, scale, flip)
}

impl crate::passive_object::EffectClip {
    /// A1120 4A1690 取当前片段创建独立时钟、实例属性及登记序号，暂不加入地图队列。
    pub(crate) fn CreatePooledObject(
        &self,
        now: i32,
        position: [i32; 3],
        right: bool,
    ) -> Result<WorldAnimation> {
        self.instantiate(now, position, right)
    }
    /// A1121 51F090 直接加入场景的对象按创建位置排序，不随之后的角色移动重排。
    pub(crate) fn CreateDrawOnlyObject(
        &self,
        now: i32,
        position: [i32; 3],
        right: bool,
    ) -> Result<WorldAnimation> {
        let mut effect = self.CreatePooledObject(now, position, right)?;
        effect.independent = true;
        Ok(effect)
    }
    /// A1072 51F090 → 521B70 在独立对象上记录三轴差值，角色换动作不会撤销它。
    pub(crate) fn AddDrawOnlyAniFromParent(
        &self,
        now: i32,
        parent: [i32; 3],
        offset: [i32; 3],
        right: bool,
    ) -> Result<WorldAnimation> {
        let mut effect =
            self.CreateDrawOnlyObject(now, std::array::from_fn(|i| parent[i] + offset[i]), right)?;
        effect.follow_offset = Some(offset);
        Ok(effect)
    }
}

/// A1332 5B9FF0 实例化本版的帧残影参数，停止取样后仍按样本自己的寿命退出。
pub fn SetParameterOcularSpectrum(
    parameters: crate::character::action_effects::FrameAfterimageParameters,
) -> crate::character::action_effects::FrameAfterimages {
    crate::character::action_effects::FrameAfterimages::new(parameters)
}
/// A1312 ADE670 武器附层继承主体速度，回卷后保留到显式解除。层序由角色的有序层表保存。
pub(crate) fn AddLayerAnimation(clock: &mut CNRDAnimation, speed: f32, now: i32) -> Result<()> {
    clock.setSpeedRate(speed, now)?;
    clock.detach_on_finish = false;
    clock.seek_elapsed(0, now)?;
    Ok(())
}

/// A1215 8A5755、51F090 为本次场景登记指定相对插入的参照物。层内查找和缺失时的尾插由绘制队列统一处理。
pub fn AddObjectTarget(
    node: &mut WorldAnimation,
    reference: Option<crate::passive_object::GraphicReference>,
) {
    node.reference = reference;
}
