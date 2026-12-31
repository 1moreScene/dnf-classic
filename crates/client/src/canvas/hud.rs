//! 桌面 MainHUD 先沿用原坐标绘制，再整组缩放和混合。世界与独立窗口不经过此层。
use crate::global::draw::releaseClip;
#[cfg(not(mobile_platform))]
use super::{Canvas, Sprite, SpriteStyle, retained::Frame};
use crate::{
    game_ui::CNRDBaseInterface,
    scene::Scene,
    town::{VIEW_WIDTH, mobile::HEIGHT},
};
#[cfg(not(mobile_platform))]
use anyhow::Result;

#[derive(Clone, Copy, Debug)]
pub(crate) struct HudLayout {
    /// 状态图标在场景阶段先生成，与主底栏之间还隔着队伍、怪物、评分等独立控件。
    pub(crate) status: [usize; 2],
    pub(crate) status_right: i32,
    /// 扩展栏与上方图标的公共边，按原坐标记录左端、行号和右端，不含右端。
    pub(crate) skill_edge: Option<[i32; 3]>,
    /// 导航展开时，五个按钮和弹出的菜单一起在模态层顶端合成。
    pub(crate) menu: [usize; 2],
    pub(crate) first: usize,
    pub(crate) end: usize,
    pub(crate) percent: u8,
    pub(crate) near_exit: bool,
}

impl Default for HudLayout {
    /// 单独加载控件、移动端及没有快捷栏的场景沿用原始坐标。
    fn default() -> Self {
        Self {
            status: [0; 2],
            status_right: 0,
            skill_edge: None,
            menu: [0; 2],
            first: 0,
            end: 0,
            percent: 100,
            near_exit: false,
        }
    }
}

impl HudLayout {
    /// 只投影本次 MainHUD 生成的控件，排除弹窗、场景上方状态栏和提示层。
    pub(crate) fn contains(self, index: usize) -> bool {
        (self.first..self.end).contains(&index)
            || (self.status[0]..self.status[1]).contains(&index)
            || (self.menu[0]..self.menu[1]).contains(&index)
    }

    /// 按底部中点对齐。左右边界各自取整，避免共享边出现一列重叠或空隙。
    fn point(self, [x, y]: [i32; 2]) -> [i32; 2] {
        let apply = |v: i32, origin: i32| {
            origin + ((v - origin) * i32::from(self.percent) + 50).div_euclid(100)
        };
        [apply(x, VIEW_WIDTH / 2), apply(y, HEIGHT)]
    }

    /// 矩形的最后一个像素与下一格的第一个像素共用同一条半开边。
    pub(crate) fn rect(self, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
        let [l, t] = self.point([x, y]);
        let [r, b] = self.point([x + w, y + h]);
        [l, t, r - l, b - t]
    }

    /// 入口由实际通道矩形给出。向房间内提前留出一条底栏的高度，横向按原门口宽度。
    #[cfg(not(mobile_platform))]
    pub(crate) fn approaching(gates: &[dnf_game::dungeon::PathGate], [x, y]: [i32; 2]) -> bool {
        gates.iter().any(|g| {
            if g.destination.is_none() || g.direction != dnf_game::dungeon::Direction::Down {
                return false;
            }
            let [l, t, w, h] = g.area();
            (l..l + w).contains(&x)
                && (t - (HEIGHT - CNRDBaseInterface::BACKGROUND_TOP)..t + h).contains(&y)
        })
    }
}

impl Scene {
    /// 将快捷栏的局部逻辑点换到屏幕坐标，原控件状态不受影响。
    pub(crate) fn hud_point(&self, index: usize, p: [i32; 2]) -> [i32; 2] {
        if self.hud_layout.contains(index) {
            self.hud_layout.point(p)
        } else {
            p
        }
    }

    /// 控件登记命中、悬停和帮助矩形时使用同一缩放比例。
    pub(crate) fn hud_rect(&self, index: usize, r: [i32; 4]) -> [i32; 4] {
        if self.hud_layout.contains(index) {
            self.hud_layout.rect(r)
        } else {
            r
        }
    }

    /// 原 A4BEC1 的底部父控件拖放范围也跟着底栏缩放。
    pub(crate) fn hud_control_rect(&self) -> [i32; 4] {
        self.hud_layout.rect(CNRDBaseInterface::CONTROL_RECT)
    }
}

#[cfg(not(mobile_platform))]
mod desktop {
    use super::*;

    pub(crate) struct Layer {
        pub(crate) canvas: Canvas,
        black: Vec<u32>,
        cached: Option<Sprite>,
        percent: u8,
        at: [i32; 2],
    }

    impl Canvas {
        /// 原尺寸且远离下门时完全沿用直接绘制。只在首次使用时分配离屏画布。
        pub(crate) fn take_hud(
            &mut self,
            layout: HudLayout,
            menu: bool,
        ) -> Result<Option<Box<Layer>>> {
            if layout.end == layout.first || (layout.percent == 100 && !layout.near_exit) {
                return Ok(None);
            }
            let mut layer = match self.hud_layers[usize::from(menu)].take() {
                Some(layer) => layer,
                None => {
                    let mut canvas = Self::new(VIEW_WIDTH as usize, HEIGHT as usize)?;
                    canvas.retained = Some(Frame::new(canvas.width, canvas.height));
                    Box::new(Layer {
                        canvas,
                        black: Vec::new(),
                        cached: None,
                        percent: 0,
                        at: [0; 2],
                    })
                }
            };
            layer.canvas.retained.as_mut().unwrap().begin();
            layer.canvas.recording = true;
            releaseClip(&mut layer.canvas, None);
            Ok(Some(layer))
        }

        /// 只对最终精灵应用一次半透明，重叠的键帽、图标、文字和底板不会反复叠加。
        pub(crate) fn present_hud(
            &mut self,
            mut layer: Box<Layer>,
            mut layout: HudLayout,
            menu: bool,
        ) {
            if menu {
                layout.skill_edge = None;
            }
            layer.update(layout);
            if let Some(sprite) = &layer.cached {
                let mut style = SpriteStyle::default();
                if layout.near_exit {
                    style.rgba[3] = 128;
                }
                self.sprite_styled(sprite, layer.at, style);
            }
            self.hud_layers[usize::from(menu)] = Some(layer);
        }
    }

    impl Layer {
        /// 对同组指令分别在黑白底回放，提取预乘颜色及覆盖率，不重跑动画、输入或音频。
        fn update(&mut self, layout: HudLayout) {
            let canvas = &mut self.canvas;
            canvas.recording = false;
            let mut frame = canvas.retained.take().unwrap();
            if frame.current != frame.previous || self.percent != layout.percent {
                self.percent = layout.percent;
                self.cached = None;
                if let Some(y) = frame.current.iter().map(|cmd| cmd.bounds[1]).min() {
                    let start = y as usize * canvas.width;
                    canvas.pixels[start..].fill(0);
                    frame.replay(canvas, false);
                    self.black.clear();
                    self.black.extend_from_slice(&canvas.pixels[start..]);
                    canvas.pixels[start..].fill(0xffffff);
                    frame.replay(canvas, false);
                    let [l, t, w, h] = layout.rect([0, y, VIEW_WIDTH, HEIGHT - y]);
                    self.at = [l, t];
                    if w > 0 && h > 0 {
                        let pixels = sample(
                            &self.black,
                            &canvas.pixels[start..],
                            w as usize,
                            h as usize,
                            layout,
                        );
                        self.cached = Some(Sprite {
                            width: w as usize,
                            height: h as usize,
                            canvas: [w, h],
                            trim: [0; 2],
                            pixels: std::sync::Arc::new(pixels),
                            additive: Default::default(),
                            raster: Default::default(),
                        });
                    }
                }
            }
            frame.commit();
            canvas.retained = Some(frame);
        }
    }

    /// 白底与黑底的通道差是底色透过量。加色闪光保留亮部并限制成合法的预乘色。
    fn premultiplied(black: u32, white: u32) -> [u8; 4] {
        let [b, g, r, _] = black.to_le_bytes();
        let [wb, wg, wr, _] = white.to_le_bytes();
        let alpha = 255
            - wr.saturating_sub(r)
                .min(wg.saturating_sub(g))
                .min(wb.saturating_sub(b));
        [r, g, b, alpha]
    }

    /// 在预乘颜色上做双线性采样，避免小尺寸快捷栏的汉字细笔画和透明外沿变黑。
    fn sample(black: &[u32], white: &[u32], w: usize, h: usize, layout: HudLayout) -> Vec<[u8; 4]> {
        let width = VIEW_WIDTH as usize;
        let height = black.len() / width;
        let mut pixels = Vec::with_capacity(w * h);
        let texel = |i| premultiplied(black[i], white[i]);
        let axis = |p: usize, dest: usize, src: usize, len: usize| {
            let v = (((2 * p + 1) * src * 128) / dest)
                .saturating_sub(128)
                .min((len - 1) * 256);
            (v / 256, (v / 256 + 1).min(len - 1), (v % 256) as u32)
        };
        let columns: Vec<_> = (0..w).map(|x| axis(x, w, width, width)).collect();
        for y in 0..h {
            // 与 HudLayout::point 一样从底边按设置比例取样。派生栏改变裁剪高度时，
            // 不能把取整后的目标高度反算为缩放率，否则下方整行图标也会移动。
            let (i, j, dy) = axis(h - 1 - y, usize::from(layout.percent), 100, height);
            let (i, j) = (height - 1 - i, height - 1 - j);
            // 取样跨越贴合的上下两行时，只在各自的行内插值。其余列仍做双线性采样。
            let edge = layout
                .skill_edge
                .filter(|&[_, top, _]| i != j && HEIGHT - (height - i) as i32 == top);
            for &(l, r, dx) in &columns {
                let dy =
                    match edge {
                        Some([left, _, right]) if (left..right).contains(&(l as i32)) => {
                            if dy >= 128 { 256 } else { 0 }
                        }
                        _ => dy,
                    };
                let mut color = texel(i * width + l);
                if dx | dy != 0 {
                    let b = texel(i * width + r);
                    let c = texel(j * width + l);
                    let d = texel(j * width + r);
                    for k in 0..4 {
                        let a0 = u32::from(color[k]) * (256 - dx) + u32::from(b[k]) * dx;
                        let a1 = u32::from(c[k]) * (256 - dx) + u32::from(d[k]) * dx;
                        color[k] = ((a0 * (256 - dy) + a1 * dy + 32768) >> 16) as u8;
                    }
                }
                let a = u32::from(color[3]);
                if a > 0 && a < 255 {
                    for v in &mut color[..3] {
                        *v = ((u32::from(*v) * 255 + a / 2) / a).min(255) as u8;
                    }
                }
                pixels.push(color);
            }
        }
        pixels
    }
}

#[cfg(not(mobile_platform))]
pub(super) use desktop::Layer;
#[cfg(all(test, not(mobile_platform)))]
mod tests {
    use super::*;
    use dnf_game::dungeon::{Direction, PathGate};

    /// 封墙、其他方向与离开入口均恢复；判断不借用摄像机坐标。
    #[test]
    fn only_a_real_lower_exit() {
        let mut g = PathGate {
            direction: Direction::Down,
            object: 619,
            position: [596, 479],
            destination: Some([1, 1]),
        };
        let close = |gate: &PathGate, p| HudLayout::approaching(std::slice::from_ref(gate), p);
        assert!(close(&g, [597, 473]));
        assert!(close(&g, [596, 390]));
        assert!(!close(&g, [596, 310]));
        assert!(!close(&g, [666, 469]));
        g.destination = None;
        assert!(!close(&g, [596, 479]));
        g.destination = Some([1, 1]);
        g.direction = Direction::Up;
        assert!(!close(&g, [596, 479]));
    }

    /// 检验缩放中心、相邻格的共享边以及两层叠加仍为一次半透明。
    #[test]
    fn group_blend_and_projection() -> Result<()> {
        let mut out = Canvas::new(854, 480)?;
        out.mobile_surface = true;
        for (pct, near) in [
            (50, false),
            (50, true),
            (100, true),
            (125, true),
            (125, false),
            (100, false),
        ] {
            let layout = HudLayout {
                percent: pct,
                status: [1, 3],
                first: 5,
                end: 8,
                near_exit: near,
                ..Default::default()
            };
            for i in 0..=8 {
                assert_eq!(layout.contains(i), matches!(i, 1 | 2 | 5..=7));
            }
            let [l, t, w, h] = layout.rect([0, 416, 640, 64]);
            assert_eq!(2 * l + w, 640);
            assert_eq!(t + h, 480);
            assert_eq!(layout.rect([0, 416, 320, 64])[2] + l, 320);
            out.begin_frame();
            out.clear(0x0000ff);
            if let Some(mut layer) = out.take_hud(layout, false)? {
                layer.canvas.rect(0, 416, 640, 64, [255, 0, 0, 255]);
                layer.canvas.rect(0, 416, 640, 64, [0, 255, 0, 255]);
                out.present_hud(layer, layout, false);
            } else {
                assert!(!near && pct == 100);
                out.rect(0, 416, 640, 64, [0, 255, 0, 255]);
            }
            out.finish_frame();
            let left = (l + 107) as usize;
            let k = t as usize * out.width + left;
            assert_eq!(out.pixels[k - 1], 255);
            assert_eq!(out.pixels[k], if near { 0x00807f } else { 0x00ff00 });
            assert_eq!(out.pixels[k + w as usize], 255);
        }
        Ok(())
    }
}
