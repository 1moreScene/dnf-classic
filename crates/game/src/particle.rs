//! 粒子生成时钟、坐标、三轴运动和着地。随机源由场景传入。
use anyhow::{Context, Result, ensure};
use dnf_pvf::particle::ParticleDocument;

#[derive(Clone, Copy, Debug)]
pub struct Spawn {
    pub object: usize,
    pub at: i32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub rate: f32,
}
pub struct Emitter {
    pub origin_ms: i32,
    created: usize,
}
impl Emitter {
    /// 每个发射器独立计数，重建不会重置其它实例。
    pub fn new(now: i32) -> Self {
        Self {
            origin_ms: now,
            created: 0,
        }
    }
    /// 只检查生成时限及数量，粒子自身寿命由运动实例独立检查。
    pub fn complete(&self, d: &ParticleDocument, now: i32) -> bool {
        (d.max_count > 0 && self.created >= d.max_count as usize)
            || (d.max_time > 0 && now.wrapping_sub(self.origin_ms) >= d.max_time)
    }
    /// 原样例中频率负一表示一次发射最大数量，正频率按每秒数量推进。
    pub fn advance(
        &mut self,
        doc: &ParticleDocument,
        now: i32,
        position: [f32; 3],
        right: bool,
        quality: usize,
        mut random: impl FnMut() -> f32,
    ) -> Result<Vec<Spawn>> {
        let elapsed = now.wrapping_sub(self.origin_ms);
        ensure!(
            elapsed >= 0 && !doc.objects.is_empty(),
            "invalid particle clock or object table"
        );
        let freq = doc
            .frequency
            .ok_or_else(|| anyhow::anyhow!("unspecified particle frequency"))?;
        let duration = if doc.max_time > 0 {
            elapsed.min(doc.max_time)
        } else {
            elapsed
        };
        let cap = usize::try_from(doc.max_count)?;
        let count = if freq == -1. {
            ensure!(cap != 0, "unbounded particle burst");
            cap
        } else {
            ensure!(freq > 0., "invalid particle frequency");
            let n = ((duration as f64 * freq as f64 / 1000.).floor() as usize)
                .checked_add(1)
                .context("particle count overflow")?;
            if cap == 0 { n } else { n.min(cap) }
        };
        ensure!(count >= self.created, "particle clock moved backwards");
        let mut result = Vec::new();
        result.try_reserve(count - self.created)?;
        ensure!(quality < 3, "invalid effect quality");
        let chance = doc.effect_rate.unwrap_or([100; 3])[quality];
        for i in self.created..count {
            if chance < 100 && random() * 100. >= chance as f32 {
                continue;
            }
            let object = if doc.order == "[in order]" || doc.objects.len() == 1 {
                i % doc.objects.len()
            } else {
                (random() * doc.objects.len() as f32) as usize % doc.objects.len()
            };
            let mut offset = std::array::from_fn(|k| {
                if doc.area[k] == 0 {
                    0.
                } else {
                    doc.area[k] as f32 * (random() - 0.5)
                }
            });
            offset = rotate(offset, doc.area_rotation.map(|v| v as f32));
            for (value, position) in offset.iter_mut().zip(doc.creation_pos) {
                *value += position as f32;
            }
            if !right {
                offset[0] = -offset[0];
            }
            let mut rotation = doc.rotation.map(|v| v as f32);
            match doc.range_type.as_str() {
                "[circle]" if doc.angle[0] != 0 => {
                    let rad = random() * std::f32::consts::TAU;
                    let distance = random().sqrt() * doc.angle[0] as f32 * 0.5;
                    rotation[0] += rad.cos() * distance;
                    rotation[1] += rad.sin() * distance;
                }
                "[rectangle]" => {
                    for (value, angle) in rotation.iter_mut().zip(doc.angle) {
                        *value += (random() - 0.5) * angle as f32;
                    }
                }
                _ => {}
            }
            let rate = if doc.random_range == 0 {
                1.
            } else {
                1. + (random() * 2. - 1.) * doc.random_range as f32 / 100.
            };
            let delay = if freq > 0. {
                (i as f64 * 1000. / freq as f64) as i32
            } else {
                0
            };
            result.push(Spawn {
                object,
                at: self.origin_ms.wrapping_add(delay),
                position: std::array::from_fn(|k| position[k] + offset[k]),
                rotation,
                rate,
            });
        }
        self.created = count;
        Ok(result)
    }
}
/// 水平、垂直和滚转角以度表示，先在局部坐标系旋转，最后应用朝向。
fn rotate([x, y, z]: [f32; 3], angles: [f32; 3]) -> [f32; 3] {
    let [(a, b), (c, d), (e, f)] = angles.map(|v| v.to_radians().sin_cos());
    let (y, z) = (y * f - z * e, z * f + y * e);
    let (x, z) = (x * d - z * c, z * d + x * c);
    [x * b - y * a, x * a + y * b, z]
}
#[derive(Clone, Debug)]
pub struct ParticleMotion {
    pub spawn: Spawn,
    pub right: bool,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub alpha: f32,
    last_ms: i32,
    landed: bool,
}
/// 区分粒子寿命到期与落地消失，后者才会进入对象的地面碰撞回调。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParticleStep {
    Moving,
    Expired,
    Landed,
}
impl ParticleMotion {
    /// 新粒子从自身发射时刻开始积分。
    pub fn new(spawn: Spawn, right: bool) -> Self {
        Self {
            spawn,
            right,
            position: spawn.position,
            velocity: [0.; 3],
            alpha: 1.,
            last_ms: spawn.at,
            landed: false,
        }
    }
    /// 落地当帧与后续帧使用相同的速度约束。
    fn constrain_landing(&mut self, kind: &str) {
        self.velocity[2] = 0.;
        if kind == "[stop]" {
            self.velocity = [0.; 3];
        }
    }
    /// 插值只作用于声明的轴参数，返回 false 表示已到达寿命或着地销毁条件。
    pub fn advance(&mut self, d: &ParticleDocument, now: i32) -> Result<bool> {
        Ok(self.step(d, now)? == ParticleStep::Moving)
    }
    /// 同一次积分返回终止原因，供被动对象和纯显示粒子共用。
    pub(crate) fn step(&mut self, d: &ParticleDocument, now: i32) -> Result<ParticleStep> {
        let age = now.wrapping_sub(self.spawn.at);
        let step = now.wrapping_sub(self.last_ms);
        ensure!(step >= 0 && age >= 0, "particle clock moved backwards");
        if d.life.is_some_and(|ms| ms > 0 && age >= ms) {
            return Ok(ParticleStep::Expired);
        }
        let t = if d.changing_term > 0 {
            age as f32 / d.changing_term as f32
        } else {
            0.
        };
        let f = match d.changing_type.as_str() {
            "[keep changing]" => t.fract(),
            "[ping pong]" => 1. - (t.rem_euclid(2.) - 1.).abs(),
            _ => t.min(1.),
        };
        let lerp = |[a, b]: [i32; 2]| a as f32 + (b as f32 - a as f32) * f;
        let mut linear = [0.; 3];
        for (k, axis) in d.axes.iter().enumerate() {
            let amplitude = lerp(axis.first) * self.spawn.rate;
            linear[k] = match axis.kind.as_str() {
                "" | "[stop]" => 0.,
                "[straight line]" => amplitude,
                "[sin]" | "[cos]" => {
                    let period = lerp(axis.second);
                    if period == 0. || step == 0 {
                        0.
                    } else {
                        let phase = |at: i32| {
                            let a = std::f32::consts::TAU * at as f32 / period;
                            if axis.kind == "[sin]" {
                                a.sin()
                            } else {
                                a.cos()
                            }
                        };
                        amplitude * (phase(age) - phase(age - step)) * 1000. / step as f32
                    }
                }
                _ => anyhow::bail!("unknown particle movement {}", axis.kind),
            };
        }
        self.velocity = rotate(linear, self.spawn.rotation);
        if !self.right {
            self.velocity[0] = -self.velocity[0];
        }
        self.velocity[2] -= d.gravity as f32 * (age as f32 - step as f32 * 0.5) / 1000.;
        if let (Some([start, end]), Some(ms)) = (d.transparency, d.life)
            && ms > 0
        {
            self.alpha =
                (start as f32 + (end as f32 - start as f32) * age as f32 / ms as f32) / 100.;
        }
        if self.landed {
            self.constrain_landing(&d.landing);
        }
        for k in 0..3 {
            self.position[k] += self.velocity[k] * (step as f32 / 1000.);
        }
        self.last_ms = now;
        if self.position[2] <= 0. && self.velocity[2] < 0. {
            match d.landing.as_str() {
                "[vanish]" => return Ok(ParticleStep::Landed),
                "[slide]" | "[stop]" => {
                    self.position[2] = 0.;
                    self.landed = true;
                    self.constrain_landing(&d.landing);
                }
                _ => {}
            }
        }
        Ok(ParticleStep::Moving)
    }
}
