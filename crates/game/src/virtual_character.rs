//! CNRDVirtualCharacter 的公共城镇移动记录；与 IRDCharacter 的副本动作、重力和攻击分开。
use crate::{
    character::movement::{
        MovementDirection, StickDirection, movement_directions, running_parameters,
        walking_parameters,
    },
    command::CNCommandChecker,
    numeric::truncate_i32,
    physics::{AxisMotionState, MotionAxis, round_coordinate},
    world::CNRDMap,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TownMotionState {
    pub facing: MovementDirection,
    pub moving: bool,
}

/// 原 4B1170：按有符号整除解码，原入口没有将字节限定为 1..9。
pub fn decode_direction(value: u8) -> [MovementDirection; 2] {
    let value = i32::from(value) - 1;
    [
        match value % 3 {
            0 => MovementDirection::Left,
            1 => MovementDirection::Stopped,
            _ => MovementDirection::Right,
        },
        match value / 3 {
            0 => MovementDirection::Down,
            1 => MovementDirection::Stopped,
            _ => MovementDirection::Up,
        },
    ]
}

/// 原 4B2110 的两轴方向编码；只有水平、垂直各自所属的方向可进入此接口。
pub fn encode_direction(directions: [MovementDirection; 2]) -> Result<u8> {
    let column = match directions[0] {
        MovementDirection::Left => 0,
        MovementDirection::Stopped => 1,
        MovementDirection::Right => 2,
        _ => anyhow::bail!("town horizontal direction is not horizontal"),
    };
    let row = match directions[1] {
        MovementDirection::Down => 0,
        MovementDirection::Stopped => 1,
        MovementDirection::Up => 2,
        _ => anyhow::bail!("town vertical direction is not vertical"),
    };
    Ok(row * 3 + column + 1)
}

/// 原 4B6FF0、4B1CC0 共用的城镇轴速度；常量来自 D2429C..D242A8，不套用副本步行速度。
pub fn town_velocity(directions: [MovementDirection; 2], multiplier: f32) -> Result<[f32; 2]> {
    Ok(town_speed_values(directions, multiplier)?.map(|value| value as f32))
}

/// 原收包外推先使用截断得到的整数速度；写回轴速度才转换为 f32，不能先转 f32 再转回整数。
fn town_speed_values(directions: [MovementDirection; 2], multiplier: f32) -> Result<[i32; 2]> {
    encode_direction(directions)?;
    ensure!(
        multiplier.is_finite(),
        "non-finite town movement multiplier"
    );
    let horizontal = if directions[1] == MovementDirection::Stopped {
        223
    } else {
        186
    };
    let vertical = if directions[0] == MovementDirection::Stopped {
        149
    } else {
        122
    };
    Ok(std::array::from_fn(|axis| {
        let value = truncate_i32(
            f64::from(if axis == 0 { horizontal } else { vertical }) * f64::from(multiplier),
        );
        match directions[axis] {
            MovementDirection::Left | MovementDirection::Up => value.wrapping_neg(),
            MovementDirection::Right | MovementDirection::Down => value,
            MovementDirection::Stopped => 0,
        }
    }))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CNRDVirtualCharacter {
    pub axes: [MotionAxis; 2],
    pub directions: [MovementDirection; 2],
    pub facing: MovementDirection,
    pub speed_multiplier: f32,
    /// 原 +264/+268 的目标与 +274/+278 的上一帧位置分别保存。
    pub target: [i32; 2],
    pub previous_position: [i32; 2],
    /// 1091F94 仅控制本机的输入分支，远端角色始终按收包目标移动。
    #[serde(skip)]
    following_local_target: bool,
    /// 城镇原位置包只容纳八个移动方向和一个倍率。此处只保留本机摇杆的外推参数。
    #[serde(skip)]
    stick_prediction: Option<([MovementDirection; 2], f32)>,
}
impl CNRDVirtualCharacter {
    /// 42973B..429793 的列表行只初始化坐标与朝向。521C80 忽略纵向值，保留构造时的朝右。
    pub fn from_area_user(position: [i32; 2], direction: u8) -> Result<Self> {
        let facing = match direction {
            6 | 9 | 3 | 8 | 2 => MovementDirection::Right,
            _ => MovementDirection::Left,
        };
        Self::entered(position, facing)
    }

    /// 429324..429344 单人入场先定位，再以速度字零走原位置接收入口。
    pub fn from_user_area(position: [i32; 2], direction: u8) -> Result<Self> {
        let mut player = Self::entered(position, MovementDirection::Right)?;
        player.receive_position(position, direction, 0)?;
        Ok(player)
    }

    /// 4B6FF0 的远端分支按旧速度积分、更新朝向和动作，再经虚表 +1F0 追赶目标。
    pub fn advance_remote(&mut self, elapsed_ms: i32, map: &CNRDMap) -> Result<TownMotionState> {
        self.advance_physics(elapsed_ms, Some(map))?;
        let motion = self.motion_state();
        self.update_target()?;
        self.finish_tick();
        Ok(motion)
    }

    /// 建立已入图且目标等于当前位置的移动记录，朝向由真实入场对象提供，不在此猜测职业朝向。
    pub fn entered(position: [i32; 2], facing: MovementDirection) -> Result<Self> {
        ensure!(
            matches!(facing, MovementDirection::Left | MovementDirection::Right),
            "invalid town facing"
        );
        Ok(Self {
            axes: position.map(|position| MotionAxis {
                position: position as f32,
                velocity: 0.0,
                acceleration: 0,
                acceleration_remaining_ms: -1,
            }),
            directions: [MovementDirection::Stopped; 2],
            facing,
            speed_multiplier: 1.0,
            target: position,
            previous_position: position,
            following_local_target: false,
            stick_prediction: None,
        })
    }
    /// 原 CNRDObject +94 → 521AE0 → 449F70，对外读取经过原坐标舍入的整数位置。
    pub fn position(&self) -> [i32; 2] {
        self.axes.map(|axis| round_coordinate(axis.position))
    }
    /// 原 4B6FF0 在更新本帧输入之前使用既有方向设置朝向和静止/移动动作。
    pub fn motion_state(&mut self) -> TownMotionState {
        if self.directions[0] != MovementDirection::Stopped {
            self.facing = self.directions[0];
        }
        TownMotionState {
            facing: self.facing,
            moving: self.directions != [MovementDirection::Stopped; 2],
        }
    }
    /// 953EF9..953F0A 先写入本人目标，再启用后续帧的追赶分支。
    pub fn move_to(&mut self, target: [i32; 2]) -> Result<()> {
        self.set_target(target)?;
        self.following_local_target = true;
        Ok(())
    }
    /// 4B761E 只清除本地追赶标志，下一次方向输入仍按原帧序决定速度。
    pub fn cancel_move_to(&mut self) {
        self.following_local_target = false;
    }
    /// 4B7567、4B760F：无方向键时继续追赶，任一有效方向立即取消鼠标目标。
    pub fn update_local_input(&mut self, checker: &CNCommandChecker) -> Result<()> {
        let directions = movement_directions(checker, false);
        if self.following_local_target && directions == [MovementDirection::Stopped; 2] {
            return self.update_target();
        }
        self.cancel_move_to();
        self.directions = directions;
        self.update_velocity()
    }

    /// 城镇只有一套移动速度。外圈沿用其上限，内圈按原步行和奔跑两套轴参数的比例收缩。
    pub fn update_stick(&mut self, stick: StickDirection) -> Result<()> {
        use MovementDirection::Stopped;
        let [x, y] = stick.directions();
        let candidates = [[x, Stopped], [Stopped, y], [x, y]];
        let mut straight = [
            town_velocity(candidates[0], self.speed_multiplier)?[0],
            town_velocity(candidates[1], self.speed_multiplier)?[1],
        ];
        let mut diagonal = town_velocity(candidates[2], self.speed_multiplier)?;
        if !stick.running {
            let walk = walking_parameters([1.; 2])?;
            let run = running_parameters([1.; 2])?;
            for axis in 0..2 {
                straight[axis] *=
                    walk[axis].straight_speed as f32 / run[axis].straight_speed as f32;
                diagonal[axis] *=
                    walk[axis].diagonal_speed as f32 / run[axis].diagonal_speed as f32;
            }
        }
        let velocity = stick.velocity(straight, diagonal);
        self.cancel_move_to();
        self.directions = [x, y];
        for (axis, speed) in self.axes.iter_mut().zip(velocity) {
            axis.velocity = speed;
        }

        // 对同象限的两条轴线和斜线做投影，选原包接收端外推误差最小的方向。
        // 单纯发符号会让接近水平的档位在远端按斜线连续外推 500 ms。
        let mut best = f32::INFINITY;
        for dirs in candidates {
            if dirs == [Stopped; 2] {
                continue;
            }
            let [a, b] = town_velocity(dirs, 1.)?;
            let scale = (velocity[0] * a + velocity[1] * b) / (a * a + b * b);
            let error = (velocity[0] - scale * a).powi(2) + (velocity[1] - scale * b).powi(2);
            if error < best {
                best = error;
                self.stick_prediction = Some((dirs, scale));
            }
        }
        Ok(())
    }

    /// 只有摇杆移动需要投影；暂停、键盘和点击移动原样使用既有方向。
    pub fn network_directions(&self) -> [MovementDirection; 2] {
        self.prediction().0
    }

    /// 暂停清除了当前方向时，上一帧的外推参数失效。
    fn prediction(&self) -> ([MovementDirection; 2], f32) {
        self.stick_prediction
            .filter(|_| self.directions != [MovementDirection::Stopped; 2])
            .unwrap_or((self.directions, self.speed_multiplier))
    }
    /// 原 4B6FF0/4B1CC0 的整数截断完成后写入浮点速度；不改变正在进行的轴积分。
    fn update_velocity(&mut self) -> Result<()> {
        self.stick_prediction = None;
        let velocity = town_velocity(self.directions, self.speed_multiplier)?;
        for (axis, velocity) in self.axes.iter_mut().zip(velocity) {
            axis.velocity = velocity;
        }
        Ok(())
    }
    /// 复用逐轴物理积分；原 4B3B20 的城镇通行只查 MAP 虚拟区域，不回退到副本格子。
    pub fn advance_physics(
        &mut self,
        elapsed_ms: i32,
        map: Option<&CNRDMap>,
    ) -> Result<[AxisMotionState; 2]> {
        let mut states = [AxisMotionState::Stopped; 2];
        for (axis, state) in states.iter_mut().enumerate() {
            let other = round_coordinate(self.axes[1 - axis].position);
            let mut allowed = |candidate| {
                let [x, y] = if axis == 0 {
                    [candidate, other]
                } else {
                    [other, candidate]
                };
                map.is_none_or(|map| map.in_virtual_movable_area(x, y))
            };
            *state = self.axes[axis].advance(elapsed_ms, Some(&mut allowed))?;
        }
        Ok(states)
    }
    /// 原 4B1F70：非零速度字先按 i16 百分比更新倍率，按整数速度外推 500ms，再设目标。
    pub fn receive_position(
        &mut self,
        position: [i32; 2],
        direction: u8,
        speed: u16,
    ) -> Result<()> {
        if speed != 0 {
            self.speed_multiplier = (f64::from(speed as i16) * f64::from(0.01_f32)) as f32;
        }
        let directions = decode_direction(direction);
        let velocity = town_speed_values(directions, self.speed_multiplier)?;
        let mut target = std::array::from_fn(|axis| {
            let displacement = velocity[axis].wrapping_mul(500) / 1000;
            position[axis].wrapping_add(displacement)
        });
        if directions == [MovementDirection::Stopped; 2] {
            let current = self.position();
            for (target, current) in target.iter_mut().zip(current) {
                if crate::global::math::Abs(target.wrapping_sub(current)) < 50 {
                    *target = current;
                }
            }
        }
        self.set_target(target)
    }
    /// 4B1200：本机点击和远端预测共用目标写入及首次追赶，点击坐标无需网络外推。
    fn set_target(&mut self, target: [i32; 2]) -> Result<()> {
        self.target = target;
        self.update_target()
    }
    /// 原 4B1CC0：越过目标时立即校正坐标并停止该轴；其它情况逐轴朝向目标。
    pub fn update_target(&mut self) -> Result<()> {
        for axis in 0..2 {
            let current = self.position()[axis];
            let previous = self.previous_position[axis];
            let target = self.target[axis];
            let positive = if axis == 0 {
                MovementDirection::Right
            } else {
                MovementDirection::Down
            };
            let negative = if axis == 0 {
                MovementDirection::Left
            } else {
                MovementDirection::Up
            };
            let crossed =
                (previous < target && current > target && self.directions[axis] == positive)
                    || (previous > target && current < target && self.directions[axis] == negative);
            self.directions[axis] = if crossed {
                // 原 4A5D00 同时写回三轴；另一水平轴通过整数位置 getter 取值，也会在这里舍入。
                let other = 1 - axis;
                self.axes[other].position = self.position()[other] as f32;
                self.axes[axis].position = target as f32;
                MovementDirection::Stopped
            } else if current < target {
                positive
            } else if current > target {
                negative
            } else {
                MovementDirection::Stopped
            };
        }
        self.update_velocity()
    }
    /// 原 4B6FF0 结束时保存位置；收包设目标不会提前覆盖这一上一帧快照。
    pub fn finish_tick(&mut self) {
        self.previous_position = self.position();
    }
    /// 原 4B2110 发送倍率乘一百后截断的低十六位，不能采用饱和浮点转换。
    pub fn network_speed(&self) -> u16 {
        truncate_i32(f64::from(self.prediction().1) * 100.0) as u16
    }
}
