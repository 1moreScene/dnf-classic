//! 4AD8BF 安装追踪参数，522C60 锁定一次对象，522D60 在三轴积分后更新速度。
use crate::global::animation::SetfRotateAngle;
use super::*;
use crate::action::Subject;
use crate::numeric::truncate_i32;
use dnf_pvf::passive_object::Homing;

pub(super) struct Tracking {
    /// 520B50 保留浮点坐标，523205 只在写入 PTL 原点时截断。
    origin: [f32; 2],
    target: Option<Key>,
    point: [i32; 3],
    next_check: i32,
    angle: f32,
    speed: f32,
}

impl Subject<'_> {
    /// 4AAF80 按来源种类选择目标。普通敌人按场景顺序取首个，角色席位失效时从零查找。
    fn homing_target(&self, h: &Homing) -> Option<Key> {
        let parent = self.master.and_then(|key| self.find(key));
        match h.follow.as_str() {
            "[ME]" => Some(parent.unwrap_or(&self.me).key),
            "[ENEMY]" | "" => match parent {
                Some(p) if matches!(p.kind, Kind::Monster(_) | Kind::Apc) => p
                    .ai_target
                    .filter(|&key| self.find(key).is_some_and(|o| o.alive)),
                _ => self.enemies().next().map(|o| o.key),
            },
            "[MONSTER]" => self
                .objects
                .iter()
                .find(|o| {
                    o.alive && matches!(o.kind, Kind::Monster(n) if Some(n as i32) == h.index)
                })
                .map(|o| o.key),
            "[CHARACTER]" => {
                let mut seats = self.objects.iter().filter_map(|o| match o.kind {
                    Kind::Character(seat) if seat < 4 => Some((seat, o)),
                    _ => None,
                });
                if seats.clone().count() == 1 {
                    let (_, single) = seats.next()?;
                    return single.alive.then_some(single.key);
                }
                seats
                    .filter(|(_, o)| o.alive)
                    .min_by_key(|(seat, _)| (Some(i32::from(*seat)) != h.index, *seat))
                    .map(|(_, o)| o.key)
            }
            _ => None,
        }
    }
}

/// 4085D0 → 4A60D0 以整数场景坐标反算平面角度，先截断有符号角度再取模。
pub(super) fn direction(from: [i32; 3], to: [i32; 3]) -> i32 {
    planar_direction(from, to, false)
}

/// 4085D0 → 4A60D0 末参数为真时保留平面纵距，为假时按投影纵深还原。
pub(super) fn planar_direction(from:[i32;3],to:[i32;3],flat:bool)->i32 {
    let dx = f64::from(to[0].wrapping_sub(from[0]));
    let dy = f64::from(to[1].wrapping_sub(from[1]));
    let dy = if flat {dy} else {dy * 100. / 29.};
    (crate::global::math::ToDegree(crate::global::math::Atan2(dy, dx)) as i32).rem_euclid(360)
}

impl Tracking {
    /// 520B50 的物理起点保留小数。后续转角和定时速度更新各自维护选定的目标。
    fn new(motion: &ParticleMotion, target: Option<Key>, speed: f32) -> Self {
        Self {
            origin: [motion.position[0], motion.position[1]],
            target,
            point: [0; 3],
            next_check: 0,
            angle: 0.,
            speed,
        }
    }

    /// 52305B..523171 恰好半圈时取正向。偏差达到阈值时保持原整数角度。
    fn turn(&self, wanted: i32, limit: f32, tolerance: f32, delta: i32) -> f32 {
        let current = truncate_i32(f64::from(self.angle)).rem_euclid(360);
        let mut difference = (wanted - current).rem_euclid(360);
        if difference == 0 {
            return wanted as f32;
        }
        if difference > 180 {
            difference -= 360;
        }
        let distance = difference.abs() as f32;
        if distance >= tolerance {
            return current as f32;
        }
        let step = (f64::from(limit) * f64::from(delta) * f64::from(0.001_f32)) as f32;
        if distance < step {
            return wanted as f32;
        }
        let angle = self.angle + difference.signum() as f32 * step;
        if angle > 360. {
            angle - 360.
        } else if angle < 0. {
            angle + 360.
        } else {
            angle
        }
    }

    /// 5227B0 先按整数度的正余弦设置两轴，再为下次调用累计速度。Z 轴由原运动器保持。
    fn set_angle(
        &mut self,
        h: &Homing,
        angle: f32,
        delta: i32,
        motion: &mut ParticleMotion,
    ) -> Option<f32> {
        self.angle = angle;
        let degrees = truncate_i32(f64::from(angle));
        let (sin, cos) = crate::global::math::ToRadian(f64::from(degrees.rem_euclid(360))).sin_cos();
        motion.velocity[0] = self.speed * cos as f32;
        motion.velocity[1] =
            (f64::from(self.speed) * f64::from(sin as f32) * 29. * f64::from(0.01_f32)) as f32;
        self.speed = ((f64::from(self.speed)
            + f64::from(delta)
                * f64::from(truncate_i32(f64::from(h.velocity[1])))
                * f64::from(0.001_f32)) as f32)
            .max(0.);
        // D2BD70 的双精度常量是 3.14。
        h.sync_rotation.then(|| {
            let a = degrees.wrapping_add(180) % 360;
            (f64::from(a) * f64::from(1.0_f32 / 180.) * (314. / 100.)) as f32
        })
    }
}

impl PassiveObject {
    /// 520B50 只积分独立运动轴，523217 按截断后的物理原点叠加 PTL，不改写发射参数。
    pub(super) fn step_particle_axis(
        &mut self, now: i32, delta: i32, index: usize, y_offset: f32,
    ) -> Result<crate::particle::ParticleStep> {
        let mut origin = self.motion.spawn.position;
        let axis = self.particle_axis.get_or_insert_with(|| Box::new(crate::physics::MotionAxis {
            position: origin[index], velocity: 0., acceleration: 0, acceleration_remaining_ms: -1,
        }));
        axis.advance(delta, None)?;
        origin[index] = truncate_i32(f64::from(axis.position)) as f32;
        origin[1] += y_offset;
        let doc = self.particle.as_ref().context("missing particle motion")?;
        let step = self.motion.step_from(doc, now, origin)?;
        self.motion.velocity[index] = axis.velocity;
        Ok(step)
    }

    /// 60596B 保存创建参数。6C0BA0 先推进物理和 PTL，6C0AB0 每隔至少 100ms
    /// 按显示坐标的纵向差更新物理速度。副本用创建包中的 Y 预测，不重新选敌。
    pub(super) fn advance_guided_particle(
        &mut self, now: i32, delta: i32,
    ) -> Result<crate::particle::ParticleStep> {
        let step = self.step_particle_axis(now, delta, 1, 0.)?;
        let axis = self.particle_axis.as_mut().unwrap();
        if now.wrapping_sub(self.last_class_reset) >= 100 {
            self.last_class_reset = now;
            let dy = self.level - crate::physics::round_coordinate(self.motion.position[1]);
            // BC7400 的带符号线性插值。与 522130 共用速度的相对误差判定。
            let speed = dy.clamp(-100, 100) as f32 * 150. / 100.;
            if crate::physics::control::velocity_changed(axis.velocity, speed) {
                axis.velocity = speed;
            }
        }
        self.motion.velocity[1] = axis.velocity;
        Ok(step)
    }

    /// 944F9E..944FDA 在接收端安装位置、方向后也执行同一套初始化，不自行发送目标消息。
    pub(super) fn start_homing(&mut self) {
        let Some(h) = self
            .definition
            .document
            .homing
            .as_ref()
            .filter(|h| h.enabled)
        else {
            return;
        };
        let me = self.candidate();
        let subject = Subject {
            frame: -1,
            me,
            objects: &self.scene,
            master: self.master,
            hit: None,
            attacker: None,
            removed: None,
        };
        let mut tracking = Tracking::new(&self.motion, subject.homing_target(h),
            truncate_i32(f64::from(h.velocity[0])) as f32);
        let initial =
            h.initial_rotation.unwrap_or_default() + if self.motion.right { 0. } else { 180. };
        let rotation = tracking.set_angle(h, initial, 0, &mut self.motion);
        self.tracking = Some(Box::new(tracking));
        self.rotate_motion(rotation);
    }

    /// 6C7670 先安装直接创建者，再从该怪物的 +5D8 锁定当前目标。15h 两端使用同一入口。
    pub(crate) fn set_throw_creator(&mut self, owner: Identity, target: Option<Key>) {
        self.set_monster_creator(owner);
        if let factory::Class::CNDarkElfSpiritHunterArrow { steering_interval, speed, .. } = self.definition.class {
            let mut tracking = Tracking::new(&self.motion, target, speed as f32);
            tracking.next_check = steering_interval;
            self.tracking = Some(Box::new(tracking));
        }
    }

    /// 6C77B3…6C783C 从本次运动后的坐标求纵深修正距离，直接写两轴供下一帧积分。
    fn steer_spirit_arrow(&mut self, age: i32, speed: i32, interval: i32) {
        let point = self.position();
        let Some(track) = &mut self.tracking else { return };
        let Some(key) = track.target else { return };
        let Some(target) = self.scene.iter().find(|c| c.key == key && c.alive) else {
            // 6C7740 在锁定对象移除时清指针，不重新选敌或清掉上一帧速度。
            track.target = None;
            return;
        };
        if age <= track.next_check { return; }
        track.next_check = age.wrapping_add(interval);
        let distance = crate::global::motion::GetDistanceObject(point, target.position, false);
        for axis in 0..2 {
            let difference = point[axis].wrapping_sub(target.position[axis]);
            let velocity = if distance == 0 { speed } else { difference.wrapping_mul(speed) / distance };
            self.motion.velocity[axis] = -(velocity as f32);
        }
    }

    /// 522DFA 和 523217 使 PTL 局部位移相对于追踪运动的原点；失去目标后仍沿末速度前进。
    pub(super) fn advance_homing_particle(
        &mut self,
        now: i32,
        age: i32,
        delta: i32,
    ) -> Result<crate::particle::ParticleStep> {
        let mut origin = self.motion.spawn.position;
        let track = self.tracking.as_mut().context("missing homing controller")?;
        for (i, value) in track.origin.iter_mut().enumerate() {
            let mut axis = crate::physics::MotionAxis {
                position: *value,
                velocity: self.motion.velocity[i],
                acceleration: 0,
                acceleration_remaining_ms: -1,
            };
            axis.advance(delta, None)?;
            *value = axis.position;
            origin[i] = truncate_i32(f64::from(*value)) as f32;
        }
        // 522E19 的转角使用前一次 PTL 输出的显示坐标。平面速度留给下一次 520B50。
        self.advance_homing(age, delta);
        let velocity = self.motion.velocity;
        let doc = self.particle.as_ref().context("missing homing particle")?;
        let step = self.motion.step_from(doc, now, origin)?;
        self.motion.velocity[..2].copy_from_slice(&velocity[..2]);
        // 6C778E 先走公共更新，6C77A9 才检查改向时钟。普通追踪仍使用上一次显示坐标。
        if let factory::Class::CNDarkElfSpiritHunterArrow { steering_interval, speed, .. } = self.definition.class {
            self.steer_spirit_arrow(age, speed, steering_interval);
        }
        Ok(step)
    }

    /// AD7AA0 同时写入主体和已挂接的动画，不修改共享的 ANI 帧。
    pub(super) fn rotate_motion(&mut self, rotation: Option<f32>) {
        if let Some(value) = rotation {
            if let Some(clock) = &mut self.animation {
                SetfRotateAngle(clock, value);
            }
            for sub in &mut self.attached {
                SetfRotateAngle(&mut sub.clock, value);
            }
        }
    }

    /// 522E19..523178 只更新已锁定的目标。4ADDB8 在目标移除时清空引用，保留最后速度。
    pub(super) fn advance_homing(&mut self, age: i32, delta: i32) {
        if !self.homing {
            return;
        }
        let position = self.position();
        let (Some(track), Some(h)) = (&mut self.tracking, &self.definition.document.homing) else {
            return;
        };
        let Some(key) = track.target else { return };
        let target = if key == Key::Passive(self.owner, self.id) {
            position
        } else if let Some(obj) = self.scene.iter().find(|o| o.key == key) {
            obj.position
        } else {
            track.target = None;
            return;
        };
        if h.time.is_some_and(|t| t > 0 && age > t) {
            self.homing = false;
        }
        let limit = h.max_rotation.unwrap_or_default();
        if age > track.next_check {
            track.next_check = age.wrapping_add(h.check_gap.unwrap_or(500));
            track.point = target;
            if !h.sync_rotation {
                self.motion.right = target[0] > position[0];
            }
        } else if limit == 0. {
            return;
        }
        let wanted = direction(position, track.point);
        let angle = if limit == 0. {
            wanted as f32
        } else {
            track.turn(wanted, limit, h.diff_rotation.unwrap_or(180.), delta)
        };
        let rotation = track.set_angle(h, angle, delta, &mut self.motion);
        self.rotate_motion(rotation);
    }
}

#[cfg(test)]
#[path = "spirit_arrow_test.rs"]
mod spirit_arrow_test;
