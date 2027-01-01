//! CNPowerWarCharacterStatue 只在已有的场景 NPC 上显示 196，装备不写入任何玩家或背包。
use crate::{appearance, assets::Assets, font::Font, layout, scene::Scene};
use anyhow::{Context, Result};
use dnf_protocol::{
    Appearance, Character,
    guild::power::{PowerWar, RankedCharacter},
};
use dnf_pvf::{
    npc::Npc,
    ui::{Control, Parameters, TextStyle},
};

/// 4374DA..4374F4 先用 4DABF0 补 0 与 -1 的部位。名册的六个默认 EQU 与原槽排列不同。
fn character(who: &RankedCharacter) -> Result<Character> {
    let mut slots = who.equipment;
    for (slot, default) in [1, 3, 4, 5, 8, 9]
        .into_iter()
        .zip(dnf_protocol::default_appearance(who.job)?)
    {
        if matches!(slots[slot], 0 | u32::MAX) {
            slots[slot] = default.item;
        }
    }
    // 4DAD7A、4DADA6 两个额外的默认部位。
    if let Some((slot, item)) = match who.job {
        4 => Some((2, 55820)),
        5 => Some((0, 1600000)),
        _ => None,
    } && matches!(slots[slot], 0 | u32::MAX)
    {
        slots[slot] = item;
    }
    let appearance = slots
        .into_iter()
        .enumerate()
        .filter(|(_, v)| !matches!(*v, 0 | u32::MAX))
        .map(|(slot, item)| Appearance {
            slot: slot as u8,
            item,
            look: 0,
            attribute: 0,
            enchant: 0,
        })
        .collect();
    Ok(Character {
        slot: 0xfffe,
        name: who.name.clone(),
        job: who.job,
        growth: who.growth,
        level: who.level,
        pvp_grade: 0,
        appearance,
    })
}

/// 898DD0 保留地图原底座，仅为有成绩且职业有效的名次装入角色、横幅和两行标签。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    npc: &Npc,
    [x, y]: [i32; 2],
    place: u8,
    war: &PowerWar,
) -> Result<bool> {
    let Some(who) = place
        .checked_sub(1)
        .and_then(|p| war.ranking.get(usize::from(p)))
        .filter(|r| r.job < 6)
    else {
        return Ok(false);
    };
    let [banner, default, ..] = npc.strings.as_slice() else {
        return Ok(false);
    };
    let Some(offset) = npc.integers.first() else {
        return Ok(false);
    };
    let character = character(who)?;
    let prefix = format!("power-statue:{place}");
    let path = assets.script_text(banner)?;
    scene.add_control(
        Control::new(
            format!("{prefix}:banner"),
            [x, y],
            Parameters::Animation { path },
        )?,
        assets,
    )?;
    // 虚表 408FF0 返回 +1EC。898DAD 用 ADAF80 暂停，898B81 每次绘制前更新到同一帧。
    let motion = assets.preview_motion(&character, "[rest motion]")?;
    let first = scene.states.len();
    let height = motion.add_named(scene, assets, &prefix, [x, y - offset], false, false)?;
    for index in first..scene.states.len() {
        let id = scene.id(index)?;
        scene.seek_animation(id, 0)?;
        scene.play_animation(id, false, false)?;
    }
    appearance::draw_player_name(
        scene,
        assets,
        font,
        &prefix,
        [x, y - offset - height],
        character.slot,
        &character,
        appearance::PlayerLabel::Level(i32::from(who.level)),
        false,
    )?;
    // 898C68 取底座 Y 而非人物 Y，4B1BA0 先减身高和 12，898C8F 再减 36。
    let label = format!("[{}]", who.guild_name);
    let left = x - font.width(&label)? / 2;
    let style = TextStyle {
        string_id: 0,
        width: u16::MAX,
        alignment: 0,
        bold: false,
        outline: false,
        line_limit: 1,
        rgba: [255; 4],
    };
    layout::styled_text(
        scene,
        assets,
        font,
        &format!("{prefix}:guild"),
        &label,
        [left, y - height - 48],
        style,
    )?;
    // 8988C0、538BB0 只读 206 中第一段文本。缺失或空值按 8989D0 取脚本原句并填入姓名。
    let line = match war
        .messages
        .get(&place)
        .filter(|row| !row.message.is_empty())
    {
        Some(row) => row.message.clone(),
        None => assets
            .optional_script_text(default)?
            .context("missing powerwar statue text")?
            .replace("%s", &who.name),
    };
    layout::styled_text(
        scene,
        assets,
        font,
        &format!("{prefix}:message"),
        &line,
        [x - 56, y - 215],
        TextStyle {
            // 中文词条比原横幅更长，按 898CED 文字起点到中心的两倍宽度使用公共换行。
            width: 56 * 2,
            line_limit: 3,
            outline: true,
            ..style
        },
    )?;
    Ok(true)
}
