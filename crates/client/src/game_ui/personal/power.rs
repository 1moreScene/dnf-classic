//! A0A460、A06970、A06BE0 个人信息的势力战页。只读本人角色资料和已生效的公会技能。
use super::*;
use dnf_protocol::skill::{GUILD_SKILL_COUNT, GUILD_SLOT_FIRST};

impl crate::game_ui::GameUi {
    /// A07405 换页和 A0C73C 重开本人窗口都向频道申请刷新，五秒限制集中在 57F500 对应接口。
    pub(crate) fn request_power_profile(&mut self) -> bool {
        let active = self.personal.page == 3
            && self
                .manager
                .find(crate::game_ui::WindowKind::Popup(27))
                .is_some();
        let changed = self.personal.power_open != active;
        self.personal.power_open = active;
        active && changed
    }
}

/// A06E17..A06EBF 中 3、4 是两方等待加入状态，颜色和正式加入相同。
fn affiliation(side: u8, empty: i32) -> (i32, u32) {
    match side {
        1 => (21601, 0xff3232ff),
        2 => (21602, 0xffedd568),
        3 => (21634, 0xff3232ff),
        4 => (21635, 0xffedd568),
        _ => (empty, 0xff8dc5dd),
    }
}

/// 原始列起点为 22 和 96。中文战点标签比原列宽时仅将该行数值向右让开。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    [x, y]: [i32; 2],
    data: &PlayerData,
) -> Result<()> {
    const PROFILE: &str = "interface/newwindowui/profile.img";
    const COLOR: u32 = 0xff8dc5dd;
    layout::image(
        scene,
        assets,
        "personal:power-panel",
        PROFILE,
        19,
        [x - 1, y + 42],
    )?;
    for dy in [73, 94, 136, 178, 199, 220, 241, 262, 301] {
        layout::image(
            scene,
            assets,
            "personal:power-mark",
            PROFILE,
            if dy == 136 { 20 } else { 21 },
            [x + 10, y + dy],
        )?;
    }
    // A0A5C5..A0A725 每行六格，先绘制 SkillShop 5，再由本人运行时技能表提供图标、等级及说明。
    for i in 0..GUILD_SKILL_COUNT {
        let slot = GUILD_SLOT_FIRST + i as u8;
        let left = x + 77 + (i % 6) as i32 * 30;
        let top = y + 275 + (i / 6) as i32 * 30;
        layout::image(
            scene,
            assets,
            &format!("personal:power-cell:{slot}"),
            "interface/skillshop.img",
            5,
            [left, top],
        )?;
        scene.profile_skill_slot(assets, slot, [left + 1, top + 1])?;
    }
    let war = &data.power_war;
    let guild = data.guild.as_ref();
    let word = |id| assets.strings.getStr(id).map(str::to_owned);
    let level = |v: Option<u16>| -> Result<String> {
        if let Some(n) = v {
            Ok(word(21569)?.replace("%d", &n.to_string()))
        } else {
            word(336)
        }
    };
    let date = if war.active {
        word(21636)?
    } else if let Some(parts) = war.schedule {
        parts.into_iter().fold(word(21637)?, |line, n| {
            line.replacen("%d", &n.to_string(), 1)
        })
    } else {
        String::new()
    };
    let (win, wc) = affiliation(war.winner, 21639);
    let (side, sc) = affiliation(guild.map_or(0, |g| g.power), 336);
    let points = word(21571)?;
    let rows = [
        (52, 21640, String::new(), COLOR),
        (70, 0, date, COLOR),
        (91, 21638, word(win)?, wc),
        (112, 21561, String::new(), COLOR),
        (
            133,
            21603,
            points.replace("%d", &war.personal_points.to_string()),
            COLOR,
        ),
        (154, 21563, String::new(), COLOR),
        (
            175,
            21604,
            points.replace("%d", &guild.map_or(0, |g| g.points).to_string()),
            COLOR,
        ),
        (
            196,
            21565,
            guild.map_or_else(String::new, |g| g.name.clone()),
            COLOR,
        ),
        (217, 21566, word(side)?, sc),
        (
            238,
            21567,
            level(data.guild_agit_stage.map(u16::from))?,
            COLOR,
        ),
        (
            259,
            21568,
            level(guild.map(|g| u16::from(g.level) + 1))?,
            COLOR,
        ),
        (298, 21570, String::new(), COLOR),
    ];
    for (dy, label, value, color) in rows {
        let mut left = 22;
        if label != 0 {
            let text = assets.strings.getStr(label)?.to_owned();
            left = 96.max(left + font.width(&text)? + font.width(" ")?);
            layout::text(
                scene,
                assets,
                font,
                &format!("personal:power-label:{label}"),
                &text,
                [x + 22, y + dy, 240, 14],
                COLOR.to_le_bytes(),
            )?;
        }
        if !value.is_empty() {
            layout::fitted_text(
                scene,
                assets,
                font,
                &format!("personal:power-value:{label}"),
                &value,
                [x + left, y + dy],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: (260 - left).try_into()?,
                    alignment: 0,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: color.to_le_bytes(),
                },
                [x + left, x + 260],
            )?;
        }
    }
    Ok(())
}
