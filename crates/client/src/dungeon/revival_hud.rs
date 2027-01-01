//! A9FF10 的本机复活、倒计时及 A46EE0 的队友提示。生死和次数都取已确认的会话状态。
use super::{Assets, DungeonScene, Scene};
use crate::{
    font::{
        Font,
        picture::{Erase, Label, picture_text},
    },
    layout,
    scene::ControlId,
};
use anyhow::{Context, Result};
use dnf_pvf::{
    town::dungeon::Parameter,
    ui::{Control, Parameters, parameters::NumberSet},
};

// 440616、AA0539 和 A4BDD1 共用第 18 个预载图集，头像死亡标记来自第 3 个图集。
const COUNTDOWN: &str = "interface/countdown.img";
const TEAM: &str = "interface/pvp_ongamenet.img";
const COUNTDOWN_X: i32 = 282;
const BASE: &str = "interface/base.img";
const HINT_TOP: i32 = 24;
// 12 帧上边框在第 11 行、正文距左右各 4 像素。13 帧的闪光向下错开一行。
const HINT_BORDER: i32 = 11;
const HINT_EDGE: i32 = 4;
const LABEL: [u8; 4] = 0xffbde9ffu32.to_le_bytes();
// 中文 countdown.img 的价格帧 37、43 中，数量和点券字样共用的金色。
const PRICE: [u8; 4] = [255, 204, 0, 255];

#[derive(Default, Clone, Copy)]
pub(crate) struct RevivalHud {
    /// A47397 每席单独计时，换房时保留仍处于死亡状态的席位。
    pub elapsed: [Option<u64>; 8],
    /// 42BA5A 全灭时另行启动，各席不共用此起点。
    pub wipe: Option<u64>,
    /// 未限制，或本次挑战的剩余可用次数与上限。
    pub limit: Option<(u32, u32)>,
    pub balance: u32,
    /// 只有可购买时才附带所持点券和本次实际报价。
    pub purchase: Option<(u32, u32)>,
}

/// AA0401…AA0445 用 9999 减去毫秒数，末秒显示零。声音和绘制须使用同一数值。
pub(crate) fn countdown_digit(elapsed: u64) -> i32 {
    (9999u64.saturating_sub(elapsed) / 1000) as i32
}

/// AA0588 的公共数字组从第 13 帧开始，最多显示四位余额。
fn balance(
    scene: &mut Scene,
    assets: &mut Assets,
    count: u32,
    pos: [i32; 2],
    seat: usize,
) -> Result<()> {
    scene.add_control(
        Control::new(
            &format!("revival-balance-{seat}"),
            pos,
            Parameters::NumberSet(NumberSet {
                path: COUNTDOWN.into(),
                first_frame: 13,
                digits: 4,
                spacing: 0,
                alignment: 0,
                value: count.try_into().unwrap_or(i32::MAX),
                zero_pad: false,
            }),
        )?,
        assets,
    )?;
    Ok(())
}

/// AA0142、AA0181、AA01B5 的限额三个字符各自按原图宽高居中。
fn centered(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    frame: i32,
    [x, y]: [i32; 2],
) -> Result<()> {
    let sprite = assets.sprite(COUNTDOWN, frame)?;
    let pos = [x - sprite.width as i32 / 2, y - sprite.height as i32 / 2];
    layout::image(scene, assets, key, COUNTDOWN, frame, pos)?;
    Ok(())
}

/// 直接用图集的逻辑画布作触屏命中。桌面仍由快捷键处理，不改变队伍条菜单。
fn touch(
    scene: &mut Scene,
    assets: &mut Assets,
    seat: usize,
    frame: i32,
    [x, y]: [i32; 2],
) -> Result<()> {
    if scene.touch_controls {
        let [w, h] = assets.sprite(COUNTDOWN, frame)?.canvas;
        // 气泡顶端箭头伸入头像栏，保留整行队伍条和复活头像的独立命中。
        let inset = if frame == 12 { HINT_BORDER } else { 0 };
        if let Some(war) = &mut scene.touch_war {
            // 战场队友使用上方独立席位卡片，只有本人报价或使用框经过此处。
            war.revival = Some([x, y, w, h]);
        }
        scene.touch_button(
            assets,
            &format!("revive:{seat}"),
            [x, y + inset, w, h - inset],
        )?;
    }
    Ok(())
}

/// 触屏两类复活入口都取设置里「其他 - 复活」的动作名，不在手机上提示功能键。
fn revival_action(assets: &Assets) -> Result<String> {
    let label = assets.strings.getStr(1592)?;
    Ok(label.rsplit('-').next().unwrap_or(label).trim().to_owned())
}

/// 战场的触屏复活窗只替换 countdown.img 首行的 X 键说明，保留左侧叹号、余额和报价。
/// 35、40 帧的文字连黑边都在第 12..=24 行，底色与字色取自原帧。
fn war_prompt(scene: &mut Scene, assets: &mut Assets, id: ControlId) -> Result<()> {
    let Parameters::Image(image) = scene.parameters(id)? else {
        return Ok(());
    };
    let frame = image.sprite.frame;
    let rect = match frame {
        35 => [73, 12, 136, 13],
        40 => [60, 12, 114, 13],
        _ => return Ok(()),
    };
    let text = crate::characters::war_text(assets, "countdown", frame)?;
    picture_text(
        scene,
        assets,
        id,
        Erase::Solid(rect, [0, 0, 0, 204]),
        &[Label::new(&text, rect, [255, 238, 187]).outline(1)],
    )
}

/// 触屏用原词条的动作名和本席角色名。分行注册，交给公共单行样式为长角色名留出省略号。
fn member_label(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    seat: usize,
    name: &str,
    [x, y]: [i32; 2],
) -> Result<()> {
    let width = assets.sprite(COUNTDOWN, 12)?.canvas[0];
    let action = revival_action(assets)?;
    let action_width = font.width(&action)?;
    layout::text(
        scene,
        assets,
        font,
        &format!("revival-key-{seat}"),
        &action,
        [x + 29, y + 45, width - 29, 0],
        LABEL,
    )?;
    // A533DF 的原图集按零起的真实席位取图，图标画布比同一行昵称上移三像素。
    layout::image(
        scene,
        assets,
        &format!("revival-seat-{seat}"),
        TEAM,
        seat as i32,
        [x + 29 + action_width, y + 45 - 3],
    )?;
    // Font::lines 允许超出标称宽度五像素，预扣两端余量，字号和行距沿用标题登记值。
    let name_y = y + 45 + font.height + 2;
    crate::dialog::centered(
        scene,
        assets,
        font,
        &format!("revival-member-{seat}"),
        name,
        [x + 5, name_y, width - 10, 0],
    )
}

/// 原编号 240 两行各按 A475B1 的起点绘制。只在字体超出边框时从首行字间均匀扣除多余宽度。
fn keyboard_label(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    seat: usize,
    [x, y]: [i32; 2],
    width: i32,
) -> Result<()> {
    let suffix = assets
        .strings
        .getStr(if matches!(seat, 0 | 3) { 242 } else { 241 })?;
    let text = assets
        .strings
        .getStr(240)?
        .replace("%d", &(seat + 9).to_string())
        .replace("%s", suffix);
    let (title, key) = text.split_once('\n').context("missing revival key line")?;
    let title = title.trim_end_matches('\r');
    let available = width - 29 - HINT_EDGE;
    layout::fitted_text(
        scene,
        assets,
        font,
        &format!("revival-title-{seat}"),
        title,
        [x + 29, y + 45],
        dnf_pvf::ui::TextStyle {
            string_id: 0,
            width: available.try_into()?,
            alignment: 0,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: LABEL,
        },
        [x + 29, x + width - HINT_EDGE],
    )?;
    let second_line = y + 45 + font.height + 2;
    layout::text(
        scene,
        assets,
        font,
        &format!("revival-key-{seat}"),
        key,
        [x + 29, second_line, available, 0],
        LABEL,
    )?;
    Ok(())
}

/// 沿用触屏队伍条的两行 35 像素行距。同队最多七名队友，超出两行时才借用状态栏首行。
/// 额外的席位避开 RESULT[77] 的 [220,421) 以及屏幕右侧占两倍页签宽的触区。
fn war_party_rect(scene: &Scene, count: i32, index: i32, line: i32, maximum: i32) -> [i32; 4] {
    let height = 35;
    let spacing = HINT_EDGE / 2;
    let minimum = line + 2 * HINT_EDGE + spacing;
    let [left, right] = scene.touch_header_space();
    let columns = ((right - left) / minimum).clamp(0, count);
    let (left, available, n, col, y) = if index < 2 * columns {
        let row = index / columns;
        (
            left,
            right - left,
            columns,
            index % columns,
            HINT_EDGE + height * row,
        )
    } else {
        let view = scene.screen_view();
        let first = view.left + HINT_EDGE;
        let space = 220 - HINT_EDGE - first;
        let index = index - 2 * columns;
        let count = count - 2 * columns;
        let slots = if count * minimum <= space {
            count
        } else {
            (count + 1) / 2
        };
        if index < slots {
            (first, space, slots, index, scene.touch_status_top)
        } else {
            let first = 421 + HINT_EDGE;
            let end = view.left + view.width - 2 * (640 - 618) - HINT_EDGE;
            (
                first,
                end - first,
                count - slots,
                index - slots,
                scene.touch_status_top,
            )
        }
    };
    let step = (available / n).min(maximum);
    let x = left + (available - step * n) / 2 + step * col;
    [x, y, step - spacing, height]
}

impl RevivalHud {
    /// 战场没有普通队伍条。只在可付币时显示同队阵亡者，按真实席位排入顶部通知与菜单之间。
    /// 固定同队各席的顺序，其他人复活或积分排名变化时，手指下的目标不会换人。
    fn war_party(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        room: &DungeonScene,
    ) -> Result<i32> {
        if self.balance == 0 || matches!(self.limit, Some((0, _))) {
            return Ok(0);
        }
        let mut allies = [None; 8];
        for member in &room.others {
            if room.revival_ally(member.seat, member.active.actor_id) {
                allies[usize::from(member.seat)] = Some(member);
            }
        }
        let count = allies.iter().flatten().count() as i32;
        if !allies
            .iter()
            .flatten()
            .any(|m| room.revival_target(m.seat, &m.active))
        {
            return Ok(0);
        }
        let action = revival_action(assets)?;
        let action_width = font.width(&action)?;
        // A533DF 的八枚席号都是 46×16 画布，使用实际着色宽度留出两端金边。
        let badge = assets.sprite(TEAM, 0)?;
        let line = action_width + HINT_EDGE + badge.width as i32;
        let maximum = assets.sprite(COUNTDOWN, 12)?.canvas[0];
        let mut bottom = 0;
        for (index, member) in allies.into_iter().flatten().enumerate() {
            let seat = member.seat;
            if !room.revival_target(seat, &member.active) {
                continue;
            }
            let rect = war_party_rect(scene, count, index as i32, line, maximum);
            let [x, top, width, height] = rect;
            scene.touch_panel(assets, &format!("revival-party-{seat}"), rect)?;
            // 极窄画幅且同队过多时用第二行显示唯一席号，两个目标不能因昵称相同而混淆。
            let compact = width < line + 2 * HINT_EDGE;
            let label_x = x + (width - if compact { action_width } else { line }) / 2;
            let label_y = top + HINT_EDGE;
            layout::text(
                scene,
                assets,
                font,
                &format!("revival-key-{seat}"),
                &action,
                [label_x, label_y, action_width, 0],
                LABEL,
            )?;
            let badge = assets.sprite(TEAM, i32::from(seat))?;
            let second = label_y + font.height + 2;
            let [sx, sy] = if compact {
                [x + (width - badge.width as i32) / 2, second]
            } else {
                crate::dialog::centered(
                    scene,
                    assets,
                    font,
                    &format!("revival-member-{seat}"),
                    &member.name,
                    [x + 5, second, width - 10, 0],
                )?;
                [label_x + action_width + HINT_EDGE, label_y]
            };
            layout::image(
                scene,
                assets,
                &format!("revival-seat-{seat}"),
                TEAM,
                i32::from(seat),
                [sx - badge.trim[0], sy - badge.trim[1]],
            )?;
            scene.touch_button(assets, &format!("revive:{seat}"), rect)?;
            bottom = top + height;
        }
        if bottom > scene.touch_status_top {
            scene.touch_status_top = bottom + HINT_EDGE;
        }
        Ok(bottom)
    }

    /// AA04AA 的无上限与限额两处纵坐标同时供触屏避让。
    fn digit_y(&self) -> i32 {
        if self.limit.is_some() { 116 } else { 121 }
    }

    /// A47412 的死亡标记在第一秒闪烁。A47485 只在普通地下城显示非本人席的 F 键提示。
    fn party(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        room: &DungeonScene,
        tower: bool,
    ) -> Result<i32> {
        let mut hint_bottom = 0;
        let local = usize::from(room.revival_seat());
        let mut bars = [None; 4];
        for (seat, anchor) in bars.iter_mut().enumerate() {
            if (scene.touch_controls || self.elapsed[seat].is_some())
                && let Ok(bar) = scene.find(&format!("party-bar-{seat}-background"))
            {
                *anchor = Some(scene.state(bar)?.position);
            }
        }
        let bottom = bars
            .iter()
            .flatten()
            .map(|p| p[1])
            .max()
            .unwrap_or_default();
        let mut next_x = scene.screen_view().left;
        for (seat, entry) in self.elapsed.iter().zip(bars).enumerate() {
            let (&Some(age), Some([x, y])) = entry else {
                continue;
            };
            let pos = [x + 2, y + 2];
            let blink = age / 250 % 2 == 0;
            if age >= 1000 || blink {
                layout::image(
                    scene,
                    assets,
                    &format!("revival-dead-{seat}"),
                    BASE,
                    91,
                    pos,
                )?;
            }
            if tower || seat == local || self.balance == 0 || matches!(self.limit, Some((0, _))) {
                continue;
            }
            // A47496 仅对提示计时。9551F1 检查目标仍然死亡，未对 F 键另加十秒限制。
            let target = if scene.touch_controls {
                let Some(member) = room.others.iter().find(|m| usize::from(m.seat) == seat) else {
                    continue;
                };
                let [w, h] = assets.sprite(BASE, 91)?.canvas;
                scene.touch_button(
                    assets,
                    &format!("revive-face:{seat}"),
                    [pos[0], pos[1], w, h],
                )?;
                Some(member.name.as_str())
            } else {
                None
            };
            if age >= 10000 {
                continue;
            }
            // A4750D 的原坐标在相邻席同时死亡时会覆盖前一席的提示，按实际图宽避让。
            // 触屏有两行时移到最后一行下方，碰到数字时在两侧各保留两席。
            let anchor = [x, y];
            let [width, height] = assets.sprite(COUNTDOWN, 12)?.canvas;
            let y = if scene.touch_controls { bottom } else { y };
            let x = if self.wipe.is_some() && y + HINT_TOP + height > self.digit_y() {
                let column = seat as i32 - 2;
                COUNTDOWN_X + (column + i32::from(column >= 0)) * width
            } else {
                x.max(next_x)
            };
            next_x = x + width;
            let shifted = anchor != [x, y];
            let body = layout::image(
                scene,
                assets,
                &format!("revival-party-{seat}"),
                COUNTDOWN,
                12,
                [x, y + HINT_TOP],
            )?;
            if shifted {
                scene.set_image_clip(body, Some([0, HINT_BORDER, width, height - HINT_BORDER]))?;
            }
            if blink {
                let flash = layout::image(
                    scene,
                    assets,
                    &format!("revival-flash-{seat}"),
                    COUNTDOWN,
                    13,
                    [x + 2, y + 25],
                )?;
                if shifted {
                    let [w, h] = assets.sprite(COUNTDOWN, 13)?.canvas;
                    let inset = HINT_BORDER - 1;
                    scene.set_image_clip(flash, Some([0, inset, w, h - inset]))?;
                }
            }
            if let Some(name) = target {
                member_label(scene, assets, font, seat, name, [x, y])?;
            } else {
                keyboard_label(scene, assets, font, seat, [x, y], width)?;
            }
            balance(scene, assets, self.balance, [x + 71, y + 74], seat)?;
            touch(scene, assets, seat, 12, [x, y + HINT_TOP])?;
            hint_bottom = hint_bottom.max(y + HINT_TOP + height);
        }
        Ok(hint_bottom)
    }

    /// AA02CB 在零币、未超限且能支付倒计时商品时显示购买引导。
    fn purchase_panel(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        local: usize,
        blink: bool,
    ) -> Result<()> {
        let Some((owned, price)) = self.purchase else {
            return Ok(());
        };
        layout::image(scene, assets, "revival-buy", COUNTDOWN, 35, [193, 236])?;
        if blink {
            layout::image(
                scene,
                assets,
                "revival-buy-flash",
                COUNTDOWN,
                36,
                [195, 238],
            )?;
        }
        // AA0359 选用的 37、43 帧写死旧价。保留原标价位置，用 248 显示本次商城报价。
        let quote = assets
            .strings
            .getStr(248)?
            .replace("%d", &price.to_string());
        let current = assets
            .strings
            .getStr(335)?
            .replace("%d", &owned.to_string());
        layout::text(
            scene,
            assets,
            font,
            "revival-price",
            &quote,
            [328, 304, u16::MAX.into(), 0],
            PRICE,
        )?;
        layout::text(
            scene,
            assets,
            font,
            "revival-cera",
            &current,
            [272, 333, u16::MAX.into(), 0],
            LABEL,
        )?;
        touch(scene, assets, local, 35, [193, 236])
    }

    /// A9FF80 依次选择不限、限额、点券入口。达到上限后依旧保留团灭读秒。
    fn prompt(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        local: usize,
        age: u64,
        decorated: bool,
    ) -> Result<()> {
        if matches!(self.limit, Some((0, _))) {
            return Ok(());
        }
        let blink = age < 10000 && age / 500 % 2 == 1;
        if self.balance == 0 {
            return self.purchase_panel(scene, assets, font, local, blink);
        }
        let (frame, pos, number_y) = match self.limit {
            None => (0, [213, 236], 276),
            Some(_) if decorated => (38, [209, 206], 267),
            Some(_) => (40, [211, 237], 267),
        };
        layout::image(scene, assets, "revival-use", COUNTDOWN, frame, pos)?;
        if blink && frame != 38 {
            layout::image(
                scene,
                assets,
                "revival-use-flash",
                COUNTDOWN,
                frame + 1,
                [pos[0] + 2, pos[1] + 2],
            )?;
        }
        balance(scene, assets, self.balance, [338, number_y], local)?;
        if let Some((remaining, total)) = self.limit {
            let [left, slash, y] = if decorated {
                [352, 365, 310]
            } else {
                [347, 363, 311]
            };
            centered(scene, assets, "revival-slash", 24, [slash, y])?;
            centered(
                scene,
                assets,
                "revival-left",
                25 + i32::try_from(remaining)?,
                [left, y],
            )?;
            centered(
                scene,
                assets,
                "revival-total",
                25 + i32::try_from(total)?,
                [378, y],
            )?;
        }
        touch(scene, assets, local, frame, pos)
    }
}

impl DungeonScene {
    /// 42BA60 以全灭或本机死亡状态启动提示。A9FF27 对模块 10 隐藏本机提示及数字。
    pub(crate) fn draw_revival_hud(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        hud: RevivalHud,
    ) -> Result<i32> {
        if self.entry.is_arena() || hud.elapsed.iter().all(Option::is_none) {
            return Ok(0);
        }
        let local = usize::from(self.revival_seat());
        let tower = self.entry.tower_floor().is_some();
        let touch_war = scene.touch_controls && self.war.is_some();
        let hint_bottom = if touch_war {
            hud.war_party(scene, assets, font, self)?
        } else {
            hud.party(scene, assets, font, self, tower)?
        };
        let Some(age) = hud.elapsed[local].filter(|_| !tower) else {
            return Ok(hint_bottom);
        };
        // AA0040、AA0062、AA0084 按 DGN 对象的 +220、+23C、+244 选择限额图。
        let script = self.entry.script();
        let decorated = hud.limit.is_some()
            && (script.dimension_dungeon().is_some()
                || script.parameters.iter().any(|(tag, value)| {
                    matches!(tag.as_str(), "[ancient dungeon]" | "[hell dungeon]")
                        && matches!(value, Parameter::Integer(n) if *n != 0)
                }));
        if !touch_war || self.can_request_self_revival() {
            hud.prompt(
                scene,
                assets,
                font,
                local,
                hud.wipe.unwrap_or(age),
                decorated,
            )?;
        }
        if let Some(elapsed) = hud.wipe {
            layout::image(
                scene,
                assets,
                "revival-countdown",
                COUNTDOWN,
                countdown_digit(elapsed) + 2,
                [COUNTDOWN_X, hud.digit_y()],
            )?;
        }
        if touch_war {
            // 复用生存战的避让范围。聊天与状态说明按真实提示左缘截断，购买框撤下时释放原占位。
            for name in ["revival-buy", "revival-use", "revival-countdown"] {
                if let Ok(id) = scene.find(name) {
                    war_prompt(scene, assets, id)?;
                    scene.touch_pvp_revival = Some(scene.state(id)?.position);
                    break;
                }
            }
        }
        Ok(hint_bottom)
    }
}

#[cfg(test)]
#[path = "revival_hud_test.rs"]
mod tests;
