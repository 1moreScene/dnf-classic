//! BC6790 的普通缩放批次使用纹理过滤。画布、缓存与 GPU 共用像素中心和八位小数权重。
use super::Sprite;

/// 高位是左侧或上侧纹素，低八位是下一纹素的权重。图像外的像素不参与混合。
#[derive(Clone, Copy)]
pub(super) struct Sample(pub(super) u32);

impl Sample {
    /// 先按裁剪矩形判断覆盖，再把边界处的取样限制在本帧内，避免串到图集相邻帧。
    #[inline]
    pub(super) fn at(p: f64, size: usize) -> Option<Self> {
        if !(0.0..size as f64).contains(&p) {
            return None;
        }
        Some(Self(
            ((p - 0.5).clamp(0., (size - 1) as f64) * 256.).round() as u32,
        ))
    }

    /// 返回当前轴的起始纹素。末端权重为零时无需再读邻居。
    #[inline]
    pub(super) fn index(self) -> usize {
        (self.0 >> 8) as usize
    }
}

/// 先对四个通道分别插值，最后一次舍入。普通贴图随后调色并混合，HUD 传入预乘色。
#[inline]
pub(super) fn bilinear([a, b, c, d]: [[u8; 4]; 4], dx: u32, dy: u32) -> [u8; 4] {
    if dx | dy == 0 {
        return a;
    }
    std::array::from_fn(|k| {
        let top = u32::from(a[k]) * (256 - dx) + u32::from(b[k]) * dx;
        let bottom = u32::from(c[k]) * (256 - dx) + u32::from(d[k]) * dx;
        ((top * (256 - dy) + bottom * dy + 32768) >> 16) as u8
    })
}

/// 同一输出行的上下两行与纵向权重固定，横坐标来自本次裁剪后的列号表。
pub(super) struct Row<'a> {
    top: &'a [[u8; 4]],
    bottom: &'a [[u8; 4]],
    dy: u32,
}

impl<'a> Row<'a> {
    /// 只取当前 IMG 的两行。单行图和末行均复用上方数据。
    #[inline]
    pub(super) fn new(sprite: &'a Sprite, y: Sample) -> Self {
        let dy = y.0 & 255;
        let start = y.index() * sprite.width;
        let next = start + usize::from(dy != 0) * sprite.width;
        Self {
            top: &sprite.pixels[start..start + sprite.width],
            bottom: &sprite.pixels[next..next + sprite.width],
            dy,
        }
    }

    /// 图像裁剪范围内按连续坐标读取四个纹素，镜像方向已包含在列号中。
    #[inline]
    pub(super) fn pixel(&self, x: Sample) -> [u8; 4] {
        let dx = x.0 & 255;
        let i = x.index();
        let j = i + usize::from(dx != 0);
        bilinear(
            [self.top[i], self.top[j], self.bottom[i], self.bottom[j]],
            dx,
            self.dy,
        )
    }
}
