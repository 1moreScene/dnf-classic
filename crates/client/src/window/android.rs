//! Android 的 NativeActivity 入口和资源入口。
use anyhow::{Context, Result};
use std::cell::RefCell;
use winit::platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp};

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
