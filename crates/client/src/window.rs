//! PVF 窗口和控件示例共用的平台后端，鼠标、IME、剪贴板和计时保持同一实现。
use crate::global::draw::DrawBox;
#[cfg(not(target_env = "ohos"))]
mod damage;
#[cfg(target_env = "ohos")]
pub(crate) mod ohos;
#[cfg(target_env = "ohos")]
use ohos::run_window;
#[cfg(not(target_env = "ohos"))]
pub use winit::event::TouchPhase;

/// XComponent 与其他平台共用四种触点阶段，不把桌面窗口库链接进鸿蒙应用。
#[cfg(target_env = "ohos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}
#[cfg(target_os = "android")]
pub(crate) mod android;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(mobile_platform)]
mod mobile;
#[cfg(mobile_install)]
mod gles;
#[cfg(target_os = "macos")]
mod macos;
pub(crate) mod metrics;
#[cfg(windows)]
mod popup;
#[cfg(not(target_env = "ohos"))]
mod scheduling;
use crate::{assets::Assets, canvas::Canvas, font::Font, scene::Scene};
use anyhow::Result;
#[cfg(not(target_env = "ohos"))]
use anyhow::{Context, ensure};
use std::time::{Duration, Instant};
#[cfg(not(target_env = "ohos"))]
use std::{num::NonZeroU32, sync::Arc};
#[cfg(not(any(target_env = "ohos",target_os = "macos")))]
use winit::event::MouseScrollDelta;
#[cfg(not(target_env = "ohos"))]
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, Ime, MouseButton, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, ModifiersState},
    window::{Window, WindowId},
};

/// winit 的 iOS inner_size 只含安全区。Metal 图层与 UITouch 都使用整个 UIWindow。
#[cfg(not(target_env = "ohos"))]
fn surface_pixels(window: &Window) -> PhysicalSize<u32> {
    #[cfg(target_os = "ios")]
    { window.outer_size() }
    #[cfg(not(target_os = "ios"))]
    { window.inner_size() }
}

// Citris-60 客户端两张同场景截图的差分覆盖 y=0..22，首尾各为一像素边线。
const BANNER_HEIGHT: i32 = 23;
impl Scene {
    /// 横幅、开始拖动与维持拖动共用场景许可，进入副本时立即失效。
    fn can_drag_window(&self) -> bool {
        self.windowed && self.allow_window_drag && self.window_focused
    }

    /// 顶部的队伍头像、菜单等交互控件优先，空白处才显示横幅并开始移动窗口。
    pub(crate) fn window_banner(&self) -> bool {
        self.can_drag_window()
            && self.pressed.is_none()
            && self.control_window_drag.is_none()
            && self.drag.is_none()
            && !self.edit_drag
            && self
                .pointer
                .is_some_and(|[_, y]| (0..BANNER_HEIGHT).contains(&y))
            && self.hit().is_none()
    }

    /// 在当前画面上合成横幅，保留下面的频道信息，游戏光标最后绘制。
    pub(crate) fn draw_window_banner(&self, canvas: &mut Canvas) {
        if !self.window_banner() {
            return;
        }
        let edge = [229, 204, 154, 191];
        // 宽屏在录制时会加上中央界面原点，横幅从物理画布的第一列开始。
        let left = -canvas.origin_x();
        let width = canvas.width as i32;
        DrawBox(canvas, left, 0, width, 1, edge);
        DrawBox(canvas, left, 1, width, BANNER_HEIGHT - 2, [0, 0, 0, 201]);
        DrawBox(canvas, left, BANNER_HEIGHT - 1, width, 1, edge);
    }
}

/// 示例在公共控件绘制后追加类型及状态标注，不改变控件输入或资源。
pub type Decoration = fn(&Scene, &mut Font, &mut Canvas) -> Result<()>;

/// 页面控制器在同一窗口事件循环消费业务通知，不复制平台输入和绘制实现。
pub trait Controller {
    /// 先由可见的移动控件捕获触点，其余输入沿用公共窗口的单指鼠标。
    fn game_touch(&mut self, _scene: &mut Scene, _font: &mut Font, _mouse_free: bool,
        _id: u64, _phase: TouchPhase, _point: Option<[i32; 2]>) -> Result<bool> {
        Ok(false)
    }
    /// 全屏页面可在保留采样的同时隐藏顶层性能文字。
    fn show_metrics(&self) -> bool {
        true
    }

    /// 仅正式客户端提供本机窗口配置，预览和测试控制器不读写。
    fn load_window_position(&self, _assets: &Assets) -> Result<Option<[i32; 2]>> {
        Ok(None)
    }

    /// 保存最近一次普通窗口的物理坐标。
    fn save_window_position(&self, _assets: &Assets, _position: [i32; 2]) -> Result<()> {
        Ok(())
    }

    /// 处理输入与异步响应；返回 true 请求关闭窗口。
    fn update(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<bool>;
    /// 读取网络线程最近一次取得的频道往返时间，离线窗口没有样本。
    fn ping(&self) -> Option<Duration> {
        None
    }
    /// 页面可消费公共命名键；未消费的键继续交给编辑与控件焦点处理。
    fn key(&mut self, _key: &str, _scene: &mut Scene, _font: &mut Font, _assets: &mut Assets) -> Result<bool> {
        Ok(false)
    }
    /// 游戏控制器消费完整按下/松开事件；页面控件仍使用既有命名键接口。
    fn key_state(&mut self, _key: &str, _down: bool) -> bool {
        false
    }
    /// 游戏界面按硬件按下沿分发快捷键，文字编辑仍走逻辑键。
    fn game_keyboard(&self) -> bool {
        false
    }
    /// 游戏控制器选择物理键语义；None 表示当前页面继续沿用 UI 的逻辑键入口。
    fn physical_key_state(&mut self, _key: &str, _down: bool) -> Option<bool> {
        None
    }
    /// 转交窗口焦点，允许游戏解除丢失松键事件后的持续输入。
    fn window_focus(&mut self, _focused: bool) {}
}

/// 在窗口消息循环中等待上一帧时保留已经完成的场景录制，不能二次推进逻辑。
struct Prepared {
    now: Instant,
    update_end: Option<Instant>,
    report: crate::scene::Report,
    #[cfg(mobile_platform)]
    text_start: Instant,
    ready: Instant,
}

/// 异步呈现返回前只保存本帧计时和统计，不持有可变的游戏场景。
#[cfg(not(target_env = "ohos"))]
struct Submitted {
    #[cfg(mobile_platform)]
    stages: [Instant; 4],
    now: Instant,
    render_end: Option<Instant>,
    sample: Option<crate::frame_profile::FrameSample>,
}

struct App {
    #[cfg(target_env = "ohos")]
    pixels: [u32; 2],
    #[cfg(target_env = "ohos")]
    keyboard: ohos::Keyboard,
    #[cfg(target_os = "ios")]
    frame_proxy: winit::event_loop::EventLoopProxy<()>,
    #[cfg(target_os = "ios")]
    display_link: Option<ios::DisplayLink>,
    #[cfg(not(target_env = "ohos"))]
    prepared: Option<Prepared>,
    #[cfg(not(target_env = "ohos"))]
    submitted: std::collections::VecDeque<Submitted>,
    audio: Option<crate::audio::Output>,
    assets: Assets,
    font: Font,
    scene: Scene,
    canvas: Canvas,
    #[cfg(not(target_env = "ohos"))]
    window: Option<Arc<Window>>,
    #[cfg(not(target_env = "ohos"))]
    gpu: Option<Box<crate::canvas::gpu::GpuWindow>>,
    #[cfg(not(target_env = "ohos"))]
    selection: crate::canvas::gpu::Selection,
    #[cfg(not(target_env = "ohos"))]
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    #[cfg(not(target_env = "ohos"))]
    error: Option<anyhow::Error>,
    #[cfg(not(target_env = "ohos"))]
    smoke: bool,
    frames: usize,
    last_tick: Instant,
    #[cfg(not(target_env = "ohos"))]
    modifiers: ModifiersState,
    #[cfg(target_os = "macos")]
    scroll_remainder: f64,
    #[cfg(target_os = "macos")]
    metal_skipped: bool,
    #[cfg(not(mobile_platform))]
    clipboard: Option<arboard::Clipboard>,
    #[cfg(mobile_platform)]
    mobile: mobile::Mobile,
    #[cfg(target_os = "android")]
    gles: Option<gles::Presenter>,
    decorate: Option<Decoration>,
    controller: Option<Box<dyn Controller>>,
    close_requested: bool,
    metrics: Option<metrics::GameMetrics>,
    #[cfg(not(target_env = "ohos"))]
    profile: Option<crate::frame_profile::FrameProfile>,
    #[cfg(not(target_env = "ohos"))]
    cursor_visible: Option<bool>,
    #[cfg(not(target_env = "ohos"))]
    platform_ime: Option<(Option<[i32; 4]>, [u32; 2])>,
    #[cfg(target_os = "android")]
    android_ime: android::ime::Keyboard,
    #[cfg(not(target_env = "ohos"))]
    surface_size: Option<[u32; 2]>,
    #[cfg(not(target_env = "ohos"))]
    surface_invalidated: bool,
    #[cfg(not(target_env = "ohos"))]
    display_mode: u32,
    #[cfg(not(target_env = "ohos"))]
    window_position: Option<[i32; 2]>,
    #[cfg(windows)]
    window_drag: popup::Drag,
    #[cfg(not(target_env = "ohos"))]
    presentation: damage::Presentation,
}

/// 允许窗口跨屏，只要顶部仍有可拖动的部分位于某块显示器上。
#[cfg(not(target_env = "ohos"))]
fn reachable(
    [x, y]: [i32; 2],
    width: u32,
    origin: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
) -> bool {
    let (left, top) = (i64::from(origin.x), i64::from(origin.y));
    let (x, y) = (i64::from(x), i64::from(y));
    x < left + i64::from(size.width)
        && x + i64::from(width) > left
        && (top..top + i64::from(size.height)).contains(&y)
}

#[cfg(not(target_env = "ohos"))]
impl App {
    /// Mac 的原生窗口按点布局，画布继续使用原始游戏坐标。其他平台沿用物理客户区尺寸。
    fn window_size(&self) -> winit::dpi::Size {
        let (w, h) = (self.canvas.width, self.canvas.height);
        if cfg!(target_os = "macos") {
            winit::dpi::LogicalSize::new(w as f64, h as f64).into()
        } else {
            PhysicalSize::new(w as u32, h as u32).into()
        }
    }

    /// macOS 前台客户端从登录页起沿用游戏设置。文字输入和战斗按键的切换不改变呈现模式。
    fn vertical_sync(&self) -> bool {
        if cfg!(target_os = "macos") {
            return self.controller.is_none()
                || !self.scene.window_focused
                || self.assets.options.game.vertical_sync_enabled();
        }
        self.controller.as_ref().is_some_and(|c| c.game_keyboard())
            && self.assets.options.game.vertical_sync_enabled()
    }

    /// 各平台共用选区和剪贴板，只有写入系统剪贴板成功后才删除原文。
    fn clipboard_shortcut(&mut self, text: &str, shift: bool) -> Result<()> {
        match text.to_lowercase().as_str() {
            "a" => self.scene.key("SelectAll", shift, true)?,
            #[cfg(not(mobile_platform))]
            "c" | "x" => {
                let cut = text.eq_ignore_ascii_case("x");
                if let Some(text) = self.scene.copy_selection(false) {
                    if self.clipboard.is_none() {
                        self.clipboard = Some(arboard::Clipboard::new()?);
                    }
                    self.clipboard
                        .as_mut()
                        .expect("clipboard created")
                        .set_text(text)?;
                    if cut {
                        self.scene.copy_selection(true);
                    }
                }
            }
            #[cfg(not(mobile_platform))]
            "v" => {
                if self.clipboard.is_none() {
                    self.clipboard = Some(arboard::Clipboard::new()?);
                }
                let text = self
                    .clipboard
                    .as_mut()
                    .expect("clipboard created")
                    .get_text()?;
                self.scene.text_input(&text, &mut self.font)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 切换应用或暂停后不能沿用上一轮焦点中的修饰键和触控板余量。
    fn reset_input(&mut self) {
        self.modifiers = ModifiersState::default();
        #[cfg(mobile_platform)]
        {
            self.mobile = Default::default();
        }
        #[cfg(target_os = "macos")]
        {
            self.scroll_remainder = 0.0;
        }
    }

    /// 移动时只更新内存。最小化、最大化及全屏坐标不能覆盖普通窗口位置。
    fn remember_position(&mut self) {
        if !self.smoke
            && self.display_mode == 0
            && let Some(window) = &self.window
            && window.is_minimized() != Some(true)
            && !window.is_maximized()
            && window.fullscreen().is_none()
            && let Ok(p) = window.outer_position()
        {
            self.window_position = Some([p.x, p.y]);
        }
    }

    /// 切换显示器后忽略不可达的位置，保留系统默认放置策略。
    fn initial_position(&self, event_loop: &ActiveEventLoop) -> Option<PhysicalPosition<i32>> {
        if self.smoke {
            return None;
        }
        let point = self.window_position.or_else(|| {
            self.controller
                .as_ref()?
                .load_window_position(&self.assets)
                .unwrap_or_else(|err| {
                    eprintln!("读取窗口位置失败 {err:#}");
                    None
                })
        })?;
        event_loop
            .available_monitors()
            .any(|m| reachable(point, self.canvas.width as u32, m.position(), m.size()))
            .then(|| PhysicalPosition::from(point))
    }

    /// 同步桌面显示模式并开始录制，移动端将实际表面尺寸传给文字层。
    fn begin_canvas(&mut self) -> Result<Option<Instant>> {
        // 保持宽屏逻辑坐标和同一套指针换算，切换时只改变平台窗口。
        let mode = self.assets.options.game.0[18];
        if mode != self.display_mode && self.display_mode == 0 {
            self.remember_position();
        }
        if mode != self.display_mode
            && let Some(window) = &self.window
        {
            if mode == 2 {
                window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
            } else {
                window.set_fullscreen(None);
                window.set_maximized(mode == 1);
                if mode == 0 {
                    let _ = window.request_inner_size(self.window_size());
                }
            }
            #[cfg(windows)]
            popup::apply(window)?;
            self.display_mode = mode;
            self.surface_invalidated = true;
        }
        self.scene.windowed = cfg!(windows) && mode == 0;
        #[cfg(windows)]
        self.window_drag.sync_scene(&mut self.scene);
        let update_end = (self.profile.is_some() || cfg!(mobile_platform)).then(Instant::now);
        if let Some(gpu) = &self.gpu {
            gpu.begin(&mut self.canvas);
        } else {
            self.canvas.begin_frame();
        }
        #[cfg(mobile_platform)]
        if let Some(window) = &self.window {
            let size = surface_pixels(window);
            if self.surface.is_none() {
                self.canvas.begin_text(size.width as usize, size.height as usize);
            }
        }
        Ok(update_end)
    }
}

impl App {
    /// 只处理游戏逻辑和 CPU 侧绘制指令，可与前一帧的硬件绘制或呈现并行。
    fn prepare(&mut self) -> Result<Prepared> {
        #[cfg(target_os = "android")]
        self.receive_ime()?;
        let now = Instant::now();
        let elapsed = now
            .duration_since(self.last_tick)
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        self.assets.effect_monitor.update(
            self.assets.options.game.0[3],
            dnf_game::character::damage::system_milliseconds,
            crate::assets::effect_tick,
        );
        // 性能测试循环使用已在指定技能时刻生成的场景，禁止墙钟再推进快照。
        #[cfg(all(test, windows))]
        let frozen = render_benchmark_active();
        #[cfg(not(all(test, windows)))]
        let frozen = false;
        if !frozen {
            self.scene.advance(elapsed);
        }
        // 高帧率下保留不足一毫秒的真实余量，不能因每帧取整而冻结或放慢游戏时钟。
        self.last_tick += Duration::from_millis(elapsed);
        if let Some(controller) = &mut self.controller {
            self.close_requested =
                controller.update(&mut self.scene, &mut self.assets, &mut self.font)?;
        }
        // 战斗事件已经确定，无需等整帧绘制。绘制时新进入的 ANI 帧仍在下方提交。
        if let Some(audio) = &mut self.audio {
            audio.submit(&mut self.scene);
        }
        let update_end = self.begin_canvas()?;
        self.assets.begin_frame();
        let report = self
            .scene
            .render_frame(&mut self.assets, &mut self.font, &mut self.canvas)?;
        if let Some(audio) = &mut self.audio {
            audio.submit(&mut self.scene);
        } else {
            self.scene.audio.drain();
        }
        if let Some(decorate) = self.decorate {
            decorate(&self.scene, &mut self.font, &mut self.canvas)?;
        }
        // 场景、弹窗、转场遮罩和光标均已绘完。顶层文字不参与控件命中。
        if let Some(metrics) = &mut self.metrics
            && self.controller.as_ref().is_none_or(|c| c.show_metrics())
        {
            let ping = self
                .controller
                .as_ref()
                .and_then(|controller| controller.ping());
            metrics.draw(
                &mut self.font,
                &mut self.canvas,
                ping,
                &self.scene,
            )?;
        }
        // 物理文字合成仍计入场景录制，另记耗时以区分场景提交和文字重绘。
        #[cfg(mobile_platform)]
        let text_start = Instant::now();
        #[cfg(mobile_platform)]
        if self.physical_text() { self.canvas.finish_text(); }
        let ready = Instant::now();
        Ok(Prepared {
            now,
            update_end,
            report,
            #[cfg(mobile_platform)]
            text_start: if self.physical_text() { text_start } else { ready },
            ready,
        })
    }
}

#[cfg(not(target_env = "ohos"))]
impl App {
    /// 软件窗口直接缩放逻辑画布，只有独立的 GPU 纹理可以保留物理文字层。
    #[cfg(mobile_platform)]
    fn physical_text(&self) -> bool {
        self.surface.is_none()
    }

    /// 计时与 FPS 都以图形 API 实际返回的时间为准，不能把任务入队当作呈现。
    fn presented(&mut self, submitted: Submitted, end: Instant, swap: Option<Duration>) {
        self.frames += 1;
        #[cfg(mobile_platform)]
        self.mobile.presented(end, &self.scene.audio.map.path, submitted.now, submitted.stages);
        if let (Some(profile), Some(mut frame)) = (&mut self.profile, submitted.sample) {
            use crate::frame_profile::nanos;
            if let (Some(gpu), Some(elapsed)) = (&mut frame.gpu, swap) {
                gpu.swap_ns = nanos(elapsed);
            }
            frame.present_ns = nanos(end - submitted.render_end.unwrap());
            frame.frame_work_ns = nanos(end - submitted.now);
            frame.elapsed_wall_ns = profile.elapsed_ns(submitted.now, end);
            profile.record(submitted.now, end, frame);
            self.close_requested |= profile.complete();
        }
        if let Some(metrics) = &mut self.metrics {
            metrics.presented(end);
        }
    }

    /// 按提交顺序确认上一帧。交换链重配和复用纹理前必须完成交付。
    fn complete_previous(&mut self) -> Result<bool> {
        let Some(previous) = self.submitted.pop_front() else {
            return Ok(true);
        };
        let Some((end, elapsed)) = self.gpu.as_mut().context("缺少 GPU 窗口")?.completion()? else {
            self.submitted.push_front(previous);
            return Ok(false);
        };
        self.presented(previous, end, Some(elapsed));
        Ok(true)
    }

    /// 尾帧、切换交换链与退出必须排空所有未交付的纹理。异步呈现超时交还事件循环。
    fn drain_previous(&mut self) -> Result<bool> {
        while !self.submitted.is_empty() {
            if !self.complete_previous()? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// 更新一帧像素并提交窗口；最小化时不创建零尺寸表面。
    fn redraw(&mut self) -> Result<()> {
        use crate::canvas::gpu::Presentation;
        if self.close_requested {
            self.drain_previous()?;
            return Ok(());
        }
        #[cfg(mobile_platform)]
        if let Some(window) = self.window.clone()
            && self.canvas.mobile_surface
            && {
                let size = surface_pixels(&window);
                crate::town::mobile::configure(size.width,size.height) as usize != self.canvas.width
            }
        {
            if !self.drain_previous()? { return Ok(()); }
            self.fit_mobile_surface(&window)?;
            self.prepared = None;
            self.gpu = None;
            #[cfg(target_os = "android")]
            { self.gles = None; }
            self.surface = None;
            self.open_surface(&window)?;
        }
        let prepared = match self.prepared.take() {
            Some(frame) => frame,
            None => self.prepare()?,
        };
        let waiting = !self.submitted.is_empty();
        // 同尺寸前台 Metal 允许先提交下一帧，再等待上一帧完成；尾帧、失焦和重配仍先排空。
        #[cfg(target_os = "macos")]
        let pipeline = waiting
            && !self.close_requested
            && !self.vertical_sync()
            && self
                .profile
                .as_ref()
                .map_or(!self.smoke, |p| p.has_next(self.submitted.len()))
            && self
                .window
                .as_ref()
                .zip(self.gpu.as_ref())
                .is_some_and(|(w, g)| {
                    let size = w.inner_size();
                    g.can_pipeline([size.width, size.height])
                });
        #[cfg(not(target_os = "macos"))]
        let pipeline = false;
        if !pipeline && !self.drain_previous()? {
            self.prepared = Some(prepared);
            return Ok(());
        }
        let Prepared {
            now,
            update_end,
            report,
            #[cfg(mobile_platform)]
            text_start,
            ready,
        } = prepared;
        let wait = if waiting && !pipeline {
            ready.elapsed()
        } else {
            Duration::ZERO
        };
        if let Some(gpu) = &mut self.gpu {
            gpu.draw(&mut self.canvas)?;
        } else {
            self.canvas.finish_frame();
        }
        self.assets.finish_frame();
        let render_end = (self.profile.is_some() || cfg!(mobile_platform)).then(Instant::now);
        if self.frames == 0 {
            eprintln!(
                "UI {}: {} / {} controls drawn; {} pending consumers",
                report.path,
                report.drawn,
                report.controls,
                report.pending.len()
            );
        }
        let window = self.window.as_ref().context("window missing")?;
        let cursor_visible = !self.scene.cursor_owns_pointer();
        if self.cursor_visible != Some(cursor_visible) {
            window.set_cursor_visible(cursor_visible);
            self.cursor_visible = Some(cursor_visible);
        }
        let size = surface_pixels(window);
        let ime = self
            .scene
            .ime_rect()
            .map(|[x, y, w, h]| [x, y, w, h.min(self.font.height).max(0)]);
        let ime_state = (ime, [size.width, size.height]);
        #[cfg(target_os = "android")]
        self.android_ime.update(&self.scene, &self.canvas, ime, size)?;
        #[cfg(not(target_os = "android"))]
        if self
            .platform_ime
            .is_none_or(|previous| previous.0.is_some() != ime.is_some())
        {
            window.set_ime_allowed(ime.is_some());
        }
        if self.platform_ime != Some(ime_state)
            && let Some([x, y, w, h]) = ime
            && let Some([left, top, width, height]) = self
                .canvas
                .viewport(size.width as usize, size.height as usize)
        {
            let sx = width as f64 / self.canvas.width as f64;
            let sy = height as f64 / self.canvas.height as f64;
            window.set_ime_cursor_area(
                winit::dpi::PhysicalPosition::new(
                    left as f64 + f64::from(x + self.canvas.ime_origin_x()) * sx,
                    top as f64 + f64::from(y.saturating_add(h)) * sy,
                ),
                PhysicalSize::new(f64::from(w) * sx, f64::from(h) * sy),
            );
        }
        self.platform_ime = Some(ime_state);
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            let mut gpu_sample = None;
            let mut pending = false;
            let vsync = self.vertical_sync();
            let present_damage = if let Some(gpu) = &mut self.gpu {
                let sample = self
                    .profile
                    .as_ref()
                    .map(|_| gpu_sample.insert(Default::default()));
                let overlap = !self.close_requested
                    && self.frames > 0
                    && self
                        .profile
                        .as_ref()
                        .map_or(!self.smoke, |p| p.has_next(self.submitted.len()));
                match gpu.present(
                    &self.canvas,
                    [size.width, size.height],
                    vsync,
                    overlap,
                    sample,
                )? {
                    #[cfg(target_os = "macos")]
                    Presentation::Busy => {
                        self.complete_previous()?;
                        return Ok(());
                    }
                    Presentation::Skipped => {
                        #[cfg(target_os = "macos")]
                        {
                            ensure!(!self.smoke, "隐藏 Metal 图层未取得可绘制纹理");
                            self.metal_skipped = true;
                        }
                        return Ok(());
                    }
                    state => {
                        pending = matches!(state, Presentation::Pending);
                        [1, size.width as usize * size.height as usize]
                    }
                }
            } else {
                self.present_software(w, h)?
            };
            #[cfg(target_os = "macos")]
            {
                self.metal_skipped = false;
            }
            self.surface_invalidated = false;
            let end = Instant::now();
            let sample = self.profile.as_ref().map(|_| {
                let update_end = update_end.expect("profile update clock");
                let render_end = render_end.expect("profile render clock");
                crate::frame_profile::FrameSample {
                    gpu: gpu_sample,
                    previous_wait_ns: crate::frame_profile::nanos(wait),
                    update_ns: crate::frame_profile::nanos(update_end.duration_since(now)),
                    render_ns: crate::frame_profile::nanos(
                        render_end.duration_since(update_end).saturating_sub(wait),
                    ),
                    present_ns: 0,
                    frame_work_ns: 0,
                    elapsed_wall_ns: 0,
                    controls: report.controls,
                    drawn: report.drawn,
                    surface: [size.width, size.height],
                    scene_elapsed_ms: self.scene.elapsed_ms,
                    processor: scheduling::current_processor(),
                    item_info: report.item_info.is_some(),
                    skill_info: report.skill_info.is_some(),
                    draw_cache: self.canvas.frame_damage,
                    present_damage,
                    overlay: self.metrics.as_ref().map(|m| m.text.clone()),
                }
            });
            let submitted = Submitted {
                #[cfg(mobile_platform)]
                stages: [update_end.unwrap(), text_start, ready, render_end.unwrap()],
                now,
                render_end,
                sample,
            };
            if pending {
                #[cfg(target_os = "macos")]
                if pipeline && self.submitted.len() + 1 >= crate::canvas::gpu::MAX_IN_FLIGHT {
                    self.complete_previous()?;
                    if self.gpu.is_none() {
                        return Ok(());
                    }
                }
                self.submitted.push_back(submitted);
            } else {
                self.presented(submitted, end, None);
            }
        } else {
            self.surface_invalidated = true;
        }
        Ok(())
    }

    /// 移动端随窗口实际比例配置逻辑宽度，保留游戏会话和渲染器选择。
    #[cfg(mobile_platform)]
    fn fit_mobile_surface(&mut self, window: &Window) -> Result<bool> {
        if !self.canvas.mobile_surface { return Ok(false); }
        let size = surface_pixels(window);
        let width = crate::town::mobile::configure(size.width, size.height);
        #[cfg(target_os = "ios")]
        eprintln!("iOS surface={size:?} safe={:?} canvas={width}x{}", window.inner_size(), self.canvas.height);
        if width as usize == self.canvas.width { return Ok(false); }
        self.canvas = Canvas::mobile()?;
        self.platform_ime = None;
        self.surface_invalidated = true;
        Ok(true)
    }

    /// 按当前逻辑画布尺寸创建渲染目标。
    fn open_surface(&mut self, window: &Arc<Window>) -> Result<()> {
        self.gpu = self.selection.open(window, &self.canvas, |instance, window| {
            #[cfg(target_os = "macos")]
            if self.smoke {
                return macos::smoke_surface(instance);
            }
            let surface = instance.create_surface(window.clone())?;
            #[cfg(target_os = "ios")]
            ios::disable_metal_hud(&surface);
            Ok(surface)
        })?;
        if let Some(gpu) = &self.gpu {
            gpu.log();
        } else {
            self.create_software(window)?;
        }
        Ok(())
    }

    /// 仅在选用软件合成时创建系统位图表面。
    fn create_software(&mut self, window: &Arc<Window>) -> Result<()> {
        #[cfg(target_os = "android")]
        match gles::Presenter::open(window.clone(), &self.canvas) {
            Ok(presenter) => {
                self.gles = Some(presenter);
                return Ok(());
            }
            Err(err) => eprintln!("GLES 初始化失败 {err:#}"),
        }
        let context =
            softbuffer::Context::new(window.clone()).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let surface = softbuffer::Surface::new(&context, window.clone())
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        self.surface = Some(surface);
        self.surface_invalidated = true;
        self.surface_size = None;
        eprintln!("renderer=software");
        Ok(())
    }

    /// 软件合成仍可只提交变化区域。
    fn present_software(&mut self, w: NonZeroU32, h: NonZeroU32) -> Result<[usize; 2]> {
        #[cfg(target_os = "android")]
        if let Some(gles) = &mut self.gles {
            return gles.present(&self.canvas, w.get() as usize, h.get() as usize);
        }
        let window = self.window.as_ref().context("window missing")?;
        let size = PhysicalSize::new(w.get(), h.get());
        let surface = self.surface.as_mut().context("surface missing")?;
        if self.surface_size != Some([size.width, size.height]) {
            surface
                .resize(w, h)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            self.surface_size = Some([size.width, size.height]);
            self.surface_invalidated = true;
        }
        let mut buffer = surface
            .buffer_mut()
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        self.canvas
            .present(&mut buffer, size.width as usize, size.height as usize);
        let fresh = self.surface_invalidated || buffer.age() == 0;
        let (submitted, present_damage) = if let Some(regions) = self.presentation.regions(
            &self.canvas,
            window,
            [size.width, size.height],
            fresh,
            &buffer,
        ) {
            let stats = [
                regions.len(),
                regions
                    .iter()
                    .map(|r| r.width.get() as usize * r.height.get() as usize)
                    .sum(),
            ];
            (buffer.present_with_damage(regions), stats)
        } else {
            (
                buffer.present(),
                [1, size.width as usize * size.height as usize],
            )
        };
        submitted.map_err(|e| anyhow::anyhow!(e.to_string()))?;
        Ok(present_damage)
    }

    /// 按平台创建客户区，文字与素材统一由画布按整数倍呈现。
    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if self.window.is_some() {
            return Ok(());
        }
        let position = self.initial_position(event_loop);
        let mut attributes = Window::default_attributes();
        if let Some(point) = position {
            attributes = attributes.with_position(point);
        }
        // UIKit 由屏幕给出实际物理尺寸，逻辑画布尺寸不能当作 UIWindow 的尺寸。
        #[cfg(target_os = "ios")]
        let attributes = {
            use winit::platform::ios::{ValidOrientations, WindowAttributesExtIOS};
            attributes.with_valid_orientations(ValidOrientations::Landscape)
                .with_prefers_status_bar_hidden(true)
        };
        #[cfg(not(target_os = "ios"))]
        let attributes = attributes.with_inner_size(self.window_size())
            .with_min_inner_size(PhysicalSize::new(self.canvas.width as u32, self.canvas.height as u32));
        let window = Arc::new(
            event_loop.create_window(
                attributes
                    .with_title(if self.controller.is_some() {
                        "地下城与勇士".to_owned()
                    } else {
                        format!("DNF60 UI — {}", self.scene.path)
                    })
                    // BA4ACA…BA4B52 的游戏窗口使用 WS_POPUP，保留任务栏标题及原客户区大小。
                    .with_decorations(!cfg!(windows))
                    .with_resizable(!cfg!(windows))
                    .with_visible(!self.smoke),
            )?,
        );
        #[cfg(windows)]
        popup::install(&window)?;
        // macOS 创建参数使用客户区原点，创建后按外框位置校正标题栏偏移。
        #[cfg(target_os = "macos")]
        if let Some(point) = position {
            window.set_outer_position(point);
        }
        #[cfg(target_os = "macos")]
        if self.smoke {
            let size = window.inner_size();
            eprintln!(
                "macOS canvas={}x{} surface={}x{} scale={}",
                self.canvas.width,
                self.canvas.height,
                size.width,
                size.height,
                window.scale_factor()
            );
        }
        #[cfg(mobile_platform)]
        self.fit_mobile_surface(&window)?;
        self.open_surface(&window)?;
        #[cfg(target_os = "ios")]
        if !self.smoke {
            self.display_link = ios::DisplayLink::start(&window, self.frame_proxy.clone());
        }
        self.window = Some(window);
        // 首次编译着色器或恢复表面所花的时间不属于场景播放时间。
        self.last_tick = Instant::now();
        self.redraw()?;
        Ok(())
    }
}

#[cfg(not(target_env = "ohos"))]
impl ApplicationHandler for App {
    /// 显示回调经主事件循环提交，暂停后忽略残留的帧事件。
    #[cfg(target_os = "ios")]
    fn user_event(&mut self, event_loop: &ActiveEventLoop, (): ()) {
        if self.display_link.is_some() && let Err(error) = self.redraw() {
            self.error = Some(error);
            event_loop.exit();
        }
    }

    /// 释放可重建的显存缓存，不改变游戏对象及动画时钟。
    fn memory_warning(&mut self, _: &ActiveEventLoop) {
        if let Some(gpu) = &mut self.gpu {
            gpu.trim();
        }
    }

    /// 轮询及显示器刷新期限到达后走同一重绘入口。
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(
            cause,
            StartCause::Poll | StartCause::ResumeTimeReached { .. }
        ) && let Some(window) = &self.window
        {
            if self.smoke {
                // 隐藏窗口可能没有平台重绘事件，按帧计时请求继续提交同一表面。
                if let Err(error) = self.redraw() {
                    self.error = Some(error);
                    event_loop.exit();
                }
            } else {
                window.request_redraw();
            }
        }
    }
    /// 在应用恢复时建立窗口，把平台错误交回主入口报告。
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(any(target_os = "ios", target_os = "android"))]
        if let Some(audio) = &mut self.audio {
            audio.set_active(true);
        }
        if let Err(error) = self.create(event_loop) {
            self.error = Some(error);
            event_loop.exit();
        }
        if self.smoke && self.frames > 0 && self.profile.is_none() {
            event_loop.exit();
        }
    }

    /// 将窗口事件转换为逻辑坐标和公共控件状态，禁止业务按钮隐式发送联机消息。
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };
        if window.id() != id {
            return;
        }
        let result: Result<()> = (|| {
            match event {
                WindowEvent::CloseRequested if !self.submitted.is_empty() => {
                    self.close_requested = true
                }
                WindowEvent::CloseRequested => event_loop.exit(),
                WindowEvent::Moved(_) => self.remember_position(),
                WindowEvent::ModifiersChanged(value) => self.modifiers = value.state(),
                WindowEvent::Focused(value) => {
                    // Android 切换应用或被系统覆盖时，失焦可能早于表面销毁，也可能保留表面。
                    #[cfg(target_os = "android")]
                    if let Some(audio) = &mut self.audio {
                        audio.set_active(value);
                    }
                    if !value {
                        self.reset_input();
                    }
                    // 激活和失活都重新提交整个客户区，不能沿用焦点切换前的局部提交缓存。
                    self.surface_invalidated = true;
                    #[cfg(windows)]
                    if !value {
                        self.window_drag.cancel(&mut self.scene);
                    }
                    if let Some(controller) = &mut self.controller {
                        controller.window_focus(value);
                    }
                    self.scene.window_focus(value);
                    window.set_cursor_visible(!self.scene.cursor_owns_pointer());
                    window.request_redraw();
                }
                WindowEvent::Ime(Ime::Preedit(text, cursor)) => {
                    self.scene.ime_preedit(text, cursor, &mut self.font);
                    window.request_redraw();
                }
                WindowEvent::Ime(Ime::Commit(text)) => {
                    self.scene.text_input(&text, &mut self.font)?;
                    window.request_redraw();
                }
                WindowEvent::Ime(Ime::Disabled) => {
                    self.scene.ime_preedit(String::new(), None, &mut self.font);
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    #[cfg(target_os = "macos")]
                    if event.state == ElementState::Pressed {
                        use macos::Shortcut;
                        let action = macos::shortcut(
                            &event.logical_key,
                            self.modifiers,
                            self.scene.is_editing(),
                            self.scene.is_composing(),
                            event.repeat,
                        );
                        let shift = self.modifiers.shift_key();
                        match action {
                            Shortcut::Pass => {}
                            Shortcut::Consume => return Ok(()),
                            Shortcut::Close => event_loop.exit(),
                            Shortcut::Minimize => window.set_minimized(true),
                            Shortcut::Fullscreen => {
                                self.remember_position();
                                window.set_fullscreen(
                                    window
                                        .fullscreen()
                                        .is_none()
                                        .then_some(winit::window::Fullscreen::Borderless(None)),
                                );
                            }
                            Shortcut::Clipboard => {
                                if let Key::Character(text) = &event.logical_key {
                                    self.clipboard_shortcut(text, shift)?;
                                }
                            }
                            Shortcut::Edit(name) => self.scene.key(name, shift, true)?,
                        }
                        if action != Shortcut::Pass {
                            window.request_redraw();
                            return Ok(());
                        }
                    }
                    // 自动重复不产生第二个改键沿，编辑框仍由平台处理重复按键。
                    if event.repeat
                        && !self.scene.is_editing()
                        && self.controller.as_ref().is_some_and(|c| c.game_keyboard())
                    {
                        return Ok(());
                    }
                    // 编辑时数字键和方向键交给输入框，松键仍回送角色，避免移动状态滞留。
                    let physical =
                        if event.state == ElementState::Pressed && self.scene.is_editing() {
                            Some(false)
                        } else if let (Some(controller), winit::keyboard::PhysicalKey::Code(key)) =
                            (&mut self.controller, event.physical_key)
                        {
                            controller.physical_key_state(
                                &format!("{key:?}"),
                                event.state == ElementState::Pressed,
                            )
                        } else {
                            None
                        };
                    let handled = if let Some(handled) = physical {
                        handled
                    } else if let (Some(controller), Key::Named(key)) =
                        (&mut self.controller, &event.logical_key)
                    {
                        controller
                            .key_state(&format!("{key:?}"), event.state == ElementState::Pressed)
                    } else {
                        false
                    };
                    if handled || event.state != ElementState::Pressed {
                        window.request_redraw();
                        return Ok(());
                    }
                    if physical.is_some()
                        && !self.scene.is_editing()
                        && let winit::keyboard::PhysicalKey::Code(code) = event.physical_key
                        && let Some(controller) = &mut self.controller
                        && controller.game_keyboard()
                    {
                        let key = format!("{code:?}");
                        if controller.key(&key, &mut self.scene, &mut self.font, &mut self.assets)? {
                            window.request_redraw();
                            return Ok(());
                        }
                        // 已按扫描码派发过，避免不同布局的逻辑字符再触发一次窗口。
                        if matches!(&event.logical_key, Key::Character(_)) {
                            return Ok(());
                        }
                    }
                    let control = self.modifiers.control_key() || self.modifiers.super_key();
                    let shift = self.modifiers.shift_key();
                    // UIKit 通过 insertText 发送回车字符，沿用账号跳转、提交和编辑框的 Enter 分派。
                    #[cfg(target_os = "ios")]
                    if self.scene.is_editing() && matches!(event.text.as_deref(), Some("\n" | "\r")) {
                        if let Some(controller) = &mut self.controller
                            && controller.key("Enter", &mut self.scene, &mut self.font, &mut self.assets)?
                        {
                            window.request_redraw();
                            return Ok(());
                        }
                        self.scene.key("Enter", shift, control)?;
                        window.request_redraw();
                        return Ok(());
                    }
                    if !control
                        && !self.modifiers.alt_key()
                        && !event.repeat
                        && !self.scene.is_editing()
                        && let Key::Character(text) = &event.logical_key
                        && let Some(controller) = &mut self.controller
                        && controller.key(text.as_str(), &mut self.scene, &mut self.font, &mut self.assets)?
                    {
                        window.request_redraw();
                        return Ok(());
                    }
                    if let Key::Character(text) = &event.logical_key
                        && control
                    {
                        self.clipboard_shortcut(text, shift)?;
                    } else {
                        if let Key::Named(key) = event.logical_key {
                            let key = format!("{key:?}");
                            let handled = if let Some(controller) = &mut self.controller {
                                controller.key(&key, &mut self.scene, &mut self.font, &mut self.assets)?
                            } else {
                                false
                            };
                            if !handled {
                                self.scene.key(&key, shift, control)?;
                            }
                        }
                        if !control
                            && (!self.modifiers.alt_key()
                                || (cfg!(target_os = "macos") && self.scene.is_editing()))
                            && let Some(text) = event.text
                            && text.chars().any(|c| !c.is_control())
                        {
                            self.scene.text_input(&text, &mut self.font)?;
                        }
                    }
                    window.request_redraw();
                }
                WindowEvent::MouseWheel { delta, phase, .. } => {
                    #[cfg(target_os = "macos")]
                    let lines = macos::scroll(
                        &mut self.scroll_remainder,
                        delta,
                        phase,
                        window.scale_factor(),
                    );
                    #[cfg(not(target_os = "macos"))]
                    let _ = phase;
                    #[cfg(not(target_os = "macos"))]
                    let lines = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y as i32,
                        MouseScrollDelta::PixelDelta(p) => (p.y / 16.0) as i32,
                    };
                    if lines != 0 {
                        self.scene.wheel(lines)?;
                        window.request_redraw();
                    }
                }
                #[cfg(mobile_platform)]
                WindowEvent::Touch(touch) => {
                    self.touch(&window, touch)?;
                }
                WindowEvent::CursorMoved { position, .. } => {
                    #[cfg(windows)]
                    if self
                        .window_drag
                        .motion(&window, &mut self.scene, position.cast())?
                    {
                        window.request_redraw();
                        return Ok(());
                    }
                    let size = surface_pixels(&window);
                    let pointer = self.canvas.pointer(
                        position.x,
                        position.y,
                        size.width as usize,
                        size.height as usize,
                    );
                    self.scene.pointer_move(pointer, &mut self.font)?;
                    window.set_cursor_visible(!self.scene.cursor_owns_pointer());
                    window.request_redraw();
                }
                WindowEvent::CursorLeft { .. } => {
                    self.scene.pointer_move(None, &mut self.font)?;
                    window.set_cursor_visible(true);
                    window.request_redraw();
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Right,
                    ..
                } => {
                    self.scene.right_mouse(state == ElementState::Pressed);
                    window.request_redraw();
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    #[cfg(windows)]
                    if self
                        .window_drag
                        .button(state == ElementState::Pressed, &mut self.scene)
                    {
                        window.request_redraw();
                        return Ok(());
                    }
                    self.scene
                        .mouse(state == ElementState::Pressed, &mut self.font)?;
                    window.request_redraw();
                }
                #[cfg(target_os = "macos")]
                WindowEvent::ScaleFactorChanged { .. } => {
                    // 让 AppKit 保持点尺寸，下一帧按新屏幕的实际像素重建视口与候选框。
                    self.surface_invalidated = true;
                    self.platform_ime = None;
                    self.scroll_remainder = 0.0;
                    window.request_redraw();
                }
                #[cfg(not(target_os = "macos"))]
                WindowEvent::ScaleFactorChanged {
                    mut inner_size_writer,
                    ..
                } => {
                    self.surface_invalidated = true;
                    // 跨屏或系统 DPI 改变时保留物理客户区，不按新的逻辑比例放大画布。
                    inner_size_writer
                        .request_inner_size(surface_pixels(&window))
                        .context("preserve physical client size after DPI change")?;
                    window.request_redraw();
                }
                WindowEvent::Resized(_) => {
                    self.surface_invalidated = true;
                    window.request_redraw();
                }
                WindowEvent::Occluded(_) => self.surface_invalidated = true,
                WindowEvent::RedrawRequested => {
                    // 输入和布局产生的重绘请求并入下一次屏幕刷新，避免额外推进一帧。
                    #[cfg(target_os = "ios")]
                    if self.display_link.is_some() {
                        return Ok(());
                    }
                    if let Err(error) = self.redraw() {
                        self.error = Some(error);
                        event_loop.exit();
                    }
                }
                _ => {}
            }
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("UI input: {error:#}");
        }
        // 预览器没有游戏业务订阅者，及时消费通知，避免长期开窗累积事件。
        for event in if self.controller.is_none() {
            self.scene.drain_events()
        } else {
            Vec::new()
        } {
            if !self.smoke {
                eprintln!("UI event: {} {:?}", event.name, event.kind);
            }
        }
    }

    /// 为隐藏窗口自动验证设置退出上限，不长期占用用户会话。
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.close_requested && !self.submitted.is_empty() {
            match self.drain_previous() {
                Ok(false) => {
                    event_loop.set_control_flow(ControlFlow::Poll);
                    return;
                }
                Err(err) => self.error = Some(err),
                Ok(true) => {}
            }
        }
        if (self.smoke && self.profile.is_none()) || self.close_requested {
            event_loop.exit();
        } else {
            let minimized = self
                .window
                .as_ref()
                .is_some_and(|window| window.is_minimized() == Some(true));
            if minimized && let Some(metrics) = &mut self.metrics {
                *metrics = Default::default();
            }
            #[cfg(target_os = "ios")]
            if self.display_link.is_some() || self.window.is_none() {
                event_loop.set_control_flow(ControlFlow::Wait);
                return;
            }
            let pace = self.gpu.is_none() && self.vertical_sync();
            // 被遮挡时 Metal 不等垂直同步，仍按显示器频率更新会话，避免事件循环空转。
            #[cfg(target_os = "macos")]
            let pace = pace || self.metal_skipped;
            event_loop.set_control_flow(if minimized {
                ControlFlow::Wait
            } else if pace
                && let Some(hz) = self
                    .window
                    .as_ref()
                    .and_then(|w| w.current_monitor())
                    .and_then(|m| m.refresh_rate_millihertz())
                    .filter(|v| *v > 0)
            {
                // softbuffer 没有交换间隔接口，按当前显示器的毫赫兹刷新率安排下一帧。
                ControlFlow::WaitUntil(
                    self.last_tick + Duration::from_secs_f64(1000.0 / f64::from(hz)),
                )
            } else {
                ControlFlow::Poll
            });
        }
    }

    /// 系统关闭和游戏内退出统一在事件循环结束前写回一次。
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.remember_position();
        if let (Some(controller), Some(point)) = (&self.controller, self.window_position)
            && let Err(err) = controller.save_window_position(&self.assets, point)
        {
            eprintln!("保存窗口位置失败 {err:#}");
        }
    }

    /// 释放暂停期间的平台表面和窗口，让恢复事件重新创建。
    fn suspended(&mut self, _: &ActiveEventLoop) {
        #[cfg(any(target_os = "ios", target_os = "android"))]
        if let Some(audio) = &mut self.audio {
            audio.set_active(false);
        }
        #[cfg(target_os = "android")]
        self.android_ime.close();
        #[cfg(target_os = "ios")]
        { self.display_link = None; }
        self.remember_position();
        self.reset_input();
        if let Some(controller) = &mut self.controller {
            controller.window_focus(false);
        }
        self.scene.window_focus(false);
        #[cfg(windows)]
        self.window_drag.cancel(&mut self.scene);
        if let Some(metrics) = &mut self.metrics {
            *metrics = Default::default();
        }
        self.gpu = None;
        #[cfg(target_os = "android")]
        { self.gles = None; }
        self.prepared = None;
        self.submitted.clear();
        self.canvas.reset_backend(None);
        self.surface = None;
        self.window = None;
        self.cursor_visible = None;
        self.platform_ime = None;
        self.surface_size = None;
    }
}

/// 使用公共平台后端打开预览，隐藏窗口默认提交一帧，显式帧计时按请求帧数退出。
pub fn open(
    assets: Assets,
    font: Font,
    scene: Scene,
    canvas: Canvas,
    smoke: bool,
    decorate: Option<Decoration>,
) -> Result<usize> {
    run_window(
        assets,
        font,
        scene,
        canvas,
        smoke,
        decorate,
        WindowMode::Preview,
    )
}

/// 在公共窗口后端挂接页面控制器，离屏回放可以直接调用同一控制器。
pub fn open_controlled(
    assets: Assets,
    font: Font,
    scene: Scene,
    canvas: Canvas,
    smoke: bool,
    decorate: Option<Decoration>,
    controller: Option<Box<dyn Controller>>,
) -> Result<usize> {
    run_window(
        assets,
        font,
        scene,
        canvas,
        smoke,
        decorate,
        WindowMode::Game(controller),
    )
}

enum WindowMode {
    Preview,
    Game(Option<Box<dyn Controller>>),
}

/// 游戏窗口即使离线也统计帧率，纯控件预览不绘制游戏信息。
#[cfg(not(target_env = "ohos"))]
fn run_window(
    assets: Assets,
    font: Font,
    scene: Scene,
    canvas: Canvas,
    smoke: bool,
    decorate: Option<Decoration>,
    mode: WindowMode,
) -> Result<usize> {
    scheduling::configure();
    let (controller, metrics) = match mode {
        WindowMode::Preview => (None, None),
        WindowMode::Game(controller) => (controller, Some(metrics::GameMetrics::default())),
    };
    #[cfg(all(test, windows))]
    let event_loop = test_event_loop()?;
    #[cfg(target_os = "macos")]
    let event_loop = {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        let mut builder = EventLoop::builder();
        if smoke {
            // 隐藏窗口测试无需激活应用或在 Dock 和菜单栏展示入口。
            builder
                .with_activation_policy(ActivationPolicy::Prohibited)
                .with_activate_ignoring_other_apps(false)
                .with_default_menu(false);
        }
        builder.build()?
    };
    #[cfg(target_os = "android")]
    let event_loop = android::event_loop()?;
    #[cfg(not(any(all(test, windows), target_os = "macos", target_os = "android")))]
    let event_loop = EventLoop::new()?;
    if smoke {
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_secs(5),
        ));
    }
    let mut app = App {
        #[cfg(target_os = "ios")]
        frame_proxy: event_loop.create_proxy(),
        #[cfg(target_os = "ios")]
        display_link: None,
        prepared: None,
        submitted: Default::default(),
        audio: if smoke {
            None
        } else {
            crate::audio::Output::open(&assets.root)
                .map_err(|err| {
                    eprintln!("无法初始化音频，继续无声运行 {err:#}");
                })
                .ok()
        },
        assets,
        font,
        scene,
        canvas,
        window: None,
        gpu: None,
        selection: crate::canvas::gpu::Selection::new()?,
        surface: None,
        error: None,
        smoke,
        frames: 0,
        last_tick: Instant::now(),
        modifiers: ModifiersState::default(),
        #[cfg(target_os = "macos")]
        scroll_remainder: 0.0,
        #[cfg(target_os = "macos")]
        metal_skipped: false,
        #[cfg(not(mobile_platform))]
        clipboard: None,
        #[cfg(mobile_platform)]
        mobile: Default::default(),
        #[cfg(target_os = "android")]
        gles: None,
        decorate,
        metrics,
        controller,
        close_requested: false,
        profile: crate::frame_profile::FrameProfile::from_environment()?,
        cursor_visible: None,
        platform_ime: None,
        #[cfg(target_os = "android")]
        android_ime: Default::default(),
        surface_size: None,
        surface_invalidated: true,
        display_mode: 0,
        window_position: None,
        #[cfg(windows)]
        window_drag: popup::Drag::default(),
        presentation: damage::Presentation::new(),
    };
    // 真机部署显式检查时走正常界面音效队列，不模拟触摸或提交账号。
    #[cfg(target_os = "ios")]
    if std::env::var_os("DNF_CHECK_AUDIO").is_some() {
        app.scene.audio.play("CLICK_BUTTON2");
    }
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error);
    }
    app.canvas.finish_profile()?;
    if std::env::var_os("DNF_ASSET_MEMORY_PROFILE").is_some() {
        eprintln!("asset_cache_memory={}", app.assets.cache_memory());
    }
    if smoke {
        ensure!(app.frames > 0, "window smoke did not present a frame");
    }
    if let Some(profile) = app.profile {
        profile.finish()?;
        // 仅显式请求帧计时截图时保存最后提交的逻辑画布，文件写入不占用采样时间。
        if let Some(path) = std::env::var_os("DNF_FRAME_PROFILE_PNG") {
            if let Some(gpu) = &mut app.gpu {
                gpu.readback(&mut app.canvas)?;
            }
            app.canvas.save(std::path::Path::new(&path))?;
        }
    }
    Ok(app.frames)
}

#[cfg(all(test, windows))]
include!("window_test.rs");
