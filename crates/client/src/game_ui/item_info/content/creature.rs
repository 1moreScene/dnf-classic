//! 9C0FB0、9C2210 和 9C7D40 的宠物装备、普通技能与终结技能。
use super::*;
use dnf_pvf::equipment::CreatureSkillInfo;

/// 532870 将主人等级与宠物等级分别截到对应上限，再作整数插值。
fn value(info: &CreatureSkillInfo, owner: i32, level: i32, [lo, hi]: [i32; 2]) -> f64 {
    let total = info.parent_maximum + info.maximum;
    let n = owner.min(info.parent_maximum) + level.min(info.maximum);
    f64::from(lo + (hi - lo) * n / total)
}

/// 出战宠物使用本人 USERINFO 等级，缺少实例时按 9C7E31 取 CRE 初始等级。
pub(super) fn lines(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    f: &ItemFields,
    viewer: &Viewer,
    level: Option<u8>,
) -> Result<()> {
    let s = &a.strings;
    if let Some(level) = f.number("[creature minimum level]").filter(|&n| n > 1) {
        page.line(&number(s.getStr(0x8c4)?, level as f32)?, WHITE);
    }
    for (i, tag) in [
        "[creature physical attack]",
        "[creature magical attack]",
        "[creature skill consume mp rate]",
        "[creature skill charge time rate]",
        "[creature skill over charge time rate]",
        "[creature experience amount rate]",
        "[creature physical critical hit]",
        "[creature magical critical hit]",
        "[creature stuck]",
    ]
    .iter()
    .enumerate()
    {
        if let Some(v) = f.number(tag).filter(|&v| v != 0) {
            page.line(&number(s.getStr(0x9c5 + i as i32)?, v as f32)?, WHITE);
        }
    }
    let Some(id) = f.number("[creature species]") else {
        return Ok(());
    };
    let Some(info) = CreatureSkillInfo::load(&a.pvf, id as u32)? else {
        return Ok(());
    };
    let level = level.map(i32::from).unwrap_or(info.start);
    for (i, pair) in info.strings.chunks_exact(2).enumerate() {
        let Some(name) = a.optional_script_text(&pair[0])? else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let title = match (i, info.passive[i]) {
            (0, false) => 0x8a6,
            (0, true) => 0x8d7,
            (_, false) => 0x8c0,
            (_, true) => 0x8d8,
        };
        page.rows += 1;
        page.line(s.getStr(title)?, HINT);
        page.wrap(font, &name, WHITE)?;
        if i == 1 && info.learn > 0 {
            page.line(
                &number(s.getStr(0x8c1)?, info.learn as f32)?,
                if level < info.learn { RED } else { WHITE },
            );
        }
        if !info.passive[i] && info.recovery[i] > 0 {
            page.line(
                &number(
                    s.getStr(if i == 0 { 0x8aa } else { 0x8c7 })?,
                    (info.recovery[i] / 1000) as f32,
                )?,
                WHITE,
            );
        }
        if let Some(template) = a.optional_script_text(&pair[1])? {
            let args: Vec<_> = info.levels[i]
                .iter()
                .map(|&p| value(&info, viewer.level.into(), level, p))
                .collect();
            let count = template.matches("%d").count();
            if let Some(params) = args.get(..count) {
                page.wrap(font, &format_numbers(&template, params)?, BLUE)?;
            }
        }
    }
    Ok(())
}
