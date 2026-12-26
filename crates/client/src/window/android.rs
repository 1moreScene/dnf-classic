//! Android 的 NativeActivity 入口、单指操作和测试包帧间隔统计。
use super::App;
use anyhow::{Context, Result};
use std::{cell::RefCell, time::Instant};
use winit::{
    event::{Touch, TouchPhase},
    platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp},
    window::Window,
};

thread_local! {
    static ACTIVITY: RefCell<Option<AndroidApp>> = const { RefCell::new(None) };
}

/// 从 NativeActivity 的实例线程启动登录场景，资源由安装包预先展开到应用私有目录。
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    if let Err(error) = run(app) {
        eprintln!("DNF Android 启动失败 {error:#}");
    }
}

/// 保留当前活动的句柄到创建窗口时，避免重建活动后复用失效的窗口。
fn run(app: AndroidApp) -> Result<()> {
    let root = app
        .internal_data_path()
        .context("Android 私有目录不可用")?
        .join("dnf-client");
    ACTIVITY.set(Some(app));
    let result = crate::characters::run_cli(&[
        "--characters".into(),
        "--assets".into(),
        root.to_str().context("Android 路径无效")?.into(),
    ]);
    ACTIVITY.take();
    result
}

/// 仅在创建窗口时移交当前 AndroidApp，沿用现有的暂停和恢复处理。
pub(super) fn event_loop() -> Result<super::EventLoop<()>> {
    let app = ACTIVITY.take().context("缺少 AndroidApp")?;
    Ok(super::EventLoop::builder().with_android_app(app).build()?)
}

#[derive(Default)]
pub(super) struct Mobile {
    finger: Option<u64>,
    last: Option<Instant>,
    intervals: Vec<u64>,
}

impl Mobile {
    /// 每 120 个帧间隔向 logcat 写入耗时及分位数，失焦时清空，不记录触点及账号。
    pub(super) fn presented(&mut self, now: Instant) {
        let Some(last) = self.last.replace(now) else {
            return;
        };
        self.intervals.push((now - last).as_nanos() as u64);
        if self.intervals.len() == 120 {
            self.intervals.sort_unstable();
            let total = self.intervals.iter().sum::<u64>();
            eprintln!(
                "DNF_FRAME frames=120 ns={total} p95_ns={} p99_ns={} max_ns={}",
                self.intervals[113], self.intervals[118], self.intervals[119]
            );
            self.intervals.clear();
        }
    }
}

impl App {
    /// 只捕获在画面内按下的首指；拖出、取消和抬起都交给公共控件释放捕获。
    pub(super) fn touch(&mut self, window: &Window, touch: Touch) -> Result<()> {
        let size = window.inner_size();
        let pos = self.canvas.pointer(
            touch.location.x,
            touch.location.y,
            size.width as usize,
            size.height as usize,
        );
        match touch.phase {
            TouchPhase::Started if self.mobile.finger.is_none() && pos.is_some() => {
                self.scene.pointer_move(pos, &mut self.font)?;
                self.scene.mouse(true, &mut self.font)?;
                self.mobile.finger = Some(touch.id);
            }
            TouchPhase::Moved if self.mobile.finger == Some(touch.id) => {
                self.scene.pointer_move(pos, &mut self.font)?;
            }
            TouchPhase::Ended | TouchPhase::Cancelled if self.mobile.finger == Some(touch.id) => {
                self.mobile.finger = None;
                let end = if touch.phase == TouchPhase::Cancelled {
                    None
                } else {
                    pos
                };
                self.scene.pointer_move(end, &mut self.font)?;
                self.scene.mouse(false, &mut self.font)?;
            }
            _ => return Ok(()),
        }
        window.request_redraw();
        Ok(())
    }
}
