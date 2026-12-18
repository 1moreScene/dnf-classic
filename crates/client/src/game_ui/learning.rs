//! NPC 教授的普通技能。打开时读取 SKL，预览和频道采用相同的 SP 计算。
use super::{GameUi, IRDWindow, WindowKind, window};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::skill::{
    SkillDataTables,
    learning::{guild_price, has_prereqs, load, prepare, price, required_level},
};
use dnf_protocol::{Character, skill::Learned};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};

const WINDOW: WindowKind = WindowKind::Resident(4);
const CONFIRM: WindowKind = WindowKind::Popup(32);

#[derive(Clone, Debug, Default)]
pub(super) struct SkillShop {
    rows: Vec<(u8, String, SkillDataTables)>,
    page: usize,
    start: usize,
    pub(super) pending: Option<Learned>,
}

/// 9B22F1 公会技能的预览使用公会等级、点数及角色对应的职业表。
fn preview(
    table: &SkillDataTables,
    id: u8,
    actor: &Character,
    info: &dnf_protocol::skill::SkillInfo,
    guild: Option<&dnf_protocol::guild::GuildInfo>,
    gold: u32,
) -> Result<Learned, (i32, u32)> {
    if !(200..=211).contains(&id) {
        return prepare(table, id, actor, info).map_err(|code| (code, 0));
    }
    let g = guild.ok_or((1250, 0))?;
    let old = info
        .skills
        .iter()
        .find(|row| row[1] == id)
        .map_or(0, |v| v[2]);
    let (need, points, fee) = guild_price(table, actor, old).ok_or((1250, 0))?;
    // 98A86A..98A8A5 显示所需金币总额。
    if gold < fee {
        return Err((7003, fee));
    }
    if i64::from(g.level) + 1 < need || points > g.skill_points {
        return Err((1250, 0));
    }
    Ok(Learned {
        sp: info.sp,
        slot: u8::MAX,
        id,
        level: old + 1,
    })
}

impl GameUi {
    /// 955AE4 的常驻项在管理器 +80h，技能列表只在当前窗口存活。
    pub(crate) fn learning_open(&self) -> bool {
        self.manager.find(WINDOW).is_some()
    }
    /// 收回学习确认，清除本 NPC 的候选技能。
    pub(super) fn close_learning(&mut self) -> Result<()> {
        self.manager.close_popup_type(32)?;
        if let Some(h) = self.manager.find(WINDOW) {
            self.manager.close(h)?;
        }
        self.manager.proc();
        self.learning = Default::default();
        Ok(())
    }
    /// 98AF5F..98AF79 为 19×22 格的技能学习栏。一个技能在同一窗口只列一次。
    pub(super) fn open_learning(&mut self, assets: &Assets, job: u8, ids: Vec<u8>) -> Result<()> {
        self.close_npc()?;
        self.close_storage()?;
        let mut rows = vec![];
        for id in ids {
            if rows.iter().any(|(k, _, _)| *k == id) {
                continue;
            }
            let Ok(table) = load(&assets.pvf, job, id) else {
                continue;
            };
            let Some(name) = table.description.name.as_ref() else {
                continue;
            };
            if let Some(name) = assets.optional_script_text(name)? {
                rows.push((id, name, table));
            }
        }
        // 98B804..98B961 按技能所属系列分组，当前页没有候选时选择第一张非空页。
        rows.retain(|(_, _, t)| matches!(t.skill_class, Some(0..=4)));
        if let Some(first) = rows.iter().filter_map(|r| r.2.skill_class).min() {
            let page = if rows
                .iter()
                .any(|r| r.2.skill_class.map(usize::from) == Some(self.learning.page))
            {
                self.learning.page
            } else {
                usize::from(first)
            };
            self.learning = SkillShop {
                rows,
                page,
                ..Default::default()
            };
            self.manager.open(WINDOW, [78, 106])?;
            // 98ADD6..98ADDD 调用 953440(5,0)，已打开的技能栏保持原位置和选页。
            if self.manager.find(WindowKind::Resident(5)).is_none() {
                self.command_mode = None;
                self.manager
                    .open(WindowKind::Resident(5), Self::SKILL_POSITION)?;
            }
        }
        Ok(())
    }
    /// Escape 只关闭最上层，防止学习确认落到快捷栏或系统菜单。
    pub(super) fn learning_key(&mut self, key: &str) -> Result<bool> {
        if !self.learning_open() {
            return Ok(false);
        }
        if key == "Escape" {
            if self.learning.pending.take().is_some() {
                self.manager.close_popup_type(32)?;
                self.manager.proc();
            } else {
                self.close_learning()?;
            }
            return Ok(true);
        }
        Ok(self.learning.pending.is_some())
    }
    /// 98A7F5 先检查技能，再通过 98A9FD 打开 32 号确认窗。确认时复查等级、前置和剩余 SP。
    pub(crate) fn learning_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        actor: &Character,
        modal: &mut Option<Modal>,
    ) -> Result<Option<u8>> {
        let info = self
            .data
            .skill_info
            .as_ref()
            .context("missing skill information")?;
        for e in events {
            if let Some(old) = self.learning.pending {
                if matches!(e.kind, EventKind::Clicked)
                    && self
                        .manager
                        .find(CONFIRM)
                        .is_some_and(|h| Some(h.generation) == e.window_generation)
                {
                    self.learning.pending = None;
                    self.manager.close_popup_type(32)?;
                    self.manager.proc();
                    if e.name == "learn:accept"
                        && self.learning.rows.iter().any(|(id, _, t)| {
                            *id == old.id
                                && preview(
                                    t,
                                    *id,
                                    actor,
                                    info,
                                    self.data.guild.as_ref(),
                                    self.data.inventory.currency(0).unwrap_or_default(),
                                ) == Ok(old)
                        })
                    {
                        return Ok(Some(old.id));
                    }
                }
                continue;
            }
            if !self
                .manager
                .find(WINDOW)
                .is_some_and(|h| Some(h.generation) == e.window_generation)
            {
                continue;
            }
            match (&*e.name, &e.kind) {
                ("learn:scroll", EventKind::ValueChanged(value)) => {
                    self.learning.start = usize::try_from(*value)?
                }
                ("game-window:learn:close", EventKind::Clicked) => {
                    self.close_learning()?;
                    return Ok(None);
                }
                (key, EventKind::Clicked) => {
                    if let Some(page) = key
                        .strip_prefix("learn:page:")
                        .and_then(|s| s.parse::<usize>().ok())
                        .filter(|&v| v < 5)
                    {
                        self.learning.page = page;
                        self.learning.start = 0;
                        return Ok(None);
                    }
                    let Some(id) = key
                        .strip_prefix("learn:skill:")
                        .and_then(|s| s.parse::<u8>().ok())
                    else {
                        continue;
                    };
                    let Some((_, _, table)) = self.learning.rows.iter().find(|r| {
                        r.0 == id && r.2.skill_class.map(usize::from) == Some(self.learning.page)
                    }) else {
                        continue;
                    };
                    match preview(
                        table,
                        id,
                        actor,
                        info,
                        self.data.guild.as_ref(),
                        self.data.inventory.currency(0).unwrap_or_default(),
                    ) {
                        Ok(plan) => {
                            self.manager
                                .open(CONFIRM, scene.pointer.unwrap_or_default())?;
                            self.learning.pending = Some(plan);
                        }
                        Err((code, amount)) => {
                            *modal = Some(Modal::Notice {
                                message: assets
                                    .strings
                                    .getStr(code)?
                                    .replace("%d", &amount.to_string()),
                            })
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }
        Ok(None)
    }
    /// 1143 的技能名称和花费取本次学习前后的差额。
    pub(super) fn learn_message(&self, assets: &Assets) -> Result<String> {
        let plan = self.learning.pending.context("missing learning choice")?;
        let info = self.data.skill_info.as_ref().context("missing SP")?;
        let (_, name, table) = self
            .learning
            .rows
            .iter()
            .find(|r| r.0 == plan.id)
            .context("missing skill")?;
        if plan.slot == u8::MAX {
            let cost = table
                .learning
                .purchase_gsp
                .get(usize::from(plan.level - 1))
                .context("missing guild skill cost")?;
            return Ok(assets
                .strings
                .getStr(7002)?
                .replace("%s", name)
                .replace("%d", &cost.to_string()));
        }
        Ok(assets
            .strings
            .getStr(1143)?
            .replace("%s", name)
            .replace("%d", &info.sp.saturating_sub(plan.sp).to_string()))
    }
    /// 989EA0、98A20E、98A738 的五个列表命中区。图标和名称来自本职业 SKL。
    pub(super) fn learning_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
        actor: &Character,
    ) -> Result<()> {
        let [x, y] = w.position;
        let guild = self
            .learning
            .rows
            .iter()
            .all(|r| (200..=211).contains(&r.0));
        let title = assets
            .strings
            .getStr(if guild { 21570 } else { 21062 })?
            .to_owned();
        let focused = self.manager.focused(w.handle);
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "game-window:learn",
                cells: [19, 22],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        let info = self
            .data
            .skill_info
            .as_ref()
            .context("missing skill information")?;
        Self::skill_tabs(
            scene,
            assets,
            font,
            [x, y],
            actor.job,
            "learn",
            self.learning.page,
        )?;
        let rows = self
            .learning
            .rows
            .iter()
            .filter(|r| r.2.skill_class.map(usize::from) == Some(self.learning.page));
        let count = rows.clone().count();
        let max = count.saturating_sub(5);
        // 98A214..98A26B 空位也绘制列表底图，但不注册点击区。
        for i in count..5 {
            layout::image(
                scene,
                assets,
                &format!("learn:empty:{i}"),
                layout::COMMON,
                26,
                [x, y + 46 + i as i32 * 43],
            )?;
        }
        let start = self.learning.start.min(max);
        for (i, (id, name, table)) in rows.skip(start).take(5).enumerate() {
            let key = format!("learn:skill:{id}");
            let top = y + 46 + i as i32 * 43;
            let row = scene.add_control(
                Control::new(
                    &key,
                    [x, top],
                    Parameters::Button(Button {
                        path: layout::COMMON.into(),
                        frames: [26; 4],
                    }),
                )?,
                assets,
            )?;
            let plan = preview(
                table,
                *id,
                actor,
                info,
                self.data.guild.as_ref(),
                self.data.inventory.currency(0).unwrap_or_default(),
            );
            if let Some(icons) = &table.icons {
                let (path, n) = &icons[usize::from(plan.is_err())];
                if assets.sprite(path, *n).is_ok() {
                    layout::image(
                        scene,
                        assets,
                        &format!("{key}:icon"),
                        path,
                        *n,
                        [x + 5, top + 4],
                    )?;
                }
            }
            layout::text(
                scene,
                assets,
                font,
                &format!("{key}:name"),
                name,
                [x + 39, top + 6, 135, 14],
                [255; 4],
            )?;
            let level = info.skills.iter().find(|v| v[1] == *id).map_or(0, |v| v[2]);
            // 98A0E5、9D9592 以已学习等级加一构造说明，超过技能表上限时不生成详情。
            if i32::from(level) < table.maximum_level && self.learning.pending.is_none() {
                scene.learning_previews.insert(
                    row.index(),
                    super::skill_info::Preview {
                        id: (*id).into(),
                        levels: dnf_game::skill::SkillLevels {
                            learned_level: level.into(),
                            level: i32::from(level) + 1,
                        },
                        has_command: false,
                        command_blocked: false,
                        context: if guild { 3 } else { 2 },
                    },
                );
            }
            let lv = assets
                .strings
                .getStr(2200)?
                .replace("%d", &level.to_string());
            layout::text(
                scene,
                assets,
                font,
                &format!("{key}:level"),
                &lv,
                [x + 174, top + 6, 40, 14],
                [255; 4],
            )?;
            const SHOP: &str = "interface/skillshop.img";
            if guild {
                if let Some((_, cost, gold)) = guild_price(table, actor, level) {
                    let points = assets
                        .strings
                        .getStr(6206)?
                        .replace("%d", &cost.to_string());
                    let fee = assets
                        .strings
                        .getStr(7004)?
                        .replace("%d", &gold.to_string());
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("{key}:cost"),
                        &points,
                        [x + 39, top + 23, 55, 14],
                        [255; 4],
                    )?;
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("{key}:gold"),
                        &fee,
                        [x + 95, top + 23, 120, 14],
                        [255; 4],
                    )?;
                }
                continue;
            }
            if let Some(cost) = price(table, actor, level) {
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:sp"),
                    SHOP,
                    0,
                    [x + 37, top + 19],
                )?;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("{key}:cost"),
                    &cost.to_string(),
                    [x + 60, top + 23, 16, 14],
                    [255; 4],
                )?;
            }
            if let Some(need) = required_level(table, level)
                && need > i64::from(actor.level)
            {
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:lv"),
                    SHOP,
                    1,
                    [x + 76, top + 19],
                )?;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("{key}:need"),
                    &need.to_string(),
                    [x + 114, top + 23, 28, 14],
                    [255; 4],
                )?;
            }
            if !has_prereqs(table, info) {
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:prerequisite"),
                    SHOP,
                    2,
                    [x + 142, top + 19],
                )?;
            }
        }
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "learn:scroll",
                [x, y + 46, 228, 215],
                max.try_into()?,
                start,
            )?;
        }
        frame.finish(scene, w.handle.generation, focused)
    }
}
