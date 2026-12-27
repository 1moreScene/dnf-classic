//! UIKit 主线程按当前屏幕最高刷新率唤醒 winit，场景和 Metal 提交仍由窗口统一处理。
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_foundation::{NSDictionary, NSObject, NSRunLoop, NSRunLoopCommonModes, ns_string};
use objc2_quartz_core::{CADisplayLink, CAFrameRateRange};
use winit::{event_loop::EventLoopProxy, window::Window};

/// 仅关闭本窗口的系统性能面板。恢复前台重建表面时同样设置，游戏内帧率和延迟照常绘制。
pub(super) fn disable_metal_hud(surface: &wgpu::Surface<'_>) {
    // SAFETY: 表面已在主线程创建，借用期间不配置表面，也不保留底层对象。
    let Some(metal) = (unsafe { surface.as_hal::<wgpu::hal::api::Metal>() }) else {
        return;
    };
    let layer = metal.render_layer().lock();
    let properties = NSDictionary::from_slices(&[ns_string!("mode")], &[ns_string!("disabled")]);
    // SAFETY: iOS 16 起 CAMetalLayer 会复制属性字典。键和值都是 NSString，仅擦除泛型。
    unsafe { layer.setDeveloperHUDProperties(Some(properties.cast_unchecked())) };
}

define_class!(
    // SAFETY: 对象仅在主运行循环使用，不持有窗口或可变的游戏状态。
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = EventLoopProxy<()>]
    struct DNFDisplayTarget;

    impl DNFDisplayTarget {
        /// 一次屏幕回调只发送一次帧事件，避免在 UIKit 回调里重入绘制器。
        #[unsafe(method(displayTick:))]
        fn display_tick(&self, _: &CADisplayLink) {
            let _ = self.ivars().send_event(());
        }
    }
);

pub(super) struct DisplayLink(Retained<CADisplayLink>);

impl DisplayLink {
    /// winit 在 iOS 用 UIScreen.maximumFramesPerSecond 提供毫赫兹，恢复窗口时重新取值。
    pub(super) fn start(window: &Window, proxy: EventLoopProxy<()>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let rate = window
            .current_monitor()?
            .refresh_rate_millihertz()
            .filter(|hz| *hz > 0)?;
        let hz = rate as f32 / 1000.0;
        let this = DNFDisplayTarget::alloc(mtm).set_ivars(proxy);
        // SAFETY: 使用 NSObject 的无参初始化方法，displayTick: 的参数与 CADisplayLink.h 一致。
        let target: Retained<DNFDisplayTarget> = unsafe { msg_send![super(this), init] };
        let link =
            unsafe { CADisplayLink::displayLinkWithTarget_selector(&target, sel!(displayTick:)) };
        link.setPreferredFrameRateRange(CAFrameRateRange::new(hz, hz, hz));
        // SAFETY: 已验证为主线程，公共模式使触摸跟踪期间的帧回调也能继续执行。
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
        eprintln!(
            "iOS CADisplayLink maximum={hz} preferred={}",
            link.preferredFrameRateRange().preferred
        );
        Some(Self(link))
    }
}

impl Drop for DisplayLink {
    /// 暂停和退出时解除运行循环对回调目标的持有，避免恢复后重复发帧。
    fn drop(&mut self) {
        self.0.invalidate();
    }
}
