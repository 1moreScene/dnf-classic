//! 4DB8E0 的 CustomUI 计时与余次。框和数字走 BCBAF0，四段表盘走 BCBC60。
use super::{Assets, Result, Scene};
use crate::{canvas::SpriteStyle, layout::image};
use dnf_game::{jobs::common::CountedGauge, random::interpolate_range};

// 4DB8E0 使用的每行槽数、列距和行距。触屏也保留槽号和每槽图层的原始偏移。
const COLUMNS: i32 = 5;
const STEP: [i32; 2] = [58, 33];

/// 4DBA39 使用 BC7400 将已过时间映射到六十格，四段依次扣除各十五格。
fn frames(elapsed: i32, duration: i32) -> [i32; 4] {
    if duration == 0 {
        return [16; 4];
    }
    let mut n = interpolate_range(0., 60., elapsed, duration) as i32;
    std::array::from_fn(|_| {
        let spent = n.min(15);
        n -= spent;
        15 - spent
    })
}

/// 4DBC28…4DBC74 以独立时钟计算亮框的淡出或往返闪烁，灰色状态不叠亮框。
fn highlight(ms: i32, fade: bool) -> Result<u8> {
    if ms < 0 || fade && ms >= 500 {
        return Ok(0);
    }
    if fade {
        return Ok(interpolate_range(255., 0., ms, 500) as u8);
    }
    let t = dnf_game::animation::triangle_phase(ms as u64, 250)? as i32;
    Ok(interpolate_range(0., 255., t, 250) as u8)
}

/// 4E3935 加载六张共用图集，+6AC 对每个有效槽位各调用一次，不持有跨帧计数。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    gauges: impl IntoIterator<Item = CountedGauge>,
) -> Result<()> {
    if scene.touch_controls {
        scene.touch_counted_gauges.extend(gauges);
    } else {
        for g in gauges {
            let x = 75 + (g.slot % COLUMNS) * STEP[0];
            let y = 380 - (g.slot / COLUMNS) * STEP[1];
            draw_slot(scene, assets, g, [x, y])?;
        }
    }
    Ok(())
}

impl Scene {
    /// 从当帧物品栏上缘开始向上排，保留没有提交的槽位。自定义按键占用的区域不参加排版。
    pub(crate) fn draw_touch_counted_gauges(
        &mut self,
        assets: &mut Assets,
        [left, top, width, _]: [i32; 4],
    ) -> Result<()> {
        if self.touch_counted_gauges.is_empty() {
            return Ok(());
        }
        let [w, h] = assets
            .sprite("character/common/customui/frame.img", 0)?
            .canvas;
        let start = left + (width - (COLUMNS - 1) * STEP[0] - w) / 2;
        let rows = (top - crate::town::mobile::HEIGHT / 2) / STEP[1];
        let slots = (1..=rows)
            .flat_map(|row| {
                (0..COLUMNS).map(move |col| [start + col * STEP[0], top - row * STEP[1]])
            })
            .filter(|&[x, y]| self.touch_clear_of_controls([x, y, w, h]))
            .collect::<Vec<_>>();
        for gauge in std::mem::take(&mut self.touch_counted_gauges) {
            if let Some(&origin) = slots.get(gauge.slot as usize) {
                draw_slot(self, assets, gauge, origin)?;
            }
        }
        Ok(())
    }
}

/// 4DB8E0 先绘制底框和四段表盘，再叠图标、可选数字及高亮。
fn draw_slot(
    scene: &mut Scene,
    assets: &mut Assets,
    g: CountedGauge,
    [x, y]: [i32; 2],
) -> Result<()> {
    let numbered = g.stock != -1;
    let dim = g.highlight_ms < 0;
    for frame in [0, 3].into_iter().take(1 + usize::from(numbered)) {
        image(
            scene,
            assets,
            &format!("counted-frame-{}-{frame}", g.slot),
            "character/common/customui/frame.img",
            frame,
            [x, y],
        )?;
    }
    let indices = frames(g.elapsed, g.duration);
    for (i, [dx, dy]) in [[14, 3], [15, 3], [15, 4], [14, 4]].into_iter().enumerate() {
        let id = image(
            scene,
            assets,
            &format!("counted-gauge-{}-{i}", g.slot),
            if g.red {
                "character/common/customui/redgauge.img"
            } else {
                "character/common/customui/gauge.img"
            },
            indices[i],
            [x + dx, y + dy],
        )?;
        scene.set_image_scale(id, [0, 11], [1.; 2])?;
        scene.sprite_styles.insert(
            id.index(),
            SpriteStyle {
                rotation: -(i as f32) * std::f32::consts::FRAC_PI_2,
                ..Default::default()
            },
        );
    }
    image(
        scene,
        assets,
        &format!("counted-icon-{}", g.slot),
        "character/common/customui/icon.img",
        g.icon + i32::from(dim),
        [x, y],
    )?;
    if numbered {
        for (i, frame) in [10, g.stock / 10, g.stock % 10].into_iter().enumerate() {
            image(
                scene,
                assets,
                &format!("counted-digit-{}-{i}", g.slot),
                if dim {
                    "character/common/customui/number_gray.img"
                } else {
                    "character/common/customui/number_color.img"
                },
                frame,
                [x + 24 + i as i32 * 8, y + 16],
            )?;
        }
    }
    let alpha = highlight(g.highlight_ms, g.fade)?;
    if alpha != 0 {
        for frame in [1, 4].into_iter().take(1 + usize::from(numbered)) {
            let id = image(
                scene,
                assets,
                &format!("counted-highlight-{}-{frame}", g.slot),
                "character/common/customui/frame.img",
                frame,
                [x, y],
            )?;
            scene.set_alpha(id, alpha)?;
        }
    }
    Ok(())
}

#[cfg(test)]
include!("counted_gauge_test.rs");
