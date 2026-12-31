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

/// A1119 从非空动画片段创建独立的播放实例，以 `now` 为播放起点。
pub fn CreateAnimation(clip: Arc<AnimationClip>, now: i32) -> Result<CNRDAnimation> {
    CNRDAnimation::new(clip, now)
}
/// A1012 返回角色当前的主体动作标识和动画实例。尚未选择动作时返回 `None`。
pub fn GetCurrentAnimation(player: &CharacterMotionPlayer) -> Option<(BodyMotion, &CNRDAnimation)> {
    player.getCurrentAnimation()
}
/// A1014 按 CHR 额外动作表的索引查找已加载的主体动作标识。没有对应动作时返回 `None`。
pub fn GetCustomAni(player: &CharacterMotionPlayer, index: usize) -> Option<BodyMotion> {
    player.body_motion(ActionMotion::Extra, index)
}
/// A1089 将角色的主体动作切换到指定的 CHR 额外动作。动作缺失时报错，切换本身不会重播动画或替换攻击资料。
pub fn setCurrentAnimationFromCutomIndex(
    player: &mut CharacterMotionPlayer,
    index: usize,
) -> Result<()> {
    let body = GetCustomAni(player, index).ok_or_else(|| anyhow::anyhow!("job motion missing"))?;
    player.setCurrentAnimation(Some(body))
}
/// A1015 返回角色主体动作快照中的当前帧号，尚未选帧时返回 -1。
pub fn GetCurrentFrameIndex(body: &MotionSnapshot) -> i32 {
    body.frame
}
/// A1044 返回动画实例当前的帧号。首帧为 0，尚未选帧时返回 `None`。
pub fn GetAnimationFrameIndex(clock: &CNRDAnimation) -> Option<usize> {
    clock.GetCurrentFrameIndex()
}
/// A1237 返回动画片段包含的帧数，重复播放的帧只计一次。
pub fn GetAniFrameNumber(clock: &CNRDAnimation) -> usize {
    clock.clip.frames.len()
}
/// A1038 返回动画按当前速度完整播放一遍的时长（毫秒），包含片段内的局部重复。
pub fn GetDelaySum(clock: &CNRDAnimation) -> i32 {
    clock.scaled_duration_ms()
}
/// A1039 返回动画实例自播放起点以来已播放的毫秒数，包含当前帧之前的时间。
pub fn GetCurrentTime(clock: &CNRDAnimation) -> i32 {
    clock.elapsed_time()
}
/// A1040 返回指定帧在当前播放速度下的起始时间（毫秒），以动画开头为零点。
pub fn GetFrameStartTime(clock: &CNRDAnimation, frame: i32) -> i32 {
    clock.GetFrameStartTime(frame)
}
/// A1045 立即切换到指定动画帧。帧号越界时报错，重复选择当前帧不会再次触发换帧。
pub fn SetAnimationFrameIndex(clock: &mut CNRDAnimation, frame: usize) -> Result<()> {
    clock.setCurrentFrame(frame)
}
/// A1046 将动画时钟定位到指定帧的起点。暂停时立即选帧并返回进入的帧号，播放时等下次推进再选帧。
pub fn SetAnimationCurrentTimeByFrame(
    clock: &mut CNRDAnimation,
    frame: i32,
    now: i32,
) -> Result<Vec<usize>> {
    clock.seek_to_frame(frame, now)
}
/// A1061 暂停或恢复动画，返回切换过程中进入的帧号。重复设置同一状态时返回空列表。
pub fn AnimationSetPause(clock: &mut CNRDAnimation, paused: bool, now: i32) -> Result<Vec<usize>> {
    clock.SetPause(paused, now)
}
/// A1062 判断该动画实例当前是否暂停。
pub fn IsPause(clock: &CNRDAnimation) -> bool {
    clock.IsPause()
}
/// A1071 判断该动画实例是否已经播放结束。
pub fn IsEnd(clock: &CNRDAnimation) -> bool {
    clock.IsEnd()
}
/// A1346 让当前动画从指定时刻重新开始播放，保留播放速度、翻转和阴影设置。
pub fn Rewind(clock: &mut CNRDAnimation, now: i32) -> Result<()> {
    clock.restart(now)
}
/// A1043 将动画推进到指定时刻，按进入顺序返回本次经过的帧号，供调用方处理帧事件。时钟倒退时报错。
pub fn ProcAnimation(clock: &mut CNRDAnimation, now: i32) -> Result<Vec<usize>> {
    clock.advance(now)
}
/// A1024 推进角色当前的主体动画，处理帧声音并返回本次进入的帧号。未选择动作时返回空列表。
pub fn CurrentAnimationProc(player: &mut CharacterMotionPlayer, now: i32) -> Result<Vec<usize>> {
    player.advance(now)
}
/// A1154 将纯显示动画推进到指定时刻，无需处理帧事件。需要逐帧执行指令时使用 `ProcAnimation`。
pub fn AnimationProc(clock: &mut CNRDAnimation, now: i32) -> Result<()> {
    clock.advance_visual(now)
}
/// A1234 在动画实例已有的额外旋转角上再旋转指定弧度。
pub fn AddfRotateAngle(clock: &mut CNRDAnimation, radians: f32) {
    clock.setCurrentRotate(clock.rotation + radians);
}
/// A1235 设置动画实例相对于原始帧的额外旋转角，单位为弧度。
pub fn SetfRotateAngle(clock: &mut CNRDAnimation, radians: f32) {
    clock.setCurrentRotate(radians);
}
/// A1236 返回动画实例的额外旋转角（弧度），不含当前帧自身的角度。
pub fn GetAnifRotateAngle(clock: &CNRDAnimation) -> f32 {
    clock.rotation
}
/// A1050 设置角色当前主体动画的额外旋转角（弧度）。未选择动作时无效果。
pub fn SetCustomRotate(player: &mut CharacterMotionPlayer, radians: f32) {
    player.set_rotation(radians);
}
/// A1056 返回当前附层列表中的动画数量。
pub fn AniLayerListSize(layers: &[AttachedAnimation]) -> usize {
    layers.len()
}
/// A1057 按列表顺序取得指定下标的附层动画。下标越界时返回 `None`。
pub fn getAniLayerListObject(
    layers: &[AttachedAnimation],
    index: usize,
) -> Option<&AttachedAnimation> {
    layers.get(index)
}
/// A1219 指定场景动画所在的地图绘制层，不改变动画内部的附层顺序。
pub fn SetEnumDrawLayer(object: &mut WorldAnimation, layer: dnf_pvf::town::Layer) {
    object.set_map_layer(layer);
}

/// A1041 设置指定动画帧的显示时长，单位为毫秒。
pub fn SetFrameDelayTime(frame: &mut crate::animation::AnimationFrame, delay_ms: i32) {
    frame.delay_ms = delay_ms;
}

/// A1179 判断两个引用是否指向同一动画实例。共用片段的独立实例返回假。
pub fn IsSameAni(first: &CNRDAnimation, second: &CNRDAnimation) -> bool {
    crate::global::object::isSameObject(first, second)
}

/// A1217 分别按 X、Y、Z 轴的倍率缩放所有攻击框，同时调整每个框的起点和尺寸。
pub fn SetAttackBoundingBoxSizeRate(boxes: &mut [[i32; 6]], scale: [f32; 3]) {
    for bounds in boxes {
        for (n, v) in bounds.iter_mut().enumerate() {
            *v = crate::physics::round_coordinate(*v as f32 * scale[n % 3]);
        }
    }
}

/// A1054 返回当前帧实际图像各边相对锚点的距离，包含裁剪偏移、缩放和翻转的影响。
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
    /// A1120 在指定位置和朝向创建独立计时的场景动画，返回尚未加入场景队列的实例。
    pub(crate) fn CreatePooledObject(
        &self,
        now: i32,
        position: [i32; 3],
        right: bool,
    ) -> Result<WorldAnimation> {
        self.instantiate(now, position, right)
    }
    /// A1121 创建仅用于绘制的独立场景动画。默认停留在创建位置，不跟随角色移动。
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
    /// A1072 创建跟随父对象移动的纯显示动画，保持指定的三轴偏移，角色换动作时仍可继续显示。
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

/// A1332 按指定参数创建帧残影效果。停止采集新残影后，已有残影各自显示到寿命结束。
pub fn SetParameterOcularSpectrum(
    parameters: crate::character::action_effects::FrameAfterimageParameters,
) -> crate::character::action_effects::FrameAfterimages {
    crate::character::action_effects::FrameAfterimages::new(parameters)
}
/// A1312 将附层动画重置到起点并设为指定的播放速度。播放结束后仍保留该层，直到显式移除。
pub(crate) fn AddLayerAnimation(clock: &mut CNRDAnimation, speed: f32, now: i32) -> Result<()> {
    clock.setSpeedRate(speed, now)?;
    clock.detach_on_finish = false;
    clock.seek_elapsed(0, now)?;
    Ok(())
}

/// A1215 指定场景动画在同一绘制层内的排序参照对象。未指定或找不到参照时排在层末。
pub fn AddObjectTarget(
    node: &mut WorldAnimation,
    reference: Option<crate::passive_object::GraphicReference>,
) {
    node.reference = reference;
}
