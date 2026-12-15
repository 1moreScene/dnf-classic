//! 9C1360、9CD55C 的使用效果和作用对象；只生成说明，不执行消耗或结算。
use super::*;

/// 9C1090 将药剂的属性转换为编号文字，速度保留十分之一的百分数。
fn change(a: &Assets, row: &[String], last: bool) -> Result<String> {
    let id = match row[2].as_str() {
        "physical attack" => 0xfd5,
        "physical defense" => 0xfd6,
        "magical attack" => 0xfd7,
        "magical defense" => 0xfd8,
        "physical equipment defense" => 0xfda,
        "hp max" => 0xfd3,
        "mp max" => 0xfd4,
        "fire resistance" => 0xfdd,
        "water resistance" => 0xfde,
        "dark resistance" => 0xfdf,
        "light resistance" => 0xfe0,
        "all elemental resistance" => 0xfe1,
        "freeze resistance" => 0xfe3,
        "curse resistance" => 0xfe6,
        "hold resistance" => 0xff1,
        "all activestatus resistance" => 0xff2,
        "hp regen speed" => 0xff4,
        "move speed" => 0xff7,
        "attack speed" => 0xff8,
        "cast speed" => 0xff9,
        "hit recovery" => 0xffa,
        "jump power" => 0xffb,
        "physical critical hit" => 0xffc,
        "magical critical hit" => 0x1569,
        "stuck" => 0x1568,
        "stuck resistance" => 0x1583,
        _ => return Ok(String::new()),
    };
    let speed = matches!(id, 0xff7..=0xff9 | 0x1583);
    let mut v = row[1].parse::<f32>()?;
    if speed {
        v *= 0.1;
    }
    let percent = speed || row[0] == "%" || matches!(id, 0xffc | 0x1569 | 0x1568);
    let base = match (v < 0., v.fract() != 0.) {
        (false, false) => 0x1561,
        (true, false) => 0x157d,
        (false, true) => 0x1588,
        (true, true) => 0x1584,
    };
    let format = a
        .strings
        .getStr(base + i32::from(percent) + 2 * i32::from(last))?;
    number(&format.replace("%s", a.strings.getStr(id)?), v)
}

/// 同时包含队伍与自身效果时才逐条标注对象，全部队伍效果使用统一尾行。
pub(super) fn usage(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    f: &ItemFields,
) -> Result<()> {
    let s = &a.strings;
    let mut effects = Vec::new();
    for (tag, name) in [("[hp recovery]", "HP"), ("[mp recovery]", "MP")] {
        if let [op, value, _, target, ..] = f.args(tag) {
            let template = s
                .getStr(if op == "%" { 0x1565 } else { 0x1556 })?
                .replace("%s", name);
            effects.push((number(&template, value.parse()?)?, target == "party"));
        }
    }
    if let [name, level, target, ..] = f.args("[active status recovery]") {
        let id = if name == "all" {
            Some(0x1582)
        } else {
            attributes::status(name)
        };
        if let Some(id) = id {
            let level = level.parse::<i32>()?;
            let label = s.getStr(id)?;
            let line = if level > 0 {
                number(&s.getStr(0x155d)?.replace("%s", label), level as f32)?
            } else {
                s.getStr(0x1557)?.replace("%s", label)
            };
            effects.push((line, target == "party"));
        }
    }
    if let [name, chance, ..] = f.args("[my status]")
        && let Some(id) = attributes::status(name)
    {
        let line = number(
            &s.getStr(0x1558)?.replace("%s", s.getStr(id)?),
            chance.parse()?,
        )?;
        effects.push((line, false));
    }
    if let [ms, target, ..] = f.args("[stat change duration]") {
        let mut changes = f.args("[stat change]").chunks_exact(3).peekable();
        if changes.peek().is_some() {
            let mut line = number(s.getStr(0x155a)?, ms.parse::<f32>()? * 0.001)?;
            while let Some(row) = changes.next() {
                line.push_str(&change(a, row, changes.peek().is_none())?);
            }
            line.push_str(s.getStr(0x155b)?);
            effects.push((line, target == "party"));
        }
    }
    if effects.is_empty() {
        return Ok(());
    }
    let party = effects.iter().any(|e| e.1);
    let personal = effects.iter().any(|e| !e.1);
    page.rows += 1;
    page.line(s.getStr(0x1555)?, WHITE);
    for (mut line, team) in effects {
        if party && personal {
            line.push_str(s.getStr(if team { 0x155c } else { 0x1566 })?);
        }
        page.wrap(font, &line, BLUE)?;
    }
    if party && !personal {
        page.wrap(font, s.getStr(0x1567)?, BLUE)?;
    }
    Ok(())
}
