//! 地下城 HUD 的操作、技巧、被击、评级及本人连击。共用怪物血条已挂载的 Combo.img。
use super::{Assets, DungeonScene, Scene, gauge::COMBO};
use crate::{game_ui::interpolate, layout::image};
use anyhow::Result;
use dnf_game::{dungeon::score::Score, numeric::truncate_i32, random::interpolate_curve};

/// 54D904..54D973 第二击从右侧进入，其余数字使用较短的横向回弹。
fn combo_x(count: i32, age: i32) -> i32 {
    let (start, duration) = if count == 2 { (110., 250) } else { (5., 50) };
    let offset = if age < duration {
        interpolate_curve(start, 0., age, 250, true)
    } else {
        interpolate_curve(0., 5., age - duration, 50, false)
    };
    510 + truncate_i32(offset)
}

/// 54D994、54FEA0 和 BB6F90 从个位向左绘制，使用画布宽度及原字距。
fn draw_combo(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &crate::font::Font,
    count: i32,
    age: i32,
) -> Result<()> {
    // 移动端小地图下方还需容纳帧率和延迟，按当前系统字体行高避让。
    let top = if scene.right_offset() > 0 {
        123.max(crate::window::metrics::bottom(scene.hud_title_height, font))
    } else {
        123
    };
    let mut x = combo_x(count, age);
    let base = match count {
        ..=10 => 0,
        11..=20 => 11,
        _ => 22,
    };
    image(
        scene,
        assets,
        "combo-label",
        COMBO,
        base + 10,
        [x, top + (131 - 123)],
    )?;
    let mut value = count.min(99999);
    let mut index = 0;
    while value > 0 {
        let frame = base + value % 10;
        x -= assets.sprite(COMBO, frame)?.canvas[0] - 6;
        image(
            scene,
            assets,
            &format!("combo-digit-{index}"),
            COMBO,
            frame,
            [x, top],
        )?;
        value /= 10;
        index += 1;
    }
    Ok(())
}

impl DungeonScene {
    /// A4B5DE 的设置只控制评分，54EFD4 绘制的连击不依赖该开关。
    #[cfg(any(test, feature = "probe"))]
    pub(crate) fn draw_score(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &crate::font::Font,
        now: i32,
    ) -> Result<()> {
        self.draw_score_with_pad(scene, assets, font, now, false)
    }

    /// 移动端将评分放在连击与跳跃按钮之间，桌面和离屏基准仍沿用原位置。
    pub(crate) fn draw_score_with_pad(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &crate::font::Font,
        now: i32,
        touch: bool,
    ) -> Result<()> {
        let first = scene.states.len();
        self.draw_score_panel(scene, assets, font, now, touch)?;
        scene.align_right_from(first);
        self.combat.draw_gate_countdown(scene, assets, now)
    }

    /// 54EFD4 至 54EFF7 的连击、评分在 54EFFE 的过门数字之前绘制。
    fn draw_score_panel(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &crate::font::Font,
        now: i32,
        touch: bool,
    ) -> Result<()> {
        let score = &self.combat.battle.score;
        if let Some((count, age)) = score.display(now) {
            draw_combo(scene, assets, font, count, age)?;
        }
        // A4B5FD 仅在状态 3 打开评分条。两塔为状态 10，54EFD4 的连击仍独立显示。
        if self.entry.tower_floor().is_some() || assets.options.game.0[12] == 0 {
            return Ok(());
        }
        let result = score.report(self.others.len() + 1);
        // 54CD31 的标签列从 570 开始。Citris 的整幅标签图仍带负裁剪偏移，
        // 按可见左边缘定位，抵消公共绘制器随后加上的横向偏移。
        let panel_x = 570 - assets.sprite(COMBO, 153)?.trim[0];
        // 54D106、54D160 给出普通和最宽评级的起点。中间宽度也不能越过最宽评级的右边界。
        let grade_frame = 165 + Score::grade_index(result.grade);
        let grade_right = 552 + assets.sprite(COMBO, 173)?.canvas[0];
        let grade_x = 567.min(grade_right - assets.sprite(COMBO, grade_frame)?.canvas[0]);
        let mut sprite = |name: &str, frame, mut position: [i32; 2]| -> Result<()> {
            if touch {
                position[1] -= 156;
            }
            let id = image(scene, assets, name, COMBO, frame, position)?;
            scene.set_alpha(id, 0xa5)
        };
        sprite("score-panel", 153, [panel_x, 308])?;
        sprite("score-style-percent", 164, [567, 308])?;
        sprite("score-technic-percent", 164, [552, 324])?;
        // 52D252、52D268 上限均为 70。54D001 读取原始被击次数，独立于扣分。
        for (field, mut value, mut x, y) in [
            ("style", interpolate(100, result.style.into(), 70), 553, 308),
            (
                "technic",
                interpolate(100, result.technic.into(), 70),
                538,
                324,
            ),
            ("hits", score.hit_count(), 583, 340),
        ] {
            let mut index = 0;
            loop {
                sprite(&format!("score-{field}-{index}"), 154 + value % 10, [x, y])?;
                value /= 10;
                if value == 0 {
                    break;
                }
                x -= 12;
                index += 1;
            }
        }
        sprite("score-grade", grade_frame, [grade_x, 356])
    }
}
