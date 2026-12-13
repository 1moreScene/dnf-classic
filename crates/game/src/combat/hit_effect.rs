//! 4FBCE0 → 4A15D0 → 4A0F60 的普通角色命中画面。坐标只取自接收后的接触框。
use crate::{
    attack::AttackInfo, character::movement::MovementDirection, collision::CollisionBox,
    numeric::truncate_i32,
};
#[derive(Debug)]
pub struct HitEffect {
    pub position: [i32; 3],
    pub mirrored: bool,
    pub paths: Vec<String>,
}
impl HitEffect {
    /// 4FBFA4 的 X/Z 中心与目标地面 Y 在命中时固定，后续浮空不再拖动特效。
    pub fn normal(
        attack: &AttackInfo,
        contact: CollisionBox,
        y: i32,
        direction: MovementDirection,
        custom: Option<&str>,
        large: bool,
    ) -> Self {
        let center = |axis: usize| {
            truncate_i32(f64::from(contact.origin[axis]) + f64::from(contact.size[axis] * 0.5))
        };
        let position = [center(0), y, center(2)];
        let size = if large { "large" } else { "small" };
        let mut paths = Vec::new();
        let root = "common/hiteffect/animation";
        match attack.hit_attack_type {
            0 => paths.push(format!("{root}/knock{size}.ani")),
            1 => {
                let index = match attack.attack_direction {
                    0 => 3,
                    1 => 2,
                    _ => 1,
                };
                paths.push(format!("{root}/slash{size}{index}.ani"));
            }
            3 => {
                if let Some(path) = custom {
                    paths.push(path.to_owned())
                }
            }
            _ => {}
        }
        // 4A1394..4A1433 普通资源分支，大小和打击图共用同一次选择。
        if attack.blood {
            let index = match attack.attack_direction {
                0 => "1",
                1 => "2",
                _ => "3",
            };
            let suffix = if large { "" } else { index };
            paths.push(format!("{root}/splashblood{size}{suffix}.ani"));
        }
        Self {
            position,
            mirrored: direction == MovementDirection::Right,
            paths,
        }
    }
}
