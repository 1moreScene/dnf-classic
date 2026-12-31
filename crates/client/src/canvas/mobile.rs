//! 移动端所有平台共用同一个逻辑原点。只在录制时平移一次，软件回放和 GPU 消费相同坐标。
use crate::global::draw::{DrawBox, releaseClip};
use super::{Canvas, retained::Operation};
use crate::town::{
    VIEW_WIDTH,
    mobile::{HEIGHT, width},
};

impl Canvas {
    /// 只在原有背景以外续画。裁剪偏移以素材锚点计算，前景与交互不会被复制。
    pub(crate) fn extend_backdrop(
        &mut self,
        sprite: &super::Sprite,
        [x, y]: [i32; 2],
        offset: [i32; 2],
        mut style: super::SpriteStyle,
    ) {
        if !self.mobile_surface
            || sprite.width < VIEW_WIDTH as usize
            || style.scale != [1., 1.]
            || style.rotation != 0.
            || style.flip != 0
        {
            return;
        }
        let left = x + offset[0] + sprite.trim[0];
        let right = left + sprite.width as i32;
        style.scale[0] = -1.;
        if left > -self.origin_x() {
            self.sprite_anchored(sprite, [2 * left - x, y], offset, style);
        }
        if right < self.width as i32 - self.origin_x() {
            self.sprite_anchored(sprite, [2 * right - x, y], offset, style);
        }
    }

    /// 桌面窗口、预览、测试回放共用 16∶9 视口。真机保留平台设置的物理比例。
    pub fn desktop() -> anyhow::Result<Self> {
        // 手机目标上的离屏测试也会在同一线程依次建立桌面和手机画布。
        #[cfg(any(test, not(mobile_platform)))]
        crate::town::mobile::configure_desktop();
        Self::mobile()
    }

    /// 固定一块画布，切换普通页面和地图时无需重新分配显存或重建表面。
    pub(crate) fn mobile() -> anyhow::Result<Self> {
        let mut canvas = Self::new(width() as usize, HEIGHT as usize)?;
        canvas.mobile_surface = true;
        Ok(canvas)
    }

    /// 4:3 页面及待处理的地图保留原可视边界，禁止两侧接收命中。
    pub(crate) fn mask_mobile_edges(&mut self, wide: bool) {
        if !self.mobile_surface {
            return;
        }
        self.mobile_content = wide;
        if wide {
            return;
        }
        let old = releaseClip(self, None);
        let color = [16, 16, 16, 255];
        let inset = self.ime_origin_x();
        DrawBox(self, -inset, 0, inset, HEIGHT, color);
        DrawBox(
            self,
            VIEW_WIDTH,
            0,
            self.width as i32 - inset - VIEW_WIDTH,
            HEIGHT,
            color,
        );
        releaseClip(self, old);
    }

    /// 允许逻辑列数向上取整产生的亚像素偏差，超出支持的比例才保留边界。
    pub(super) fn mobile_viewport(&self, w: usize, h: usize) -> Option<[usize; 4]> {
        if (w * self.height).abs_diff(h * self.width) < h {
            return Some([0, 0, w, h]);
        }
        let width = w.min(h * self.width / self.height);
        let height = h.min(w * self.height / self.width);
        (width > 0 && height > 0).then(|| [(w - width) / 2, (h - height) / 2, width, height])
    }
}

impl Operation {
    /// 所有指令及其外部裁剪统一从 UI 原点换到画布原点。清屏直接覆盖整个目标。
    pub(super) fn mobile_translate(&mut self, inset: i32) {
        let x = match self {
            Self::Clear(_) => return,
            Self::Vignette(p, _) | Self::Hit(_, p, _) | Self::Sprite { position: p, .. } => {
                &mut p[0]
            }
            Self::Rect(r, _) | Self::Tile(_, r) => &mut r[0],
        };
        *x = x.saturating_add(inset);
    }
}
