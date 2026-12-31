//! 130 号装扮属性设置窗口，单件领取沿用原下拉项编号和属性文字。
use crate::global::window::SetEnableControl;
use super::{GameUi, IRDWindow, WindowKind, item_info, item_inventory, window};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{EventKind, Item, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::inventory::ClaimItem;
use dnf_pvf::{
    equipment::{Avatar, JOBS, SelectAbility},
    ui::{
        Control, Parameters,
        parameters::{ComboBox, ListBox},
    },
};

const WINDOW: WindowKind = WindowKind::Popup(130);

#[derive(Clone, Debug)]
pub(super) struct CNRDAvatarAbilitySettingPopupWindow {
    id: u32,
    name: String,
    choices: Vec<Item>,
    selection: Option<u16>,
    period: String,
}

/// 45F450 接收装备的选择属性记录，按 0FD2 起的原类型表、增减模板与单位生成组合框正文。
pub(super) fn option_name(assets: &Assets, option: &SelectAbility, current_job: u8) -> Result<String> {
    let s = &assets.strings;
    let (attribute, value) = match option {
        SelectAbility::SkillLevel { job, skill, level } => {
            // 公共技能与物品详情一样，沿本职业 LST 解析名称。
            let job = JOBS
                .iter()
                .position(|owner| owner == job)
                .map_or(current_job, |i| i as u8);
            if let Some(name) = item_info::skill_name(assets, job, *skill)? {
                return Ok(s
                    .getStr(0x185)?
                    .replace("%s", &name)
                    .replace("%+d", &format!("{level:+}")));
            }
            return Ok(s.getStr(0x184)?.to_owned());
        }
        SelectAbility::Status {
            attribute, value, ..
        } => (attribute.as_str(), *value),
    };
    let kind = match attribute {
        "[HP MAX]" => 1,
        "[MP MAX]" => 2,
        "[PHYSICAL_ATTACK]" => 3,
        "[PHYSICAL_DEFENSE]" => 4,
        "[MAGICAL_ATTACK]" => 5,
        "[MAGICAL_DEFENSE]" => 6,
        "[EQUIPMENT_PHYSICAL_DEFENSE]" => 8,
        "[EQUIPMENT_MAGICAL_DEFENSE]" => 10,
        "[ELEMENT_TOLERANCE_FIRE]" => 11,
        "[ELEMENT_TOLERANCE_WATER]" => 12,
        "[ELEMENT_TOLERANCE_DARK]" => 13,
        "[ELEMENT_TOLERANCE_LIGHT]" => 14,
        "[ACTIVESTATUS_TOLERANCE_STUCK]" => 29,
        "[ACTIVESTATUS_TOLERANCE_ALL]" => 32,
        "[INVENTORY_MAX_WEIGHT]" => 33,
        "[HP_REGENRATE]" => 34,
        "[MP_REGENRATE]" => 35,
        "[MOVE_SPEED]" => 37,
        "[ATTACK_SPEED]" => 38,
        "[CAST_SPEED]" => 39,
        "[HIT_RECOVERY]" => 40,
        "[JUMP_POWER]" => 41,
        "[PHYSICAL ABSOLUTE DEFENSE]" => 44,
        "[MAGICAL ABSOLUTE DEFENSE]" => 45,
        "[STUCK ON ATTACK]" => 46,
        _ => anyhow::bail!("unknown avatar ability {attribute}"),
    };
    let name = s.getStr(0xfd2 + kind)?;
    let direction = |base| s.getStr(base + i32::from(value < 0.));
    let whole = value.round_ties_even() as i32;
    Ok(match kind {
        34 | 35 => {
            let (template, scale) = if kind == 34 {
                (0x181, 0.6)
            } else {
                (0x182, 3.)
            };
            s.getStr(template)?
                .replace("%.1f", &format!("{:.1}", value * scale))
        }
        33 => format!(
            "{name} {}.{:03}kg {}",
            whole / 1000,
            (whole % 1000).abs(),
            direction(0x17f)?
        ),
        29 | 37..=39 => format!(
            "{name} {:.1}% {}",
            value * 0.1,
            direction(if kind == 29 { 0x186 } else { 0x17d })?
        ),
        44 | 45 => format!(
            "{name} {value:.1}% {}",
            s.getStr(if value < 1. { 0x17c } else { 0x17b })?
        ),
        46 => format!("{name} {:.1}% {}", value.abs(), s.getStr(0x186)?),
        _ => format!("{name} {whole} {}", direction(0x188)?),
    })
}

impl GameUi {
    /// 9EA940 按当前物品建立选项，先保持未选择状态，不在打开窗口时发包。
    pub(super) fn open_avatar_ability(
        &mut self,
        assets: &Assets,
        id: u32,
        name: &str,
        avatar: &Avatar,
    ) -> Result<()> {
        let job = self
            .data
            .current
            .as_ref()
            .context("missing current character")?
            .job;
        let choices = avatar
            .select_ability
            .iter()
            .enumerate()
            .map(|(i, option)| {
                Ok(Item {
                    text: option_name(assets, option, job)?,
                    value: i as i64,
                    enabled: true,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let period = if let Some(days) = avatar.integers.get("[usable period]") {
            assets
                .strings
                .getStr(2156)?
                .replace("%d", &days.to_string())
        } else if avatar
            .integers
            .get("[expiration date]")
            .is_some_and(|&v| v > 0)
        {
            String::new()
        } else {
            assets.strings.getStr(0xde0)?.to_owned()
        };
        self.manager.open(WINDOW, [158, 28])?;
        self.avatar_ability = Some(CNRDAvatarAbilitySettingPopupWindow {
            id,
            name: name.to_owned(),
            choices,
            selection: None,
            period,
        });
        Ok(())
    }

    /// 键盘与鼠标共用同一弹窗生命周期。
    pub(crate) fn choosing_avatar(&self) -> bool {
        self.avatar_ability.is_some()
    }

    /// 关闭或离开城镇时丢弃尚未提交的选择。
    pub(crate) fn cancel_avatar_ability(&mut self) -> Result<()> {
        if let Some(handle) = self.manager.find(WINDOW) {
            self.manager.close(handle)?;
            self.manager.proc();
        }
        self.avatar_ability = None;
        Ok(())
    }

    /// 下拉项按 EQU 原序传递。只有确认按钮能提交当前物品，不可在下拉时提前入包。
    pub(super) fn avatar_ability_event(&mut self, event: &UiEvent) -> Result<bool> {
        let Some(w) = self.avatar_ability.as_mut() else {
            return Ok(false);
        };
        match (&*event.name, &event.kind) {
            ("ability:choice", EventKind::Selection(i)) => {
                let next = w
                    .choices
                    .get(*i as usize)
                    .filter(|item| item.enabled)
                    .map(|item| u16::try_from(item.value))
                    .transpose()?;
                if next == w.selection {
                    return Ok(false);
                }
                w.selection = next;
            }
            ("ability:accept", EventKind::Clicked)
                if w.selection.is_some() || w.choices.is_empty() =>
            {
                self.item_claim.request = Some(ClaimItem {
                    id: w.id,
                    selection: w.selection,
                    amount: 1,
                });
                self.cancel_avatar_ability()?;
            }
            ("ability:cancel" | "game-window:ability:close", EventKind::Clicked) => {
                self.cancel_avatar_ability()?
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 9EAC40 的五号框、9E9A60 的内衬和 EB5830 首个物品区，领取时期限只读。
    pub(super) fn avatar_ability_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        win: &IRDWindow,
    ) -> Result<()> {
        let w = self
            .avatar_ability
            .as_ref()
            .context("missing avatar selection")?;
        assets.mount("avatar-ability-resources.json")?;
        scene.begin_modal();
        // 9E9B65–9E9BD6 在弹窗前覆盖全屏，沿用公共遮罩的同一提交位置。
        scene.screen_fade_before = Some(crate::scene::ControlId(scene.modal_start));
        scene.screen_fade = 0x66;
        let [x, y] = win.position;
        let focused = self.manager.focused(win.handle);
        let title = assets.strings.getStr(0x5a32)?.to_owned();
        let frame = window::frame(
            scene,
            assets,
            font,
            win,
            window::FrameStyle {
                name: "game-window:ability",
                cells: [24, 30],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        layout::image(
            scene,
            assets,
            "ability:background",
            "interface/cashshop/cs_setavataedit.img",
            0,
            [x - 1, y + 17],
        )?;
        let [left, top] = [x + 4, y + 39];
        layout::image(
            scene,
            assets,
            "ability:row",
            "interface/cashshop/cs_buywindow.img",
            0,
            [left, top],
        )?;
        item_inventory::item_icon(scene, assets, "ability:icon", w.id, [left + 8, top + 8])?;
        layout::text(
            scene,
            assets,
            font,
            "ability:name",
            &w.name,
            [left + 48, top + 14, 231, 13],
            [255; 4],
        )?;
        // 9EB28E / 9EB2C6 分别放置期限和属性下拉框；自助领取只允许改变属性。
        for (name, dy, enabled, prompt, selection) in [
            ("ability:period", 48, false, w.period.clone(), None),
            (
                "ability:choice",
                27,
                !w.choices.is_empty(),
                assets
                    .strings
                    .getStr(if w.choices.is_empty() { 0x18a } else { 0x394 })?
                    .to_owned(),
                w.selection,
            ),
        ] {
            let combo = scene.add_control(
                Control::new(
                    name,
                    [left + 48, top + dy],
                    Parameters::BasicComboBox(ComboBox {
                        list: ListBox {
                            width: 231,
                            rows: 9,
                            alignment: 0,
                            scroll_bar: true,
                            selection: selection.map_or(-1, i32::from),
                        },
                        editable: false,
                        max_units: 30,
                    }),
                )?,
                assets,
            )?;
            if enabled {
                scene.set_items(combo, w.choices.clone())?;
            }
            scene.set_text(combo, &prompt, font)?;
            SetEnableControl(scene, combo, !(!enabled))?;
        }
        let accept = layout::numbered_button(
            scene,
            assets,
            font,
            "ability:accept",
            0x5398,
            [x + 89, y + 368],
            12,
        )?;
        SetEnableControl(
            scene,
            accept,
            !(!w.choices.is_empty() && w.selection.is_none()),
        )?;
        layout::numbered_button(
            scene,
            assets,
            font,
            "ability:cancel",
            0x5399,
            [x + 146, y + 368],
            12,
        )?;
        frame.finish(scene, win.handle.generation, focused)
    }
}
