//! 66A6C0 与 6698C0 以各自的转折点和到达时刻插值，不从发射表现推导命中。
use crate::global::animation::{IsEnd, SetfRotateAngle};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::{
    collision::CollisionBox,
    numeric::truncate_i32,
    random::{SeededRandom, interpolate_range},
};
pub(in crate::passive_object) struct Flight {
    pub(super) target: Option<Identity>,
    pub(super) tail: laser::Tail,
    pub(super) smoke: std::cell::RefCell<super::super::launcher_bomb::CNDrawFootprint>,
    origin: [i32; 3],
    ordinal: u8,
    damage: i32,
    course: Option<Course>,
}
struct Course {
    pivot: [i32; 3],
    at: [i32; 3],
    end: [i32; 3],
    offset: [i32; 3],
    duration: i32,
    angles: Option<[f32; 2]>,
}
/// 51CCE0 只在同房活动对象中查组合号。+F0 高度与 4FAF50 接触点读同一个快照。
fn receiver(o: &PassiveObject, id: Identity) -> Option<([i32; 3], i32)> {
    let c = o.scene.iter().find(|c| c.alive && c.network == Some(id))?;
    let h = o.hold_targets.iter().find(|t| t.key == c.key)?;
    Some((c.position, h.height))
}
impl Flight {
    /// 66AA00、66AD00 的出生状态为 2。先登记飞行期间仅允许的 13，不提前制造直击。
    pub(super) fn start(
        o: &mut PassiveObject,
        b: &[u8],
        target: Option<Identity>,
        now: i32,
        control: bool,
    ) -> Result<()> {
        let d = o.definition.clone();
        let factory::Class::CNG0(res) = &d.class else {
            anyhow::bail!("missing G0 projectile")
        };
        let damage = i32::from_le_bytes(b[1..5].try_into()?);
        o.attack.as_mut().context("missing G0 ATK")?.damage = o.level as f32;
        o.attack_enabled = false;
        o.received_state = Some(SHOT_FLYING);
        o.last_class_reset = now;
        if d.index == factory::G0_MISSILE {
            let mut a = res.clips[0].start(now, 0.)?;
            a.layer = 1;
            o.attached.push(a);
        }
        if !control && let Some(id) = target {
            o.remote = true;
            o.attack_enabled = true;
            o.bind_single_contact(
                id,
                CollisionBox {
                    origin: [0.; 3],
                    size: [0.; 3],
                },
                [1, 1],
            );
        }
        o.additional.g0 = Some(Box::new(Instance::Projectile(Self {
            origin: o.position(),
            ordinal: b[0],
            target,
            damage,
            course: None,
            tail: Default::default(),
            smoke: std::cell::RefCell::new(super::super::launcher_bomb::CNDrawFootprint::new(
                0., o.random,
            )),
        })));
        Ok(())
    }
    /// 66AB09 和 66AE09 分别读取 60、100 的 X 随机半径，Z 在目标高度上加 30、70。
    fn trajectory(&mut self, o: &mut PassiveObject) -> Course {
        let [net, id] = o.local_identity();
        let mut random = SeededRandom {
            seed: (u32::from(net) << 16) | u32::from(id),
        };
        let mut sample = |a: i32, b: i32| {
            GetUniformVelocity(a as f32, b as f32, (random.next_value() % 100) as i32, 99)
        };
        let laser = o.definition.index == factory::G0_LASER;
        let sign = if o.motion.right { 1 } else { -1 };
        let [x, y, z] = self.origin;
        let (end, offset) = if let Some((pos, height)) = self.target.and_then(|id| receiver(o, id))
        {
            let (radius, extra) = if laser { (100, 70) } else { (60, 30) };
            let offset = [sample(-radius, radius), 0, sample(0, height + extra)];
            (std::array::from_fn(|i| pos[i] + offset[i]), offset)
        } else {
            self.target = None;
            let x = x + sign * sample(300, 600);
            let y = y + if laser {
                sample(0, 100) - if self.ordinal >= 6 { 100 } else { 0 }
            } else {
                sample(-100, 200)
            };
            ([x, y, 0], [0; 3])
        };
        if laser {
            let n = usize::from(self.ordinal);
            let [dx, dy, dz] = [
                [-150, 60, 133],
                [-150, 60, 82],
                [-150, 60, 50],
                [-150, 60, 18],
                [-150, 60, -32],
                [-150, 60, -64],
                [-70, -60, 123],
                [-70, -60, 72],
                [-70, -60, 40],
                [-70, -60, 8],
                [-70, -60, -42],
                [-70, -60, -74],
            ][n];
            let duration = (n as i32 % 6 + 12) * 100 + if n < 6 { 150 } else { 0 };
            return Course {
                end,
                offset,
                pivot: [x + sign * dx, y + dy, z + dz],
                at: [550, 700, 600],
                angles: None,
                duration,
            };
        }
        let duration = if self.ordinal == 1 { 800 } else { 900 };
        let dx = end[0] - x;
        if dx * sign < 0 {
            o.motion.right = !o.motion.right;
        }
        let mut at = [0, 0, 350];
        let mut pivot = [(x + end[0]) / 2, (y + end[1]) / 2, z.max(end[2]) + 150];
        if dx.abs() < 350 {
            pivot[0] = end[0] + if o.motion.right { 50 } else { -50 };
            at = if dx.abs() > y - end[1] + end[2] - z {
                [550, 0, 400]
            } else {
                [400, 0, 550]
            };
        }
        // 669F6F…66A06D。发射时固定角度，受体后续移动只更新目标坐标。
        let heading = |a: [i32; 3], b: [i32; 3]| {
            let dx = (b[0] - a[0]) * if o.motion.right { 1 } else { -1 };
            let dz = (b[2] - b[1]) - (a[2] - a[1]);
            crate::global::math::Atan2(f64::from(dz), f64::from(dx)) as f32
        };
        let mut angles = [heading(self.origin, pivot), heading(pivot, end)];
        let reverse = at[0] == 400;
        let turn = f32::from_bits(0x40c8f5c3);
        if reverse && angles[1] < angles[0] {
            angles[0] -= turn;
        } else if !reverse && angles[1] > angles[0] {
            angles[1] -= turn;
        }
        Course {
            angles: Some(angles),
            pivot,
            at,
            end,
            offset,
            duration,
        }
    }
    /// 66A711、669913 每轴先减速再加速。没有转折时间的轴只线性插值一次。
    pub(super) fn advance(&mut self, o: &mut PassiveObject, now: i32) -> Result<Option<u8>> {
        if o.received_state == Some(SHOT_EXPLODE) {
            if o.native_controls() && o.animation.as_ref().is_some_and(|c| IsEnd(c)) {
                o.destroy()?;
            }
            return Ok(None);
        }
        if o.pending_contact {
            return Ok(None);
        }
        if self.course.is_none() {
            self.course = Some(self.trajectory(o));
        }
        let course = self.course.as_mut().unwrap();
        let age = now.wrapping_sub(o.last_class_reset);
        for i in 0..3 {
            let at = course.at[i];
            let a = self.origin[i] as f32;
            let b = course.pivot[i] as f32;
            let c = course.end[i] as f32;
            let value = if at == 0 {
                interpolate_range(a, c, age, course.duration)
            } else if age <= at {
                interpolate_curve(a, b, age, at, true)
            } else {
                interpolate_curve(b, c, age - at, course.duration - at, false)
            };
            o.motion.position[i] = truncate_i32(value) as f32;
        }
        if let Some([start, end]) = course.angles {
            let turn = if course.at[0] == 0 {
                course.at[2]
            } else {
                (course.at[0] + course.at[2]) / 2
            };
            let mid = (start + end) * 0.5;
            let angle = if age <= turn {
                interpolate_curve(start, mid, age, turn, false)
            } else {
                interpolate_curve(mid, end, age - turn, course.duration - turn, true)
            } as f32;
            if let Some(a) = &mut o.animation {
                SetfRotateAngle(a, angle);
            }
            for layer in &mut o.attached {
                SetfRotateAngle(&mut layer.clock, angle);
            }
        }
        let to = self.target.and_then(|id| receiver(o, id));
        if let Some((pos, _)) = to {
            course.end = std::array::from_fn(|i| pos[i] + course.offset[i]);
        } else {
            self.target = None;
        }
        if age < course.duration || !o.native_controls() {
            return Ok(None);
        }
        if let (Some(id), Some(([x, y, z], h))) = (self.target, to) {
            o.attack_enabled = true;
            o.bind_single_contact(
                id,
                CollisionBox {
                    origin: [x, y, z + h / 2].map(|n| n as f32),
                    size: [0.; 3],
                },
                [1, 1],
            );
            return Ok(None);
        }
        Ok(Some(SHOT_EXPLODE))
    }
    /// 669B81 和 66C121 分别安装导弹、激光的周边攻击。05 清除直击绑定，不把接触转给下一枚弹。
    pub(super) fn explode(
        &self,
        o: &mut PassiveObject,
        res: &Resources,
        args: &[i32],
        now: i32,
    ) -> Result<()> {
        let ground = match (o.definition.index, args) {
            (factory::G0_MISSILE, [g @ (0 | 1)]) => *g == 1,
            (factory::G0_LASER, []) => false,
            _ => anyhow::bail!("invalid G0 explosion"),
        };
        o.pending_contact = false;
        o.single_contact = None;
        o.attached.clear();
        if let Some(laser) = &res.laser {
            res.main(o, 0, now)?;
            laser.explode(o, now, self.origin)?;
        } else {
            let slot = if ground { 3 } else { 1 };
            if ground {
                o.motion.position[2] = 0.;
            }
            res.main(o, slot, now)?;
            let mut a = res.clips[slot + 1].start(now, 0.)?;
            a.layer = -1;
            o.attached.push(a);
            o.g0_missile_shake();
        }
        o.attack.as_mut().context("missing G0 area ATK")?.damage = self.damage as f32;
        o.attack_enabled = true;
        o.history.reset_for_attack();
        Ok(())
    }
}
