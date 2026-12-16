//! AF77DB 的 SET POS FORCE 将一组坐标绑定到当前动作帧。一次取样，逐帧重新读取参照对象。
use super::*;
use crate::{numeric::truncate_i32, random::interpolate_range};

#[derive(Clone, Copy, Debug, Default)]
enum Reference {
    #[default]
    Target,
    Source,
    Map,
}
#[derive(Clone, Copy, Debug, Default)]
enum Facing {
    #[default]
    Target,
    Source,
    Right,
}
#[derive(Clone, Copy, Debug, Default)]
enum Curve {
    #[default]
    Uniform,
    Accelerate,
    Reduce,
}

#[derive(Clone, Debug, Default)]
pub struct ForcePosition {
    axes: Vec<(usize, bool, Number)>,
    reference: Reference,
    facing: Facing,
    curve: Curve,
    move_me: bool,
}
impl ForcePosition {
    /// AF783C..AF7B88。修饰符按出现顺序覆盖，坐标的随机参数沿用 AF3E80。
    pub(super) fn parse(fields: &[Declaration], i: &mut usize) -> Result<Self> {
        let mut f = Self::default();
        loop {
            let d = next(fields, i)?;
            match d.tag.as_str() {
                "[/SET POS FORCE]" => return Ok(f),
                "[X START]" | "[Y START]" | "[Z START]" | "[X END]" | "[Y END]" | "[Z END]" => {
                    let axis = usize::from(d.tag.as_bytes()[1] - b'X');
                    let [value] = vector(d, fields, i)?;
                    f.axes.push((axis, d.tag.ends_with(" END]"), value));
                }
                "[USE MY DIRECTION]" => f.facing = Facing::Source,
                "[NOT USE OBJECT DIRECTION]" => f.facing = Facing::Right,
                "[USE MY BASEPOS]" => f.reference = Reference::Source,
                "[USE MAP POS]" => f.reference = Reference::Map,
                "[USE TARGET POS]" => f.reference = Reference::Target,
                "[MOVE UNIFORM]" => f.curve = Curve::Uniform,
                "[MOVE ACCELATE]" => f.curve = Curve::Accelerate,
                "[MOVE REDUCE]" => f.curve = Curve::Reduce,
                "[MOVE TARGET]" => f.move_me = false,
                "[MOVE ME]" => f.move_me = true,
                tag => bail!("{}: unsupported SET POS FORCE {tag}", d.line),
            }
        }
    }
    /// AEF97B..AEFC4C。单独的 END 同时写入起点；缺少的轴保持目标坐标。
    pub fn bind(&self, target: Key, rng: &mut SeededRandom) -> PositionBinding {
        let mut axes = [(0, 0, 0); 3];
        for (axis, end, value) in &self.axes {
            let (count, first, last) = &mut axes[*axis];
            let n = value.draw(rng);
            if *end {
                *last = n;
            }
            if !*end || *count == 0 {
                *first = n;
            }
            *count += 1;
        }
        PositionBinding {
            target,
            axes,
            reference: self.reference,
            facing: self.facing,
            curve: self.curve,
            move_me: self.move_me,
        }
    }
}
#[derive(Debug)]
pub struct PositionBinding {
    pub target: Key,
    axes: [(usize, i32, i32); 3],
    reference: Reference,
    facing: Facing,
    curve: Curve,
    pub move_me: bool,
}
impl PositionBinding {
    /// AE41A4..AE4429。加速分支调用 BC7430，末参数为零。其余分支调用 BC7400。
    fn offset(&self, axis: usize, elapsed: i32, duration: i32) -> Option<i32> {
        let (count, a, b) = self.axes[axis];
        match count {
            1 => Some(a),
            2 => {
                let (a, b) = (a as f32, b as f32);
                let n =
                    if matches!(self.curve, Curve::Accelerate) && elapsed > 0 && elapsed < duration
                    {
                        let d = f64::from(duration);
                        let t = f64::from(duration - elapsed);
                        let distance = f64::from(b) - f64::from(a);
                        let speed = 2. * distance.abs() / d;
                        let travel =
                            (f64::from(speed as f32) - 0.5 * f64::from((speed / d) as f32) * t) * t;
                        f64::from(b) - travel.copysign(distance)
                    } else {
                        interpolate_range(a, b, elapsed, duration)
                    };
                Some(truncate_i32(n))
            }
            _ => None,
        }
    }
    /// AE40E6 读取参照坐标、朝向和同一动画帧内时钟，MOVE ME 只改变写入对象。
    pub fn position(
        &self,
        source: Candidate,
        target: Candidate,
        elapsed: i32,
        duration: i32,
    ) -> [i32; 3] {
        let base = match self.reference {
            Reference::Source => source.position,
            Reference::Target => target.position,
            Reference::Map => [0; 3],
        };
        let right = match self.facing {
            Facing::Source => source.right,
            Facing::Target => target.right,
            Facing::Right => true,
        };
        std::array::from_fn(|i| {
            self.offset(i, elapsed, duration)
                .map_or(target.position[i], |n| {
                    if i == 0 && !right {
                        base[i].wrapping_sub(n)
                    } else {
                        base[i].wrapping_add(n)
                    }
                })
        })
    }
}
