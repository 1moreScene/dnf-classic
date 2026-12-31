//! 客户端全局函数显式接收当前界面、画布和窗口管理器。
#![allow(non_snake_case)]

pub mod draw;
pub mod window;

#[cfg(test)]
mod tests {
    use super::{draw::*, window::*};
    use crate::{
        canvas::Canvas,
        game_ui::{CNRDInterfaceManager, WindowKind},
    };
    use anyhow::Result;

    /// 说明窗不夺取焦点，关闭请求到管理器推进时才释放句柄。
    #[test]
    fn popup_focus_and_deferred_close() -> Result<()> {
        let mut ui = CNRDInterfaceManager::default();
        let handle = OpenPopupWindow(&mut ui, 33, [0, 0])?;
        assert!(IsIgnoreWindowFocusOnOpen(WindowKind::Popup(33)));
        assert!(IsPopupWindowOpened(&ui, 33));
        assert_eq!(GetPopupWindows(&ui).next_back().unwrap().handle, handle);
        ui.close(handle)?;
        assert!(IsPopupWindowOpened(&ui, 33));
        ui.proc();
        assert!(!IsPopupWindowOpened(&ui, 33));
        Ok(())
    }

    /// 用实际宽屏画布确认内层只缩小裁剪，恢复后保留外层边界。
    #[test]
    fn nested_clip_and_pointer() -> Result<()> {
        let mut canvas = Canvas::desktop()?;
        assert_eq!([canvas.width, canvas.height], [854, 480]);
        let outer = setClip(&mut canvas, [10, 10, 30, 20]);
        let inner = setClip(&mut canvas, [20, 15, 60, 40]);
        assert_eq!(inner, Some([10, 10, 30, 20]));
        assert_eq!(releaseClip(&mut canvas, inner), Some([20, 15, 20, 15]));
        assert_eq!(releaseClip(&mut canvas, outer), inner);
        assert_eq!(GetMouseXPos([-1, 20]), -1);
        assert_eq!(GetMouseYPos([-1, 20]), 20);
        assert!(!GetShadowTypeByAnimation(Some(false), true));
        Ok(())
    }

    /// 裁剪边界相接时不绘制，右端点先提升位宽。视口外和指针隐藏分别判断。
    #[test]
    fn clip_edges_and_cursor() {
        assert_eq!(IsIntersectRect([0, 0, 4, 5], [4, 0, 5, 5]), None);
        assert_eq!(
            IsIntersectRect([i32::MAX - 1, 0, 2, 2], [i32::MAX, 0, 2, 2]),
            Some([i32::MAX, 0, 1, 2])
        );
        assert_eq!(GetWidthObject(None), -1);
        assert_eq!(GetHeightObject(None), -1);
        let mut cursor = crate::cursor::CNRDCursor::new(false);
        SetVisibleCursor(&mut cursor, true);
        assert!(IsVisibleCursor(&cursor));
        SetVisibleCursor(&mut cursor, false);
        assert!(!IsVisibleCursor(&cursor));
        assert!(!IsMousePtInWindowRect(None));
        assert!(IsMousePtInWindowRect(Some([0, 0])));
    }
}
pub mod stage;
