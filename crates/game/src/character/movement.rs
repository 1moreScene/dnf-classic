//! 原角色移动参数选择；速度属性、基础轴速度和方向分开，供全部职业复用。
use crate::command::CNCommandChecker;
use crate::numeric::truncate_i32;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[repr(i32)]
pub enum MovementDirection {
    Left = 0,
    Right = 1,
    Up = 2,
    Down = 3,
    Stopped = 4,
}
impl MovementDirection {
    /// 原 449870 对调水平或垂直方向，停止方向保持不变。
    pub fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
            Self::Stopped => Self::Stopped,
        }
    }
}

/// 原 4DB450：分别查最近仍按住的水平、垂直逻辑键，再应用混乱方向反转。
pub fn movement_directions(checker: &CNCommandChecker, confused: bool) -> [MovementDirection; 2] {
    let mut result = [
        checker.newest_held_key(&[2, 3]),
        checker.newest_held_key(&[0, 1]),
    ]
    .map(|key| match key {
        Some(2) => MovementDirection::Left,
        Some(3) => MovementDirection::Right,
        Some(0) => MovementDirection::Up,
        Some(1) => MovementDirection::Down,
        _ => MovementDirection::Stopped,
    });
    if confused {
        result = result.map(MovementDirection::opposite);
    }
    result
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct MovementAxisParameters {
    pub straight_speed: i32,
    pub diagonal_speed: i32,
    pub acceleration: i32,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct AxisMovement {
    pub velocity: f32,
    pub acceleration: i32,
}

/// 双圈摇杆只描述本地输入。原键盘方向、物理倍率和网络状态仍分别由各自入口处理。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickDirection {
    index: u8,
    pub running: bool,
}

impl StickDirection {
    /// 从屏幕正右开始顺时针分成 32 档，越过最后一档回到正右。
    pub fn new(index: u8, running: bool) -> Self {
        Self {
            index: index % 32,
            running,
        }
    }

    /// 用整数档位判定轴符号，避免正上、正下因浮点余弦残差误转身。
    pub fn directions(self) -> [MovementDirection; 2] {
        use MovementDirection::*;
        [
            match self.index {
                8 | 24 => Stopped,
                9..=23 => Left,
                _ => Right,
            },
            match self.index {
                0 | 16 => Stopped,
                1..=15 => Down,
                _ => Up,
            },
        ]
    }

    /// 按八方向划分扇区。32 档中每个纵轴两侧各含两档，恰在斜向分界时优先纵向。
    /// 上下由角色仲裁后的方向区分，不改变移动速度、朝向或指令历史。
    pub(super) fn in_vertical_sector(self) -> bool {
        (self.index % 16).abs_diff(8) <= 2
    }

    /// 以两轴直向速度和斜向速度为边界，求摇杆射线与最近一段的交点。
    /// 这是移动端插值，直接归一化乘 X 速度会使 Y 超速，分别缩放则会扭曲输入角度。
    pub(crate) fn velocity(self, straight: [f32; 2], diagonal: [f32; 2]) -> [f32; 2] {
        let [x, y] = straight;
        let [dx, dy] = diagonal;
        if self.index.is_multiple_of(8) {
            return straight;
        }
        let (s, c) = (f32::from(self.index) * std::f32::consts::FRAC_PI_8 * 0.5).sin_cos();
        let (u, v) = (c.abs(), s.abs());
        let limit = if v * dx.abs() <= u * dy.abs() {
            (x * dy).abs() / (u * dy.abs() + v * (x.abs() - dx.abs()))
        } else {
            (y * dx).abs() / (v * dx.abs() + u * (y.abs() - dy.abs()))
        };
        if !limit.is_finite() || limit <= 0. {
            return [0.; 2];
        }
        [(u * limit).copysign(x), (v * limit).copysign(y)]
    }
}
impl MovementAxisParameters {
    /// 原 4C8C80：斜向使用另一组基础速度；属性率等于 1000 时跳过乘法，保留原舍入顺序。
    pub fn resolve(
        self,
        direction: MovementDirection,
        diagonal: bool,
        movement_rate: i32,
    ) -> AxisMovement {
        let direction = match direction {
            MovementDirection::Left | MovementDirection::Up => -1.0_f32,
            MovementDirection::Right | MovementDirection::Down => 1.0,
            MovementDirection::Stopped => 0.0,
        };
        let scale = if movement_rate == 1000 {
            direction
        } else {
            (f64::from(movement_rate) * f64::from(direction) * f64::from(0.001_f32)) as f32
        };
        let speed = if diagonal {
            self.diagonal_speed
        } else {
            self.straight_speed
        };
        AxisMovement {
            velocity: (f64::from(speed) * f64::from(scale)) as f32,
            acceleration: truncate_i32(f64::from(self.acceleration) * f64::from(scale)),
        }
    }
}

/// 原 4CA1AF/4E9053：先应用附加效果的轴倍率，再截断基础速度；不把斜向改为归一化向量。
fn scaled_parameters(
    values: [[i32; 2]; 2],
    modifiers: [f32; 2],
) -> Result<[MovementAxisParameters; 2]> {
    ensure!(
        modifiers.into_iter().all(f32::is_finite),
        "non-finite axis movement modifier"
    );
    Ok(std::array::from_fn(|axis| MovementAxisParameters {
        straight_speed: truncate_i32(f64::from(values[axis][0]) * f64::from(modifiers[axis])),
        diagonal_speed: truncate_i32(f64::from(values[axis][1]) * f64::from(modifiers[axis])),
        acceleration: 0,
    }))
}

/// 原状态 0 的基础轴参数，常量位值来自 D26320..D2632C。
pub fn walking_parameters(modifiers: [f32; 2]) -> Result<[MovementAxisParameters; 2]> {
    scaled_parameters([[143, 119], [114, 95]], modifiers)
}

/// 原状态 11 的基础轴参数，X 与 Y 不使用相同的奔跑倍数，见 D292D4..D292DC。
pub fn running_parameters(modifiers: [f32; 2]) -> Result<[MovementAxisParameters; 2]> {
    scaled_parameters([[286, 238], [136, 114]], modifiers)
}

/// 原跳跃阶段 1 的 4CB2BE：保留起跳前步行/奔跑基础，Y 的两个整数先除二，再应用倍率。
pub fn jumping_parameters(
    from_running: bool,
    modifiers: [f32; 2],
) -> Result<[MovementAxisParameters; 2]> {
    let mut basis = if from_running {
        [[286, 238], [136, 114]]
    } else {
        [[143, 119], [114, 95]]
    };
    basis[1] = basis[1].map(|value| value / 2);
    scaled_parameters(basis, modifiers)
}
