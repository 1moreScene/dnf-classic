//! PVF 窗口和控件示例共用的平台后端，鼠标、IME、剪贴板和计时保持同一实现。
use crate::{assets::Assets, canvas::Canvas, font::Font, scene::Scene};
use anyhow::{Context, Result, ensure};
use std::{
    num::NonZeroU32,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, ModifiersState},
    window::{Window, WindowId},
};

/// 示例在公共控件绘制后追加类型及状态标注，不改变控件输入或资源。
pub type Decoration = fn(&Scene, &mut Font, &mut Canvas) -> Result<()>;

struct App {
    assets: Assets,
    font: Font,
    scene: Scene,
    canvas: Canvas,
    window: Option<Arc<Window>>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    error: Option<anyhow::Error>,
    smoke: bool,
    frames: usize,
    last_tick: Instant,
    modifiers: ModifiersState,
    clipboard: Option<arboard::Clipboard>,
    decorate: Option<Decoration>,
}

impl App {
    /// 更新一帧像素并提交窗口；最小化时不创建零尺寸表面。
    fn redraw(&mut self) -> Result<()> {
        let now = Instant::now();
        self.scene.advance(
            now.duration_since(self.last_tick)
                .as_millis()
                .min(u128::from(u64::MAX)) as u64,
        );
        self.last_tick = now;
        let report = self
            .scene
            .render(&mut self.assets, &mut self.font, &mut self.canvas)?;
        if let Some(decorate) = self.decorate {
            decorate(&self.scene, &mut self.font, &mut self.canvas)?;
        }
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
        let size = window.inner_size();
        let ime = self.scene.ime_rect();
        window.set_ime_allowed(ime.is_some());
        if let Some([x, y, w, h]) = ime {
            let scale = (f64::from(size.width) / self.canvas.width as f64)
                .min(f64::from(size.height) / self.canvas.height as f64);
            let left = (f64::from(size.width) - self.canvas.width as f64 * scale) / 2.0;
            let top = (f64::from(size.height) - self.canvas.height as f64 * scale) / 2.0;
            window.set_ime_cursor_area(
                winit::dpi::PhysicalPosition::new(
                    left + f64::from(x) * scale,
                    top + f64::from(y.saturating_add(h)) * scale,
                ),
                winit::dpi::PhysicalSize::new(f64::from(w) * scale, f64::from(h) * scale),
            );
        }
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            let surface = self.surface.as_mut().context("surface missing")?;
            surface
                .resize(w, h)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            let mut buffer = surface
                .buffer_mut()
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            self.canvas
                .present(&mut buffer, size.width as usize, size.height as usize);
            buffer
                .present()
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            self.frames += 1;
        }
        Ok(())
    }

    /// 创建跨平台窗口及软件呈现表面，初始尺寸取当前画布尺寸。
    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if self.window.is_some() {
            return Ok(());
        }
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title(format!("DNF60 UI — {}", self.scene.path))
                    .with_inner_size(LogicalSize::new(
                        self.canvas.width as f64,
                        self.canvas.height as f64,
                    ))
                    .with_visible(!self.smoke),
            )?,
        );
        let context =
            softbuffer::Context::new(window.clone()).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let surface = softbuffer::Surface::new(&context, window.clone())
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        self.surface = Some(surface);
        self.window = Some(window);
        self.redraw()?;
        Ok(())
    }
}

impl ApplicationHandler for App {
    /// 在定时唤醒时请求更新动画及编辑光标，不以忙循环驱动窗口。
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. })
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
    }
    /// 在应用恢复时建立窗口，把平台错误交回主入口报告。
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.create(event_loop) {
            self.error = Some(error);
            event_loop.exit();
        }
        if self.smoke && self.frames > 0 {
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
                WindowEvent::CloseRequested => event_loop.exit(),
                WindowEvent::ModifiersChanged(value) => self.modifiers = value.state(),
                WindowEvent::Focused(value) => {
                    self.scene.window_focus(value);
                    window.request_redraw();
                }
                WindowEvent::Ime(Ime::Preedit(text, cursor)) => {
                    self.scene.ime_preedit(text, cursor);
                    window.request_redraw();
                }
                WindowEvent::Ime(Ime::Commit(text)) => {
                    self.scene.text_input(&text, &mut self.font)?;
                    window.request_redraw();
                }
                WindowEvent::Ime(Ime::Disabled) => self.scene.ime_preedit(String::new(), None),
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed =>
                {
                    let control = self.modifiers.control_key() || self.modifiers.super_key();
                    let shift = self.modifiers.shift_key();
                    if let Key::Character(text) = &event.logical_key
                        && control
                    {
                        match text.to_lowercase().as_str() {
                            "a" => self.scene.key("SelectAll", shift, true)?,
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
                    } else {
                        if let Key::Named(key) = event.logical_key {
                            self.scene.key(&format!("{key:?}"), shift, control)?;
                        }
                        if !control
                            && !self.modifiers.alt_key()
                            && let Some(text) = event.text
                            && text.chars().any(|c| !c.is_control())
                        {
                            self.scene.text_input(&text, &mut self.font)?;
                        }
                    }
                    window.request_redraw();
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let lines = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y as i32,
                        MouseScrollDelta::PixelDelta(p) => (p.y / 16.0) as i32,
                    };
                    self.scene.wheel(lines)?;
                    window.request_redraw();
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let size = window.inner_size();
                    let pointer = self.canvas.pointer(
                        position.x,
                        position.y,
                        size.width as usize,
                        size.height as usize,
                    );
                    self.scene.pointer_move(pointer, &mut self.font)?;
                    window.request_redraw();
                }
                WindowEvent::CursorLeft { .. } => {
                    self.scene.pointer_move(None, &mut self.font)?;
                    window.request_redraw();
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    self.scene
                        .mouse(state == ElementState::Pressed, &mut self.font)?;
                    window.request_redraw();
                }
                WindowEvent::Resized(_) => window.request_redraw(),
                WindowEvent::RedrawRequested => {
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
        for event in self.scene.drain_events() {
            if !self.smoke {
                eprintln!("UI event: {} {:?}", event.name, event.kind);
            }
        }
    }

    /// 为隐藏窗口自动验证设置退出上限，不长期占用用户会话。
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.smoke {
            event_loop.exit();
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(16),
            ));
        }
    }

    /// 释放暂停期间的平台表面和窗口，让恢复事件重新创建。
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.scene.window_focus(false);
        self.surface = None;
        self.window = None;
    }
}

/// 使用公共平台后端打开交互场景；自动化模式仅创建隐藏窗口并提交一帧。
pub fn open(
    assets: Assets,
    font: Font,
    scene: Scene,
    canvas: Canvas,
    smoke: bool,
    decorate: Option<Decoration>,
) -> Result<usize> {
    let event_loop = EventLoop::new()?;
    if smoke {
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_secs(5),
        ));
    }
    let mut app = App {
        assets,
        font,
        scene,
        canvas,
        window: None,
        surface: None,
        error: None,
        smoke,
        frames: 0,
        last_tick: Instant::now(),
        modifiers: ModifiersState::default(),
        clipboard: None,
        decorate,
    };
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error);
    }
    if smoke {
        ensure!(app.frames > 0, "window smoke did not present a frame");
    }
    Ok(app.frames)
}
