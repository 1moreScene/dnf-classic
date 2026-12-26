//! 9C3E70 的基础属性、选择属性、镶嵌和套装共用同一输出顺序。
use super::*;
use dnf_game::character::equipment::UpgradeBonuses;

/// 9C49C2..9C6E79、9D46CF..9D5979 的负向属性颜色，按原窗口的 ABGR 顺序保存。
pub(super) const NEGATIVE: u32 = 0xffac8faf;

const MP_RATE: &str = "MP MAX %+.*f%%%%";
const HP_VALUE: &str = "HP MAX %+.*f";
const MP_VALUE: &str = "MP MAX %+.*f";
const STATS: &[(&str, i32, f32)] = &[
    ("[equipment physical attack]", 0x42a, 1.),
    ("[equipment magical attack]", 0x42c, 1.),
    ("[equipment physical defense]", 0x42b, 1.),
    ("[equipment magical defense]", 0x42d, 1.),
    ("[physical attack]", 0x42e, 1.),
    ("[magical attack]", 0x430, 1.),
    ("[physical defense]", 0x42f, 1.),
    ("[magical defense]", 0x431, 1.),
    ("[anti evil]", 0x9c65, 1.),
    ("[hp max]", 0, 1.),
    ("[hp regen speed]", 0x427, 0.6),
    ("[mp max]", 0, 1.),
    ("[mp max rate]", 0, 1.),
    ("[mp regen speed]", 0x428, 3.),
    ("[attack speed]", 0x432, 0.1),
    ("[move speed]", 0x434, 0.1),
    ("[cast speed]", 0x436, 0.1),
    ("[fire resistance]", 0x438, 1.),
    ("[water resistance]", 0x439, 1.),
    ("[light resistance]", 0x43a, 1.),
    ("[dark resistance]", 0x43b, 1.),
    ("[fire attack]", 0x5375, 1.),
    ("[water attack]", 0x5376, 1.),
    ("[dark attack]", 0x5377, 1.),
    ("[light attack]", 0x5378, 1.),
    ("[all elemental resistance]", 0x43c, 1.),
    ("[all activestatus resistance]", 0x43e, 1.),
    ("[piercing resistance]", 0x43f, 1.),
    ("[stuck resistance]", 0x440, 0.1),
    ("[inventory limit]", 0x441, 0.001),
    ("[hit recovery]", 0x442, 1.),
    ("[rigidity]", 0x5379, 1.),
    ("[jump power]", 0x443, 1.),
    ("[physical critical hit]", 0x83b, 1.),
    ("[magical critical hit]", 0x83c, 1.),
    ("[stuck]", 0x44b, -1.),
];

/// 原异常状态表按状态下标同时服务抗性与使用效果。
pub(super) fn status(name: &str) -> Option<i32> {
    [
        "slow",
        "freeze",
        "poison",
        "stun",
        "curse",
        "blind",
        "lightning",
        "stone",
        "sleep",
        "burn",
        "weakness",
        "bleeding",
        "haste",
        "bless",
        "element",
        "confuse",
        "hold",
        "break armor",
    ]
    .iter()
    .position(|&x| x == name)
    .map(|i| 0x149d + i as i32)
}

/// 按原模板与单位产生单条记录。HP、MP 上限是 EXE 内的 EB4B60、EB4B7C 字面量。
pub(super) fn stat(a: &Assets, page: &mut InfoPage, tag: &str, v: f32, color: u32) -> Result<()> {
    if v == 0. {
        return Ok(());
    }
    let line = if let Some(&(_, id, scale)) = STATS.iter().find(|&&(name, _, _)| name == tag) {
        match tag {
            "[hp max]" => number(HP_VALUE, v)?,
            "[mp max rate]" => number(MP_RATE, v)?,
            "[mp max]" => number(MP_VALUE, v)?,
            "[anti evil]" => format!("{} {v:+}", a.strings.getStr(id)?),
            _ => number(a.strings.getStr(id)?, v * scale)?,
        }
    } else if tag == "[room list move speed rate]" {
        number(a.strings.getStr(0x4e36)?, v * 100.)?
    } else if let Some(id) = tag
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(" resistance]"))
        .and_then(status)
    {
        number(
            &a.strings
                .getStr(0x43d)?
                .replace("%s", a.strings.getStr(id)?),
            v,
        )?
    } else {
        return Ok(());
    };
    // 9C6E25 与 9D592F 对 [stuck] 正值取负后使用负向色。基础攻防、四维、
    // 抗魔和负重走各自的颜色分支，不根据格式化结果中的减号决定颜色。
    let negative = match tag {
        "[stuck]" => v > 0.,
        "[hp max]"
        | "[mp max]"
        | "[hp regen speed]"
        | "[mp regen speed]"
        | "[attack speed]"
        | "[move speed]"
        | "[cast speed]"
        | "[fire attack]"
        | "[water attack]"
        | "[light attack]"
        | "[dark attack]"
        | "[hit recovery]"
        | "[rigidity]"
        | "[jump power]"
        | "[physical critical hit]"
        | "[magical critical hit]" => v < 0.,
        _ => tag.ends_with(" resistance]") && v < 0.,
    };
    if a.touch_controls {
        page.stats.push((tag.to_owned(), v));
    }
    page.line(&line, if negative { NEGATIVE } else { color });
    Ok(())
}

/// 9C1750..9C21FF 单件按原顺序保留小数。未掌握重甲、板甲时整组使用惩罚色。
pub(super) fn armor_mastery(
    a: &Assets,
    page: &mut InfoPage,
    viewer: &Viewer,
    fields: &ItemFields,
    item: &Item,
    slot: u8,
) -> Result<()> {
    use dnf_game::character::equipment::ArmorChange;
    let Some((learned, bonus)) =
        ArmorChange::for_item(&a.pvf, viewer.job, slot, fields, item.attribute, |id| {
            viewer.skill_level(id).is_some_and(|level| level > 0)
        })?
    else {
        return Ok(());
    };
    let (title, color) = if let Some(id) = learned {
        let name = skill_name(a, viewer.job, id)?.context("missing armor mastery name")?;
        (format!("[{name}]"), WHITE)
    } else {
        (a.strings.getStr(0xe07)?.to_owned(), NEGATIVE)
    };
    page.rows += 1;
    page.line(&title, color);
    // 9BEE40、9BEE80、9BEEC0 将速度千分数转换为百分数。命中直接用正向加成。
    for (value, template) in [
        (bonus.intelligence, a.strings.getStr(0x430)?),
        (bonus.spirit, a.strings.getStr(0x3a9b)?),
        (bonus.mp_rate, MP_RATE),
        (bonus.mp_regen, a.strings.getStr(0x429)?),
        (bonus.movement * 0.1, a.strings.getStr(0x434)?),
        (bonus.cast * 0.1, a.strings.getStr(0x436)?),
        (bonus.magic_critical, a.strings.getStr(0x83c)?),
        (bonus.strength, a.strings.getStr(0x42e)?),
        (bonus.attack * 0.1, a.strings.getStr(0x432)?),
        (bonus.critical, a.strings.getStr(0x83b)?),
        (bonus.defense, a.strings.getStr(0x42b)?),
        (bonus.vitality, a.strings.getStr(0x42f)?),
        (bonus.recovery, a.strings.getStr(0x442)?),
        (bonus.mp, MP_VALUE),
        (bonus.hp, HP_VALUE),
        (bonus.stuck, a.strings.getStr(0x44b)?),
    ] {
        if value == 0. {
            continue;
        }
        page.line(&format!("  {}", number(template, value)?), color);
    }
    Ok(())
}

/// 装备脚本中每一行技能都有自己的职业下标，公共技能取本人职业。
pub(super) fn skill(
    a: &Assets,
    page: &mut InfoPage,
    viewer: &Viewer,
    owner: &str,
    id: i32,
    level: i32,
    color: u32,
) -> Result<()> {
    let job = JOBS
        .iter()
        .position(|&s| s == owner)
        .map_or(viewer.job, |j| j as u8);
    if let Some(name) = skill_name(a, job, id)? {
        let fmt = a.strings.getStr(0x44f)?.replace("%s", &name);
        page.line(&number(&fmt, level as f32)?, color);
    }
    Ok(())
}

/// 8D718A 解析作用属性、运算符、数值和半径。9BF6E0 与 9D2690 使用各自的字符串表索引。
fn aura(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    args: &[String],
    color: u32,
    full_set: bool,
) -> Result<()> {
    let [attribute, op, amount, radius] = args else {
        anyhow::bail!("invalid [item aura] parameters");
    };
    let id = match attribute.as_str() {
        "physical attack" => 0xcbc,
        "magical attack" => 0xcbd,
        "physical defense" => 0xcbb,
        "magical defense" => 0xcbe,
        "equipment physical attack" => 0xcbf,
        "equipment physical defense" => 0xcc0,
        "equipment magical attack" => 0xcc1,
        "equipment magical defense" => 0xcc2,
        "jump power" => 0xcc3,
        "fire element" => 0xcc4,
        "water element" => 0xcc5,
        "dark element" => 0xcc6,
        "light element" => 0xcc7,
        "all element" => 0xcc8,
        // 8D751D 的 0x1E 与背击暴击、回避抗性均跳转到 9D27FA / 9BF855。
        "hit recovery"
        | "stuck resistance"
        | "physical back attack critical rate"
        | "magical back attack critical rate" => 0xcc9,
        "hp max" => 0xcd6,
        "mp max" => {
            if full_set {
                0xcd7
            } else {
                0x544c
            }
        }
        "move speed" => 0xcd8,
        "attack speed" => 0xcd9,
        "cast speed" => 0xcda,
        "physical critical hit rate" => 0xcdb,
        "magical critical hit rate" => 0xcdc,
        "hp regen rate" => 0xcdd,
        "mp regen rate" => 0xcde,
        "all active status resistance" => 0xcdf,
        _ => return Ok(()),
    };
    let speed = (0xcd8..=0xcda).contains(&id);
    let percent = op != "+";
    let mut value = amount.parse::<f32>()?.trunc();
    if speed && !percent {
        value = (value * 0.1).trunc();
    }
    let template = a
        .strings
        .getStr(id)?
        .replace("%s", if speed || percent { "%%%%" } else { "" });
    let line = format_numbers(&template, &[radius.parse::<i32>()?.into(), value.into()])?;
    page.wrap(font, &line, color)
}

/// 9C3FA8..9C46A9 在对应攻防后分别输出非零整数及百分比，两项独立判断符号和占行。
fn upgrade_lines(
    a: &Assets,
    page: &mut InfoPage,
    tag: &str,
    bonus: UpgradeBonuses,
    color: u32,
) -> Result<()> {
    let (id, value, rate) = match tag {
        "[equipment physical attack]" => (2041, bonus.ignore_attack[0], None),
        "[equipment magical attack]" => (2042, bonus.ignore_attack[1], None),
        "[equipment physical defense]" => (2043, bonus.ignore_defense[0], Some((2045, bonus.flat_reduction[0]))),
        "[equipment magical defense]" => (2044, bonus.ignore_defense[1], Some((2046, bonus.flat_reduction[1]))),
        _ => return Ok(()),
    };
    if value != 0 {
        let line = format_numbers(a.strings.getStr(id)?, &[value.into()])?;
        page.line(&line, if value > 0 { color } else { NEGATIVE });
    }
    if let Some((id, percent)) = rate && percent != 0. {
        let line = number(a.strings.getStr(id)?, percent)?;
        page.line(&line, if percent > 0. { color } else { NEGATIVE });
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum Section {
    Base(Option<u8>, UpgradeBonuses),
    Extra,
    FullSet,
}

/// 只读取当前段，不递归叠加条件、未选项或未激活的套装。
pub(super) fn lines(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    f: &ItemFields,
    viewer: &Viewer,
    color: u32,
    section: Section,
) -> Result<()> {
    // 9C3F20 为主窗预留间距。9C4940 将基础攻防、四维和抗魔与后续特殊属性分组。
    let start = page.rows;
    let base = matches!(section, Section::Base(..));
    if base {
        page.rows += 1;
    }
    let mut grouped = false;
    let mut after_gap = page.rows;
    for &(tag, _, _) in STATS {
        // 9C4DE6：武器的基础攻速已在 9CB179 等处用档位表示，跳过百分比行。
        if matches!(section, Section::Base(Some(9), _)) && tag == "[attack speed]" {
            continue;
        }
        if let Some(n) = f.number(tag) {
            let tint = if base && !grouped {
                if tag == "[anti evil]" && n < 0 {
                    RED
                } else {
                    WHITE
                }
            } else {
                color
            };
            stat(a, page, tag, n as f32, tint)?;
        }
        if let Section::Base(Some(_), bonus) = section {
            upgrade_lines(a, page, tag, bonus, color)?;
        }
        if tag == "[anti evil]" {
            grouped = true;
            if base && page.rows > start + 1 {
                page.rows += 1;
                after_gap = page.rows;
            }
        }
        if tag == "[all elemental resistance]" {
            for field in &f.0 {
                if field
                    .tag
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(" resistance]"))
                    .and_then(status)
                    .is_some()
                    && let Some(n) = f.number(&field.tag)
                {
                    stat(a, page, &field.tag, n as f32, color)?;
                }
            }
        }
        if tag == "[jump power]"
            && let Some(i) = [
                "[fire element]",
                "[water element]",
                "[light element]",
                "[dark element]",
            ]
            .iter()
            .position(|&v| v == f.value("[elemental property]"))
        {
            page.line(a.strings.getStr(0x444 + i as i32)?, color);
        }
    }
    for field in f.0.iter().filter(|entry| entry.tag == "[skill levelup]") {
        for row in field.values.chunks_exact(3) {
            skill(
                a,
                page,
                viewer,
                &row[0],
                row[1].parse()?,
                row[2].parse()?,
                color,
            )?;
        }
    }
    if let Some(field) = f.field("[item aura]") {
        aura(
            a,
            font,
            page,
            &field.values,
            color,
            matches!(section, Section::FullSet),
        )?;
    }
    if let Some(rate) = f.args("[room list move speed rate]").first() {
        stat(a, page, "[room list move speed rate]", rate.parse()?, color)?;
    }
    // 9C7BF9 后面无属性时撤回末尾预留行。
    if base && page.rows == after_gap {
        page.rows -= 1;
    }
    Ok(())
}
