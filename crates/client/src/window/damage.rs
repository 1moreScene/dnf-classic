//! Windows 窗口只重传变化区域；系统失效区域、首次提交和恢复窗口仍完整修复。
use crate::canvas::Canvas;
use softbuffer::Rect;
use winit::window::Window;

pub(super) struct Presentation {
    #[cfg(windows)]
    rectangles: Vec<Rect>,
    #[cfg(windows)]
    enabled: bool,
    #[cfg(windows)]
    reference: Option<Vec<u32>>,
}

impl Presentation {
    /// 开关只在窗口建立时读取，普通游戏不分配验证用的第二份物理画布。
    pub(super) fn new() -> Self {
        Self {
            #[cfg(windows)]
            rectangles: Vec::new(),
            #[cfg(windows)]
            enabled: std::env::var_os("DNF_DISABLE_PRESENT_DAMAGE").is_none(),
            #[cfg(windows)]
            reference: std::env::var_os("DNF_VERIFY_PRESENT_DAMAGE").map(|_| Vec::new()),
        }
    }

    /// 返回当前画布及 Windows 失效区域的并集；其他平台和新缓冲区沿用完整提交。
    pub(super) fn regions(
        &mut self,
        canvas: &Canvas,
        window: &Window,
        size: [u32; 2],
        fresh: bool,
        pixels: &[u32],
    ) -> Option<&[Rect]> {
        #[cfg(windows)]
        {
            use std::ffi::c_void;
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            #[repr(C)]
            struct WinRect {
                left: i32,
                top: i32,
                right: i32,
                bottom: i32,
            }
            #[link(name = "user32")]
            unsafe extern "system" {
                /// 读取本窗口尚未验证的客户区，不擦除背景或操作其它窗口。
                fn GetUpdateRect(window: *mut c_void, rect: *mut WinRect, erase: i32) -> i32;
            }
            let partial = (|| {
                if fresh || !self.enabled {
                    return None;
                }
                let regions = canvas.damage_regions()?;
                let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
                    return None;
                };
                self.rectangles.clear();
                transform(canvas, size, regions, &mut self.rectangles);
                let mut invalid = WinRect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                // SAFETY: HWND 来自仍存活的本窗口；WinRect 与 Win32 RECT 布局相同，erase=FALSE。
                if unsafe { GetUpdateRect(handle.hwnd.get() as *mut c_void, &mut invalid, 0) } != 0
                {
                    append(
                        &mut self.rectangles,
                        size,
                        [
                            i64::from(invalid.left),
                            i64::from(invalid.top),
                            i64::from(invalid.right) - i64::from(invalid.left),
                            i64::from(invalid.bottom) - i64::from(invalid.top),
                        ],
                    );
                }
                Some(())
            })()
            .is_some();
            if let Some(reference) = &mut self.reference {
                verify(
                    reference,
                    pixels,
                    size,
                    partial.then_some(self.rectangles.as_slice()),
                );
            }
            partial.then_some(self.rectangles.as_slice())
        }
        #[cfg(not(windows))]
        {
            let _ = (canvas, window, size, fresh, pixels);
            None
        }
    }
}

/// 裁掉客户区以外的系统矩形，零面积不传给窗口后端。
#[cfg(any(windows, test))]
fn append(output: &mut Vec<Rect>, size: [u32; 2], [x, y, w, h]: [i64; 4]) {
    let left = x.max(0).min(i64::from(size[0]));
    let top = y.max(0).min(i64::from(size[1]));
    let right = (x + w.max(0)).max(0).min(i64::from(size[0]));
    let bottom = (y + h.max(0)).max(0).min(i64::from(size[1]));
    if let (Some(width), Some(height)) = (
        std::num::NonZeroU32::new((right - left).max(0) as u32),
        std::num::NonZeroU32::new((bottom - top).max(0) as u32),
    ) {
        output.push(Rect {
            x: left as u32,
            y: top as u32,
            width,
            height,
        });
    }
}

/// 对最近邻取样的反像求精确整数边界，包含放大、缩小以及居中留边。
#[cfg(any(windows, test))]
fn transform(canvas: &Canvas, size: [u32; 2], regions: &[[i32; 4]], output: &mut Vec<Rect>) {
    let Some([left, top, width, height]) = canvas.viewport(size[0] as usize, size[1] as usize)
    else {
        return;
    };
    for &[x, y, w, h] in regions {
        let x0 = (x as u64 * width as u64).div_ceil(canvas.width as u64);
        let x1 = ((x + w) as u64 * width as u64).div_ceil(canvas.width as u64);
        let y0 = (y as u64 * height as u64).div_ceil(canvas.height as u64);
        let y1 = ((y + h) as u64 * height as u64).div_ceil(canvas.height as u64);
        append(
            output,
            size,
            [
                left as i64 + x0 as i64,
                top as i64 + y0 as i64,
                (x1 - x0) as i64,
                (y1 - y0) as i64,
            ],
        );
    }
}

/// 验证模式模拟只复制提交矩形的前台画布，逐像素核对完整物理缓冲区，耗时不用于性能验收。
#[cfg(any(windows, test))]
fn verify(reference: &mut Vec<u32>, pixels: &[u32], size: [u32; 2], regions: Option<&[Rect]>) {
    if let Some(regions) = regions {
        assert_eq!(
            reference.len(),
            pixels.len(),
            "partial present without a complete initial frame"
        );
        for rect in regions {
            for y in rect.y..rect.y + rect.height.get() {
                let start = y as usize * size[0] as usize + rect.x as usize;
                let end = start + rect.width.get() as usize;
                reference[start..end].copy_from_slice(&pixels[start..end]);
            }
        }
        assert_eq!(reference, pixels, "partial/full physical pixel mismatch");
    } else {
        reference.clear();
        reference.extend_from_slice(pixels);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 独立完整物理取样与变化矩形复制逐点一致；覆盖非整数缩小、整数放大和外部背景失效。
    #[test]
    fn physical_regions_match_complete_frames() {
        let mut canvas = Canvas::new(73, 51).unwrap();
        for size in [[73, 51], [146, 102], [230, 173], [31, 29], [8, 5]] {
            canvas.clear(0x153b79);
            let mut pixels = vec![0; size[0] as usize * size[1] as usize];
            canvas.present(&mut pixels, size[0] as usize, size[1] as usize);
            let mut reference = pixels.clone();
            for i in 0..40 {
                let rect = [i % 71, (i * 7) % 49, 2, 2];
                canvas.rect(rect[0], rect[1], 2, 2, [(i * 23) as u8, 178, 91, 171]);
                canvas.present(&mut pixels, size[0] as usize, size[1] as usize);
                let mut regions = Vec::new();
                transform(&canvas, size, &[rect], &mut regions);
                // 模拟客户区外部失效，验证游戏内容未变时也会修复系统要求的区域。
                reference[0] = !pixels[0];
                append(&mut regions, size, [-1, -1, 2, 2]);
                verify(&mut reference, &pixels, size, Some(&regions));
            }
        }
    }
}
