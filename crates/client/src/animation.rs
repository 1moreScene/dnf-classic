//! UI 动画公共时间轴；读取原 PVF ANI，帧延迟、循环和插值不依赖实际窗口时钟。
use dnf_game::global::animation::{GetAnifRotateAngle, GetAnimationFrameIndex, IsEnd};
use anyhow::{Context, Result, ensure};
use dnf_pvf::ani::{Animation, Value};
use serde::Serialize;
use std::sync::Arc;

pub use dnf_game::animation::triangle_phase;

#[derive(Clone, Debug, Serialize)]
pub struct Frame {
    pub image: Option<(String, i32)>,
    pub position: [i32; 2],
    /// 视觉层未独立持有时钟时，沿用本层之前最后一次显式的 SHADOW。
    #[serde(skip)]
    pub(crate) shadow: bool,
    #[serde(skip)]
    pub(crate) centered: bool,
    pub delay: u64,
    pub rgba: [u8; 4],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub effect: i16,
    pub effect_rgb: Option<[u8; 3]>,
    pub flip: i16,
    pub interpolate: bool,
    pub clip: Option<[i16; 4]>,
    pub flag: Option<i16>,
    pub sound: Option<String>,
    pub loop_start: bool,
    pub loop_end: Option<i32>,
    pub loop_target: Option<usize>,
}
impl Frame {
    /// 动画与地图粒子共用颜色、锚点缩放和混合方式，对象透明度在插值之后调制一次。
    pub(crate) fn sprite_style(&self, alpha: u8, alpha_ref: u8) -> crate::canvas::SpriteStyle {
        let mut rgba = self.rgba;
        rgba[3] = ((u32::from(rgba[3]) * u32::from(alpha) + 127) / 255) as u8;
        crate::canvas::SpriteStyle {
            rgba,
            scale: self.scale,
            rotation: self.rotation,
            flip: self.flip,
            effect: self.effect,
            effect_rgb: self.effect_rgb,
            alpha_ref,
        }
    }

    /// AD61F0 使用当前主体帧的 ANI 位移、IMG 裁剪边与帧缩放，不合并装备或附加层。
    pub(crate) fn bounds(
        &self,
        assets: &mut crate::assets::Assets,
        scale: f32,
    ) -> Result<dnf_game::passive_object::visibility::FrameBounds> {
        let Some((path, number)) = &self.image else {
            return Ok(Default::default());
        };
        let sprite = assets.sprite(path, *number)?;
        if sprite.pixels.is_empty() {
            return Ok(Default::default());
        }
        Ok(dnf_game::global::animation::GetAniRealImageSize(
            self.position,
            sprite.trim,
            [crate::global::draw::GetWidthObject(Some(&sprite)), crate::global::draw::GetHeightObject(Some(&sprite))],
            self.scale.map(|axis| axis * scale),
            self.flip,
        ))
    }
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub frames: Vec<Frame>,
    pub(crate) global_shadow: bool,
    pub looping: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct Playback {
    pub frame: usize,
    pub elapsed_ms: u64,
    pub playing: bool,
    pub finished: bool,
    pub loops: u64,
    pub flag: Option<i16>,
}
#[derive(Clone)]
pub struct Player {
    pub clip: Arc<Clip>,
    pub state: Playback,
    within: u64,
    loop_count: i32,
    local_end: Option<usize>,
    pub(crate) started: bool,
    pub(crate) visual_scale: f32,
    pub(crate) shadow_override: Option<bool>,
    rotation: f32,
    rotation_multiplier: f32,
    image_rate: Option<[f32; 2]>,
    flip_type: Option<i16>,
    /// AD79D0 对当前实例的颜色缓存使用 FF000000 掩码，帧间插值不再写回原透明度。
    alpha_override: Option<u8>,
    /// 649965 保持原帧及插值结果，按实例的消隐比例相乘。
    alpha_rate: Option<u8>,
    graphic_effect: Option<i16>,
    image_position_offset: [i32; 2],
    /// 8818E7 每个实例共用自己的替换图，不能修改共享的 ANI。
    pub(crate) image_override: Option<(String, i32)>,
}

impl Clip {
    /// 从结构解析结果构造视觉帧，原始 ANI 数据仍保存在 PVF 中供其他消费者读取。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let source = Animation::parse_for_playback(raw)?;
        ensure!(!source.frames.is_empty(), "UI ANI has no frames");
        let mut looping = false;
        // ADA701、ADA7F5 的初始值。ADB69A 只读 COORD 的低字节。
        let mut shadow = true;
        let mut centered = false;
        for p in &source.global_parameters {
            match (p.code, &p.value) {
                (0, Value::Byte(v)) => looping = *v != 0,
                (1, Value::Byte(v)) => shadow = *v != 0,
                (3, Value::Short(v)) => centered = *v as u8 == 1,
                (3, Value::Byte(v)) => centered = *v == 1,
                _ => {}
            }
        }
        let global_shadow = shadow;
        let mut frames = Vec::new();
        let mut local_start = None;
        for frame in &source.frames {
            let image = if frame.image_path_index >= 0 {
                let path = source.image_paths[frame.image_path_index as usize]
                    .text
                    .clone()
                    .context("ANI image path not decodable")?;
                // ADBCE9 跳过空路径，即使文件中有路径索引与图像帧号。
                let number = frame.image_frame.context("ANI frame index missing")?;
                (!path.is_empty()).then_some((path, number))
            } else {
                None
            };
            shadow = frame.shadow_override().unwrap_or(shadow);
            let mut visual = Frame {
                image,
                shadow,
                centered,
                position: frame.image_position,
                delay: 0,
                rgba: [255; 4],
                scale: [1.0; 2],
                rotation: 0.0,
                effect: 0,
                effect_rgb: None,
                flip: 0,
                interpolate: false,
                clip: None,
                flag: None,
                sound: None,
                loop_start: false,
                loop_end: None,
                loop_target: None,
            };
            for p in &frame.parameters {
                match (p.code, &p.value) {
                    (7, Value::FloatBits(v)) => {
                        visual.scale = [f32::from_bits(v[0]), f32::from_bits(v[1])]
                    }
                    (8, Value::FloatBits(v)) => visual.rotation = f32::from_bits(v[0]),
                    (9, Value::Rgba(v)) => visual.rgba = *v,
                    (10, Value::Byte(v)) => visual.interpolate = *v != 0,
                    (11, Value::GraphicEffect { mode, rgb }) => {
                        visual.effect = *mode;
                        visual.effect_rgb = *rgb;
                    }
                    (12, Value::Int(v)) => visual.delay = (*v).max(0) as u64,
                    // ADC027 对零长声音直接跳过，保留前一条声明。
                    (16, Value::String(v))
                        if !v.bytes.is_empty() || source.text_encoding.is_some() =>
                    {
                        visual.sound = Some(v.text.clone().context("ANI sound path not decodable")?)
                    }
                    (23, Value::Int(v)) => visual.flag = Some(*v as i16),
                    (24, Value::Short(v)) => visual.flip = *v,
                    (25, Value::Empty) => {
                        visual.loop_start = true;
                        local_start = Some(frames.len());
                    }
                    (26, _) => {
                        visual.loop_end = Some(p.loop_repetitions()?);
                        visual.loop_target = local_start.take();
                    }
                    (27, Value::Clip(v)) => visual.clip = Some(*v),
                    _ => {} // 碰撞和预载记录由各自消费者处理，不改变 UI 图像帧。
                }
            }
            ensure!(
                visual.scale.iter().all(|x| x.is_finite()) && visual.rotation.is_finite(),
                "ANI transform is not finite"
            );
            frames.push(visual);
        }
        Ok(Self {
            frames,
            looping,
            global_shadow,
        })
    }
}

impl Player {
    /// 接收游戏 CNRDAnimation 已选择的帧，仅保留此处的视觉插值，不再自行推进角色时间。
    pub(crate) fn apply_game_frame(
        &mut self,
        clock: &dnf_game::animation::CNRDAnimation,
    ) -> Result<()> {
        let frame = GetAnimationFrameIndex(clock).unwrap_or(0);
        let visual_frame = self.clip.frames.get(frame).with_context(|| {
            format!(
                "game animation frame {frame} exceeds visual frame count {}",
                self.clip.frames.len()
            )
        })?;
        // 先验证外部帧，失败时保留原播放状态和时间轴所有者。
        let within = clock.visual_elapsed_ms(visual_frame.delay);
        self.started = true;
        self.shadow_override = Some(crate::global::draw::GetShadowTypeByAnimation(clock.shadow_override, self.clip.global_shadow));
        self.image_rate = clock.image_rate;
        self.flip_type = clock.current_flip_type();
        self.alpha_override = clock.alpha_override;
        self.alpha_rate = clock.alpha_rate;
        self.graphic_effect = clock.graphic_effect;
        self.image_position_offset = clock.image_position_offset;
        self.rotation = GetAnifRotateAngle(clock);
        self.rotation_multiplier = clock.rotation_multiplier;
        self.state.frame = frame;
        // AD9452、AD9653 读取当前 ANI 的计时器，暂停、定位和切换动作均跟随外部时钟。
        self.state.elapsed_ms = clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms()).max(0) as u64;
        self.state.finished = IsEnd(clock);
        self.state.playing = false;
        self.within = within;
        Ok(())
    }
    /// 创建独立播放实例，共享不可变帧数据，初始状态取首帧。
    pub fn new(clip: Arc<Clip>) -> Self {
        Self {
            visual_scale: 1.,
            shadow_override: None,
            rotation: 0.,
            rotation_multiplier: 1.,
            image_rate: None,
            flip_type: None,
            alpha_override: None,
            alpha_rate: None,
            graphic_effect: None,
            image_override: None,
            image_position_offset: [0; 2],
            clip,
            state: Playback {
                frame: 0,
                elapsed_ms: 0,
                playing: true,
                finished: false,
                loops: 0,
                flag: None,
            },
            within: 0,
            loop_count: 0,
            local_end: None,
            started: false,
        }
    }
    /// 重置当前实例和局部循环计数，不重新加载 PVF 或 IMG。
    pub fn restart(&mut self) {
        *self = Self::new(self.clip.clone());
    }
    /// 推进已用毫秒并返回进入过的帧；暂停、结束和零延迟循环有明确终止条件。
    pub fn advance(&mut self, milliseconds: u64) -> Vec<usize> {
        if !self.state.playing || self.state.finished {
            return Vec::new();
        }
        self.state.elapsed_ms = self.state.elapsed_ms.saturating_add(milliseconds);
        self.within = self.within.saturating_add(milliseconds);
        let mut entered = Vec::new();
        let total = self.clip.frames.iter().map(|f| f.delay).sum::<u64>();
        if total == 0 {
            self.state.finished = true;
            self.state.playing = false;
            return entered;
        }
        // 普通整段循环可直接跳过完整周期，避免长时间挂起导致逐帧空转。
        if self.clip.looping
            && !self.clip.frames.iter().any(|f| f.loop_end.is_some())
            && self.within > total
        {
            self.state.loops = self.state.loops.saturating_add(self.within / total);
            self.within %= total;
        }
        let mut transitions = 0;
        loop {
            let frame = &self.clip.frames[self.state.frame];
            if self.within < frame.delay {
                break;
            }
            self.within -= frame.delay;
            // 与游戏时钟相同，重复选择当前帧不会重新进入该帧或再次消耗延迟。
            if let Some(target) = frame.loop_target.filter(|&i| i != self.state.frame) {
                if self.local_end != Some(self.state.frame) {
                    self.local_end = Some(self.state.frame);
                    self.loop_count = frame.loop_end.unwrap_or(0).max(0);
                }
                let duration = self.clip.frames[target..=self.state.frame]
                    .iter()
                    .map(|f| f.delay)
                    .sum::<u64>();
                if duration > 0 && self.loop_count > 0 {
                    let skip = (self.within / duration).min(self.loop_count as u64);
                    self.within -= skip * duration;
                    self.loop_count -= skip as i32;
                }
                if self.loop_count > 0 {
                    self.state.frame = target;
                    self.loop_count -= 1;
                } else if self.state.frame + 1 < self.clip.frames.len() {
                    self.state.frame += 1;
                } else {
                    self.state.finished = true;
                    self.state.playing = false;
                    break;
                }
            } else if self.state.frame + 1 < self.clip.frames.len() {
                self.state.frame += 1;
            } else if self.clip.looping {
                self.state.frame = 0;
                self.local_end = None;
                self.state.loops = self.state.loops.saturating_add(1);
            } else {
                self.state.finished = true;
                self.state.playing = false;
                break;
            }
            if self.state.frame >= self.clip.frames.len() {
                self.state.finished = true;
                self.state.playing = false;
                break;
            }
            entered.push(self.state.frame);
            if let Some(flag) = self.clip.frames[self.state.frame].flag {
                self.state.flag = Some(flag);
            }
            transitions += 1;
            if transitions > self.clip.frames.len() * 2 + 1 {
                break;
            }
        }
        entered
    }
    /// 正常绘制、霸体与单色重绘共用当前实例的变换，先插值再乘体型倍率。
    pub(crate) fn scaled_visual(&self) -> Frame {
        let mut frame = self.visual();
        frame.scale = frame.scale.map(|v| v * self.visual_scale);
        frame
    }

    /// 逐控件绘制只借当前 IMG。音效由入帧处消费，变换时不复制这两个字符串。
    /// 朝向镜像绕 ANI 锚点反射，保留帧自身的 IMG 翻转。
    pub(crate) fn drawing_frame(&self, mirrored: bool) -> (Frame, Option<&(String, i32)>) {
        let raw = &self.clip.frames[self.state.frame];
        let mut frame = self.transformed(Frame { image: None, sound: None, ..*raw });
        frame.scale = frame.scale.map(|v| v * self.visual_scale);
        if mirrored {
            frame.scale[0] = -frame.scale[0];
            frame.rotation = -frame.rotation;
            if let Some(clip) = &mut frame.clip {
                clip[0] = clip[0].wrapping_neg().wrapping_sub(clip[2]);
            }
        }
        (frame, self.image_override.as_ref().or(raw.image.as_ref()))
    }

    /// 无运行时变换时复用原帧，避免八向轮廓和单色重绘逐层复制图片路径。
    pub(crate) fn silhouette_frame(&self, delta: f32) -> std::borrow::Cow<'_, Frame> {
        let raw = &self.clip.frames[self.state.frame];
        if !raw.interpolate && self.visual_scale == 1. && delta == 0.
            && self.rotation == 0. && self.rotation_multiplier == 1. && self.image_position_offset == [0; 2]
            && self.image_override.is_none() && self.image_rate.is_none() && self.flip_type.is_none()
            && self.alpha_override.is_none() && self.alpha_rate.is_none() && self.graphic_effect.is_none()
        {
            return std::borrow::Cow::Borrowed(raw);
        }
        let mut frame = self.scaled_visual();
        frame.scale = frame.scale.map(|v| v + delta);
        std::borrow::Cow::Owned(frame)
    }

    /// 对启用插值的帧计算当前位置、缩放、旋转和 RGBA，其他状态保持当前帧。
    pub fn visual(&self) -> Frame {
        let mut current = self.clip.frames[self.state.frame].clone();
        if let Some(image) = &self.image_override {
            current.image = Some(image.clone());
        }
        self.transformed(current)
    }

    /// 649900 在 ADABE0 得出本帧插值颜色后按整数比例调节透明度。
    fn transformed(&self, current: Frame) -> Frame {
        let mut frame = self.interpolated(current);
        if let Some(effect) = self.graphic_effect {
            frame.effect = effect;
        }
        if let Some(rate) = self.alpha_rate {
            frame.rgba[3] = (u16::from(frame.rgba[3]) * u16::from(rate) / 255) as u8;
        }
        frame
    }

    /// 普通动画、单色层和借用 IMG 的动态特效共用同一插值顺序。
    fn interpolated(&self, mut current: Frame) -> Frame {
        current.position=std::array::from_fn(|i|current.position[i]+self.image_position_offset[i]);
        current.rotation = current.rotation * self.rotation_multiplier + self.rotation;
        if let Some(flip) = self.flip_type {
            current.flip = flip;
        }
        if let Some(alpha) = self.alpha_override {
            current.rgba[3] = alpha;
        }
        if let Some(rate) = self.image_rate {
            current.scale = rate;
        }
        if !current.interpolate || current.delay == 0 {
            return current;
        }
        let next = if self.state.frame + 1 < self.clip.frames.len() {
            &self.clip.frames[self.state.frame + 1]
        } else if self.clip.looping {
            &self.clip.frames[0]
        } else {
            return current;
        };
        let t = (self.within as f64 / current.delay as f64).clamp(0.0, 1.0) as f32;
        dnf_game::animation::bounds::interpolate_image(
            &mut current.position,
            &mut current.scale,
            next.position,
            next.scale,
            self.image_position_offset,
            self.image_rate,
            t,
        );
        current.rotation += (next.rotation * self.rotation_multiplier + self.rotation - current.rotation) * t;
        let channels = if self.alpha_override.is_some() { 3 } else { 4 };
        for i in 0..channels {
            current.rgba[i] = (f32::from(current.rgba[i])
                + (f32::from(next.rgba[i]) - f32::from(current.rgba[i])) * t)
                as u8;
        }
        current
    }
    /// 定位指定帧并重置帧内时间，越界输入返回错误。
    pub fn seek(&mut self, frame: usize) -> Result<()> {
        ensure!(frame < self.clip.frames.len(), "ANI seek out of range");
        self.state.frame = frame;
        self.within = 0;
        self.state.finished = false;
        Ok(())
    }
}

/// 同一份 PVF 主体绘制两个实例，AD79D0 只覆盖当前实例，重用绘制器时恢复脚本颜色。
#[test]
fn fighter_nen_flower_instance_alpha() -> Result<()> {
    use dnf_game::animation::AnimationClip;
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let data = pvf.read("passiveobject/character/fighter/animation/nenflower/blast.ani")?;
    let clip = Arc::new(Clip::parse(&data)?);
    let mut renderer = Player::new(clip.clone());
    let mut clock = dnf_game::global::animation::CreateAnimation(
        Arc::new(AnimationClip::from_animation(
            &Animation::parse_for_playback(&data)?,
        )?),
        0,
    )?;
    clock.advance(300)?;
    let other = clock.clone();
    clock.alpha_override = Some(152);
    renderer.apply_game_frame(&clock)?;
    assert_eq!(renderer.visual().rgba[3], 152);
    for mirrored in [false, true] {
        assert_eq!(renderer.drawing_frame(mirrored).0.rgba[3], 152);
    }
    assert_eq!(renderer.silhouette_frame(0.).rgba[3], 152);
    renderer.apply_game_frame(&other)?;
    assert_eq!(renderer.visual().rgba, clip.frames[0].rgba);
    assert_eq!(renderer.visual().rgba[3], 255);
    Ok(())
}

/// 654856、654888 复用 649900。雾层两种朝向和轮廓的消隐都要保留 ANI 自身插值。
#[test]
fn fighter_brawler_render_stages_venom_alpha() -> Result<()> {
    use dnf_game::animation::AnimationClip;
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let data = pvf.read("passiveobject/character/fighter/animation/poisonmist/bigsmokeair1.ani")?;
    let mut renderer = Player::new(Arc::new(Clip::parse(&data)?));
    let mut clock = dnf_game::global::animation::CreateAnimation(
        Arc::new(AnimationClip::from_animation(
            &Animation::parse_for_playback(&data)?,
        )?),
        0,
    )?;
    clock.advance(500)?;
    renderer.apply_game_frame(&clock)?;
    assert_eq!(renderer.visual().rgba[3], 127);
    assert_eq!(renderer.visual().effect, 2);
    clock.alpha_rate = Some(127);
    clock.graphic_effect = Some(0);
    renderer.apply_game_frame(&clock)?;
    for mirrored in [false, true] {
        assert_eq!(renderer.drawing_frame(mirrored).0.rgba[3], 63);
        assert_eq!(renderer.drawing_frame(mirrored).0.effect, 0);
    }
    assert_eq!(renderer.silhouette_frame(0.).rgba[3], 63);
    clock.graphic_effect = None;
    renderer.apply_game_frame(&clock)?;
    assert_eq!(renderer.visual().effect, 2);
    Ok(())
}
