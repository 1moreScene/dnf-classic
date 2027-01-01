//! 鸿蒙 Stage 应用。ArkUI 只转交系统事件，游戏线程独占场景、EGL 和音频设备。
mod egl;
mod napi;
use super::{
    App, Assets, Canvas, Decoration, Font, Scene, TouchPhase, WindowMode, gles, metrics, mobile,
};
use anyhow::{Context, Result, ensure};
pub(super) use egl::Egl;
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};

enum Event {
    Surface(u64, [u32; 2]),
    Active(bool),
    Touch(u64, TouchPhase, [f64; 2]),
    Input(u32, String, String),
    Stop,
}

static EVENTS: Mutex<Option<Sender<Event>>> = Mutex::new(None);
static FILES: OnceLock<PathBuf> = OnceLock::new();
thread_local! {
    static QUEUE: RefCell<Option<Receiver<Event>>> = const { RefCell::new(None) };
    static CALLBACK: RefCell<Option<napi::Notify>> = const { RefCell::new(None) };
}

/// 与包内的 resfile 隔离，配置文件和锁共享应用的 filesDir。
pub(crate) fn files_dir() -> Option<PathBuf> {
    FILES.get().cloned()
}

/// 启动时只传入沙箱路径和跨线程回调，ArkTS 对象不离开原线程。
fn start(root: PathBuf, files: PathBuf, callback: napi::Notify) -> Result<()> {
    let mut events = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, rx) = mpsc::channel();
    ensure!(
        FILES.get_or_init(|| files.clone()) == &files,
        "应用目录已改变"
    );
    if let Some(old) = events.take() {
        let _ = old.send(Event::Stop);
    }
    std::thread::Builder::new()
        .name("dnf-game".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            // 同进程重建 Ability 时等旧线程归还设备，UI 线程不会同步等待。
            static GAME: Mutex<()> = Mutex::new(());
            let _guard = GAME.lock().unwrap_or_else(|e| e.into_inner());
            QUEUE.set(Some(rx));
            CALLBACK.set(Some(callback));
            if let Err(err) = launch(root) {
                log(&format!("启动或运行失败 {err:#}"));
            }
            notify("finish", 0);
            CALLBACK.take();
        })?;
    *events = Some(tx);
    Ok(())
}

/// resfile 在系统安装目录内只读，保持与 Android 相同的归档映射、登录和触屏入口。
fn launch(root: PathBuf) -> Result<()> {
    // SAFETY: Context.resourceDir 中的文件由系统安装器管理，应用只能读取。
    unsafe { dnf_pvf::FileBytes::register_mobile_assets(&root)? };
    crate::characters::run_cli(&[
        "--characters".into(),
        "--assets".into(),
        root.to_str().context("资源路径不是 UTF-8")?.into(),
    ])
}

/// 停止后忽略旧页面的晚到事件，直到创建下一次会话。
fn send(event: Event) {
    let mut events = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(tx) = events.as_ref() {
        let stop = matches!(event, Event::Stop);
        if tx.send(event).is_err() || stop {
            events.take();
        }
    }
}

/// 所有系统服务都在 ArkUI 的 JS 线程上调用。
fn notify(kind: &'static str, session: u32) {
    CALLBACK.with_borrow(|cb| {
        if let Some(cb) = cb {
            cb.send(kind, session);
        }
    });
}

/// 与移动端控件相同的两种反馈，尊重系统振动设置。
pub(crate) fn touch_feedback(full: bool) {
    notify(if full { "hard" } else { "soft" }, 0);
}

/// HiLog 只写入启动和设备错误，不输出账号和输入内容。
fn log(message: &str) {
    use std::ffi::{CString, c_char};
    #[link(name = "hilog_ndk.z")]
    unsafe extern "C" {
        fn OH_LOG_Print(
            kind: i32,
            level: i32,
            domain: u32,
            tag: *const c_char,
            fmt: *const c_char,
            ...
        ) -> i32;
    }
    if let Ok(message) = CString::new(message) {
        // SAFETY: LOG_APP / LOG_INFO，静态格式与本次调用的字符串指针一致。
        unsafe {
            OH_LOG_Print(
                0,
                4,
                0,
                c"DNF".as_ptr(),
                c"%{public}s".as_ptr(),
                message.as_ptr(),
            );
        }
    }
}

#[derive(Default)]
pub(super) struct Keyboard {
    focus: Option<mobile::Focus>,
    session: u32,
    pub(super) reopen: bool,
}

impl Keyboard {
    /// 控件切换、失焦和重复点按都更新序号，拒绝已脱离模态窗口的输入。
    fn update(&mut self, scene: &Scene) {
        let focus = scene.ime_rect().and_then(|_| mobile::editor(scene));
        if self.focus != focus || (self.reopen && focus.is_some()) {
            self.focus = focus;
            self.session = self.session.wrapping_add(1).max(1);
            let kind = match focus {
                Some(f) if f.password => "password",
                Some(_) => "text",
                None => "hide",
            };
            notify(kind, self.session);
        }
        self.reopen = false;
    }
}

impl App {
    /// 使用与 Android GLES 相同的逻辑画布和物理分辨率文字层。
    pub(super) fn begin_canvas(&mut self) -> Result<Option<Instant>> {
        let update = Instant::now();
        self.scene.windowed = false;
        self.canvas.begin_frame();
        self.canvas
            .begin_text(self.pixels[0] as usize, self.pixels[1] as usize);
        Ok(Some(update))
    }

    /// 鸿蒙使用两张独立纹理，始终按物理分辨率合成文字。
    pub(super) fn physical_text(&self) -> bool {
        true
    }

    /// 退格、回车、方向键和系统返回键走现有控制器及场景键盘入口。
    fn input(&mut self, session: u32, text: String, key: String) -> Result<()> {
        if !(session == 0 && key == "Escape")
            && (session != self.keyboard.session
                || self.keyboard.focus.is_none()
                || self.keyboard.focus != mobile::editor(&self.scene))
        {
            return Ok(());
        }
        if key.is_empty() {
            self.scene.text_input(&text, &mut self.font)?;
        } else {
            if let Some(controller) = &mut self.controller
                && controller.key(&key, &mut self.scene, &mut self.font, &mut self.assets)?
            {
                return Ok(());
            }
            self.scene.key(&key, false, false)?;
        }
        Ok(())
    }

    /// 暂停时释放所有触点并停止设备，恢复时舍弃后台时长。
    fn activate(&mut self, active: bool) {
        if let Some(controller) = &mut self.controller {
            controller.window_focus(active);
        }
        self.scene.window_focus(active);
        if !active {
            self.mobile = Default::default();
            self.canvas.reset_backend(None);
            if let Some(metrics) = &mut self.metrics {
                *metrics = Default::default();
            }
            self.keyboard.update(&self.scene);
        }
        if self
            .audio
            .as_ref()
            .is_some_and(|out| !out.set_active(active))
        {
            self.audio.take();
        }
        if active && self.audio.is_none() {
            self.audio = crate::audio::Output::open(&self.assets.root)
                .map_err(|e| log(&format!("音频初始化失败 {e:#}")))
                .ok();
        }
        self.last_tick = Instant::now();
    }

    /// 无表面或后台时阻塞等待；重建表面保留角色、连接和整个游戏场景。
    fn run(&mut self, rx: Receiver<Event>) -> Result<()> {
        let mut visible = true;
        let mut surface = None;
        let mut renderer = None;
        let mut active = false;
        while !self.close_requested {
            let first = if renderer.is_none() {
                Some(rx.recv()?)
            } else {
                None
            };
            for event in first.into_iter().chain(rx.try_iter()) {
                match event {
                    Event::Stop => return Ok(()),
                    Event::Active(value) => visible = value,
                    Event::Surface(id, [w, h]) => {
                        if w == 0 || h == 0 {
                            if surface == Some(id) {
                                surface = None;
                            }
                        } else if surface != Some(id) || self.pixels != [w, h] {
                            renderer = None;
                            surface = Some(id);
                            self.pixels = [w, h];
                            if crate::town::mobile::configure(w, h) as usize != self.canvas.width {
                                self.canvas = Canvas::mobile()?;
                            }
                        }
                    }
                    Event::Touch(id, phase, point) if visible && surface.is_some() => {
                        self.touch_at(self.pixels, id, phase, point)?;
                    }
                    Event::Input(session, text, key) if visible && surface.is_some() => {
                        self.input(session, text, key)?;
                    }
                    _ => {}
                }
                if active && (!visible || surface.is_none()) {
                    renderer = None;
                    self.activate(false);
                    active = false;
                }
            }
            let Some(id) = surface.filter(|_| visible) else {
                continue;
            };
            if renderer.is_none() {
                match gles::Presenter::from_surface(id, &self.canvas) {
                    Ok(gl) => renderer = Some(gl),
                    Err(err) => {
                        log(&format!("表面初始化失败 {err:#}"));
                        surface = None;
                        if active {
                            self.activate(false);
                            active = false;
                        }
                        continue;
                    }
                }
                if !active {
                    self.activate(true);
                    active = true;
                }
                self.last_tick = Instant::now();
            }
            let frame = self.prepare()?;
            self.canvas.finish_frame();
            self.assets.finish_frame();
            self.keyboard.update(&self.scene);
            let draw = Instant::now();
            let [w, h] = self.pixels;
            if let Err(err) =
                renderer
                    .as_mut()
                    .unwrap()
                    .present(&self.canvas, w as usize, h as usize)
            {
                log(&format!("窗口提交失败 {err:#}"));
                renderer = None;
                self.activate(false);
                active = false;
                surface = None;
                continue;
            }
            let end = Instant::now();
            if self.frames == 0 {
                log(&format!("首帧 {} {w}x{h}", frame.report.path));
            }
            self.frames += 1;
            self.mobile.presented(
                end,
                &self.scene.audio.map.path,
                frame.now,
                [
                    frame.update_end.unwrap_or(frame.now),
                    frame.text_start,
                    frame.ready,
                    draw,
                ],
            );
            if let Some(metrics) = &mut self.metrics {
                metrics.presented(end);
            }
        }
        Ok(())
    }
}

/// 控制器、场景及资源由公共登录入口创建，不在 ArkUI 中重建菜单或游戏状态。
pub(super) fn run_window(
    assets: Assets,
    font: Font,
    scene: Scene,
    canvas: Canvas,
    _: bool,
    decorate: Option<Decoration>,
    mode: WindowMode,
) -> Result<usize> {
    let rx = QUEUE.take().context("未创建鸿蒙窗口事件队列")?;
    let (controller, metrics) = match mode {
        WindowMode::Preview => (None, None),
        WindowMode::Game(c) => (c, Some(metrics::GameMetrics::default())),
    };
    let mut app = App {
        assets,
        font,
        scene,
        canvas,
        controller,
        metrics,
        decorate,
        audio: None,
        pixels: [0, 0],
        last_tick: Instant::now(),
        frames: 0,
        mobile: Default::default(),
        keyboard: Default::default(),
        close_requested: false,
    };
    app.run(rx)?;
    app.canvas.finish_profile()?;
    Ok(app.frames)
}
