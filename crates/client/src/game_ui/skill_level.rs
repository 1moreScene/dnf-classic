//! 561AB0 普通模式技能图标的等级标记和连续数字帧。
use crate::{assets::Assets, canvas::Canvas, scene::Scene};
use anyhow::Result;
use dnf_game::skill::{SkillLevels, SkillType};
use dnf_pvf::ui::parameters::NumberSet;

pub(super) const LEVEL: &str = "interface/skillbuywindow.img";

/// 561CBD..561D14 指定等级时按主动、被动取标记和数字，不参与装扮加成比较。
pub(super) fn level_numbers(kind: SkillType, level: i32) -> NumberSet {
    NumberSet {
        path: LEVEL.into(),
        first_frame: if kind == SkillType::Passive {
            0x47
        } else {
            0x3c
        },
        digits: 3,
        // 560E5A 的 EBX 为 -1，56102A..561060 写入各数字组。右对齐时首位也计入间距。
        spacing: -1,
        alignment: 2,
        value: level,
        zero_pad: false,
    }
}

/// 561B97、561C95 的自动等级分支。每组首帧为等级标记，随后为 0 到 9。
pub(super) fn draw(
    assets: &mut Assets,
    canvas: &mut Canvas,
    [x, y]: [i32; 2],
    levels: SkillLevels,
    kind: SkillType,
    disabled: bool,
) -> Result<()> {
    let mut numbers = level_numbers(kind, levels.level);
    if disabled {
        numbers.first_frame = 0x53;
    } else if levels.boosted() {
        numbers.first_frame = 0x6b;
    }
    canvas.sprite(&assets.sprite(LEVEL, numbers.first_frame)?, x + 9, y);
    Scene::draw_numbers(assets, canvas, &numbers, levels.level, [x + 27, y], 255)?;
    Ok(())
}
