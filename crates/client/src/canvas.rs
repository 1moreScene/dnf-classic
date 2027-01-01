//! 窗口 GPU 与软件合成共享绘制指令，逻辑坐标独立于系统 DPI。
use crate::global::draw::{DrawBox, releaseClip, setClip};
mod blend;
mod sampling;
use sampling::{Row, Sample};
pub(crate) mod hud;
#[cfg(not(target_env = "ohos"))]
pub(crate) mod gpu;
mod hit_raster;
pub(crate) use hit_raster::{HitRaster, TintedFrame};
mod profile;
mod retained;
pub(crate) use retained::intersection;
mod mobile;
#[cfg(any(test, mobile_platform))]
mod native_text;
#[cfg(test)]
#[path = "canvas/space_distort_test.rs"]
mod space_distort;
use crate::assets::Sprite;
use anyhow::{Result, ensure};
use std::{fs::OpenOptions, io::BufWriter, path::Path};

pub struct Canvas {
    pub(crate) camera_zoom:Option<CameraZoom>,
    pub(crate) mobile_surface: bool,
    mobile_content: bool,
    #[cfg(any(test, mobile_platform))]
    text_layer: native_text::TextLayer,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    clip: Option<[i32; 4]>,
    columns: Vec<Sample>,
    tile_rgb: Vec<u32>,
    tile_pixels: Vec<[u8; 4]>,
    sampled_pixels: Vec<[u8; 4]>,
    profile: Option<profile::Profile>,
    #[cfg(not(mobile_platform))]
    hud_layers: [Option<Box<hud::Layer>>; 2],
    retained: Option<retained::Frame>,
    pub(super) recording: bool,
    pub(crate) gpu_recording: bool,
    outline_clip: Option<[i32; 4]>,
    pub(crate) frame_damage: [usize; 3],
}

/// 548FAA 与 54A842 以同一锚点变换逻辑像素，保留帧自身的镜像、旋转和裁剪。
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(crate) struct CameraZoom {
    pub center:[i32;2],
    pub scale:f32,
}
impl CameraZoom {
    /// 原 x87 相对锚点向零截断，画布的宽屏边距在提交后统一加一次。
    pub fn point(self,point:[i32;2])->[i32;2]{
        std::array::from_fn(|i|self.center[i].saturating_add(
            (f64::from(point[i].saturating_sub(self.center[i]))*f64::from(self.scale)) as i32))
    }
    /// 以两个端点计算整数边界，避免相邻矩形按独立宽度舍入产生空隙。
    fn rect(self,[x,y,w,h]:[i32;4])->[i32;4]{
        let [l,t]=self.point([x,y]);
        let [r,b]=self.point([x.saturating_add(w),y.saturating_add(h)]);
        [l,t,r.saturating_sub(l),b.saturating_sub(t)]
    }
}

/// 按字节独立饱和加法，避免红绿蓝之间进位，保持画布最高字节为零。
#[inline]
fn add_rgb(pixel: &mut u32, [r, g, b]: [u8; 3]) {
    let [blue, green, red, _] = pixel.to_le_bytes();
    *pixel = u32::from_le_bytes([
        blue.saturating_add(b),
        green.saturating_add(g),
        red.saturating_add(r),
        0,
    ]);
}

#[cfg(test)]
#[path = "canvas_test.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteStyle {
    pub rgba: [u8; 4],
    /// D3DCMP_GREATER 在混合前比较调制后的 Alpha 和 ALPHAREF。
    pub alpha_ref: u8,
    pub effect: i16,
    pub scale: [f32; 2],
    /// BCBBE0 绕锚点旋转后沿屏幕轴缩放。普通 ANI 默认沿图像自身的轴缩放。
    pub screen_scale: bool,
    pub rotation: f32,
    pub flip: i16,
    pub effect_rgb: Option<[u8; 3]>,
}
impl Default for SpriteStyle {
    /// 默认图像不改变颜色、比例、角度或方向。
    fn default() -> Self {
        Self {
            rgba: [255; 4],
            alpha_ref: 0,
            effect: 0,
            scale: [1.0; 2],
            screen_scale: false,
            rotation: 0.0,
            flip: 0,
            effect_rgb: None,
        }
    }
}

/// 动作键为抗锯齿 PNG，技能图标为像素画，技能环还要保留按下时的四向旋转。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TouchImage {
    Button,
    Ring(usize),
    Icon,
}

impl TouchImage {
    /// 四个方向从正上方起按顺时针排列，其他图像始终正立。
    fn turns(self) -> usize {
        match self {
            Self::Ring(index) => index,
            _ => 0,
        }
    }
}

impl SpriteStyle {
    /// 54A6C0..54A780 对 4、5 先按顺序递归绘制旋转副本，最后以原角度绘制。
    /// 54A8FC、54AA1A 将这两类的原图也交给普通贴图路径，不再按轴镜像。
    fn rotation_passes(self) -> Option<impl Iterator<Item = Self>> {
        use std::f32::consts::{FRAC_PI_2, PI};
        let offsets: &'static [f32] = match self.flip {
            4 => &[PI, 0.],
            5 => &[FRAC_PI_2, PI, 3. * FRAC_PI_2, 0.],
            _ => return None,
        };
        Some(offsets.iter().map(move |&angle| Self {
            flip: 0,
            rotation: self.rotation + angle,
            ..self
        }))
    }

    /// 未缩放且没有展开的帧按整数合并锚点，镜像时连同动画自身的偏移一起反向。
    fn integer_anchor(self, position: [i32; 2], offset: [i32; 2]) -> Option<[i32; 2]> {
        if self.scale[0].abs() != 1. || self.scale[1] != 1. || self.rotation != 0. || self.flip != 0 {
            return None;
        }
        let x = if self.scale[0] < 0. {
            position[0].saturating_sub(offset[0])
        } else {
            position[0].saturating_add(offset[0])
        };
        Some([x, position[1].saturating_add(offset[1])])
    }

    /// AD5E07、BBC686..BBCA5B 以 ANI 锚点为拼接线。两轴同时展开时共用九个顶点。
    /// 这里给出未旋转的外边界，整帧绘制和局部重绘须覆盖相同的区域。
    fn local_corners(self, sprite: &Sprite, offset: [i32; 2]) -> [(f64, f64); 4] {
        self.frame_corners(sprite.trim, [sprite.width, sprite.height], offset)
    }

    /// 只需 IMG 帧头即可算出原版按锚点展开后的边界，解码前后使用相同的翻面规则。
    fn frame_corners(self, trim: [i32; 2], [width, height]: [usize; 2], offset: [i32; 2]) -> [(f64, f64); 4] {
        let left = f64::from(trim[0]) + f64::from(offset[0]);
        let top = f64::from(trim[1]) + f64::from(offset[1]);
        let right = if matches!(self.flip, 1 | 3) { -left } else { left + width as f64 };
        let bottom = if matches!(self.flip, 2 | 3) { -top } else { top + height as f64 };
        [(left, top), (right, top), (left, bottom), (right, bottom)]
    }

    /// B96144、B96F19 在构造屏幕旋转矩阵前取负，正投影和逆取样使用同一组值。
    fn rotation_basis(self) -> (f64, f64) {
        (-f64::from(self.rotation)).sin_cos()
    }

    /// 可见性、局部重绘和软件绘制共用四角。B96F89..B96FFF 在旋转之后才缩放两轴。
    fn project_corners(
        self,
        local: [(f64, f64); 4],
        position: [i32; 2],
        (sin, cos): (f64, f64),
    ) -> [(f64, f64); 4] {
        let [cx, cy] = position.map(f64::from);
        let [sx, sy] = self.scale.map(f64::from);
        if self.screen_scale {
            local.map(|(x, y)| (cx + (x * cos - y * sin) * sx, cy + (x * sin + y * cos) * sy))
        } else {
            local.map(|(x, y)| (cx + x * sx * cos - y * sy * sin, cy + x * sx * sin + y * sy * cos))
        }
    }

    /// 纯加法无需每个对象分别调色或计算源 Alpha。
    fn plain_additive(self) -> bool {
        self.effect == 2 && self.effect_rgb.is_none() && self.rgba == [255; 4]
    }
}

impl Canvas {
    /// 窗口挂起时丢弃旧表面的变化记录，像素测试还可要求重绘指定帧。
    pub(crate) fn reset_backend(&mut self, replay: Option<bool>) {
        self.gpu_recording = false;
        self.recording = false;
        if let Some(frame) = self.retained.take()
            && let Some(committed) = replay
        {
            frame.replay(self, committed);
        }
    }

    /// 创建有界的 RGB 画布，窗口和自动化验证使用相同像素路径。
    pub fn new(width: usize, height: usize) -> Result<Self> {
        ensure!(
            width > 0 && height > 0 && width <= 4096 && height <= 4096,
            "canvas size outside 1..4096"
        );
        Ok(Self {
            width,
            height,
            pixels: vec![0; width * height],
            mobile_surface: false,
            camera_zoom:None,
            mobile_content: false,
            #[cfg(any(test, mobile_platform))]
            text_layer: Default::default(),
            clip: None,
            columns: Vec::new(),
            tile_rgb: Vec::new(),
            tile_pixels: Vec::new(),
            sampled_pixels: Vec::new(),
            profile: profile::Profile::from_environment(),
            #[cfg(not(mobile_platform))]
            hud_layers: [None, None],
            retained: None,
            recording: false,
            gpu_recording: false,
            outline_clip: None,
            frame_damage: [0; 3],
        })
    }

    /// 返回中心 UI 原点。独立图层和已换算过的回放指令保持原坐标。
    #[inline]
    pub(crate) fn origin_x(&self) -> i32 {
        if self.mobile_surface && self.recording { return (self.width as i32 - crate::town::VIEW_WIDTH) / 2; }
        0
    }

    /// 实时窗口在完整帧边界收集绘制指令；游戏更新和命中登记不经过缓存。
    pub fn begin_frame(&mut self) {
        let enabled = std::env::var_os("DNF_DISABLE_DRAW_CACHE").is_none();
        let enabled = enabled || self.mobile_surface;
        if enabled {
            #[cfg(test)]
            self.configure_gpu_recording();
            self.retained
                .get_or_insert_with(|| retained::Frame::new(self.width, self.height))
                .begin();
            self.recording = true;
        }
    }

    /// 将变化区域按原指令顺序重新合成，相同指令覆盖的像素沿用上一帧。
    pub fn finish_frame(&mut self) {
        self.recording = false;
        if let Some(mut retained) = self.retained.take() {
            retained.finish(self);
            self.gpu_recording = false;
            self.retained = Some(retained);
        }
    }

    /// Windows 提交器与像素合成共用同一组变化矩形，未启用缓存时必须提交完整画布。
    #[cfg(any(windows, test))]
    pub(crate) fn damage_regions(&self) -> Option<&[[i32; 4]]> {
        self.retained.as_ref().map(|frame| frame.regions.as_slice())
    }

    /// 仅最外层绘制入口登记指令，回放时继续使用同一组逐像素算法。
    fn record(&mut self, operation: retained::Operation) -> bool {
        if !self.recording {
            return false;
        }
        if self.mobile_surface {
            let mut operation = operation;
            operation.mobile_translate(self.origin_x());
            let clip = self.clip.map(|[x,y,w,h]| [x.saturating_add(self.origin_x()),y,w,h]);
            self.retained.as_mut().unwrap().push(operation, clip);
            return true;
        }
        self.retained.as_mut().unwrap().push(operation, self.clip);
        true
    }

    /// 只在显式诊断时取得计时起点，普通绘制不逐控件读取时钟。
    pub(crate) fn profile_start(&self) -> Option<std::time::Instant> {
        self.profile.as_ref().map(|_| std::time::Instant::now())
    }

    /// 将同名控件的所有帧耗时汇总，帮助区分图像合成与字体开销。
    pub(crate) fn profile_control(&mut self, name: &str, start: Option<std::time::Instant>) {
        if let Some(start) = start
            && let Some(profile) = &mut self.profile
        {
            profile.record(name, start.elapsed());
        }
    }

    /// 窗口退出后写出诊断，文件写入不计入逐帧时间。
    pub(crate) fn finish_profile(&mut self) -> Result<()> {
        if let Some(profile) = self.profile.take() {
            profile.finish()?;
        }
        Ok(())
    }

    /// 使用固定背景清空当前帧。
    pub fn clear(&mut self, color: u32) {
        if self.record(retained::Operation::Clear(color)) {
            return;
        }
        if self.clip.is_none() {
            self.pixels.fill(color & 0x00ff_ffff);
            return;
        }
        DrawBox(
            self,
            0,
            0,
            self.width as i32,
            self.height as i32,
            [(color >> 16) as u8, (color >> 8) as u8, color as u8, 255],
        );
    }

    /// 对画布范围内的像素执行直通 Alpha 混合，负坐标安全裁剪。
    pub fn blend(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if self.record(retained::Operation::Rect([x, y, 1, 1], rgba)) {
            return;
        }
        if self.clip.is_some_and(|[l, t, w, h]| {
            x < l || y < t || x >= l.saturating_add(w) || y >= t.saturating_add(h)
        }) {
            return;
        }
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        Self::blend_pixel(&mut self.pixels[y as usize * self.width + x as usize], rgba);
    }

    /// 行范围已经裁剪的原尺寸图像直接复用同一 Alpha 算法。
    #[inline]
    fn blend_pixel(old: &mut u32, rgba: [u8; 4]) {
        let a = u32::from(rgba[3]);
        if a == 0 {
            return;
        }
        if a == 255 {
            *old = (u32::from(rgba[0]) << 16) | (u32::from(rgba[1]) << 8) | u32::from(rgba[2]);
            return;
        }
        let channels = [16, 8, 0].map(|shift| (*old >> shift) & 255);
        *old = (0..3).fold(0, |color, i| {
            color
                | ((u32::from(rgba[i]) * a + channels[i] * (255 - a) + 127) / 255) << [16, 8, 0][i]
        });
    }

    /// 设置绘制裁剪区域并返回旧区域，容器子控件绘制后恢复旧区域。
    pub fn clip(&mut self, clip: Option<[i32; 4]>) -> Option<[i32; 4]> {
        std::mem::replace(&mut self.clip, clip)
    }

    /// 将新裁剪与当前消费者边界取交集，保留旧值供调用方恢复，防止 ANI 内部裁剪越过窗口。
    pub fn intersect_clip(&mut self, rect: [i32; 4]) -> Option<[i32; 4]> {
        let rect=self.camera_zoom.map_or(rect,|z|z.rect(rect));
        let clipped = if let Some([x, y, w, h]) = self.clip {
            let left = x.max(rect[0]);
            let top = y.max(rect[1]);
            [
                left,
                top,
                x.saturating_add(w)
                    .min(rect[0].saturating_add(rect[2]))
                    .saturating_sub(left)
                    .max(0),
                y.saturating_add(h)
                    .min(rect[1].saturating_add(rect[3]))
                    .saturating_sub(top)
                    .max(0),
            ]
        } else {
            rect
        };
        self.clip(Some(clipped))
    }

    /// 根据原 D3D 源与目标颜色因子执行公共图像效果，文字仍使用普通 Alpha 路径。
    fn effect(&mut self, x: i32, y: i32, rgba: [u8; 4], mode: i16) {
        if rgba[3] == 0 {
            return;
        }
        if mode == 0 || mode == 5 {
            crate::global::draw::PutPixel(self, x, y, rgba);
            return;
        }
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let old = self.pixels[y as usize * self.width + x as usize];
        let dst = [(old >> 16) as u8, (old >> 8) as u8, old as u8];
        let a = u32::from(rgba[3]);
        let mut result = [0, 0, 0, 255];
        for i in 0..3 {
            let (s, d) = (u32::from(rgba[i]), u32::from(dst[i]));
            result[i] = (match mode {
                1 => (s * d + d * a + 127) / 255,
                3 => (s * (255 - s) + d * (255 - a) + 127) / 255,
                4 => (s * (255 - d) + 127) / 255,
                _ => s,
            })
            .min(255) as u8;
        }
        crate::global::draw::PutPixel(self, x, y, result);
    }

    /// 在记录绘制指令之前完成变换，软件回放、GPU 和局部重绘消费相同的已投影命令。
    fn project_sprite(&self,position:[i32;2],mut style:SpriteStyle)->([i32;2],SpriteStyle){
        let Some(z)=self.camera_zoom else{return (position,style)};
        style.scale=style.scale.map(|v|v*z.scale);
        (z.point(position),style)
    }
    /// 按逻辑画布原点缩放、翻转及旋转裁剪图像，迭代范围限制在目标画布内。
    pub fn sprite_styled(&mut self, sprite: &Sprite, position: [i32; 2], style: SpriteStyle) {
        self.sprite_anchored(sprite, position, [0; 2], style);
    }

    /// 触控图层保持逻辑锚点和指令顺序。支持物理像素合成的窗口在呈现前替换这条指令。
    pub(crate) fn touch_sprite(
        &mut self,
        sprite: &Sprite,
        center: [i32; 2],
        offset: [i32; 2],
        scale: f32,
        image: TouchImage,
        rgba: [u8; 4],
    ) {
        #[cfg(any(test, mobile_platform))]
        let command = self.command_count();
        self.sprite_anchored(sprite, center, offset, SpriteStyle {
            scale: [scale; 2],
            rotation: -(image.turns() as f32) * std::f32::consts::FRAC_PI_2,
            rgba,
            ..Default::default()
        });
        #[cfg(test)]
        if self.use_logical_controls() {
            return;
        }
        #[cfg(any(test, mobile_platform))]
        if self.text_scale().is_some() && self.command_count() == command + 1 {
            let (image, origin) = self.physical_control(sprite, offset, scale, image);
            self.text_glyph(command, &image, center, origin, rgba);
        }
    }

    /// AD5DED..AD5EA7 以负帧位置作为旋转和缩放中心。先合并裁剪偏移，再绕 ANI 锚点变换。
    pub fn sprite_anchored(
        &mut self,
        sprite: &Sprite,
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
    ) {
        if let Some(passes) = style.rotation_passes() {
            for pass in passes {
                self.sprite_anchored(sprite, position, offset, pass);
            }
            return;
        }
        let (position,style)=self.project_sprite(position,style);
        if self.recording && !self.gpu_recording
            && let Some(image) = sprite.tinted_frame(offset, style)
        {
            self.hit_raster(image, position, false);
            return;
        }
        if self.recording
            && self.record(retained::Operation::Sprite {
                sprite: sprite.clone(),
                position,
                offset,
                style,
                outline: 0,
            })
        {
            return;
        }
        self.draw_sprite::<false>(sprite, position, offset, style, 0);
    }

    /// 4BC743..4BC818 八个整数平移采用相同的单色加法。一次采样后分发到相邻像素，
    /// 省去另外七次贴图遍历、缩放和旋转计算，仍保留每个贡献的独立舍入及饱和。
    pub(crate) fn sprite_outline(
        &mut self,
        sprite: &Sprite,
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
    ) {
        self.sprite_outline_at_distance(sprite, position, offset, style, 1);
    }

    /// 偏移以变换后的画布像素为单位，八方向共用源图与取样，不填充偏移之间的空隙。
    pub(crate) fn sprite_outline_at_distance(
        &mut self,
        sprite: &Sprite,
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
        distance: u8,
    ) {
        assert!(distance > 0);
        if let Some(passes) = style.rotation_passes() {
            for pass in passes {
                self.sprite_outline_at_distance(sprite, position, offset, pass, distance);
            }
            return;
        }
        let (position,style)=self.project_sprite(position,style);
        if self.recording
            && self.record(retained::Operation::Sprite {
                sprite: sprite.clone(),
                position,
                offset,
                style,
                outline: distance,
            })
        {
            return;
        }
        self.draw_sprite::<true>(sprite, position, offset, style, distance);
    }

    /// 绘制提交回调与取样共用旋转四角和当前裁剪。离屏节点不能提前激活逻辑附加。
    pub(crate) fn sprite_submission_visible(&self, sprite: &Sprite, position: [i32; 2], offset: [i32; 2], style: SpriteStyle) -> bool {
        !sprite.pixels.is_empty()
            && self.frame_visible(sprite.trim, [sprite.width, sprite.height], position, offset, style)
    }

    /// 按 IMG 的实际裁剪边计算边界，原尺寸复用整数路径，变换帧保留所有可能相交的像素。
    pub(crate) fn frame_visible(
        &self,
        trim: [i32; 2],
        size: [usize; 2],
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
    ) -> bool {
        self.frame_visible_with_outline(trim, size, position, offset, style, 0)
    }

    /// 解码前按当前帧的真实变换判断可见性，保留能向屏幕内贡献描边的外侧源像素。
    pub(crate) fn frame_visible_with_outline(
        &self,
        trim: [i32; 2],
        size: [usize; 2],
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
        distance: u8,
    ) -> bool {
        if let Some(mut passes) = style.rotation_passes() {
            return passes.any(|pass| {
                self.frame_visible_with_outline(trim, size, position, offset, pass, distance)
            });
        }
        let (position,style)=self.project_sprite(position,style);
        if style.rgba[3] <= style.alpha_ref || style.scale.contains(&0.) {
            return false;
        }
        if let Some(anchor) = style.integer_anchor(position, offset) {
            let (_, [l, t, r, b]) = self.integer_bounds(trim, size, anchor, style.scale[0] < 0., distance);
            return l < r && t < b;
        }
        let local = style.frame_corners(trim, size, offset);
        let corners = style.project_corners(local, position, style.rotation_basis());
        let [l, t, r, b] = self.transformed_bounds(corners, distance);
        l < r && t < b
    }

    /// 旋转与翻面的外接矩形与画布、当前裁剪取交集。描边保留能平移到画布内的源像素。
    fn transformed_bounds(&self, corners: [(f64, f64); 4], outline: u8) -> [i32; 4] {
        let margin = f64::from(outline);
        let mut left = corners
            .iter()
            .map(|p| p.0)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(-margin - f64::from(self.origin_x())) as i32;
        let mut top = corners
            .iter()
            .map(|p| p.1)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(-margin) as i32;
        let mut right = corners
            .iter()
            .map(|p| p.0)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .min(self.width as f64 + margin - f64::from(self.origin_x())) as i32;
        let mut bottom = corners
            .iter()
            .map(|p| p.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .min(self.height as f64 + margin) as i32;
        // 裁剪先限制取样范围，不能为每个变化区域再次遍历整张缩放图像。
        if let Some([x, y, w, h]) = self.clip {
            left = left.max(x);
            top = top.max(y);
            right = right.min(x.saturating_add(w));
            bottom = bottom.min(y.saturating_add(h));
        }
        [left, top, right, bottom]
    }

    /// 原尺寸绘制和解码前的可见性判断共用裁剪范围及镜像后的取样起点。
    fn integer_bounds(
        &self,
        trim: [i32; 2],
        [width, height]: [usize; 2],
        position: [i32; 2],
        mirror: bool,
        outline: u8,
    ) -> ([i64; 2], [i64; 4]) {
        let x = i64::from(position[0])
            + if mirror {
                -i64::from(trim[0]) - width as i64
            } else {
                i64::from(trim[0])
            };
        let y = i64::from(position[1]) + i64::from(trim[1]);
        let margin = i64::from(outline);
        let mut bounds = [
            x.max(-margin - i64::from(self.origin_x())),
            y.max(-margin),
            (x + width as i64).min(self.width as i64 + margin - i64::from(self.origin_x())),
            (y + height as i64).min(self.height as i64 + margin),
        ];
        if let Some([left, top, width, height]) = self.clip {
            bounds[0] = bounds[0].max(i64::from(left));
            bounds[1] = bounds[1].max(i64::from(top));
            bounds[2] = bounds[2].min(i64::from(left) + i64::from(width));
            bounds[3] = bounds[3].min(i64::from(top) + i64::from(height));
        }
        ([x, y], bounds)
    }

    /// 普通 ANI 与单色描边共用几何、翻转和取样规则。
    fn draw_sprite<const OUTLINE: bool>(
        &mut self,
        sprite: &Sprite,
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
        distance: u8,
    ) {
        if sprite.pixels.is_empty()
            || style.rgba[3] <= style.alpha_ref
            || style.scale.contains(&0.0)
            || !style.scale.iter().all(|v| v.is_finite())
            || !style.rotation.is_finite()
        {
            return;
        }
        if let Some(anchor) = style.integer_anchor(position, offset) {
            self.sprite_untransformed::<OUTLINE>(sprite, anchor, style, distance);
            return;
        }
        let [x, y] = position;
        let [sx, sy] = style.scale.map(f64::from);
        let [ox, oy] = offset.map(f64::from);
        let (sin, cos) = style.rotation_basis();
        let (flip_x, flip_y) = (matches!(style.flip, 1 | 3), matches!(style.flip, 2 | 3));
        let (l, t) = (f64::from(sprite.trim[0]), f64::from(sprite.trim[1]));
        let corners = style.project_corners(style.local_corners(sprite, offset), position, (sin, cos));
        let [left, top, right, bottom] = self.transformed_bounds(corners, distance);
        if left >= right || top >= bottom {
            return;
        }
        // 无旋转缩放可分轴取样。一次生成横向列号，所有行共用，避免逐点求逆矩阵。
        if style.rotation == 0. && !flip_x && !flip_y {
            self.columns.clear();
            let mut start = left;
            for xx in left..right {
                let px = (xx as f64 + 0.5 - f64::from(x)) / sx - (ox + l);
                if let Some(column) = Sample::at(px, sprite.width) {
                    self.columns.push(column);
                } else if self.columns.is_empty() {
                    start += 1;
                }
            }
            let row_at = |yy: f64| {
                let py = (yy + 0.5 - f64::from(y)) / sy - (oy + t);
                Sample::at(py, sprite.height).map(|v| Row::new(sprite, v))
            };
            if OUTLINE && style.effect == 2 && let Some(color) = style.effect_rgb {
                // IMAGE RATE 可逐帧改变两个轴。列号已按本帧的投影产生，负倍率也已反向取样。
                let end = i64::from(start) + self.columns.len() as i64;
                self.composite_outline_rows(
                    [i64::from(start), i64::from(top), end, i64::from(bottom)],
                    false, style, color, distance,
                    |yy, columns, colors, dst| {
                        let Some(row) = row_at(yy as f64) else {
                            return false;
                        };
                        for (out, &column) in dst.iter_mut().zip(columns) {
                            *out = colors[row.pixel(column)[3] as usize];
                        }
                        true
                    },
                );
                return;
            }
            for yy in top..bottom {
                let Some(row) = row_at(yy as f64) else {
                    continue;
                };
                if !OUTLINE
                    && style.alpha_ref == 0
                    && matches!(style.effect, 0 | 2)
                    && style.effect_rgb.is_none()
                    && style.rgba[..3] == [255; 3]
                {
                    self.sampled_pixels.clear();
                    self.sampled_pixels.extend(
                        self.columns
                            .iter()
                            .map(|&column| row.pixel(column)),
                    );
                    let dst = yy as usize * self.width + start as usize;
                    let output = &mut self.pixels[dst..dst + self.sampled_pixels.len()];
                    if style.effect == 2 {
                        blend::add_alpha_row(output, &self.sampled_pixels, style.rgba[3]);
                    } else {
                        blend::alpha_row(output, &self.sampled_pixels, style.rgba[3]);
                    }
                    continue;
                }
                for i in 0..self.columns.len() {
                    let source = row.pixel(self.columns[i]);
                    self.sprite_pixel::<OUTLINE>(start + i as i32, yy, source, style, distance);
                }
            }
            return;
        }
        // BBC68F..BBC744 从裁剪起点到锚点铺满源图，另一侧反向取样。
        // 对称轴上的两个半面共用同一条边，避免 LINEARDODGE 重复叠加。
        let rx = (ox + l).abs();
        let ry = (oy + t).abs();
        if (flip_x && rx == 0.) || (flip_y && ry == 0.) {
            return;
        }
        let ux = if flip_x { sprite.width as f64 / rx } else { 1. };
        let uy = if flip_y { sprite.height as f64 / ry } else { 1. };
        for yy in top..bottom {
            for xx in left..right {
                let (dx, dy) = (
                    xx as f64 + 0.5 - f64::from(x),
                    yy as f64 + 0.5 - f64::from(y),
                );
                let (px, py) = if style.screen_scale {
                    let (u, v) = (dx / sx, dy / sy);
                    (u * cos + v * sin, -u * sin + v * cos)
                } else {
                    ((dx * cos + dy * sin) / sx, (-dx * sin + dy * cos) / sy)
                };
                let px = if flip_x { (rx - px.abs()) * ux } else { px - ox - l };
                let py = if flip_y { (ry - py.abs()) * uy } else { py - oy - t };
                let (px, py) = (px.floor() as i64, py.floor() as i64);
                if px < 0 || py < 0 || px >= sprite.width as i64 || py >= sprite.height as i64 {
                    continue;
                }
                let source = sprite.pixels[py as usize * sprite.width + px as usize];
                self.sprite_pixel::<OUTLINE>(xx, yy, source, style, distance);
            }
        }
    }

    /// 普通原尺寸图像按整数行绘制，避免每像素重复执行无需使用的矩阵逆变换。
    fn sprite_untransformed<const OUTLINE: bool>(
        &mut self,
        sprite: &Sprite,
        position: [i32; 2],
        style: SpriteStyle,
        distance: u8,
    ) {
        let mirror = style.scale[0] < 0.;
        let ([x, y], bounds) = self.integer_bounds(
            sprite.trim, [sprite.width, sprite.height], position, mirror, distance,
        );
        if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
            return;
        }
        if OUTLINE
            && style.effect == 2
            && let Some(color) = style.effect_rgb
        {
            self.outline_rows((&sprite.pixels, sprite.width), [x, y], bounds, mirror, style, color, distance);
            return;
        }
        // 不透明区段的 Alpha 只由样式决定，入口已经检验过；半透明帧须逐像素比较。
        if !OUTLINE
            && style.rgba[..3] == [255; 3]
            && style.effect == 0
            && (style.alpha_ref == 0 || sprite.raster().opaque)
        {
            let raster = sprite.raster();
            let left = (bounds[0] - x) as usize;
            let right = (bounds[2] - x) as usize;
            let (first, last) = if mirror {
                (sprite.width - right, sprite.width - left)
            } else {
                (left, right)
            };
            // 不透明图块按已裁剪行直接复制，不必在每行重新枚举透明区段。
            if raster.opaque && !mirror && style.rgba[3] == 255 {
                let width = last - first;
                let mut src = (bounds[1] - y) as usize * sprite.width + first;
                let mut dst = bounds[1] as usize * self.width + bounds[0] as usize;
                for _ in bounds[1]..bounds[3] {
                    self.pixels[dst..dst + width].copy_from_slice(&raster.rgb[src..src + width]);
                    src += sprite.width;
                    dst += self.width;
                }
                return;
            }
            for yy in bounds[1]..bounds[3] {
                let sy = (yy - y) as usize;
                let source = sy * sprite.width;
                let target = yy as usize * self.width + bounds[0] as usize;
                let spans = &raster.spans[raster.rows[sy].clone()];
                // 密集短段的逐段分派和行尾开销高于一次向量混合；稀疏图像仍按原区段复制。
                if !mirror && spans.len() >= 4 && spans.len() * 8 >= last - first {
                    blend::alpha_row(
                        &mut self.pixels[target..target + last - first],
                        &sprite.pixels[source + first..source + last],
                        style.rgba[3],
                    );
                    continue;
                }
                for span in spans {
                    let start = span.start.max(first);
                    let end = span.end.min(last);
                    if start >= end {
                        continue;
                    }
                    let dst = target + if mirror { last - end } else { start - first };
                    let output = &mut self.pixels[dst..dst + end - start];
                    if let Some(mut color) = span.uniform {
                        color[3] =
                            ((u32::from(color[3]) * u32::from(style.rgba[3]) + 127) / 255) as u8;
                        blend::solid_row(output, color);
                        continue;
                    }
                    if span.opaque && style.rgba[3] == 255 {
                        let input = &raster.rgb[source + start..source + end];
                        if mirror {
                            for (pixel, &rgb) in output.iter_mut().zip(input.iter().rev()) {
                                *pixel = rgb;
                            }
                        } else {
                            output.copy_from_slice(input);
                        }
                    } else {
                        let input = &sprite.pixels[source + start..source + end];
                        if mirror {
                            for (pixel, &rgba) in output.iter_mut().zip(input.iter().rev()) {
                                let mut source = rgba;
                                source[3] = ((u32::from(source[3]) * u32::from(style.rgba[3])
                                    + 127)
                                    / 255) as u8;
                                Self::blend_pixel(pixel, source);
                            }
                        } else {
                            blend::alpha_row(output, input, style.rgba[3]);
                        }
                    }
                }
            }
            return;
        }
        // 正向可用 AVX2 即时调制。镜像复用同一份预乘图，按行倒序相加，避免逐像素调制。
        if !OUTLINE
            && style.alpha_ref == 0
            && style.plain_additive()
            && (mirror || sprite.additive.get().is_some() || !blend::wide_supported())
        {
            let colors = sprite.additive_pixels();
            let len = (bounds[2] - bounds[0]) as usize;
            let start = if mirror {
                sprite.width - (bounds[2] - x) as usize
            } else {
                (bounds[0] - x) as usize
            };
            for yy in bounds[1]..bounds[3] {
                let src = (yy - y) as usize * sprite.width + start;
                let dst = yy as usize * self.width + bounds[0] as usize;
                let input = &colors[src..src + len];
                let output = &mut self.pixels[dst..dst + len];
                blend::add_packed_row(output, input, mirror);
            }
            return;
        }
        if !OUTLINE
            && style.alpha_ref == 0
            && style.effect == 2
            && style.effect_rgb.is_none()
            && style.rgba[..3] == [255; 3]
        {
            let len = (bounds[2] - bounds[0]) as usize;
            let start = if mirror {
                sprite.width - (bounds[2] - x) as usize
            } else {
                (bounds[0] - x) as usize
            };
            for yy in bounds[1]..bounds[3] {
                let src = (yy - y) as usize * sprite.width + start;
                let dst = yy as usize * self.width + bounds[0] as usize;
                let input = &sprite.pixels[src..src + len];
                let output = &mut self.pixels[dst..dst + len];
                if mirror {
                    for (pixel, &rgba) in output.iter_mut().zip(input.iter().rev()) {
                        blend::add_alpha(pixel, rgba, style.rgba[3]);
                    }
                } else {
                    blend::add_alpha_row(output, input, style.rgba[3]);
                }
            }
            return;
        }
        for yy in bounds[1]..bounds[3] {
            let row = (yy - y) as usize * sprite.width;
            for xx in bounds[0]..bounds[2] {
                let sx = (xx - x) as usize;
                let source = sprite.pixels[row + if mirror { sprite.width - 1 - sx } else { sx }];
                if source[3] <= style.alpha_ref {
                    continue;
                }
                if !OUTLINE && style.rgba == [255; 4] && style.effect == 0 {
                    Self::blend_pixel(
                        &mut self.pixels[yy as usize * self.width + xx as usize],
                        source,
                    );
                } else if !OUTLINE && style.effect == 5 && style.alpha_ref == 0 {
                    let [r, g, b] = style.effect_rgb.unwrap_or_default();
                    let alpha =
                        ((u32::from(source[3]) * u32::from(style.rgba[3]) + 127) / 255) as u8;
                    Self::blend_pixel(
                        &mut self.pixels[yy as usize * self.width + xx as usize],
                        [r, g, b, alpha],
                    );
                } else {
                    self.sprite_pixel::<OUTLINE>(xx as i32, yy as i32, source, style, distance);
                }
            }
        }
    }

    /// 原尺寸和已投影的图像直接按源行调色，镜像由行混合器反向读取。
    fn outline_rows(
        &mut self,
        (pixels, width): (&[[u8; 4]], usize),
        [x, y]: [i64; 2],
        bounds: [i64; 4],
        mirror: bool,
        style: SpriteStyle,
        color: [u8; 3],
        distance: u8,
    ) {
        let [left, _, right, _] = bounds;
        let first = if mirror {
            width - (right - x) as usize
        } else {
            (left - x) as usize
        };
        self.composite_outline_rows(bounds, mirror, style, color, distance, |yy, _, colors, dst| {
            let src = (yy - y) as usize * width + first;
            let row = &pixels[src..src + dst.len()];
            for (out, p) in dst.iter_mut().zip(row) {
                *out = colors[p[3] as usize];
            }
            true
        });
    }

    /// 缩放和原尺寸共用调色表及分行饱和加法。八个偏移独立舍入，不能先合并 Alpha。
    fn composite_outline_rows(
        &mut self,
        [left, top, right, bottom]: [i64; 4],
        mirror: bool,
        style: SpriteStyle,
        color: [u8; 3],
        distance: u8,
        sample: impl Fn(i64, &[Sample], &[u32; 256], &mut [u32]) -> bool,
    ) {
        if right <= left {
            return;
        }
        // 源中心允许位于画布外，目标只写入本次重绘区域。
        let d = i64::from(distance);
        let [l, t, w, h] = self
            .outline_clip
            .unwrap_or([0, 0, self.width as i32, self.height as i32])
            .map(i64::from);
        let ranges = [-d, 0, d].map(|dx| {
            let start = (left + dx).max(l);
            let end = (right + dx).min(l + w);
            (
                start as usize,
                (start - dx - left) as usize,
                (end - start).max(0) as usize,
            )
        });
        let colors: [u32; 256] = std::array::from_fn(|a| {
            let alpha = (a as u32 * u32::from(style.rgba[3]) + 127) / 255;
            if alpha <= u32::from(style.alpha_ref) {
                return 0;
            }
            let [r, g, b] = color.map(|c| ((u32::from(c) * alpha + 127) / 255) as u8);
            u32::from_le_bytes([b, g, r, 0])
        });
        let len = (right - left) as usize;
        self.tile_rgb.resize(len, 0);
        for yy in top..bottom {
            if !sample(yy, &self.columns, &colors, &mut self.tile_rgb) {
                continue;
            }
            for row in [yy - d, yy, yy + d] {
                if row < t || row >= t + h {
                    continue;
                }
                for (i, &(dst, offset, count)) in ranges.iter().enumerate() {
                    if count == 0 || (i == 1 && row == yy) {
                        continue;
                    }
                    let dst = row as usize * self.width + dst;
                    let start = if mirror { len - offset - count } else { offset };
                    blend::add_packed_row(
                        &mut self.pixels[dst..dst + count],
                        &self.tile_rgb[start..start + count],
                        mirror,
                    );
                }
            }
        }
    }

    /// AD5DA0 的 MONOCHROME 可以和 LINEARDODGE 同时开启，图像 Alpha 仍参与调制。
    #[inline]
    fn sprite_pixel<const OUTLINE: bool>(
        &mut self,
        x: i32,
        y: i32,
        source: [u8; 4],
        style: SpriteStyle,
        distance: u8,
    ) {
        if source[3] == 0 {
            return;
        }
        let tint = match style.effect {
            5 => Some(style.effect_rgb.unwrap_or_default()),
            2 | 3 => style.effect_rgb,
            _ => None,
        };
        let rgba: [u8; 4] = std::array::from_fn(|i| {
            if i < 3
                && let Some(rgb) = tint
            {
                return rgb[i];
            }
            ((u32::from(source[i]) * u32::from(style.rgba[i]) + 127) / 255) as u8
        });
        if rgba[3] <= style.alpha_ref {
            return;
        }
        if !OUTLINE && style.effect != 2 {
            self.effect(x, y, rgba, style.effect);
            return;
        }
        if let Some([l, t, w, h]) = self.clip
            && (x < l || y < t || x >= l.saturating_add(w) || y >= t.saturating_add(h))
        {
            return;
        }
        let rgb = [0, 1, 2].map(|i| ((u32::from(rgba[i]) * u32::from(rgba[3]) + 127) / 255) as u8);
        if !OUTLINE {
            add_rgb(&mut self.pixels[y as usize * self.width + x as usize], rgb);
            return;
        }
        // 画布内部的八邻域无需逐点裁剪。帧裁剪随描边一起平移，故在源中心检查一次。
        let d = i32::from(distance);
        if x >= d
            && y >= d
            && x + d < self.width as i32
            && y + d < self.height as i32
            && self
                .outline_clip
                .is_none_or(|[l, t, w, h]| x - d >= l && y - d >= t && x + d < l + w && y + d < t + h)
        {
            let mid = y as usize * self.width + x as usize;
            let d = usize::from(distance);
            for row in [mid - d * self.width, mid + d * self.width] {
                let dst = &mut self.pixels[row - d..=row + d];
                add_rgb(&mut dst[0], rgb);
                add_rgb(&mut dst[d], rgb);
                add_rgb(&mut dst[2 * d], rgb);
            }
            add_rgb(&mut self.pixels[mid - d], rgb);
            add_rgb(&mut self.pixels[mid + d], rgb);
            return;
        }
        for yy in [y - d, y, y + d] {
            if yy < 0 || yy >= self.height as i32 {
                continue;
            }
            let row = yy as usize * self.width;
            for xx in [x - d, x, x + d] {
                if xx < 0 || xx >= self.width as i32 || (xx == x && yy == y) {
                    continue;
                }
                if self
                    .outline_clip
                    .is_some_and(|[l, t, w, h]| xx < l || yy < t || xx >= l + w || yy >= t + h)
                {
                    continue;
                }
                add_rgb(&mut self.pixels[row + xx as usize], rgb);
            }
        }
    }

    /// 把一帧图像平铺到指定矩形，支持原控件中一像素宽的边框和背景条。
    pub fn tile(&mut self, sprite: &Sprite, rect: [i32; 4]) {
        if self.recording && self.record(retained::Operation::Tile(sprite.clone(), rect)) {
            return;
        }
        let [x, y, w, h] = rect;
        if w <= 0 || h <= 0 || sprite.canvas[0] <= 0 || sprite.canvas[1] <= 0 {
            return;
        }
        let old = setClip(self, rect);
        // 无裁剪留白的 IMG 可先展开一个重复周期，再按整行复制或 Alpha 混合。
        if sprite.trim == [0, 0]
            && sprite.canvas == [sprite.width as i32, sprite.height as i32]
            && !sprite.pixels.is_empty()
        {
            let [l, t, cw, ch] = self.clip.expect("tile clip");
            let left = l.max(0) as usize;
            let top = t.max(0) as usize;
            let right = l.saturating_add(cw).max(0).min(self.width as i32) as usize;
            let bottom = t.saturating_add(ch).max(0).min(self.height as i32) as usize;
            if left < right && top < bottom {
                let width = right - left;
                let rows = sprite.height.min(bottom - top);
                let first_x = ((left as i64 - i64::from(x)) % sprite.width as i64) as usize;
                let first_y = ((top as i64 - i64::from(y)) % sprite.height as i64) as usize;
                let raster = sprite.raster();
                if let Some(color) = raster.uniform {
                    DrawBox(self, x, y, w, h, color);
                    releaseClip(self, old);
                    return;
                }
                self.tile_rgb.clear();
                self.tile_pixels.clear();
                for row in 0..rows {
                    let start = ((first_y + row) % sprite.height) * sprite.width;
                    for column in 0..width {
                        let source = start + (first_x + column) % sprite.width;
                        if raster.opaque {
                            self.tile_rgb.push(raster.rgb[source]);
                        } else {
                            self.tile_pixels.push(sprite.pixels[source]);
                        }
                    }
                }
                for row in 0..bottom - top {
                    let start = (row % rows) * width;
                    let dst = (top + row) * self.width + left;
                    let output = &mut self.pixels[dst..dst + width];
                    if raster.opaque {
                        output.copy_from_slice(&self.tile_rgb[start..start + width]);
                    } else {
                        blend::alpha_row(output, &self.tile_pixels[start..start + width], 255);
                    }
                }
            }
            releaseClip(self, old);
            return;
        }
        let first_x = x.max(0) - x.max(0).saturating_sub(x) % sprite.canvas[0];
        let first_y = y.max(0) - y.max(0).saturating_sub(y) % sprite.canvas[1];
        for yy in (first_y..y.saturating_add(h).min(self.height as i32))
            .step_by(sprite.canvas[1] as usize)
        {
            for xx in (first_x..x.saturating_add(w).min(self.width as i32))
                .step_by(sprite.canvas[0] as usize)
            {
                self.sprite(sprite, xx, yy);
            }
        }
        releaseClip(self, old);
    }

    /// 在当前合成层上按圆心距离逐渐遮暗，内圈不变，外圈全黑。缓存回放只计算脏区。
    pub(crate) fn vignette(&mut self, center: [i32; 2], radii: [i32; 2]) {
        if self.record(retained::Operation::Vignette(center, radii)) {
            return;
        }
        let [cx, cy] = center.map(|n| n as f32);
        let [inner, outer] = radii.map(|n| n as f32);
        debug_assert!(inner >= 0. && outer > inner);
        let span = 1. / (outer - inner);
        let [width, height] = [self.width as i32, self.height as i32];
        let [x, y, w, h] = self.clip.unwrap_or([0, 0, width, height]);
        let left = x.max(0);
        let right = x.saturating_add(w).min(width);
        if left >= right {
            return;
        }
        for row in y.max(0)..y.saturating_add(h).min(height) {
            let dy = row as f32 + 0.5 - cy;
            let start = row as usize * self.width;
            let line = &mut self.pixels[start + left as usize..start + right as usize];
            if dy.abs() >= outer {
                line.fill(0);
                continue;
            }
            for (column, pixel) in (left..right).zip(line) {
                let dx = column as f32 + 0.5 - cx;
                let distance2 = dx * dx + dy * dy;
                if distance2 >= outer * outer {
                    *pixel = 0;
                } else if distance2 > inner * inner {
                    // 三次平滑插值让内外边界的斜率均为零，按 8 位定点分别衰减 RGB。
                    let t = (outer - distance2.sqrt()) * span;
                    let light = (t * t * (3. - 2. * t) * 256. + 0.5) as u32;
                    let rb = ((*pixel & 0xff00ff) * light + 0x800080) >> 8;
                    let g = ((*pixel & 0x00ff00) * light + 0x008000) >> 8;
                    *pixel = (rb & 0xff00ff) | (g & 0x00ff00);
                }
            }
        }
    }

    /// 绘制矩形，边界被裁剪后再迭代，避免越界坐标造成巨量循环。
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: [u8; 4]) {
        let rect=[x,y,w,h];
        let [x,y,w,h]=self.camera_zoom.map_or(rect,|z|z.rect(rect));
        if self.record(retained::Operation::Rect([x, y, w, h], color)) {
            return;
        }
        if color[3] == 0 {
            return;
        }
        let mut bounds = [
            x.max(0),
            y.max(0),
            x.saturating_add(w).min(self.width as i32),
            y.saturating_add(h).min(self.height as i32),
        ];
        if let Some([l, t, cw, ch]) = self.clip {
            bounds = [
                bounds[0].max(l),
                bounds[1].max(t),
                bounds[2].min(l.saturating_add(cw)),
                bounds[3].min(t.saturating_add(ch)),
            ];
        }
        if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
            return;
        }
        let width = (bounds[2] - bounds[0]) as usize;
        for yy in bounds[1]..bounds[3] {
            let start = yy as usize * self.width + bounds[0] as usize;
            let output = &mut self.pixels[start..start + width];
            blend::solid_row(output, color);
        }
    }

    /// 保留屏幕坐标供遮挡、变化区域和软件回放使用。未裁剪的地图原图可共用显卡镜头。
    pub(crate) fn map_tile(&mut self, sprite: &Sprite, position: [i32; 2], camera: [i32; 2]) {
        if self.camera_zoom.is_some() || !self.recording || self.clip.is_some() {
            self.sprite_styled(sprite, position, SpriteStyle::default());
            return;
        }
        let operation = retained::Operation::Sprite {
            sprite: sprite.clone(),
            position,
            offset: [0; 2],
            style: SpriteStyle::default(),
            outline: 0,
        };
        let operation = {
            let mut operation = operation;
            if self.mobile_surface { operation.mobile_translate(self.origin_x()); }
            operation
        };
        let frame = self.retained.as_mut().unwrap();
        if self.gpu_recording {
            frame.push_world(operation, camera);
        } else {
            frame.push(operation, None);
        }
    }

    /// 按 IMG 裁剪位置合成图片，空帧不访问正文。
    pub fn sprite(&mut self, sprite: &Sprite, x: i32, y: i32) {
        self.sprite_styled(sprite, [x, y], SpriteStyle::default());
    }

    /// 传统页面的状态文字仍停靠在 640 区域，宽屏地图停靠在实际右边缘。
    pub(crate) fn content_right(&self) -> usize {
        if self.mobile_surface && !self.mobile_content { return crate::town::VIEW_WIDTH as usize; }
        self.width - self.origin_x() as usize
    }

    /// 平台输入法在画布结束录制之后仍需保留 UI 原点。
    pub(crate) fn ime_origin_x(&self) -> i32 {
        if self.mobile_surface { return (self.width as i32 - crate::town::VIEW_WIDTH) / 2; }
        0
    }

    /// 计算物理像素视口：放大只取整数倍，居中留边；小于原图时才缩小。
    pub fn viewport(&self, width: usize, height: usize) -> Option<[usize; 4]> {
        if width == 0 || height == 0 {
            return None;
        }
        if self.mobile_surface { return self.mobile_viewport(width, height); }
        let scale = (width / self.width).min(height / self.height);
        let (w, h) = if scale > 0 {
            (self.width * scale, self.height * scale)
        } else if width * self.height <= height * self.width {
            (width, self.height * width / self.width)
        } else {
            (self.width * height / self.height, height)
        };
        (w > 0 && h > 0).then_some([(width - w) / 2, (height - h) / 2, w, h])
    }

    /// 按公共视口复制原始像素或整数倍像素块，不对放大的文字和素材重新采样。
    pub fn present(&self, target: &mut [u32], width: usize, height: usize) {
        if width == self.width && height == self.height && target.len() == self.pixels.len() {
            target.copy_from_slice(&self.pixels);
            return;
        }
        // Retina 的完整两倍客户区每行只展开一次。相邻两行相同，无需逐像素除法和预填留边。
        if width == self.width * 2 && height == self.height * 2 && target.len() == width * height {
            for (src, rows) in self
                .pixels
                .chunks_exact(self.width)
                .zip(target.chunks_exact_mut(width * 2))
            {
                let (first, second) = rows.split_at_mut(width);
                for (&pixel, pair) in src.iter().zip(first.chunks_exact_mut(2)) {
                    pair.copy_from_slice(&[pixel, pixel]);
                }
                second.copy_from_slice(first);
            }
            return;
        }
        target.fill(0x101010);
        let Some([left, top, w, h]) = self.viewport(width, height) else {
            return;
        };
        for y in 0..h {
            for x in 0..w {
                target[(top + y) * width + left + x] =
                    self.pixels[(y * self.height / h) * self.width + x * self.width / w];
            }
        }
    }

    /// 将窗口中的鼠标位置转换回逻辑坐标，排除居中留边区域。
    pub fn pointer(&self, x: f64, y: f64, width: usize, height: usize) -> Option<[i32; 2]> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let [left, top, w, h] = self.viewport(width, height)?;
        let (x, y) = (x - left as f64, y - top as f64);
        if self.mobile_surface {
            if x < 0. || y < 0. || x >= w as f64 || y >= h as f64 {return None;}
            let px = (x.floor() as usize * self.width / w) as i32 - self.ime_origin_x();
            let py = (y.floor() as usize * self.height / h) as i32;
            return (self.mobile_content || (0..crate::town::VIEW_WIDTH).contains(&px)).then_some([px,py]);
        }
        (x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64).then(|| {
            [
                (x.floor() as usize * self.width / w) as i32,
                (y.floor() as usize * self.height / h) as i32,
            ]
        })
    }

    /// 独占写出 PNG，供 Python 检查和人工查看，不操作桌面窗口。
    pub fn save(&self, path: &Path) -> Result<()> {
        let writer = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
        let mut encoder = png::Encoder::new(writer, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let raw: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        encoder.write_header()?.write_image_data(&raw)?;
        Ok(())
    }
}
