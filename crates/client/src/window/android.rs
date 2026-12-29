//! Android 的 NativeActivity 入口和资源入口。
use anyhow::{Context, Result};
use jni::{
    JNIEnv, JavaVM,
    objects::{JObject, JValue},
};
use std::cell::RefCell;
use winit::platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp};
pub(super) mod ime;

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
    ime::register()?;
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

/// 仅在当前活动的事件线程借用 Java 对象，局部引用不跨帧保存。
fn with_activity(
    f: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> jni::errors::Result<()>,
) -> Result<()> {
    ACTIVITY.with_borrow(|activity| {
        let app = activity.as_ref().context("缺少 Android 活动")?;
        // SAFETY: AndroidApp 在整个借用期间保持虚拟机和活动的全局引用有效。
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let mut env = vm.attach_current_thread()?;
        let result = env.with_local_frame(4, |env| -> jni::errors::Result<()> {
            // SAFETY: 只向回调传递借用，不删除 AndroidApp 管理的全局引用。
            let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
            f(env, &activity)
        });
        if result.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        Ok(result?)
    })
}

/// 查询 CPAL 的首选双声道浮点格式，系统返回最小缓冲字节数，失败时沿用完整的设备协商。
pub(crate) fn stereo_float_buffer(rate: u32) -> Option<u32> {
    let mut bytes = 0;
    with_activity(|env, _| {
        let format = env.find_class("android/media/AudioFormat")?;
        let stereo = env.get_static_field(&format, "CHANNEL_OUT_STEREO", "I")?.i()?;
        let float = env.get_static_field(&format, "ENCODING_PCM_FLOAT", "I")?.i()?;
        bytes = env.call_static_method(
            "android/media/AudioTrack",
            "getMinBufferSize",
            "(III)I",
            &[JValue::Int(rate as i32), JValue::Int(stereo), JValue::Int(float)],
        )?.i()?;
        Ok(())
    }).ok()?;
    (bytes > 0).then_some(bytes as u32)
}

/// 保留原触感接口，设备不支持振动时不影响游戏输入。
pub(crate) fn touch_feedback(full: bool) {
    let _ = with_activity(|env, activity| {
        env.call_method(
            activity,
            "touchFeedback",
            "(Z)V",
            &[JValue::Bool(u8::from(full))],
        )?;
        Ok(())
    });
}
