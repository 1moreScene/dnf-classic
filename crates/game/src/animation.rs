//! 原动画时间、帧与碰撞数据消费者；窗口渲染和职业逻辑共同读取当前帧。
use crate::global::animation::GetAniFrameNumber;
pub mod bounds;
use crate::numeric::truncate_i32;
use anyhow::{Context, Result, ensure};
use dnf_pvf::ani::{Animation, Value};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};

/// 按公共 4A2510 的往返周期计算阶段，供施放失败、光束与自身脚底光圈共同使用。
pub fn triangle_phase(elapsed_ms: u64, half_period: u64) -> Result<u64> {
    ensure!(half_period > 0, "zero animation half period");
    let period = half_period
        .checked_mul(2)
        .context("animation period overflow")?;
    let phase = elapsed_ms % period;
    Ok(if phase < half_period {
        phase
    } else {
        period - phase
    })
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AnimationFrame {
    /// ANI 参数 7 的横向比例。ADDC40 用它作为两个碰撞框表的旧倍率。
    #[serde(skip)]
    pub image_rate_x: Option<f32>,
    /// AD8030 返回的帧记录 +54。未被创建函数改写的帧继续使用该帧原有的 ANI 参数。
    #[serde(skip)]
    pub flip_override: Option<i16>,
    pub delay_ms: i32,
    pub loop_target: Option<usize>,
    pub loop_repetitions: i32,
    pub flag: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    #[serde(default)]
    pub damage_type: Option<i16>,
    pub attack_boxes: Vec<[i32; 6]>,
    pub damage_boxes: Vec<[i32; 6]>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AnimationClip {
    pub frames: Vec<AnimationFrame>,
    pub looping: bool,
}
impl AnimationClip {
    /// 5DD030 和 6A16F1 均在播放前只写指定帧。调用者持有本组独立的剪辑，其他用途仍读原档。
    pub(crate) fn set_frame_flip_type(
        &mut self,
        frames: std::ops::Range<usize>,
        flip: i16,
    ) -> Result<()> {
        for frame in self
            .frames
            .get_mut(frames)
            .context("invalid animation flip range")?
        {
            frame.flip_override = Some(flip);
        }
        Ok(())
    }

    /// 4DBD90 仅复制两套 ANI 都有的帧延迟；附层尾部和帧数量仍来自该层声明。
    pub fn copy_frame_delays_from(&mut self, owner: &Self) {
        for (target,source) in self.frames.iter_mut().zip(&owner.frames) {
            target.delay_ms=source.delay_ms;
        }
    }
    /// ADDBEB、ADDC08 将同一个动画实例的攻击框和受击框按显示倍率取整。
    pub(crate) fn scale_boxes(&mut self, scale: f32) {
        if scale == 1. {
            return;
        }
        for frame in &mut self.frames {
            frame.image_rate_x = Some(frame.image_rate_x.unwrap_or(1.) * scale);
            crate::global::animation::SetAttackBoundingBoxSizeRate(&mut frame.attack_boxes, [scale; 3]);
            for bounds in &mut frame.damage_boxes {
                for value in bounds {
                    *value = crate::physics::round_coordinate(*value as f32 * scale);
                }
            }
        }
    }

    /// 直接解释原 ANI 的延迟、局部循环及三维框，图像参数仍由 ANI 结构保留。
    pub fn from_animation(source: &Animation) -> Result<Self> {
        let mut looping = false;
        for parameter in &source.global_parameters {
            if let (0, Value::Byte(value)) = (parameter.code, &parameter.value) {
                looping = *value != 0;
            }
        }
        let mut loop_start = None;
        let mut frames = Vec::new();
        for frame in &source.frames {
            let mut result = AnimationFrame {
                image_rate_x: None,
                flip_override: None,
                delay_ms: 0,
                loop_target: None,
                loop_repetitions: -1,
                flag: None,
                shadow: frame.shadow_override(),
                sound: None,
                damage_type: None,
                attack_boxes: Vec::new(),
                damage_boxes: Vec::new(),
            };
            for parameter in &frame.boxes {
                match (parameter.code, &parameter.value) {
                    (14, Value::Bounds(value)) => result.damage_boxes.push(*value),
                    (15, Value::Bounds(value)) => result.attack_boxes.push(*value),
                    _ => {}
                }
            }
            for parameter in &frame.parameters {
                match (parameter.code, &parameter.value) {
                    (7, Value::FloatBits(v)) => result.image_rate_x = Some(f32::from_bits(v[0])),
                    (12, Value::Int(value)) => result.delay_ms = *value,
                    (13, Value::Short(value)) => result.damage_type = Some(*value),
                    // ADC027：二进制 ANI 零长度不覆盖前面的声音参数。
                    (16, Value::String(value))
                        if !value.bytes.is_empty() || source.text_encoding.is_some() =>
                    {
                        result.sound = Some(
                            value
                                .text
                                .clone()
                                .ok_or_else(|| anyhow::anyhow!("invalid ANI sound"))?,
                        );
                    }
                    (23, Value::Int(value)) => result.flag = Some(*value as i16),
                    (25, Value::Empty) => loop_start = Some(frames.len()),
                    (26, _) => {
                        result.loop_target = loop_start.take();
                        result.loop_repetitions = parameter.loop_repetitions()?;
                    }
                    _ => {}
                }
            }
            frames.push(result);
        }
        ensure!(!frames.is_empty(), "ANI has no frames");
        Ok(Self { frames, looping })
    }
    /// 原 AD8630 的声明总时长，包括原局部循环累计顺序与整数位溢出。
    pub fn duration_ms(&self) -> i32 {
        let mut total = 0_i32;
        for (index, frame) in self.frames.iter().enumerate() {
            let mut duration = frame.delay_ms;
            if let Some(start) = frame.loop_target {
                if start <= index {
                    for repeated in &self.frames[start..=index] {
                        duration = duration.wrapping_add(repeated.delay_ms);
                    }
                }
                duration = duration.wrapping_mul(frame.loop_repetitions);
            }
            total = total.wrapping_add(if duration < 0 { i32::MAX } else { duration });
        }
        if total < 0 { i32::MAX } else { total }
    }
}

/// 原 CNRDAnimation::checkCurrentFrame 日志确认类名；公共帧推进见 ADA970/ADA280。
#[derive(Clone, Debug)]
pub struct CNRDAnimation {
    pub clip: Arc<AnimationClip>,
    pub frame: Option<usize>,
    pub finished: bool,
    pub speed_percent: f32,
    /// AD7B20 对当前帧和全部后续帧写入同一横纵缩放，不能改写共享的 ANI。
    pub image_rate: Option<[f32; 2]>,
    /// ACT 改变尺寸前的碰撞框，供插值和效果结束时复用。
    size_source: Option<Arc<AnimationClip>>,
    /// 4BA080 覆盖本实例所有帧的 FLIP TYPE，与角色朝向无关。
    pub flip_type: Option<i16>,
    /// +104 第五参存入挂接节点 +18。4A755F、4A767A 只屏蔽随主体朝向的镜像。
    pub ignore_parent_direction: bool,
    /// AD79D0 取掩码 FF000000 时只替换当前动画实例的透明度，原 ANI 与其他实例不变。
    pub alpha_override: Option<u8>,
    /// 649965 对当前帧已经插值的透明度乘以实例比例，保留原 ANI 的淡入淡出。
    pub alpha_rate: Option<u8>,
    /// AD8140 同时覆盖每帧 +24 和当前缓存 +90 的 GRAPHIC EFFECT，实例间互不影响。
    pub graphic_effect: Option<i16>,
    /// AD8030 按帧覆写颜色时，若各帧值相同则只在实例中保留这一份。
    pub rgb_override: Option<[u8;3]>,
    /// +104 第七参只控制附层是否在动画结束后卸下。为零时保持末帧，等待 +108 显式解除。
    pub(crate) detach_on_finish:bool,
    /// 80D320 修改各帧 IMAGE POS 的纵向分量，实例偏移不得污染共享 ANI。
    pub image_position_offset: [i32; 2],
    /// ADA3AF 只有实际进入过的帧能改写 +168 的阴影位。
    pub shadow_override: Option<bool>,
    /// AD7AA0 的实例旋转增量，单位为弧度，独立于共享帧数据。
    pub rotation: f32,
    /// AD8030 修改全部帧的 +18 时使用实例倍率，避免复制共享 ANI 中的每一个帧。
    pub rotation_multiplier: f32,
    pub loop_remaining: i32,
    pub frame_start_ms: i32,
    pub frame_end_ms: i32,
    start_ms: i32,
    last_ms: i32,
    /// AD8290 只保留当前帧的已播放标记，每个实例独立。
    sound_frame: Option<usize>,
    paused: bool,
    /// 受击的物理阶段帧上限。暂停恢复的时间定位也遵守当前上限。
    pub(crate) phase_end: Option<usize>,
}
#[allow(non_snake_case)]
impl CNRDAnimation {
    /// 缩放后的碰撞框属于当前实例，声明匹配仍按原剪辑身份判断。
    pub(crate) fn source_clip(&self) -> &Arc<AnimationClip> {
        self.size_source.as_ref().unwrap_or(&self.clip)
    }

    /// 换装产生新的未缩放框表，保留动作时钟和正在生效的尺寸。
    pub(crate) fn replace_instance_clip(&mut self, clip: Arc<AnimationClip>) {
        let resized = self.size_source.take().is_some();
        self.clip = clip;
        if resized {
            self.set_action_size(self.image_rate.map(|rate| rate[0]));
        }
    }

    /// A260 AD7B20 实例保存横纵图像倍率，绘制每帧应用。此写入不改命中框或共享素材。
    pub(crate) fn setImageRate(&mut self, rate: [f32; 2]) {
        self.image_rate = Some(rate);
    }

    /// A288 改单实例的帧延迟，先校验帧号再分离共享片段。附层同步仍由调用方决定。
    pub(crate) fn setFrameDelay(&mut self, index: usize, delay: i32) -> Result<()> {
        ensure!(index < self.clip.frames.len(), "animation frame out of range");
        let frame = &mut Arc::make_mut(&mut self.clip).frames[index];
        crate::global::animation::SetFrameDelayTime(frame, delay);
        Ok(())
    }

    /// A278 ADAB10 取当前播放段剩余局部循环次数。负一表示尚未从帧装入。
    pub fn getRangeLoopCount(&self) -> i32 {
        self.loop_remaining
    }

    /// A289 AD7AA0 对单实例设置弧度，子层遍历由持有附层的对象处理。
    pub(crate) fn setCurrentRotate(&mut self, radians: f32) {
        self.rotation = radians;
    }

    /// ADDC40 覆盖各帧横纵比例，按新旧比调整攻击框、受击框。始终从原框取整，
    /// 避免逐帧整数舍入吞掉小幅变化。每个动作只在第一次修改时复制剪辑。
    pub(crate) fn set_action_size(&mut self, size: Option<f32>) {
        let Some(size) = size else {
            if let Some(source) = self.size_source.take() {
                self.clip = source;
                self.image_rate = None;
            }
            return;
        };
        self.resizeAbsolute(size);
    }

    /// A261 ADDC40 已核对的等比动作分支。按原始帧的倍率同步缩放攻击框与受击框。
    fn resizeAbsolute(&mut self, size: f32) {
        if self.image_rate == Some([size; 2]) && self.size_source.is_some() {
            return;
        }
        self.setImageRate([size; 2]);
        let source = self.size_source.get_or_insert_with(|| self.clip.clone());
        for (frame, base) in Arc::make_mut(&mut self.clip).frames.iter_mut().zip(&source.frames) {
            let old = base.image_rate_x.unwrap_or(1.);
            if old == 0. {
                continue;
            }
            let ratio = size / old;
            let boxes = frame.attack_boxes.iter_mut().chain(&mut frame.damage_boxes);
            let original = base.attack_boxes.iter().chain(&base.damage_boxes);
            for (bounds, values) in boxes.zip(original) {
                *bounds = values.map(|v| crate::physics::round_coordinate(v as f32 * ratio));
            }
        }
    }

    /// 4BA080 同时写入当前帧和各帧的 +54。共享剪辑只读，通过实例覆盖实现。
    pub fn set_flip_type(&mut self, flip: i16) {
        self.flip_type = Some(flip);
    }
    /// 4BA080 后写入时覆盖整段，普通换帧则以本帧 +54 为准。绘制和可见性均从同一帧取值。
    pub fn current_flip_type(&self) -> Option<i16> {
        self.flip_type
            .or_else(|| self.clip.frames.get(self.frame.unwrap_or(0))?.flip_override)
    }
    /// AD830D..AD8402 在同步附层时只消费当前帧的声音。跳过的帧不补播，离开后可再次触发。
    pub(crate) fn take_frame_sound(&mut self) -> Option<&str> {
        let frame = self.frame?;
        if self.sound_frame == Some(frame) {
            return None;
        }
        let tag = self.clip.frames[frame].sound.as_deref().filter(|s| !s.is_empty());
        self.sound_frame = tag.map(|_| frame);
        tag
    }
    /// 查询原实例的暂停状态，命中暂停结束后恢复进入暂停前的状态。
    pub fn IsPause(&self) -> bool {
        self.paused
    }
    /// 创建尚未选帧的实例；原首次检查在相对时间零处选择首帧。
    pub fn new(clip: Arc<AnimationClip>, now_ms: i32) -> Result<Self> {
        ensure!(!clip.frames.is_empty(), "animation has no frames");
        Self::from_action(clip, now_ms)
    }
    /// AE4D40 → AD9BC0 重置 ACT 主体。即使 ADE024 没有装入帧，也先清除结束位。
    pub(crate) fn from_action(clip: Arc<AnimationClip>, now_ms: i32) -> Result<Self> {
        ensure!(
            clip.frames.iter().all(|frame| frame
                .loop_target
                .is_none_or(|index| index < clip.frames.len())),
            "animation loop target out of range"
        );
        Ok(Self {
            clip,
            frame: None,
            finished: false,
            speed_percent: 100.0,
            image_rate: None,
            size_source: None,
            flip_type: None,
            ignore_parent_direction: false,
            image_position_offset: [0; 2],
            alpha_override: None,
            alpha_rate: None,
            graphic_effect: None,
            rgb_override: None,
            detach_on_finish:true,
            shadow_override: None,
            rotation: 0.,
            rotation_multiplier: 1.,
            loop_remaining: -1,
            frame_start_ms: 0,
            frame_end_ms: 0,
            start_ms: now_ms,
            last_ms: now_ms,
            sound_frame: None,
            paused: false,
            phase_end: None,
        })
    }
    /// 6CC058 按有符号短整数传速，ADE176…ADE192 只将零改为 1。负延迟不能用于无限循环。
    fn checked_speed(&self, speed: f32) -> Result<f32> {
        ensure!(
            speed.is_finite() && (speed >= 0. || !self.isLoop()),
            "invalid animation speed"
        );
        Ok(if speed == 0. { 1. } else { speed })
    }
    /// 设置新实例的初始速度。运行中的速度变化使用 setSpeedRate 保持原时钟与重复数。
    pub fn set_speed(&mut self, speed_percent: f32) -> Result<()> {
        ensure!(
            self.frame.is_none() && self.last_ms == self.start_ms,
            "initial animation speed requires an unstarted timeline"
        );
        self.speed_percent = self.checked_speed(speed_percent)?;
        Ok(())
    }
    /// 原 ADE170：差值超过相对容差才改变速度，按旧速/新速换算已缓存时间后重新选择帧。
    pub fn setSpeedRate(&mut self, speed_percent: f32, now_ms: i32) -> Result<Vec<usize>> {
        let speed_percent = self.checked_speed(speed_percent)?;
        let new = f64::from(speed_percent);
        if (new - f64::from(self.speed_percent)).abs() <= new.abs() * f64::from(f32::EPSILON) {
            return Ok(Vec::new());
        }
        ensure!(
            now_ms.wrapping_sub(self.last_ms) >= 0,
            "animation clock moved backwards"
        );
        let elapsed = crate::global::animation::GetCurrentTime(self);
        let elapsed = truncate_i32((f64::from(self.speed_percent) / new) * f64::from(elapsed));
        self.speed_percent = speed_percent;
        let mut entered = self.seek_elapsed(elapsed, now_ms)?;
        entered.extend(self.advance(now_ms)?);
        Ok(entered)
    }
    /// 结算已存在的附层在命中停顿内的时间，保留动作自身的暂停和局部循环。
    pub(crate) fn advance_frozen(&mut self, from: i32, until: i32) -> Result<()> {
        self.advance(from)?;
        let paused = self.paused;
        self.paused = true;
        let result = self.advance(until);
        self.paused = paused;
        result.map(|_| ())
    }
    /// 原 ADAF80：暂停前检查当前帧；恢复经过 ADB2A0 重建帧选择，保留局部循环计数。
    pub fn SetPause(&mut self, paused: bool, now_ms: i32) -> Result<Vec<usize>> {
        if paused == self.paused {
            return Ok(Vec::new());
        }
        let mut entered = self.advance(now_ms)?;
        if !paused {
            let elapsed = self.elapsed_time();
            entered.extend(self.seek_elapsed(elapsed, now_ms)?);
        }
        self.paused = paused;
        Ok(entered)
    }
    /// 重建本实例的帧、局部重复与结束标记，保留共享声明和速度。
    pub fn restart(&mut self, now_ms: i32) -> Result<()> {
        let speed = self.speed_percent;
        let flip_type = self.flip_type;
        let ignore_parent_direction = self.ignore_parent_direction;
        let detach_on_finish=self.detach_on_finish;
        // AD9BF1..AD9C1B 重启不清除动画当前的阴影位。
        let shadow = self.shadow_override;
        *self = Self::new(self.clip.clone(), now_ms)?;
        self.shadow_override = shadow;
        self.flip_type = flip_type;
        self.ignore_parent_direction = ignore_parent_direction;
        self.detach_on_finish=detach_on_finish;
        self.speed_percent = speed;
        Ok(())
    }
    /// A265 ADAB53 循环标志来自当前剪辑，独立于帧段重复次数。
    fn isLoop(&self) -> bool {
        self.clip.looping
    }

    /// A282 ADA33B 先除速度再乘负百分比，按 32 位回绕取反，保留越界的原截断值。
    fn getDelayBySpeedRate(&self, delay_ms: i32) -> i32 {
        truncate_i32(f64::from(delay_ms) / f64::from(self.speed_percent) * -100.0).wrapping_neg()
    }

    /// 原 ADA280：进入帧时将延迟按百分比速度截断，首次局部重复数由帧提供。
    fn enter_frame(&mut self, index: usize) {
        if self.frame == Some(index) {
            return;
        }
        self.frame = Some(index);
        if let Some(shadow) = self.clip.frames[index].shadow {
            self.shadow_override = Some(shadow);
        }
        self.frame_start_ms = self.frame_end_ms;
        let delay = self.getDelayBySpeedRate(self.clip.frames[index].delay_ms);
        self.frame_end_ms = self.frame_end_ms.wrapping_add(delay);
        if self.getRangeLoopCount() == -1 {
            self.loop_remaining = self.clip.frames[index].loop_repetitions;
        }
    }
    /// 指定原帧编号；共享攻击框和渲染帧立即切换到同一帧，不重置局部重复数。
    pub fn setCurrentFrame(&mut self, index: usize) -> Result<()> {
        ensure!(
            index < self.clip.frames.len(),
            "animation frame out of range"
        );
        self.enter_frame(index);
        Ok(())
    }
    /// AD8720 按实例速度折算整段时长，负数或溢出时返回最大正整数。
    pub(crate) fn scaled_duration_ms(&self) -> i32 {
        let duration = truncate_i32(
            f64::from(self.clip.duration_ms()) / f64::from(self.speed_percent) * 100.0,
        );
        if duration < 0 { i32::MAX } else { duration }
    }
    /// 原 AD6F00：累计目标帧之前的原延迟，先把乘 100 的结果截断，再除播放速度并再次截断。
    pub fn GetFrameStartTime(&self, index: i32) -> i32 {
        let count = usize::try_from(index)
            .unwrap_or(0)
            .min(GetAniFrameNumber(self));
        let total = self.clip.frames[..count]
            .iter()
            .fold(0_i32, |total, frame| total.wrapping_add(frame.delay_ms));
        let scaled = truncate_i32(f64::from(total) * 100.0);
        truncate_i32(f64::from(scaled) / f64::from(self.speed_percent))
    }
    /// ADB2A0 只定位时钟。调用方本帧还要查询帧号或绘制时，紧接着执行 ADABE0。
    /// 时钟本来就一致的连续帧无需反复从第一帧重放。
    pub(crate) fn sample_elapsed(&mut self, elapsed_ms: i32, now_ms: i32) -> Result<()> {
        if now_ms.wrapping_sub(self.start_ms) != elapsed_ms {
            self.seek_elapsed(elapsed_ms, now_ms)?;
        }
        self.advance(now_ms)?;
        Ok(())
    }
    /// 原 ADB2A0 的普通独立 ANI 时间定位；清理帧、结束标记和帧时间，但不清理局部重复数。
    pub fn seek_elapsed(&mut self, elapsed_ms: i32, now_ms: i32) -> Result<Vec<usize>> {
        ensure!(
            now_ms.wrapping_sub(self.last_ms) >= 0,
            "animation clock moved backwards"
        );
        self.frame = None;
        self.setEnd(false);
        self.frame_start_ms = 0;
        self.frame_end_ms = 0;
        self.start_ms = now_ms.wrapping_sub(elapsed_ms);
        self.last_ms = now_ms;
        if self.paused {
            // 原 ADB2A0 恢复暂停位时，经 ADAF80 → ADABE0 立即选择定位后的帧。
            self.paused = false;
            let entered = self.advance(now_ms)?;
            self.paused = true;
            Ok(entered)
        } else {
            Ok(Vec::new())
        }
    }
    /// 原 4C9620 → AD6F00 → ADB2A0；动作阶段切换通过累计时间定位，不直接改当前帧编号。
    pub fn seek_to_frame(&mut self, index: i32, now_ms: i32) -> Result<Vec<usize>> {
        self.seek_elapsed(self.GetFrameStartTime(index), now_ms)
    }
    /// 原 ADA970：按绝对时钟选择当前帧，长帧采用原总时长缩减规则。
    pub fn advance(&mut self, now_ms: i32) -> Result<Vec<usize>> {
        let mut entered = Vec::new();
        self.Proc(now_ms, |frame| entered.push(frame))?;
        Ok(entered)
    }
    /// 纯显示 ANI 没有帧指令消费者，仍执行相同循环和时钟检查，省去每次换帧的临时向量。
    pub(crate) fn advance_visual(&mut self, now_ms: i32) -> Result<()> {
        self.Proc(now_ms, |_| {})
    }
    /// A266 ADABE0 逻辑帧事件与纯表现共用实例时钟，先核对时序再处理停顿。
    fn Proc(&mut self, now_ms: i32, enter: impl FnMut(usize)) -> Result<()> {
        let delta = now_ms.wrapping_sub(self.last_ms);
        ensure!(delta >= 0, "animation clock moved backwards");
        if self.paused {
            self.start_ms = self.start_ms.wrapping_add(delta);
        }
        self.last_ms = now_ms;
        if self.IsPause() || self.IsEnd() {
            return Ok(());
        }
        // ADAA15 / ADAA36 → ADABA7…ADABCD 保持帧号 −1，不能触发第零帧。
        if self.clip.frames.is_empty() {
            self.setEnd(true);
            return Ok(());
        }
        self.advance_with(self.elapsed_time(), enter)
    }

    /// ADA970 在实际切帧点按顺序通知消费者。当前帧内不重复计算总时长。
    fn advance_with(&mut self, elapsed: i32, mut enter: impl FnMut(usize)) -> Result<()> {
        if elapsed < self.frame_end_ms {
            return Ok(());
        }
        let scaled_duration = self.scaled_duration_ms();
        let since_end = elapsed.wrapping_sub(self.frame_end_ms);
        if self.phase_end.is_none() && scaled_duration > 0 && since_end > scaled_duration {
            if !self.isLoop() && self.getRangeLoopCount() == -1 {
                self.frame_end_ms = elapsed;
                let last = GetAniFrameNumber(self) - 1;
                if self.frame != Some(last) {
                    self.enter_frame(last);
                    enter(last);
                }
                self.setEnd(true);
                return Ok(());
            }
            self.frame_end_ms = elapsed - since_end % scaled_duration;
        }
        let mut non_advancing_states = BTreeSet::new();
        while elapsed >= self.frame_end_ms {
            if self.phase_end.is_some() && self.frame == self.phase_end {
                break;
            }
            let next = if let Some(index) = self.frame {
                let frame = &self.clip.frames[index];
                if let Some(target) = frame.loop_target.filter(|_| self.getRangeLoopCount() > 0) {
                    // ADA280 对相同帧不复制也不累加延迟，直接耗尽这些没有副作用的重复。
                    if target == index {
                        self.loop_remaining = 0;
                        continue;
                    }
                    self.loop_remaining -= 1;
                    target
                } else if index + 1 < GetAniFrameNumber(self) {
                    index + 1
                } else if !self.isLoop() {
                    self.setEnd(true);
                    break;
                } else if GetAniFrameNumber(self) < 2 {
                    break;
                } else {
                    0
                }
            } else {
                0
            };
            let old_end = self.frame_end_ms;
            let changed = self.frame != Some(next);
            self.enter_frame(next);
            if changed {
                enter(next);
            }
            if self.frame_end_ms <= old_end {
                ensure!(
                    non_advancing_states.insert((
                        self.frame,
                        self.loop_remaining,
                        self.frame_end_ms
                    )),
                    "animation has a non-advancing cycle"
                );
            } else {
                non_advancing_states.clear();
            }
        }
        Ok(())
    }
    /// ADAD90 让常驻穿戴层在同一时刻独立检查当前帧。只采样视觉缓存，不把装备事件回送给主体。
    pub fn sample_equipment_layer(&self, clip: Arc<AnimationClip>) -> Result<Self> {
        let mut layer = Self::new(clip, self.start_ms)?;
        layer.set_speed(self.speed_percent)?;
        layer.advance_visual(self.last_ms)?;
        layer.image_rate = self.image_rate;
        layer.flip_type = self.flip_type;
        layer.alpha_override = self.alpha_override;
        layer.alpha_rate = self.alpha_rate;
        layer.graphic_effect = self.graphic_effect;
        layer.rgb_override = self.rgb_override;
        layer.image_position_offset = self.image_position_offset;
        layer.rotation = self.rotation;
        layer.rotation_multiplier = self.rotation_multiplier;
        Ok(layer)
    }

    /// A257 ADA9BB 只查询本实例已经选中的帧。未选帧保持空值，不在读取时触发声音或事件。
    pub fn GetCurrentFrameIndex(&self) -> Option<usize> {
        self.frame
    }

    /// A268 ADA9C1 读取结束位，保留最后一帧，允许仍有绘制消费者。
    pub fn IsEnd(&self) -> bool {
        self.finished
    }

    /// A267 ADE024 只改变实例结束位。回卷和重新定位各自负责重建时钟及帧缓存。
    fn setEnd(&mut self, finished: bool) {
        self.finished = finished;
    }

    /// A255 48F4A0 仅在尚未选帧时执行 ADABE0。已有缓存的读取不改变时钟。
    pub(crate) fn GetCurrentFrame(&mut self, now_ms: i32) -> Result<Option<&AnimationFrame>> {
        if self.GetCurrentFrameIndex().is_none() {
            self.Proc(now_ms, |_| {})?;
        }
        Ok(self.current_frame())
    }

    /// 当前帧的逻辑信息由动作、命中与绘制共同读取。
    pub fn current_frame(&self) -> Option<&AnimationFrame> {
        self.GetCurrentFrameIndex().map(|index| &self.clip.frames[index])
    }
    /// 将实例帧内时间换回原 ANI 的毫秒数，绘制与 AD61F0 测量使用相同的攻速和暂停时钟。
    pub fn visual_elapsed_ms(&self, delay: u64) -> u64 {
        let span = self.frame_end_ms.wrapping_sub(self.frame_start_ms);
        if span > 0 {
            (f64::from(self.frame_elapsed_ms()) / f64::from(span) * delay as f64) as u64
        } else {
            0
        }
    }
    /// 4D9A80 返回最近一次更新与起点之差，暂停推进已同步修正起点。
    pub(crate) fn elapsed_time(&self) -> i32 {
        self.last_ms.wrapping_sub(self.start_ms).max(0)
    }

    /// 返回当前帧的实际经过时间，供同一原时间轴上的图像插值使用。
    pub fn frame_elapsed_ms(&self) -> i32 {
        self.last_ms
            .wrapping_sub(self.start_ms)
            .wrapping_sub(self.frame_start_ms)
            .max(0)
    }
}

#[cfg(test)]
#[path = "animation/members_test.rs"]
mod members_test;
