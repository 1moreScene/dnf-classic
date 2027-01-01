//! 将 Creature.img 的原始蓄气槽按列绕到触控按钮内缘，保持原有两段长度与配色。
use crate::assets::{Assets, Sprite};
use anyhow::Result;
use std::{cell::RefCell, f32::consts::TAU};

#[derive(Default)]
pub(super) struct Cache(RefCell<Option<((i32, i32), Sprite)>>);

impl Cache {
    /// 只有进度跨过原图一列或技能阶段改变时才重新投影。缩放与透明度由触控绘制器处理。
    pub(super) fn image(&self, assets: &mut Assets, frame: i32, width: i32) -> Result<Sprite> {
        let key = (frame, width);
        let mut cache = self.0.borrow_mut();
        if let Some((old, image)) = &*cache
            && *old == key
        {
            return Ok(image.clone());
        }
        let back = assets.sprite("interface/creature.img", 35)?;
        let fill = assets.sprite("interface/creature.img", frame)?;
        let image = polar(&back, &fill, width);
        *cache = Some((key, image.clone()));
        Ok(image)
    }
}

/// 槽的坐标以原图画布为准，透明裁剪区不应吞掉开头或末尾的进度。
fn pixel(sprite: &Sprite, [x, y]: [i32; 2]) -> [u8; 4] {
    let x = (x - sprite.trim[0]) as usize;
    let y = (y - sprite.trim[1]) as usize;
    if x < sprite.width && y < sprite.height {
        sprite.pixels[y * sprite.width + x]
    } else {
        [0; 4]
    }
}

/// 十二点起顺时针映射一整圈。径向取原底槽的行，避开按钮最外侧的金边。
fn polar(back: &Sprite, fill: &Sprite, width: i32) -> Sprite {
    let columns = fill.canvas[0];
    let size = columns * 2;
    let outer = columns as f32 - back.canvas[1] as f32;
    let mut pixels = vec![[0; 4]; (size * size) as usize];
    for y in 0..size {
        for x in 0..size {
            let [dx, dy] = [x, y].map(|v| (v - columns) as f32 + 0.5);
            let row = (outer - dx.hypot(dy)) * 0.5;
            if !(0.0..back.canvas[1] as f32).contains(&row) {
                continue;
            }
            let angle = dnf_game::global::math::Atan2(dx, -dy).rem_euclid(TAU);
            let col = (angle / TAU * columns as f32) as i32;
            let row = row as i32;
            let ink = pixel(fill, [col, row - 1]);
            pixels[(y * size + x) as usize] = if col < width && ink[3] != 0 {
                ink
            } else {
                pixel(back, [col + 1, row])
            };
        }
    }
    Sprite {
        width: size as usize,
        height: size as usize,
        canvas: [size; 2],
        trim: [0; 2],
        pixels: pixels.into(),
        additive: Default::default(),
        raster: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::Path, sync::Arc};

    /// 用实际蓄气条验证起点、普通段、终结段和已满的外圈，头像中心不得被覆盖。
    #[test]
    fn creature_charge_circle() -> Result<()> {
        let mut assets =
            Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
        crate::game_ui::GameUi::mount(&mut assets)?;
        let cache = Cache::default();
        for frame in [36, 57, 58] {
            let empty = cache.image(&mut assets, frame, 0)?;
            let half = cache.image(&mut assets, frame, 32)?;
            let same = cache.image(&mut assets, frame, 32)?;
            let full = cache.image(&mut assets, frame, 64)?;
            assert!(Arc::ptr_eq(&half.pixels, &same.pixels));
            let center = full.width / 2;
            assert_eq!(full.pixels[center * (full.width + 1)][3], 0);
            let mut changed = [0, 0];
            for (i, (&e, &f)) in empty.pixels.iter().zip(full.pixels.iter()).enumerate() {
                let right = i % full.width >= center;
                assert_eq!(half.pixels[i], if right { f } else { e });
                if e != f {
                    changed[right as usize] += 1;
                }
            }
            assert!(changed.iter().all(|&v| v > 0));
        }
        let charge = crate::game_ui::creature_charge;
        assert_eq!(charge(6500, [6500, 120000], true), Some((36, 40)));
        assert_eq!(charge(126500, [6500, 120000], true), Some((36, 64)));
        assert_eq!(charge(126500, [6500, 120000], false), Some((57, 64)));
        Ok(())
    }
}
