//! Windows 游戏窗口。winit 的无装饰模式仍保留 WS_CAPTION，需同步原生样式。
use crate::scene::Scene;
use anyhow::{Result, bail};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

/// 只从当前线程持有的窗口取原生句柄，不跨窗口保存。
fn hwnd(window: &Window) -> Result<HWND> {
    let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
        bail!("expected Win32 window");
    };
    Ok(handle.hwnd.get() as HWND)
}

/// WM_NCACTIVATE 必须继续交给 winit 更新焦点。传入 -1 阻止 DefWindowProc 重画标题栏。
unsafe extern "system" fn popup_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: 由本线程的窗口子类链调用，销毁时移除本回调，所有消息继续向下分派。
    unsafe {
        if message == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(popup_proc), id);
        }
        let lparam = if message == WM_NCACTIVATE { -1 } else { lparam };
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

/// 创建后只安装一次，避免模式切换重复注册。回调不持有应用状态或 Rust 指针。
pub(super) fn install(window: &Window) -> Result<()> {
    let hwnd = hwnd(window)?;
    // SAFETY: 窗口和子类过程都由 winit 事件线程拥有，子类由回调地址和编号共同标识。
    if unsafe { SetWindowSubclass(hwnd, Some(popup_proc), 0, 0) } == 0 {
        bail!("SetWindowSubclass failed for game window");
    }
    apply(window)
}

/// BA4A30 的窗口模式使用 WS_POPUP。保留当前可见、最大化和裁剪状态。
pub(super) fn apply(window: &Window) -> Result<()> {
    let hwnd = hwnd(window)?;
    // SAFETY: 只在窗口所属线程持有 Window 时访问其 HWND。改变非客户区不移动、不缩放、不激活。
    unsafe {
        let before = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let style = (before & !WS_OVERLAPPEDWINDOW) | WS_POPUP;
        if before != style
            && (SetWindowLongW(hwnd, GWL_STYLE, style as i32) == 0
                || SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                ) == 0)
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

/// 保留原始物理坐标锚点。窗口移动后客户区坐标随之改变，无需积累舍入误差。
#[derive(Default)]
pub(super) struct Drag {
    cursor: Option<winit::dpi::PhysicalPosition<i32>>,
    anchor: Option<winit::dpi::PhysicalPosition<i32>>,
}
impl Drag {
    /// 控制器切换场景后立即清掉失效的锚点，不能等下一次鼠标移动。
    pub(super) fn sync_scene(&mut self, scene: &mut Scene) {
        if self.anchor.is_some() && !scene.can_drag_window() {
            self.cancel(scene);
        }
    }

    /// 松开、失焦、失去捕获或切换显示模式均须结束拖动。
    pub(super) fn cancel(&mut self, scene: &mut Scene) {
        // 捕获被别的窗口接管时收不到 WM_LBUTTONUP，同步复原 CNRDCursor 的按下帧。
        self.button(false, scene);
    }

    /// winit 在 WM_LBUTTONDOWN、WM_LBUTTONUP 已配对调用 SetCapture、ReleaseCapture。
    pub(super) fn button(&mut self, down: bool, scene: &mut Scene) -> bool {
        let handled = if down {
            if scene.window_banner() {
                self.anchor = self.cursor;
            }
            self.anchor.is_some()
        } else {
            self.anchor.take().is_some()
        };
        if handled && let Some(cursor) = &mut scene.cursor {
            cursor.button(true, down, scene.elapsed_ms);
        }
        handled
    }

    /// 43F7F0 以鼠标相对起点的差值平移原窗口。使用物理像素，移动不改变游戏视口。
    pub(super) fn motion(
        &mut self,
        window: &Window,
        scene: &mut Scene,
        position: winit::dpi::PhysicalPosition<i32>,
    ) -> Result<bool> {
        if let Some(anchor) = self.anchor {
            let hwnd = hwnd(window)?;
            // SAFETY: 在窗口线程上读取自身的鼠标捕获，句柄只用于比较。
            let capture = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() };
            if capture == hwnd {
                if position != anchor {
                    let mut origin = window.outer_position()?;
                    origin.x += position.x - anchor.x;
                    origin.y += position.y - anchor.y;
                    window.set_outer_position(origin);
                }
                return Ok(true);
            }
            self.cancel(scene);
        }
        self.cursor = Some(position);
        Ok(false)
    }
}

/// 城镇头像上缘与窗口横幅重叠。按下时应留给实际可用的控件，禁用后该处才能拖窗。
#[test]
fn review_banner_hit() -> Result<()> {
    use dnf_pvf::ui::{Control, Document, Parameters, TextStyle};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = crate::assets::Assets::open(&root)?;
    let mut scene = Scene::from_document(
        "window",
        Document {
            encoding: "utf-8-bom",
            controls: vec![Control::new(
                "member",
                [35, 4],
                Parameters::Text(TextStyle {
                    string_id: 0,
                    width: u16::MAX,
                    alignment: 0,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: [255; 4],
                }),
            )?],
        },
        &mut assets,
    )?;
    let member = scene.find("member")?;
    scene.add_hit(
        member.index(),
        0,
        [4, 4, 92, 29],
        crate::scene::Action::Activate,
    );
    scene.windowed = true;
    scene.pointer = Some([12, 7]);
    let mut drag = Drag {
        cursor: Some(winit::dpi::PhysicalPosition::new(12, 7)),
        anchor: None,
    };
    assert!(!scene.window_banner());
    assert!(!drag.button(true, &mut scene));
    scene.set_disabled(member, true)?;
    assert!(scene.window_banner());
    assert!(drag.button(true, &mut scene));
    Ok(())
}

/// 进入副本时尚未松开左键也应停拖，返回后必须重新按下。
#[test]
fn drag_stops_on_scene_change() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = crate::assets::Assets::open(&root)?;
    let mut scene = Scene::from_document(
        "window",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: Vec::new(),
        },
        &mut assets,
    )?;
    scene.windowed = true;
    scene.pointer = Some([374, 7]);
    scene.set_cursor(crate::cursor::CNRDCursor::new(true));
    let mut drag = Drag {
        cursor: Some(winit::dpi::PhysicalPosition::new(374, 7)),
        anchor: None,
    };
    assert!(drag.button(true, &mut scene));
    scene.allow_window_drag = false;
    drag.sync_scene(&mut scene);
    assert!(drag.anchor.is_none());
    assert_eq!(
        scene
            .cursor
            .as_ref()
            .unwrap()
            .report(true, true, 0, crate::cursor::CursorAction::Normal, None)
            .frame,
        62
    );
    assert!(!drag.button(true, &mut scene));
    scene.allow_window_drag = true;
    drag.sync_scene(&mut scene);
    assert!(drag.anchor.is_none());
    assert!(drag.button(true, &mut scene));
    Ok(())
}
