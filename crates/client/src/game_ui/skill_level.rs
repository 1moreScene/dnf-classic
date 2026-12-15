//! 561AB0 普通模式技能图标的等级标记和连续数字帧。
use crate::{assets::Assets, canvas::Canvas, scene::Scene};
use anyhow::Result;
use dnf_game::skill::{SkillLevels, SkillType};
use dnf_pvf::ui::parameters::NumberSet;

const LEVEL: &str = "interface/skillbuywindow.img";

/// 561B97、561C95 的自动等级分支。每组首帧为等级标记，随后为 0 到 9。
pub(super) fn draw(
    assets: &mut Assets,
    canvas: &mut Canvas,
    [x, y]: [i32; 2],
    levels: SkillLevels,
    kind: SkillType,
    disabled: bool,
) -> Result<()> {
    let first_frame = if disabled {
        0x53
    } else if levels.boosted() {
        0x6b
    } else if kind == SkillType::Passive {
        0x47
    } else {
        0x3c
    };
    canvas.sprite(&assets.sprite(LEVEL, first_frame)?, x + 9, y);
    Scene::draw_numbers(
        assets,
        canvas,
        &NumberSet {
            path: LEVEL.into(),
            first_frame,
            digits: 3,
            spacing: 0,
            alignment: 2,
            value: levels.level,
            zero_pad: false,
        },
        levels.level,
        [x + 27, y],
        255,
    )?;
    Ok(())
}
