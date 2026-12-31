//! 6AFE20 到 6B036A 的式神。51F090 按地图深度排序，动画只负责绘制，攻击框留给 24034。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd, SetfRotateAngle};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::random::interpolate_curve;

const PATHS: [&str; 10] = [
    "passiveobject/character/priest/animation/shikigami/birdappear.ani",
    "passiveobject/character/priest/animation/shikigami/birdappearw.ani",
    "passiveobject/character/priest/animation/shikigami/birdappearb1.ani",
    "passiveobject/character/priest/animation/shikigami/birdappearb2.ani",
    "passiveobject/character/priest/animation/shikigami/birdw.ani",
    "passiveobject/character/priest/animation/shikigami/birdb1.ani",
    "passiveobject/character/priest/animation/shikigami/birdb2.ani",
    "passiveobject/character/priest/animation/shikigami/birddisappearw.ani",
    "passiveobject/character/priest/animation/shikigami/birddisappearb1.ani",
    "passiveobject/character/priest/animation/shikigami/birddisappearb2.ani",
];

/// 6B1B80 每种式神的头尾附层不同。模板只有一份，飞行时动态登记图形。
pub(super) fn load(a: &Archive) -> Result<Vec<EffectClip>> {
    PATHS.iter().map(|path| EffectClip::load(a, path)).collect()
}

struct Flight {
    start: [i32; 3],
    end: [i32; 3],
    takeoff: Option<i32>,
    duration: i32,
    black: bool,
    angle: f32,
    exit_angle: f32,
    ended: bool,
}

pub(super) struct Flock {
    rate: i32,
    next: IntervalTimer,
    flights: Vec<Flight>,
}

impl Flock {
    /// 6B1163 立即发射，检查时刻作为下次起点，低帧率不补发整批。
    pub(super) fn new() -> Self {
        Self {
            rate: 0,
            next: IntervalTimer::new(50, -1, true, true),
            flights: Vec::new(),
        }
    }

    /// 6AF468 对 1A 的重复速率仅重配发射间隔。已有飞行实例保持原速度。
    pub(super) fn configure(&mut self, rate: i32) {
        self.rate = rate;
        self.next
            .setParameter(GetUniformVelocity(50., 25., rate, 100), -1, true, true);
    }

    /// 6AFCA0 回调的地图节点无需碰撞，直接使用独立动画的 Y 排序和三轴投影。
    pub(super) fn advance(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        active: bool,
        direction: u8,
        now: i32,
    ) -> Result<()> {
        let mut i = 0;
        while i < self.flights.len() {
            let fx = &mut o.scene_effects[i];
            if self.flights[i].advance(fx, &res.bird, now)? {
                o.scene_effects.swap_remove(i);
                self.flights.swap_remove(i);
            } else {
                i += 1;
            }
        }
        if active && self.next.isOnEvent(now) {
            let (bird, fx) = Flight::spawn(o, &res.bird, direction, self.rate, now)?;
            self.flights.push(bird);
            o.scene_effects.push(fx);
        }
        Ok(())
    }
}

/// 在同一世界动画节点上装入每个变种的动画，不生成第二个碰撞源。
fn attach(
    fx: &mut WorldAnimation,
    clips: &[EffectClip],
    index: usize,
    now: i32,
    angle: f32,
    layer: i32,
) -> Result<()> {
    let mut clock = clips[index].start(now)?;
    SetfRotateAngle(&mut clock, angle);
    fx.attached.push(AttachedAnimation {
        offset: [0; 2],
        scale: 1.,
        ground: false,
        path: clips[index].path.into(),
        clock,
        layer,
    });
    Ok(())
}

impl Flight {
    /// 6AFF12 到 6B013B 以同一次偏移调整 X、Y，纵向摇杆只改变终点。随机数不用于命中。
    fn spawn(
        o: &mut PassiveObject,
        clips: &[EffectClip],
        direction: u8,
        rate: i32,
        now: i32,
    ) -> Result<(Self, WorldAnimation)> {
        let [x, y, _] = o.position();
        let right = o.motion.right;
        let sign = if right { 1 } else { -1 };
        let mut random = || {
            crate::random::next_time_random(
                None,
                &mut o.random,
                &mut crate::character::damage::system_milliseconds,
            )
        };
        let black = random() % 2 == 0;
        let mut range = |a, b| interpolate_range(a, b, (random() % 100) as i32, 99);
        let exit_angle = range(-f32::from_bits(0x3eb2b8c2), f32::from_bits(0x3eb2b8c2)) as f32;
        let offset = truncate_i32(range(-30., 30.));
        let origin = [
            x - sign * (350 + offset),
            y + offset,
            truncate_i32(range(140., 260.)),
        ];
        let start = [origin[0] + sign * 30, origin[1], origin[2]];
        let distance = truncate_i32(range(270., 470.));
        let dy = match direction {
            2 => -50,
            3 => 50,
            _ => 0,
        };
        let dz = truncate_i32(range(-120., -80.));
        let end = [origin[0] + sign * distance, origin[1] + dy, origin[2] + dz];
        let duration =
            truncate_i32(f64::from(GetUniformVelocity(600., 400., rate, 100)) * range(0.8, 1.2));
        let angle = crate::global::math::Atan2(f64::from(dz - dy), f64::from(distance)) as f32;
        let mut fx = clips[0].CreateDrawOnlyObject(now, origin, right)?;
        if black {
            attach(&mut fx, clips, 2, now, 0., 1)?;
            attach(&mut fx, clips, 3, now, 0., 2)?;
        } else {
            attach(&mut fx, clips, 1, now, 0., 1)?;
        }
        Ok((
            Self {
                start,
                end,
                takeoff: None,
                duration,
                black,
                angle,
                exit_angle,
                ended: false,
            },
            fx,
        ))
    }

    /// 6B01E3 到 6B0329 按出现动画第 2 帧起飞，XY 使用 BC7400、Z 使用 BC7430。
    fn advance(&mut self, fx: &mut WorldAnimation, clips: &[EffectClip], now: i32) -> Result<bool> {
        fx.advance(now)?;
        if self.ended {
            return Ok(IsEnd(&fx.animation));
        }
        if self.takeoff.is_none() {
            if !IsEnd(&fx.animation) && GetAnimationFrameIndex(&fx.animation) < Some(2) {
                return Ok(false);
            }
            self.takeoff = Some(now);
            let i = if self.black { 5 } else { 4 };
            *fx = clips[i].CreateDrawOnlyObject(now, self.start, fx.right)?;
            SetfRotateAngle(&mut fx.animation, self.angle);
            if self.black {
                attach(fx, clips, 6, now, self.angle, 1)?;
            }
        }
        let t = now.wrapping_sub(self.takeoff.unwrap());
        fx.position = std::array::from_fn(|i| {
            let a = self.start[i] as f32;
            let b = self.end[i] as f32;
            truncate_i32(if i == 2 {
                interpolate_curve(a, b, t, self.duration, true)
            } else {
                interpolate_range(a, b, t, self.duration)
            })
        });
        if t >= self.duration {
            self.ended = true;
            let i = if self.black { 8 } else { 7 };
            *fx = clips[i].CreateDrawOnlyObject(now, self.end, fx.right)?;
            SetfRotateAngle(&mut fx.animation, self.exit_angle);
            if self.black {
                attach(fx, clips, 9, now, self.exit_angle, 1)?;
            }
        }
        Ok(false)
    }
}
