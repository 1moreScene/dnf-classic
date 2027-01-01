//! 9C0FB0、9C2210 和 9C7D40 的宠物装备、普通技能与终结技能。
use super::*;
use dnf_game::{
    creature::{skill_mp, skill_value},
    inventory::ArtifactBonuses,
};
use dnf_pvf::equipment::{CreatureGrowth, CreatureSkillInfo};

/// 9C83B0 和 9C8728 分别显示整数 MP 修正与保留两位的蓄气秒数修正。
fn skill_line(page: &mut InfoPage, a: &Assets, string: i32, base: i32, rate: f32) -> Result<()> {
    let mut text = number(a.strings.getStr(string)?, base as f32)?;
    let delta = f64::from(base) * f64::from(rate) * 0.01;
    let (delta, fmt) = if string == 0x8a7 {
        (delta.trunc(), 0x8a8)
    } else {
        (delta, 0x8ab)
    };
    if delta != 0. {
        text += &format_numbers(a.strings.getStr(fmt + i32::from(delta > 0.))?, &[delta])?;
    }
    page.line(&text, if delta == 0. { WHITE } else { 0xff1eff96 });
    Ok(())
}

/// 9C261C..9C27DC 以实例为准，远端穿戴回落到 USERINFO，预览则使用 CRE 初始等级。
pub(super) fn lines(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    f: &ItemFields,
    viewer: &Viewer,
    hit: &ItemHover,
) -> Result<()> {
    let s = &a.strings;
    // 9C0FB0 取已解析的十项参数，保留 8DBF6B..8DC0B7 的小数精度和负值取整。
    let catalog = a.equipped_catalog()?;
    if let Some(p) = hit
        .item
        .as_ref()
        .and_then(|item| catalog.0.get(&item.id))
        .and_then(|e| e.parameters.as_ref())
        .and_then(|p| p.creature.as_ref())
    {
        if p.minimum_level > 1 {
            page.line(&number(s.getStr(0x8c4)?, p.minimum_level as f32)?, WHITE);
        }
        for (i, v) in [
            p.physical_attack as f32,
            p.magical_attack as f32,
            p.skill_consume_mp_rate,
            p.skill_charge_time_rate,
            p.skill_over_charge_time_rate,
            p.experience_amount_rate,
            p.physical_critical_hit,
            p.magical_critical_hit,
            p.stuck,
            p.piercing as f32,
        ]
        .into_iter()
        .enumerate()
        {
            if v != 0. {
                page.line(&number(s.getStr(0x9c5 + i as i32)?, v)?, WHITE);
            }
        }
    }
    let Some(id) = f.number("[creature species]") else {
        return Ok(());
    };
    let Some(info) = CreatureSkillInfo::load(&a.pvf, id as u32)? else {
        return Ok(());
    };
    let equipped = hit.space == 3 && hit.slot == 19;
    let owned = equipped || hit.space == 7 && hit.context == 3;
    let record = hit
        .item
        .as_ref()
        .filter(|_| owned && f.number("[sub type]") == Some(0))
        .and_then(|item| viewer.creatures.get(&item.additional));
    let level = record
        .map(|r| r.level)
        .or_else(|| viewer.creature_level.filter(|_| equipped))
        .map(i32::from)
        .unwrap_or(info.start);
    if let Some(record) = record {
        let rules = CreatureGrowth::load(&a.pvf)?;
        let exp = crate::game_ui::creature_inventory::experience_tenths(record, &rules) / 10;
        page.line(&number(s.getStr(0x89e)?, level as f32)?, WHITE);
        page.line(&number(s.getStr(0x8a3)?, exp as f32)?, WHITE);
        page.line(
            &format_numbers(
                s.getStr(0x899)?,
                &[f64::from(record.stomach), f64::from(rules.maximum_fill)],
            )?,
            WHITE,
        );
    }
    // 9C288A..9C29DC 按 CRE 允许的颜色拼接，角色身上是否已有该装备不影响本行。
    let mut colors = Vec::new();
    for (i, enabled) in info.artifact_slots.into_iter().enumerate() {
        if enabled {
            colors.push(s.getStr(0x89b + i as i32)?);
        }
    }
    if !colors.is_empty() {
        page.line(&format!("{} {}", colors.join(","), s.getStr(0x89a)?), WHITE);
    }
    let owner = i32::from(viewer.level);
    let bonuses = ArtifactBonuses::collect_slots(
        catalog,
        &a.pvf,
        &info,
        level.try_into()?,
        viewer.equipped.iter().map(|w| (w.slot, w.id)),
    )?;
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
        if !info.passive[i] && info.mp[i] != 0 {
            let base = skill_mp(&a.pvf, &info, i, level, owner, &ArtifactBonuses::default())?;
            skill_line(page, a, 0x8a7, base, bonuses.skill_consume_mp_rate)?;
        }
        if !info.passive[i] && info.recovery[i] > 0 {
            let (label, rate) = if i == 0 {
                (0x8aa, bonuses.skill_charge_time_rate)
            } else {
                (0x8c7, bonuses.skill_over_charge_time_rate)
            };
            skill_line(page, a, label, info.recovery[i] / 1000, rate)?;
        }
        if let Some(template) = a.optional_script_text(&pair[1])? {
            let count = template.matches("%d").count();
            let args: Option<Vec<_>> = (0..count)
                .map(|index| skill_value(&info, i, index, level, owner).map(f64::from))
                .collect();
            if let Some(params) = args {
                page.wrap(font, &format_numbers(&template, &params)?, BLUE)?;
            }
        }
    }
    // 9CE83E..9CE877 只在通过 19 号槽类型和实例号查得试用标记时追加这一行。
    if record.is_some_and(|r| r.trial()) {
        page.rows += 1;
        page.line(s.getStr(2246)?, 0xff3232ff);
    }
    Ok(())
}
