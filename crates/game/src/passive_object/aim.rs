//! 4DCC00 的三维扇区及 4E43F0 的最近横向目标，普通水平辅助与原生投射物共用。
use crate::numeric::truncate_i32;
use std::sync::LazyLock;

/// 4E43F0 的活动、敌我和死亡门在调用者读取；几何只保留对象足迹和静态身高。
#[derive(Clone, Copy)]
pub struct AimTarget {
    pub(super) position: [i32; 3],
    footprint: [i32; 2],
    height: i32,
}

pub(crate) struct Cone {
    pub origin: [i32; 3],
    pub right: bool,
    pub base: [i32; 2],
    pub limits: [i32; 2],
    pub range: i32,
    pub size: [i32; 3],
}

// BD2F20 使用 D49950 的 double 弧度系数，先将每个 tan 写回单精度表再参与后续运算。
static TANGENT: LazyLock<[f32; 360]> =
    LazyLock::new(|| std::array::from_fn(|i| (i as f64 * 0.017453292519943295).tan() as f32));

impl AimTarget {
    /// 死亡和已禁用受击的对象不参与方向修正；队伍关系由拥有场景的调用者提供。
    pub fn character(t: &crate::character::runtime::CharacterRuntime) -> Option<Self> {
        (t.hit_enabled && !t.hp.dead).then(|| Self::bounds(t.position(), t.footprint, t.height))
    }

    /// 共享对象几何入口，不从当前攻击动作或贴图尺寸推测身高和地面足迹。
    pub(crate) fn bounds(position: [i32; 3], footprint: [i32; 2], height: i32) -> Self {
        Self {
            position,
            footprint,
            height,
        }
    }

    /// 4DCC00 同时检查原横向范围、纵向扇区和俯仰扇区，末项按目标身高的四分之三扩展。
    pub(crate) fn accepts(&self, c: &Cone) -> bool {
        let [x, y, z] = std::array::from_fn(|i| self.position[i].wrapping_sub(c.origin[i]));
        let d = (if c.right { x } else { -x }) + self.footprint[0] + c.size[0] / 2;
        if d < 0 || d > c.range + self.footprint[0] * 2 + c.size[0] {
            return false;
        }
        let tangent =
            |angle: i32| f64::from(TANGENT[angle.rem_euclid(360) as usize]) * f64::from(d as f32);
        // D27BFC 是 -0.01f，102A120 为整数 29；按原运算顺序截断两条边。
        let depth = |angle| {
            truncate_i32(
                tangent(angle)
                    * f64::from(crate::particle::SCALE[1])
                    * f64::from(-1.0_f32 / crate::particle::SCALE[0] as f32),
            )
        };
        let margin = self.footprint[1] + c.size[1] / 2;
        if y < -depth(c.base[0] - c.limits[0]) - margin
            || y > -depth(c.base[0] + c.limits[0]) + margin
        {
            return false;
        }
        let below = truncate_i32(tangent(c.base[1] - c.limits[1]))
            - c.size[2] / 2
            - self.height.wrapping_mul(3) / 4;
        let above = truncate_i32(tangent(c.base[1] + c.limits[1])) + c.size[2] / 2;
        (below..=above).contains(&z)
    }
}

/// 4E43F0 返回选中的对象和两项角度增量；同横距保留场景中先出现的对象，零横距不改角度。
pub(crate) fn aim(targets: &[AimTarget], c: &Cone) -> (Option<usize>, [i32; 2]) {
    let mut nearest = None;
    for (i, t) in targets.iter().enumerate() {
        let distance = t.position[0].wrapping_sub(c.origin[0]).wrapping_abs();
        if nearest.is_none_or(|(_, d)| distance < d) && t.accepts(c) {
            nearest = Some((i, distance));
        }
    }
    let Some((index, distance)) = nearest else {
        return (None, [0; 2]);
    };
    if distance == 0 {
        return (Some(index), [0; 2]);
    }
    let t = targets[index];
    let y = t.position[1].wrapping_sub(c.origin[1]);
    let z = t.height.wrapping_mul(2) / 3 + t.position[2].wrapping_sub(c.origin[2]);
    let wanted = [
        (f64::from(y) * f64::from(crate::particle::SCALE[0])
            / f64::from(crate::particle::SCALE[1])
            / f64::from(distance))
        .atan(),
        (f64::from(z) / f64::from(distance)).atan(),
    ]
    .map(|v| truncate_i32(v * 57.29577951308232));
    (
        Some(index),
        std::array::from_fn(|i| (wanted[i] - c.base[i]).clamp(-c.limits[i], c.limits[i])),
    )
}

/// 原水平辅助的兼容入口，零俯仰容差仍使用同一份三维筛选与截断。
pub(crate) fn aim_horizontal(
    targets: &[AimTarget],
    origin: [i32; 3],
    right: bool,
    angle: i32,
    limit: i32,
    range: i32,
    size: [i32; 3],
) -> i32 {
    angle
        + aim(
            targets,
            &Cone {
                origin,
                right,
                base: [angle, 0],
                limits: [limit, 0],
                range,
                size,
            },
        )
        .1[0]
}
