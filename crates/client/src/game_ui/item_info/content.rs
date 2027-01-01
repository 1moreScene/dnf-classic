//! 9CA440 读取脚本、当前实例与本人穿戴，按条件向详情和套装窗口提交行。
use dnf_game::jobs::constants::job;
use super::*;
use crate::{
    game_ui::{info::decimal, skill_info::skill_script, window},
    help::format_numbers,
};
use dnf_pvf::{
    equipment::{Catalog, Equipment, ItemFields, JOBS},
    skill::SkillDocument,
};
mod attributes;
mod creature;
mod effects;
mod sets;

const WHITE: u32 = 0xffffffff;
const BLUE: u32 = 0xffedd568;
const HINT: u32 = 0xfffab65e;
const RED: u32 = 0xff3232ff;
const GRAY: u32 = 0xff808080;
const GREEN: u32 = 0xff1eff78;
// 9CA251 仅在装备实例查到附魔能力时传给 9C3E70，按小端 RGBA 绘制。
const ENCHANT: u32 = 0xffa1ed68;

/// 483960 的颜色表和 483AF0 的装扮、宠物分支。颜色按 COLORREF 提交。
pub(crate) fn rarity(value: i32, special: bool) -> u32 {
    // 483B1B 的等值分支将 0x00FEB9B4 加到 0xFF00B1FF，结果与普通稀有品级相同。
    if special && value != 2 {
        return 0xff00b1ff;
    }
    match value {
        1 => BLUE,
        2 => 0xffff6bb3,
        3 => 0xfff000ff,
        4 => 0xff00b1ff,
        5 => 0xff6666ff,
        _ => WHITE,
    }
}

/// 详情标题和物品目录共用 483960 / 483AF0 的品级色及装扮、宠物部位判断。
pub(crate) fn name_color(fields: &ItemFields, slot: Option<u8>) -> u32 {
    rarity(
        fields.number("[rarity]").unwrap_or_default(),
        matches!(slot, Some(0..=8 | 19)),
    )
}

/// 460B61..460BB3 从装备实例读取强化等级，D20128 为原始名称模板。
pub(crate) fn instance_name(a: &Assets, f: &ItemFields, slot: Option<u8>, attribute: u8) -> Result<String> {
    let name = text(a, f, "[name]")?;
    if matches!(slot, Some(0..=8)) {
        return Ok(a.shop_language()?.lookup(&name).unwrap_or(name));
    }
    let upgrade = attribute & 31;
    if matches!(slot, Some(9..=18)) && upgrade > 0 {
        return Ok(format!("+{upgrade} {name}"));
    }
    Ok(name)
}

/// 语言表中副名等可选条目允许不存在，未挂载整张表则报错。
fn text(assets: &Assets, fields: &ItemFields, tag: &str) -> Result<String> {
    match fields.field(tag).and_then(|f| f.text.as_ref()) {
        Some(value) => Ok(assets.optional_script_text(value)?.unwrap_or_default()),
        None => Ok(String::new()),
    }
}

/// 44A260 选择有效小数位，再按客户端两次百分号转义和数字正负号排版。
fn number(template: &str, value: f32) -> Result<String> {
    let places = decimal(value, 2)
        .split_once('.')
        .map_or(0, |(_, v)| v.len());
    let fmt = template.replace(".*f", &format!(".{places}f"));
    Ok(format_numbers(&fmt, &[value.into()])?.replace("%%", "%"))
}

/// 技能名沿职业 LST 回查技能脚本，避免使用物品说明中的描述猜技能。
pub(crate) fn skill_name(assets: &Assets, job: u8, id: i32) -> Result<Option<String>> {
    if let Some(raw) = skill_script(assets, u32::from(job), id)?
        && let Some(name) = SkillDocument::name(&raw)?
    {
        return assets.optional_script_text(&name);
    }
    Ok(None)
}

/// 9CAAAF、9D6D82 在实际名称和副名之后空一行。
fn header(page: &mut InfoPage, font: &mut Font, name: &str, name2: &str, color: u32) -> Result<()> {
    page.wrap(font, name, color)?;
    if !name2.is_empty() {
        page.wrap(font, name2, color)?;
    }
    page.rows += 1;
    Ok(())
}

/// 9CE0F8 普通说明优先；简详文本和参数说明各自保留独立作用域。
fn explain(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    f: &ItemFields,
    tags: [&str; 2],
    detailed: bool,
    color: u32,
) -> Result<bool> {
    let brief = text(a, f, tags[0])?;
    let full = text(a, f, tags[1])?;
    let toggle = !brief.is_empty() && !full.is_empty();
    let selected = if detailed && toggle || brief.is_empty() {
        full
    } else {
        brief
    };
    if !selected.is_empty() {
        page.wrap(font, &selected, color)?;
    }
    if toggle && !a.touch_controls {
        page.rows += 1;
        page.wrap(
            font,
            &window::title(a, if detailed { 0x158d } else { 0x158c }, a.key_name(18)?)?,
            WHITE,
        )?;
    }
    Ok(toggle)
}

/// 9CAB92、9CAF9B 把单件重量和回收价放到同一行。装扮和宠物不显示回收价。
fn weight_and_price(
    a: &Assets,
    page: &mut InfoPage,
    f: &ItemFields,
    item: &Item,
    slot: Option<u8>,
    store_price: Option<u32>,
) -> Result<()> {
    if let Some(grams) = f.number("[weight]").filter(|&g| g != 0) {
        page.add(&format!("{}kg", decimal(grams as f32 * 0.001, 3)), WHITE, 0);
    }
    if let Some(price) = store_price {
        let digits = crate::game_ui::item_inventory::currency_number(price);
        page.add(&format!("{digits}{}", a.strings.getStr(0x1a8)?), WHITE, 2);
        page.rows += 1;
    } else if !matches!(slot, Some(0..=8 | 19)) {
        let table = a.price_table()?;
        if let Some(value) = dnf_game::item::sale_price(table, f, item.durability) {
            let digits = crate::game_ui::item_inventory::currency_number(value);
            page.add(&format!("{digits}{}", a.strings.getStr(0x1a8)?), WHITE, 2);
        }
        page.rows += 1;
    }
    Ok(())
}

/// 1160DA0 按穿戴部位索引查名称。
pub(in crate::game_ui) fn part(slot: u8) -> i32 {
    match slot {
        0..=7 => 0x3da + i32::from(slot),
        8 => 0xdac,
        9..=18 => 0x3e2 + i32::from(slot - 9),
        _ => 0xc4e + i32::from(slot - 19),
    }
}

/// 9CB124 的职业武器名称表，男女神枪手共用同组武器。
pub(in crate::game_ui) fn weapon_type(job: usize, sub: i32) -> i32 {
    [0x3ec, 0x3f2, 0x3f8, 0x3fd, 0xdfc, 0x3f8][job] + sub
}

/// 9CB124 按 EQU 子类取防具材质名称。
pub(in crate::game_ui) fn armor_type(sub: i32) -> i32 {
    0x402 + sub
}

/// 9CB124 和 9BEF00 按实际职业和子类取武器、护甲、攻击速度及当前耐久。
fn equipment(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    f: &ItemFields,
    item: &Item,
    slot: u8,
) -> Result<()> {
    let s = &a.strings;
    let job = JOBS.iter().position(|&j| j == f.value("[usable job]"));
    let sub = f.number("[sub type]").unwrap_or_default();
    if slot == 9
        && let Some(job) = job
    {
        page.add(s.getStr(weapon_type(job, sub))?, WHITE, 0);
        page.add(s.getStr(part(slot))?, WHITE, 2);
        page.rows += 1;
        let mut rate = f.number("[attack speed]").unwrap_or_default();
        if job::is_gunner(job as i32) {
            let gun = dnf_pvf::particle::GunInfo::load(&a.pvf, sub.try_into()?)?;
            rate = (1000 + rate) * gun.integers[9] / 1000 - 1000;
        }
        let speed = match rate {
            100.. => 0x3c5,
            30..=99 => 0x3c6,
            -29..=29 => 0x3c7,
            -99..=-30 => 0x3c8,
            _ => 0x3c9,
        };
        let label = if job::is_gunner(job as i32) { 0x409 } else { 0x40a };
        page.line(&s.getStr(label)?.replace("%s", s.getStr(speed)?), WHITE);
        // 9CB26F 按武器所属职业与子类读取 CHR 的四项倍率，先乘百分比再舍入。
        let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, job as u8)?;
        if let Some(row) = doc
            .weapon_skill_info
            .as_ref()
            .and_then(|rows| rows.get(sub as usize))
        {
            let rates = row.parameters.map(|v| {
                dnf_game::physics::round_coordinate((f64::from(v as f32) * 100. - 100.) as f32)
            });
            for (index, mods) in rates.chunks_exact(2).enumerate() {
                if mods == [0, 0] {
                    continue;
                }
                let mut line = s.getStr(0x83d + index as i32)?.to_owned();
                if mods[0] != 0 {
                    line.push_str(&number(" MP%+d%%%%", mods[0] as f32)?);
                }
                if mods[1] != 0 {
                    line.push_str(&number(s.getStr(0x83f)?, mods[1] as f32)?);
                }
                page.wrap(font, &line, WHITE)?;
            }
        }
    } else if (11..=15).contains(&slot) {
        page.add(s.getStr(armor_type(sub))?, WHITE, 0);
        page.add(s.getStr(part(slot))?, WHITE, 2);
        page.rows += 1;
    } else if (20..=22).contains(&slot) {
        page.line(
            &format!(
                "{} {}",
                s.getStr(0x887 + i32::from(slot))?,
                s.getStr(0x89a)?
            ),
            WHITE,
        );
    } else if matches!(slot, 10 | 16..=18) {
        page.add(s.getStr(part(slot))?, WHITE, 2);
        page.rows += 1;
    }
    if let Some(max) = f.number("[durability]").filter(|&v| v > 0) {
        let line = format_numbers(s.getStr(0x40b)?, &[item.durability.into(), max.into()])?;
        page.add(&line, if item.durability == 0 { RED } else { WHITE }, 0);
    }
    Ok(())
}

/// 9CEC60/9CEC88 的类别表。消耗、投掷与设置在同一行右侧提交冷却。
fn stackable(a: &Assets, page: &mut InfoPage, f: &ItemFields) -> Result<()> {
    let (label, cooldown) = match f.value("[stackable type]") {
        "[waste]" | "[unlimited waste]" | "[expert town potion]" => (0x410, Some(0x411)),
        "[throw]" => (0x412, Some(0x413)),
        "[set]" => (0x414, Some(0x415)),
        "[material]" | "[material expert job]" => (0x416, None),
        "[recipe]" => (0x417, None),
        "[legacy]" => (0x418, None),
        "[quest]" => (0x419, None),
        "[avatar jewel]" => (0xa45a, None),
        _ => return Ok(()),
    };
    page.add(a.strings.getStr(label)?, WHITE, 0);
    if let Some(key) = cooldown
        && let Some(ms) = f.number("[cool time]")
    {
        page.add(
            &number(a.strings.getStr(key)?, ms as f32 * 0.001)?,
            WHITE,
            2,
        );
    }
    page.rows += 1;
    Ok(())
}

/// 9CB6DD..9CC164 结合当前封装、等级和职业输出限制。
fn requirements(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    f: &ItemFields,
    item: &Item,
    viewer: &Viewer,
    (equipment, quality): (Option<&Equipment>, Option<usize>),
) -> Result<()> {
    let s = &a.strings;
    let slot = equipment.map(|equ| equ.slot);
    let attach = match f.value("[attach type]") {
        "[trade]" => Some(0x40c),
        "[trade delete]" => Some(0x40d),
        "[sealing]" if item.sealed == 1 => Some(0x40e),
        "[sealing]" => Some(0x40f),
        _ => None,
    };
    // 9CB694 不推进行号，交易限制与耐久共行。堆叠物品的限制和上限各占一行。
    if let Some(key) = attach
        && !matches!(slot, Some(0..=8))
        && !(slot == Some(19) && f.number("[sub type]").unwrap_or_default() != 0)
    {
        page.add(s.getStr(key)?, WHITE, 2);
        if slot.is_none() {
            page.rows += 1;
        }
    }
    if slot.is_some() {
        page.rows += 1;
    } else if let Some(limit) = f.number("[stack limit]").filter(|&v| v != 1_000_000) {
        page.add(&number(s.getStr(0x15c3)?, limit as f32)?, WHITE, 2);
        page.rows += 1;
    }
    // 9CBB9F 的 +184 取文字，+188 按 D1FACC 的五个 COLORREF 标色。左侧可以同时显示等级。
    if let Some(index) = quality {
        let color = [0xff9bc8e6, 0xff9bc8e6, 0xffedd568, 0xff00f2ff, 0xff00f2ff][index];
        page.add(s.getStr(0x6d6 + index as i32)?, color, 2);
    }
    if let Some(level) = f.number("[minimum level]").filter(|&n| n > 1) {
        page.line(
            &number(s.getStr(0xbb8)?, level as f32)?,
            if i32::from(viewer.equip_level(a,item.id)?) < level {
                RED
            } else {
                WHITE
            },
        );
    } else if quality.is_some() {
        page.rows += 1;
    }
    let jobs = f.args("[usable job]");
    let allowed = equipment.map_or_else(
        || {
            jobs.iter()
                .any(|j| j == "[all]" || JOBS.get(viewer.job as usize) == Some(&j.as_str()))
        },
        |equ| equ.allows_job(viewer.job),
    );
    let mut names = Vec::new();
    for j in jobs {
        if let Some(i) = JOBS.iter().position(|&tag| tag == j) {
            names.push(s.getStr(0x59fe + i as i32)?);
        }
    }
    if !names.is_empty() {
        if let Some(slot @ 0..=8) = slot {
            page.add(s.getStr(part(slot))?, WHITE, 2);
        }
        page.wrap(
            font,
            &s.getStr(0x41c)?.replace("%s", &names.join(", ")),
            if allowed { WHITE } else { RED },
        )?;
    }
    // 9CC07C 查本职业技能；职业不符时 9CC0D0 按原职业表顺序查首个允许职业的名称。
    if let Some(equ) = equipment
        && let Some(id) = equ.required_skill()
        && let Some(job) = allowed
            .then_some(viewer.job)
            .or_else(|| (0..JOBS.len() as u8).find(|&job| equ.allows_job(job)))
        && let Some(name) = skill_name(a, job, id)?
    {
        let satisfied = allowed
            && (viewer.skill_levels.is_none() || viewer.skill_level(id).is_some_and(|n| n > 0));
        page.wrap(
            font,
            &s.getStr(0x41d)?.replace("%s", &name),
            if satisfied { WHITE } else { RED },
        )?;
    }
    Ok(())
}

/// 9CC1FF 调用 9C9E50，基础属性后空一行显示异界气息说明或当前实例的异次元属性。
fn amplification(
    a: &mut Assets,
    font: &mut Font,
    page: &mut InfoPage,
    fields: &ItemFields,
    item: &Item,
    slot: u8,
) -> Result<()> {
    let option = item.enhance_type;
    if dnf_game::inventory::is_unpurified(option) {
        page.rows += 1;
        page.wrap(font, a.strings.getStr(0x5339)?, 0xff0000ff)?;
    } else if (1..=4).contains(&option) {
        let (_, value) = a.equipment_rules()?.amplification.bonus(
            fields,
            slot,
            item.attribute,
            option,
            item.enhance_value,
        )?;
        let name = a.strings.getStr(0x5339 + i32::from(option))?;
        // 9C9F7B 使用 EB4CFC 的宽字符串格式。
        page.rows += 1;
        page.wrap(font, &format!("{name} + {value}"), 0xfff000ff)?;
    }
    Ok(())
}

/// 9CC332..9CC67B 的选择属性来自装扮实例，不能把可选列表全部加到当前物品。
fn avatar(
    a: &Assets,
    page: &mut InfoPage,
    catalog: &Catalog,
    item: &Item,
    viewer: &Viewer,
    preview: bool,
) -> Result<()> {
    let Some(avatar) = catalog.get(item.id)?.avatar.as_ref() else {
        return Ok(());
    };
    if preview && !avatar.select_ability.is_empty() {
        // 领取确认前尚无实例，序号零本身是有效选项。
        page.line(a.strings.getStr(378)?, HINT);
    } else if let Some(choice) = avatar.select_ability.get(usize::from(item.durability)) {
        page.line(a.strings.getStr(0x420)?, HINT);
        let line = crate::game_ui::avatar_ability::option_name(a, choice, viewer.job)?;
        page.line(&line, WHITE);
    } else if avatar.select_ability.is_empty() {
        page.line(a.strings.getStr(0x41f)?, HINT);
    }
    // 预览显示领取时的期限，已入包物品仍使用频道下发的剩余秒数。
    let remaining = if preview {
        let days = avatar
            .integers
            .get("[usable period]")
            .map(|&d| i64::from(d) * 86400);
        let limit = avatar.integers.get("[expiration date]").filter(|&&t| t > 0);
        let seconds = if let Some(&end) = limit {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            Some(days.unwrap_or(i64::MAX).min(i64::from(end) - now as i64))
        } else {
            days
        };
        if seconds.is_some_and(|s| s <= 0) {
            return Ok(());
        }
        seconds.unwrap_or(0).try_into()?
    } else {
        item.additional
    };
    let remaining = match remaining {
        0 => a.strings.getStr(0x423)?.to_owned(),
        n if n >= 86400 => number(a.strings.getStr(0x421)?, (n / 86400) as f32)?,
        n => number(a.strings.getStr(0x422)?, (n / 3600) as f32)?,
    };
    page.rows += 1;
    page.line(&remaining, WHITE);
    Ok(())
}

/// 9CE085..9CE60E 对已开孔的装扮及徽章按孔位掩码逐项输出。
fn sockets(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    catalog: &Catalog,
    item: &Item,
    hit: &ItemHover,
    viewer: &Viewer,
) -> Result<()> {
    // 9C0C00 的 COLORREF 与 9C1420 的标签顺序相同，组合色逐位列出。
    const COLORS: [u32; 5] = [0xff3232ff, 0xff00f2ff, 0xff4eff41, 0xffffb11b, 0xfffff8ae];
    let jewel_item = catalog.1.jewels.get(&item.id);
    if let Some(j) = jewel_item {
        page.line(a.strings.getStr(0xa459)?, WHITE);
        for (i, color) in COLORS.into_iter().enumerate() {
            if j.mask & (1 << i) != 0 {
                page.line(a.strings.getStr(0xa449 + i as i32)?, color);
            }
        }
    }
    let mut any = false;
    for cell in dnf_pvf::equipment::avatar_sockets(&item.avatar_sockets)? {
        if cell.mask == 0 || !cell.mask.is_power_of_two() || cell.mask > 16 {
            continue;
        }
        let index = cell.mask.trailing_zeros();
        let name = a.strings.getStr(0xa449 + index as i32)?;
        page.rows += 1;
        page.line(&format!("[{name}]"), COLORS[index as usize]);
        any = true;
        let id = cell.jewel;
        if id == 0 {
            page.line(a.strings.getStr(0xa447)?, 0xff8c8c8c);
        } else {
            let jewel = catalog.item_info(&a.pvf, id)?;
            page.wrap(font, &text(a, &jewel, "[name]")?, GREEN)?;
            if let Some(enchant) = jewel.field("[enchant]") {
                attributes::lines(
                    a,
                    font,
                    page,
                    &enchant.children,
                    viewer,
                    GREEN,
                    attributes::Section::Extra,
                )?;
            }
        }
    }
    if any {
        page.rows += 1;
    }
    if !a.touch_controls && (jewel_item.is_some() || (any && hit.context == 2)) {
        for id in [0xa45e, 0xa45f] {
            page.line(a.strings.getStr(id)?, 0xff00f0ff);
        }
    }
    Ok(())
}

/// 9CE892..9CE9CE 和 9C22F0 按发奖顺序展开子包，保留每行的物品名与件数。
fn package_contents(
    a: &Assets,
    font: &mut Font,
    page: &mut InfoPage,
    catalog: &Catalog,
    id: u32,
) -> Result<()> {
    use crate::game_ui::cash_shop::product_name;
    use dnf_game::inventory::cash_shop::{Grant, expand_package};
    use dnf_protocol::cash_shop::CashSelection;

    let mut grants = Vec::new();
    expand_package(
        &a.pvf,
        catalog,
        Grant { id, count: 1, days: 0 },
        &mut Vec::new(),
        &mut CashSelection::normal(id),
        &mut grants,
    )?;
    page.rows += 1;
    page.line(a.strings.getStr(20020)?, WHITE);
    let template = a.strings.getStr(20021)?;
    for grant in grants {
        let line = template
            .replace("%s", &product_name(a, grant.id)?)
            .replace("%d", &grant.count.to_string());
        page.wrap(font, &line, WHITE)?;
    }
    Ok(())
}

/// A28E10 的旧礼包用 126 号窗。127 号窗先读 STK，再由 Citris.dll 6710118F 补查帧号。
fn package_preview(a: &Assets, fields: &ItemFields, id: u32) -> Result<Option<SpriteRef>> {
    // A28F48 和 A28F74 的两套在售礼包共用帧序，木偶剧团的子包不作为商品出售。
    const FRAMES: [i32; 10] = [4, 5, 2, 3, 0, 1, 6, 7, 8, 9];
    let (path, frame) = match id {
        74..=83 => ("interface/cashshop/choosukavatar.img", FRAMES[(id - 74) as usize]),
        112 | 115 | 117 | 119 | 121 | 123 | 125 | 127 | 129 | 131 => (
            "interface/cashshop/2008childrensdayeventavatar.img",
            FRAMES[((id - 112) / 2) as usize],
        ),
        _ => {
            if let Some(image) = fields.avatar_package_preview()? {
                return Ok(Some(SpriteRef { path: image.path, frame: image.frame }));
            }
            let Some(&frame) = a.shop_language()?.previews.get(&id) else {
                return Ok(None);
            };
            ("interface/cashshop/citris_pkg_preview.img", frame)
        }
    };
    Ok(Some(SpriteRef { path: path.to_owned(), frame }))
}

/// 9CA440 主说明直接使用当前档案和当前实例，无网络请求。
pub(super) fn populate(
    a: &mut Assets,
    font: &mut Font,
    item: &Item,
    hit: &ItemHover,
    viewer: &Viewer,
    detailed: bool,
) -> Result<ItemInfoReport> {
    let catalog = a.equipment()?;
    let mut f = catalog.item_info(&a.pvf, item.id)?;
    let equ = catalog.0.get(&item.id);
    let slot = equ.map(|e| e.slot);
    let quality = if let Some(slot) = slot {
        a.equipment_rules()?
            .variation
            .apply(&mut f, item.id, slot, item.additional)?
    } else {
        None
    };
    let name = if let Some(name) = super::creature_text(a, item.id, "name")? {
        name
    } else if hit.cash_product() {
        crate::game_ui::cash_shop::product_name(a, item.id)?
    } else {
        instance_name(a, &f, slot, item.attribute)?
    };
    let mut page = InfoPage::default();
    let color = name_color(&f, slot);
    header(&mut page, font, &name, &text(a, &f, "[name2]")?, color)?;
    weight_and_price(a, &mut page, &f, item, slot, hit.store_price)?;
    if let Some(slot) = slot {
        equipment(a, font, &mut page, &f, item, slot)?;
    } else {
        stackable(a, &mut page, &f)?;
    }
    requirements(a, font, &mut page, &f, item, viewer, (equ, quality))?;
    let upgrade = if let Some(slot) = slot {
        a.equipment_rules()?.upgrade_bonuses(&a.pvf, &catalog, item.id, slot, &f, item.attribute)?
    } else {
        Default::default()
    };
    attributes::lines(
        a,
        font,
        &mut page,
        &f,
        viewer,
        BLUE,
        attributes::Section::Base(slot, upgrade),
    )?;
    if let Some(slot @ 9..=18) = slot {
        amplification(a, font, &mut page, &f, item, slot)?;
    }
    // 9CA509..9CA537 按穿戴实例判断。背包、商店或奖励预览中的同编号副本不算。
    if let Some(slot @ 11..=15) = slot
        && hit.space == 3
        && hit.slot == u16::from(slot)
        && viewer.skill_levels.is_some()
        && viewer
            .equipped
            .iter()
            .any(|w| w.slot == slot && w.id == item.id)
    {
        attributes::armor_mastery(a, &mut page, viewer, &f, item, slot)?;
    }
    if let Some(enchant) = f.field("[enchant]") {
        attributes::lines(
            a,
            font,
            &mut page,
            &enchant.children,
            viewer,
            BLUE,
            attributes::Section::Extra,
        )?;
    }
    if item.enchant != 0 && catalog.1.stackables.contains_key(&item.enchant) {
        let card = catalog.item_info(&a.pvf, item.enchant)?;
        if let Some(enchant) = card.field("[enchant]") {
            attributes::lines(
                a,
                font,
                &mut page,
                &enchant.children,
                viewer,
                ENCHANT,
                attributes::Section::Extra,
            )?;
        }
    }
    if matches!(slot, Some(0..=8)) {
        sockets(a, font, &mut page, &catalog, item, hit, viewer)?;
        avatar(
            a,
            &mut page,
            &catalog,
            item,
            viewer,
            matches!(hit.context, PACKAGE_ITEM | CASH_TRIAL),
        )?;
    }
    if matches!(slot, Some(19..=22))
        || equ.and_then(|e| e.parameters.as_ref()).is_some_and(|p| p.creature.is_some())
    {
        creature::lines(a, font, &mut page, &f, viewer, hit)?;
    }
    effects::usage(a, font, &mut page, &f)?;
    if slot == Some(19) && f.number("[sub type]") == Some(1) {
        page.wrap(font, a.strings.getStr(0x8c5)?, HINT)?;
    }
    let description = match super::creature_text(a, item.id, "explain")? {
        Some(description) => description,
        None => text(a, &f, "[explain]")?,
    };
    if !description.is_empty() {
        let description = if hit.cash_product() {
            a.shop_language()?.lookup(&description).unwrap_or(description)
        } else {
            description
        };
        page.wrap(font, &description, BLUE)?;
    } else {
        explain(
            a,
            font,
            &mut page,
            &f,
            ["[basic explain]", "[detail explain]"],
            detailed,
            BLUE,
        )?;
    }
    if !matches!(slot, Some(0..=8)) {
        sockets(a, font, &mut page, &catalog, item, hit, viewer)?;
    }
    let mut preview = None;
    if hit.cash_product()
        && catalog.1.stackables.get(&item.id).is_some_and(|s| s.kind == "[cera package]")
    {
        package_contents(a, font, &mut page, &catalog, item.id)?;
        if hit.cash_slot == Some(CashSlot::Card) {
            preview = package_preview(a, &f, item.id)?;
        }
    }
    let flavor = text(a, &f, "[flavor text]")?;
    if !flavor.is_empty() {
        page.rows += 1;
        page.wrap(font, &flavor, 0xff969696)?;
    }
    if !a.touch_controls && hit.context <= 1
        && matches!(
            f.value("[stackable type]"),
            "[waste]" | "[quest receive]" | "[unlimited waste]"
        )
    {
        page.rows += 1;
        page.add(a.strings.getStr(0x424)?, HINT, 1);
        page.rows += 1;
    }
    if hit.context == MAIL_ITEM || (hit.context == 23 && hit.pending) {
        page.add(a.strings.getStr(0x807)?, HINT, 1);
    }
    let set = sets::build(a, font, &catalog, &f, hit, viewer, detailed)?;
    Ok(ItemInfoReport {
        id: item.id,
        equipment: slot.is_some(),
        detailed,
        page,
        set,
        package_preview: preview,
        cursor_alpha: 255,
    })
}

/// 只比较说明窗实际列出的同类属性，沿用原文案的百分比、单位和正负号。
pub(super) fn compare(a: &Assets, selected: &InfoPage, worn: &InfoPage) -> Result<InfoPage> {
    let mut delta = std::collections::BTreeMap::<&str, f32>::new();
    for (tag, value) in &selected.stats {
        *delta.entry(tag).or_default() += value;
    }
    for (tag, value) in &worn.stats {
        *delta.entry(tag).or_default() -= value;
    }
    let mut page = InfoPage::default();
    for (tag, difference) in delta {
        let increase = if tag == "[stuck]" { difference < 0. } else { difference > 0. };
        attributes::stat(a, &mut page, tag, difference, if increase { GREEN } else { RED })?;
    }
    Ok(page)
}

/// 镶嵌面板和替换确认使用真实徽章的附加属性，缺少附加行时显示物品名。
pub(in crate::game_ui) fn gem_text(scene: &Scene, a: &Assets, font: &mut Font, id: u32) -> Result<String> {
    if id == 0 {
        return Ok(a.strings.getStr(0xa447)?.to_owned());
    }
    let fields = a.equipped_catalog()?.item_info(&a.pvf, id)?;
    if let Some(enchant) = fields.field("[enchant]") && let Some(viewer) = &scene.items.viewer {
        let mut page = InfoPage::default();
        attributes::lines(a, font, &mut page, &enchant.children, viewer, GREEN, attributes::Section::Extra)?;
        let lines: Vec<_> = page.entries().map(|(_, value, _, _)| value).collect();
        if !lines.is_empty() { return Ok(lines.join("  ")); }
    }
    instance_name(a, &fields, None, 0)
}
