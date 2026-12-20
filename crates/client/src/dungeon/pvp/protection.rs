//! 头顶保护条只消费当前帧的受击进度。蓝、黄取自队伍蓝色和组队姓名黄色。
use crate::{canvas::Canvas, scene::Scene};

pub(crate) struct ProtectionBars {
    pub(crate) before: usize,
    offset: [i32; 2],
    remaining: [Option<i32>; 2],
}

impl ProtectionBars {
    // 沿用既有头顶量表的 71 像素外宽、69 像素内宽和四像素行距。
    pub(super) const WIDTH: i32 = 71;
    const INNER: i32 = Self::WIDTH - 2;
    const STEP: i32 = 4;
    const COLORS: [[u8; 4]; 2] = [[0, 175, 255, 255], [255, 231, 0, 255]];

    /// 无累计时不登记。严格越线才扣掉最后一像素，零余额保留空槽到脱离该阶段。
    pub(super) fn new(before: usize, progress: [f64; 2]) -> Self {
        let remaining = progress.map(|used| {
            (used > 0.).then(|| Self::INNER - (used * f64::from(Self::INNER)) as i32)
        });
        Self { before, remaining, offset: [0; 2] }
    }

    /// 未开启的行不留空白，姓名在最后一行消失后恢复原位。
    pub(super) fn height(&self) -> i32 {
        self.remaining.iter().flatten().count() as i32 * Self::STEP
    }

    /// 以姓名组首个控件作参照，适配段位图标与等级文字的不同起点。
    pub(super) fn attach(mut self, scene: &mut Scene, [x, y]: [i32; 2]) {
        let [left, top] = scene.states[self.before].position;
        self.offset = [x - left - Self::WIDTH / 2, y - top - 10];
        scene.protection_bars.push(self);
    }

    /// 通过软件画布直接绘制共用黑边、深色底槽及两行高亮，不依赖图片或精灵。
    pub(crate) fn draw(&self, canvas: &mut Canvas, [x, y]: [i32; 2]) {
        let x = x + self.offset[0];
        let mut y = y + self.offset[1];
        canvas.rect(x, y, Self::WIDTH, self.height() + 1, [0, 0, 0, 255]);
        for (width, color) in self.remaining.into_iter().zip(Self::COLORS) {
            let Some(width) = width else { continue };
            canvas.rect(x + 1, y + 1, Self::INNER, Self::STEP - 1, [28, 32, 40, 255]);
            if width > 0 {
                let [r, g, b, a] = color;
                canvas.rect(x + 1, y + 1, width, 2, color);
                canvas.rect(x + 1, y + 3, width, 1, [r / 2, g / 2, b / 2, a]);
            }
            y += Self::STEP;
        }
    }
}
