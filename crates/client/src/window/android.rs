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

/// 只在本次活动的主循环内持有句柄，重建活动时不会沿用旧窗口。
fn run(app: AndroidApp) -> Result<()> {
    let root = app
        .internal_data_path()
        .context("Android 私有目录不可用")?
        .join("dnf-client");
    // SAFETY: Launcher.install 只向私有目录的 install.tmp 写入，校验后原子替换。
    // 运行时只改设置和存档，不就地写入已发布的 PVF、NPK 或 OGG。
    unsafe { dnf_pvf::FileBytes::register_mobile_assets(&root)? };
    ACTIVITY.set(Some(app));
    let result = crate::characters::run_cli(&[
        "--characters".into(),
        "--assets".into(),
        root.to_str().context("Android 路径无效")?.into(),
    ]);
    ACTIVITY.take();
    result
}

/// 窗口与触感反馈使用相同的 Android 活动。
pub(super) fn event_loop() -> Result<super::EventLoop<()>> {
    let app = ACTIVITY
        .with_borrow(Clone::clone)
        .context("缺少 AndroidApp")?;
    Ok(super::EventLoop::builder().with_android_app(app).build()?)
}

/// 借用 AndroidApp 持有的活动全局引用，JNI 局部引用在返回前清理，不跨帧保存。
pub(crate) fn touch_feedback(full: bool) {
    use jni::{
        JavaVM,
        objects::{JObject, JValue},
    };
    ACTIVITY.with_borrow(|activity| {
        let Some(app) = activity else { return };
        // AndroidApp 的全局引用和 JavaVM 在当前回调期间均有效。
        let Ok(vm) = (unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }) else {
            return;
        };
        let Ok(mut env) = vm.attach_current_thread() else {
            return;
        };
        let result = env.with_local_frame(4, |env| -> jni::errors::Result<()> {
            let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
            env.call_method(
                &activity,
                "touchFeedback",
                "(Z)V",
                &[JValue::Bool(u8::from(full))],
            )?;
            Ok(())
        });
        if result.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
    });
}
