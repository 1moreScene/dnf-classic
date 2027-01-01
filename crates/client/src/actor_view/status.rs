//! 4C9F20 的两遍状态绘制共用于角色、APC 和怪物。投影只取当前主体和受体本身的属性。
use super::*;
use dnf_game::{
    age_type::AgeType,
    character::active_status::{ActiveStatus::*, ActiveStatuses, StatusLayer},
    numeric::truncate_i32,
};

/// 冰冻从 +398 取受击动作，灼伤从 +394 取待机动作。AD8030(0) 均只量主体首帧。
pub(crate) fn install_status_frame(
    assets: &mut Assets,
    states: &mut ActiveStatuses,
    path: &str,
    scale: f32,
    install: fn(&mut ActiveStatuses, [u16; 2], [f32; 2]),
) -> Result<()> {
    if path.is_empty() {
        return Ok(());
    }
    let clip = assets.animation(path)?;
    if let Some(frame) = clip.frames.first()
        && let Some((path, number)) = &frame.image
    {
        let sprite = assets.sprite(path, *number)?;
        install(
            states,
            [sprite.width.try_into()?, sprite.height.try_into()?],
            frame.scale.map(|axis| axis * scale),
        );
    }
    Ok(())
}

pub(crate) struct Projection {
    pub screen: [i32; 2],
    pub height: i32,
    pub z: i32,
    pub mirrored: bool,
    pub damage: bool,
    pub alpha: u8,
}

impl Projection {
    /// 526460 以已减去 Z 的投影为起点。只有睡眠需要量取本次提交的受击主体帧。
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        name: String,
        layer: &StatusLayer,
        body: Option<usize>,
    ) -> Result<()> {
        let [mut x, mut y] = self.screen;
        match layer.owner {
            // 5267D7 与 43FB80 读取的是同一客户端的分级；只抑制这张 ANI。
            Some(Bleeding) if assets.age_type == AgeType::Teen => return Ok(()),
            Some(Sleep) => {
                let Some(index) = body.filter(|_| self.damage) else {
                    return Ok(());
                };
                let frame = scene.players[index]
                    .as_ref()
                    .context("missing sleep body")?
                    .scaled_visual();
                let bounds = frame.bounds(assets, 1.)?;
                let side = if self.mirrored { 0.75 } else { -0.75 };
                x = truncate_i32(f64::from(x) + side * f64::from(bounds.right));
                y = truncate_i32(f64::from(y) - 0.5 * f64::from(bounds.top));
            }
            // 526ABF、526C62、526C9A 取 +A0 抵消离地高度。
            Some(Slow | Haste) => y += self.z,
            Some(Stun | Blind) => y -= self.height + 5,
            // 52A95B..52A9B0、52AABA..52AB0F 由 +104 挂接同高度的普通和加色层。
            Some(WeaponBreak | ArmorBreak) => y -= self.height + 35,
            Some(Confuse) => y -= self.height + 50,
            _ => {
                if let Some(rate) = layer.height_rate {
                    y = truncate_i32(f64::from(y) - f64::from(self.height) * f64::from(rate));
                }
            }
        }
        // 525D40、525AF0、526B27、526BB3 透传朝向，5266DB 重新取 +CC。+104 的第五参数为零时 4A7284 也保留朝向。
        let flip = self.mirrored
            && matches!(
                layer.owner,
                Some(Freeze | Stone | Stun | Blind | Bleeding | WeaponBreak | ArmorBreak)
            );
        let id = scene.add_control(
            Control::new(
                name,
                [x, y],
                Parameters::Animation {
                    path: layer.path.clone(),
                },
            )?,
            assets,
        )?;
        scene.set_alpha(id, self.alpha)?;
        scene.sync_game_animation(id, &layer.animation, flip, 1.)
    }
}
