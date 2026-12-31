//! 54EFE2 → 54B540。沿用 Combo.img，按受击目标分别投影，不依赖评分面板开关。
use dnf_game::global::motion::GetAccel;
use super::{ActiveCharacter, Assets, DungeonScene, Scene, gauge::COMBO};
use crate::layout::image;
use anyhow::Result;
use dnf_pvf::town::Layer;

/// 54B69C..54B75A 按画布宽度滑入、停留、滑出。透明度由取整后的位移反算。
fn sample(width: i32, age: i32) -> (i32, u8) {
    let enter = width + width / 2;
    let rest = width - enter;
    let (origin, distance, elapsed, leaving) = match age {
        0..200 => (width, enter, age, false),
        200..700 => return (rest, 255),
        _ => (rest, width, age - 700, true),
    };
    let travel = GetAccel(0., distance as f32, elapsed, 200, true);
    let alpha = (255 * travel / distance) as u8;
    (origin - travel, if leaving { 255 - alpha } else { alpha })
}

/// 54B790 从投影位置减主体高度和 64。同一目标并发的图片按实际画布高度向上排开。
fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    target: [u16; 2],
    [x, y]: [i32; 2],
    height: i32,
    ages: [Option<i32>; 3],
) -> Result<()> {
    let mut top = y - height - 64;
    let mut first = true;
    for (frame, age) in [85, 86, 87].into_iter().zip(ages) {
        let Some(age) = age else { continue };
        let [width, h] = assets.sprite(COMBO, frame)?.canvas;
        if !first {
            top -= h;
        }
        first = false;
        let (dx, alpha) = sample(width, age);
        let name = format!("hit-label-{}-{}-{frame}", target[0], target[1]);
        let id = image(scene, assets, &name, COMBO, frame, [x + dx, top])?;
        scene.set_alpha(id, alpha)?;
    }
    Ok(())
}

impl DungeonScene {
    /// 本人、队员、APC 和怪物共用世界坐标与场景震动，只有存活的提示才查询图像。
    pub(super) fn draw_hit_labels(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        active: &ActiveCharacter,
    ) -> Result<()> {
        let battle = &self.combat.battle;
        let now = active.player.runtime.resources.now_ms;
        let screen = |position| self.world.screen_position(position, Layer::Normal);
        for player in std::iter::once(&active.player)
            .chain(self.others.iter().map(|m| &m.active.player))
            .chain(battle.apcs.iter().map(|a| &a.player))
        {
            let r = &player.runtime;
            let ages = r.damage.labels.ages(now);
            if ages.iter().any(Option::is_some)
                && let Some(id) = r.network_identity
            {
                draw(scene, assets, id, screen(r.position()), r.height, ages)?;
            }
        }
        for monster in &battle.monsters {
            let ages = monster.hit_labels().ages(now);
            if ages.iter().any(Option::is_some) {
                let height = monster.hit_height();
                draw(
                    scene,
                    assets,
                    monster.identity(),
                    screen(monster.position()),
                    height,
                    ages,
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "hit_labels_test.rs"]
mod tests;
