//! XComponent 的 SurfaceId 只在游戏线程转换为 OHNativeWindow。所有 EGL 资源按相反顺序释放。
use anyhow::{Result, ensure};
use std::ffi::{c_char, c_void};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
#[link(name = "native_window")]
unsafe extern "C" {
    fn OH_NativeWindow_CreateNativeWindowFromSurfaceId(id: u64, window: *mut Handle) -> i32;
    fn OH_NativeWindow_DestroyNativeWindow(window: Handle);
}
#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(display: Handle) -> Handle;
    fn eglInitialize(display: Handle, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(
        display: Handle,
        attrs: *const i32,
        config: *mut Handle,
        limit: i32,
        count: *mut i32,
    ) -> u32;
    fn eglCreateWindowSurface(
        display: Handle,
        config: Handle,
        window: Handle,
        attrs: *const i32,
    ) -> Handle;
    fn eglCreateContext(
        display: Handle,
        config: Handle,
        share: Handle,
        attrs: *const i32,
    ) -> Handle;
    fn eglMakeCurrent(display: Handle, draw: Handle, read: Handle, context: Handle) -> u32;
    fn eglGetProcAddress(name: *const c_char) -> *const c_void;
    fn eglSwapBuffers(display: Handle, surface: Handle) -> u32;
    fn eglDestroyContext(display: Handle, context: Handle) -> u32;
    fn eglDestroySurface(display: Handle, surface: Handle) -> u32;
    fn eglGetError() -> i32;
    fn eglTerminate(display: Handle) -> u32;
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flag: i32) -> Handle;
    fn dlsym(lib: Handle, name: *const c_char) -> *const c_void;
    fn dlclose(lib: Handle) -> i32;
}

#[derive(Default)]
pub(in crate::window) struct Egl {
    window: Handle,
    display: Handle,
    surface: Handle,
    context: Handle,
    library: Handle,
}

impl Egl {
    /// 使用 SDK EGL/egl.h 的窗口、ES3 和 RGBA8888 配置。失败时只回收已创建的句柄。
    pub(in crate::window) fn open(id: u64) -> Result<Self> {
        const EGL_NONE: i32 = 0x3038;
        const EGL_SURFACE_TYPE: i32 = 0x3033;
        const EGL_WINDOW_BIT: i32 = 4;
        const EGL_RENDERABLE_TYPE: i32 = 0x3040;
        const EGL_OPENGL_ES3_BIT: i32 = 0x40;
        const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;
        let attrs = [
            EGL_SURFACE_TYPE,
            EGL_WINDOW_BIT,
            EGL_RENDERABLE_TYPE,
            EGL_OPENGL_ES3_BIT,
            0x3024,
            8,
            0x3023,
            8,
            0x3022,
            8,
            0x3021,
            8,
            EGL_NONE,
        ];
        let mut this = Self::default();
        let mut config = null_mut();
        let mut count = 0;
        // SAFETY: NativeWindow 持有对该表面的独立引用；EGL 句柄仅由当前线程访问。
        unsafe {
            ensure!(
                OH_NativeWindow_CreateNativeWindowFromSurfaceId(id, &mut this.window) == 0
                    && !this.window.is_null(),
                "XComponent 表面不可用"
            );
            this.display = eglGetDisplay(null_mut());
            ensure!(
                !this.display.is_null() && eglInitialize(this.display, null_mut(), null_mut()) != 0,
                "eglInitialize {:#x}",
                eglGetError()
            );
            ensure!(
                eglChooseConfig(this.display, attrs.as_ptr(), &mut config, 1, &mut count) != 0
                    && count == 1,
                "无 GLES 3 窗口配置"
            );
            this.surface = eglCreateWindowSurface(this.display, config, this.window, null());
            ensure!(
                !this.surface.is_null(),
                "eglCreateWindowSurface {:#x}",
                eglGetError()
            );
            this.context = eglCreateContext(
                this.display,
                config,
                null_mut(),
                [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE].as_ptr(),
            );
            ensure!(
                !this.context.is_null()
                    && eglMakeCurrent(this.display, this.surface, this.surface, this.context) != 0,
                "eglMakeCurrent {:#x}",
                eglGetError()
            );
            // dlfcn.h 的 RTLD_NOW。核心函数直接从 GLES 库读，扩展由 EGL 解析。
            this.library = dlopen(c"libGLESv3.so".as_ptr(), 2);
            ensure!(!this.library.is_null(), "无法加载 libGLESv3.so");
        }
        Ok(this)
    }

    /// 库句柄与上下文都存活到最后一次交换缓冲之后。
    pub(in crate::window) fn gl(&self) -> glow::Context {
        // SAFETY: 当前线程已经成功执行 eglMakeCurrent。
        unsafe {
            glow::Context::from_loader_function_cstr(|name| {
                let p = dlsym(self.library, name.as_ptr());
                if p.is_null() {
                    eglGetProcAddress(name.as_ptr())
                } else {
                    p
                }
            })
        }
    }

    /// 向窗口队列提交本帧，失效时由生命周期事件重新建立表面。
    pub(in crate::window) fn swap(&self) -> Result<()> {
        // SAFETY: 表面与上下文均由本线程持有。
        unsafe {
            ensure!(
                eglSwapBuffers(self.display, self.surface) != 0,
                "eglSwapBuffers {:#x}",
                eglGetError()
            );
        }
        Ok(())
    }
}

impl Drop for Egl {
    /// 先解除线程绑定，最后归还 OHNativeWindow 的引用。
    fn drop(&mut self) {
        // SAFETY: 句柄由 open 独占创建，空指针表示尚未创建。
        unsafe {
            if !self.display.is_null() {
                if !self.context.is_null() {
                    eglMakeCurrent(self.display, null_mut(), null_mut(), null_mut());
                    eglDestroyContext(self.display, self.context);
                }
                if !self.surface.is_null() {
                    eglDestroySurface(self.display, self.surface);
                }
                eglTerminate(self.display);
            }
            if !self.library.is_null() {
                dlclose(self.library);
            }
            if !self.window.is_null() {
                OH_NativeWindow_DestroyNativeWindow(self.window);
            }
        }
    }
}
