//! 被动对象与本地角色相遇时的透明度。使用主体当前帧，不读取攻击框或通行宽度。
use crate::numeric::truncate_i32;
use serde::Serialize;

/// 4AC6E0 先安装脚本声明。610710 在特定构造返回后写 +7E5，6106B0 创建的通道也置位。
/// 分派范围由 tests/reference_meet_player.py 执行原 16 位编号分支复核。
pub fn transparent_on_meet_player(index: u32, declared: Option<bool>) -> bool {
    declared == Some(true)
        || matches!(index,
        221 | 223..=231 | 235 | 238..=239 | 271..=276 | 281..=286 | 291..=296
        | 300..=316 | 338..=339 | 361..=500 | 601..=632 | 640..=654 | 660 | 671..=680
        | 735..=748 | 770..=781 | 800..=813 | 820..=823 | 826..=828 | 835..=836
        | 840..=843 | 845..=848 | 850..=856 | 860..=864 | 867..=869 | 879..=880
        | 884..=888 | 901..=922 | 950..=961 | 1000 | 1021 | 1035 | 1054
        | 5104..=5107 | 5500..=5549 | 30504)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameBounds {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

impl FrameBounds {
    /// AD61F0 返回锚点至各裁剪边的有符号距离。翻转轴的两侧都取较大值。
    pub fn new(
        offset: [i32; 2],
        trim: [i32; 2],
        size: [i32; 2],
        scale: [f32; 2],
        flip: i16,
    ) -> Self {
        let axis = |i: usize| {
            let origin = trim[i].wrapping_add(offset[i]);
            let mut edges = [origin.wrapping_neg(), origin.wrapping_add(size[i])];
            let factor = f64::from(scale[i]);
            if (factor - 1.).abs() > factor.abs() * f64::from(f32::EPSILON) {
                edges = edges.map(|v| truncate_i32(f64::from(v) * factor));
            }
            if flip & (1 << i) != 0 {
                edges = [edges[0].max(edges[1]); 2];
            }
            edges
        };
        let [left, right] = axis(0);
        let [top, bottom] = axis(1);
        Self {
            left,
            right,
            top,
            bottom,
        }
    }

    /// 4F8790 使用物件左右和上边各内收 15，角色下沿为 Y + Z + bottom，严格比较边界。
    pub fn meets(self, [x, y, _]: [i32; 3], player: Self, [px, py, pz]: [i32; 3]) -> bool {
        let left = x.wrapping_sub(self.left).wrapping_add(15);
        let right = x.wrapping_add(self.right).wrapping_sub(15);
        let top = y.wrapping_sub(self.top).wrapping_add(15);
        let bottom = y.wrapping_add(self.bottom);
        let foot = py.wrapping_add(pz).wrapping_add(player.bottom);
        let a = px.wrapping_sub(player.left);
        let b = px.wrapping_add(player.right);
        top < foot
            && foot < bottom
            && ((left < b && b < right) || (left < a && a < right) || (a < left && right < b))
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
enum Phase {
    FadingOut,
    FadingIn,
    Transparent,
    Opaque,
}

#[derive(Clone, Debug, Serialize)]
pub struct Transparency {
    phase: Phase,
    since: u32,
    pub alpha: u8,
}

impl Default for Transparency {
    /// 4AC1AF…4AC1C6 每个实例以状态 3、时钟 0 和完全不透明开始。
    fn default() -> Self {
        Self {
            phase: Phase::Opaque,
            since: 0,
            alpha: 255,
        }
    }
}

impl Transparency {
    /// 4AB8D9…4AB91B 只有稳定状态允许开始下一段过渡，中途反向不打断当前段。
    pub fn observe(&mut self, now: u32, overlap: bool) {
        self.phase = match (self.phase, overlap) {
            (Phase::Opaque, true) => Phase::FadingOut,
            (Phase::Transparent, false) => Phase::FadingIn,
            _ => return,
        };
        self.since = now;
    }

    /// 4AB94B…4ABA00 每帧以全场当前相交数量计算目标，状态改变由截断后的 alpha 决定。
    pub fn advance(&mut self, now: u32, count: u32) -> u8 {
        let dim = 100u32.saturating_sub(count.saturating_mul(15)).max(5);
        let (start, end, next) = match self.phase {
            Phase::FadingOut => (255, dim, Phase::Transparent),
            Phase::FadingIn => (dim, 255, Phase::Opaque),
            _ => return self.alpha,
        };
        let ms = (now.wrapping_sub(self.since) as i32).clamp(0, 200) as u32;
        self.alpha = ((start * (200 - ms) + end * ms) / 200) as u8;
        if u32::from(self.alpha) == end {
            self.phase = next;
        }
        self.alpha
    }
}
