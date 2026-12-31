//! NPC 教授的普通技能。打开时读取 SKL，预览和频道采用相同的 SP 计算。
use super::{GameUi, IRDWindow, WindowKind, item_info::IconDecoration, skill_level, window};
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
    learning::{
        guild_price, has_prereqs, load, prepare_with_allowance, price, steal_limit, student_level,
        teacher_limit,
    },
};
use dnf_protocol::{Character, skill::Learned};
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{Button, NumberSet},
};

const WINDOW: WindowKind = WindowKind::Resident(4);
const CONFIRM_ID: u16 = 32;
const CONFIRM: WindowKind = WindowKind::Popup(CONFIRM_ID);

/// A1161 98A9DF 只提交已通过预览的本次学习。打开成功后保存计划，9B21F0 确认时重新校验。
#[allow(non_snake_case)]
pub(crate) fn requestBuySkill(ui: &mut GameUi, plan: Learned, position: [i32; 2]) -> Result<()> {
    crate::global::window::OpenPopupWindow(&mut ui.manager, CONFIRM_ID, position)?;
    ui.learning.pending = Some(plan);
    Ok(())
}

/// 98B345..98B443 的普通、悬停、条件不足三套四位数字，BB6E80 起向右绘制。
fn shop_numbers(value: i32, insufficient: bool, hover: bool) -> NumberSet {
    let (path, first_frame) = if insufficient {
        (skill_level::LEVEL, 39)
    } else if hover {
        (skill_level::LEVEL, 13)
    } else {
        ("interface/base.img", 25)
    };
    NumberSet {
        path: path.into(),
        first_frame,
        digits: 4,
        spacing: 0,
        alignment: 0,
        value,
        zero_pad: false,
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct SkillShop {
    steal: bool,
    rows: Vec<(u8, String, SkillDataTables)>,
    page: usize,
    start: usize,
    pub(super) learn_mode: bool,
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
    allowance: u8,
) -> Result<Learned, (i32, u32)> {
    if !(200..=211).contains(&id) {
        return prepare_with_allowance(table, id, actor, info, allowance).map_err(|code| (code, 0));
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

impl SkillShop {
    /// 989FB8..989FC7 只在学习页变化时调用 989F50 回到首行。
    fn select_page(&mut self, page: usize) {
        if self.page != page {
            self.page = page;
            self.start = 0;
        }
    }
}

impl GameUi {
    /// 56208C 只为普通学习窗口读取达人之契约的等级修正。
    fn skill_allowance(&self, assets: &Assets) -> Result<u8> {
        Ok(
            if self.data.premium_seconds(dnf_pvf::equipment::EXPERT) > 0 {
                assets.equipped_catalog()?.1.premium.skill_allowance
            } else {
                0
            },
        )
    }

    /// 94E060 分别设置两个常驻窗，重复点击右侧当前页也能让左侧跟随。
    pub(super) fn select_skill_page(&mut self, page: usize) {
        self.skill_page = page;
        self.learning.select_page(page);
    }

    /// 98C2C0 只在快捷技能分类与右侧当前页不同时联动。
    pub(crate) fn follow_skill_drag(&mut self, scene: &Scene) -> bool {
        let Some(page) = scene.dragged_skill_page() else { return false };
        if self.skill_page == page {
            return false;
        }
        self.select_skill_page(page);
        true
    }

    /// 955AE4 的常驻项在管理器 +80h，技能列表只在当前窗口存活。
    pub(crate) fn learning_open(&self) -> bool {
        self.manager.find(WINDOW).is_some()
    }
    /// 收回学习确认，清除本 NPC 的候选技能。
    pub(super) fn close_learning(&mut self) -> Result<()> {
        self.manager.close_popup_type(CONFIRM_ID)?;
        if let Some(h) = self.manager.find(WINDOW) {
            self.manager.close(h)?;
        }
        self.manager.proc();
        self.learning = Default::default();
        Ok(())
    }
    /// 98B4B0 初次打开和 415D50 学习成功共用筛选。只比较已学等级，不叠加装备加成。
    pub(crate) fn refresh_learning(&mut self) -> Result<()> {
        if self.learning.rows.is_empty() {
            return Ok(());
        }
        let growth = self
            .data
            .current
            .as_ref()
            .context("missing student")?
            .growth;
        let info = self
            .data
            .skill_info
            .as_ref()
            .context("missing skill information")?;
        let shop = &mut self.learning;
        let limit = if shop.steal { steal_limit } else { teacher_limit };
        shop.rows.retain(|(id, _, table)| {
            let level = info
                .skills
                .iter()
                .find(|s| s[1] == *id)
                .map_or(0, |s| i32::from(s[2]));
            matches!(table.skill_class, Some(0..=4))
                && limit(table, growth).is_some_and(|limit| level < limit)
        });
        // 98B8C3..98B961 优先保留当前页，原页为空时选首个非空页。
        let mut counts = [0usize; 5];
        for page in shop.rows.iter().filter_map(|r| r.2.skill_class) {
            counts[usize::from(page)] += 1;
        }
        shop.start = shop.start.min(counts[shop.page].saturating_sub(5));
        if counts[shop.page] == 0
            && let Some(first) = counts.iter().position(|&n| n > 0)
        {
            self.select_skill_page(first);
        }
        Ok(())
    }

    /// 98AF5F..98AF79 为 19×22 格的技能学习栏。一个技能在同一窗口只列一次。
    pub(super) fn open_learning(&mut self, assets: &Assets, job: u8, ids: Vec<u8>, steal: bool) -> Result<()> {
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
        self.learning.steal = steal;
        self.learning.rows = rows;
        self.refresh_learning()?;
        if !self.learning.rows.is_empty() {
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
    /// 98A7F5 先检查技能，再通过 98A9FD 打开 32 号确认窗。确认时复查等级、前置和剩余 SP。
    pub(crate) fn learning_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        actor: &Character,
        modal: &mut Option<Modal>,
    ) -> Result<Option<u8>> {
        let allowance = self.skill_allowance(assets)?;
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
                    self.manager.close_popup_type(CONFIRM_ID)?;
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
                                    allowance,
                                ) == Ok(old)
                        })
                    {
                        return Ok(Some(old.id));
                    }
                    // 9B2216 只在确认学习后恢复模式 3。
                    self.learning.learn_mode = false;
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
                ("learn:mode", EventKind::Clicked) => {
                    self.command_mode = None;
                    self.learning.learn_mode = !self.learning.learn_mode;
                    return Ok(None);
                }
                ("game-window:learn:close" | "learn:exit", EventKind::Clicked) => {
                    self.close_learning()?;
                    return Ok(None);
                }
                (key, EventKind::Clicked) => {
                    if let Some(page) = key
                        .strip_prefix("learn:page:")
                        .and_then(|s| s.parse::<usize>().ok())
                        .filter(|&v| v < 5)
                    {
                        self.learning.select_page(page);
                        return Ok(None);
                    }
                    if self.command_mode.is_some() {
                        continue;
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
                        allowance,
                    ) {
                        Ok(plan) => {
                            crate::global::window::requestBuySkill(
                                self, plan, scene.pointer.unwrap_or_default(),
                            )?;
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
            let level = info.skills.iter().find(|v| v[1] == *id).map_or(0, |v| v[2]);
            // 98A348..98A388 只比较等级，点数和前置技能各自影响对应的提示。
            let owner_level = if guild {
                self.data
                    .guild
                    .as_ref()
                    .map_or(0, |g| i64::from(g.level) + 1)
            } else {
                i64::from(actor.level.saturating_add(self.skill_allowance(assets)?))
            };
            let missing_level = student_level(table, actor.growth, level).filter(|&need| need > owner_level);
            let underlevel = missing_level.is_some();
            // 561B6F 的状态 2 仍取正常图标，561D74 在下一级标记和数字之上覆盖红色。
            if let Some([(path, n), _]) = &table.icons
                && assets.sprite(path, *n).is_ok()
            {
                let pos = [x + 5, top + 4];
                layout::image(scene, assets, &format!("{key}:icon"), path, *n, pos)?;
                let next = (i32::from(level) + 1).min(table.maximum_level);
                let digits = skill_level::level_numbers(table.skill_type, next);
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:label"),
                    &digits.path,
                    digits.first_frame,
                    [pos[0] + 9, pos[1]],
                )?;
                scene.add_control(
                    Control::new(
                        format!("{key}:level"),
                        [pos[0] + 27, pos[1]],
                        Parameters::NumberSet(digits),
                    )?,
                    assets,
                )?;
                if underlevel {
                    let (path, frame, alpha) = IconDecoration::REQUIREMENT_MASK;
                    let mask =
                        layout::image(scene, assets, &format!("{key}:mask"), path, frame, pos)?;
                    scene.set_alpha(mask, alpha)?;
                }
            }
            layout::text(
                scene,
                assets,
                font,
                &format!("{key}:name"),
                name,
                [x + 39, top + 6, 135, 14],
                if underlevel {
                    0xff3232ffu32.to_le_bytes()
                } else {
                    [255; 4]
                },
            )?;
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
            const SHOP: &str = "interface/skillshop.img";
            let points = if guild {
                if let Some((_, cost, gold)) = guild_price(table, actor, level) {
                    layout::image(
                        scene,
                        assets,
                        &format!("{key}:sp"),
                        skill_level::LEVEL,
                        147,
                        [x + 37, top + 21],
                    )?;
                    if !underlevel {
                        let fee = assets
                            .strings
                            .getStr(7004)?
                            .replace("%d", &gold.to_string());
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
                    Some((
                        cost,
                        self.data.guild.as_ref().map_or(0, |g| g.skill_points),
                        [x + 66, top + 24],
                    ))
                } else {
                    None
                }
            } else if let Some(cost) = price(table, actor, level) {
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:sp"),
                    SHOP,
                    0,
                    [x + 37, top + 19],
                )?;
                Some((cost, info.sp, [x + 60, top + 23]))
            } else {
                None
            };
            if let Some((cost, available, pos)) = points {
                // 98A571、98A63F 余额不足或等级不足时，悬停也保持红色数字。
                let red = underlevel || cost > available;
                let value = i32::from(cost);
                let number = scene.add_control(
                    Control::new(
                        format!("{key}:cost"),
                        pos,
                        Parameters::NumberSet(shop_numbers(value, red, false)),
                    )?,
                    assets,
                )?;
                if !red {
                    scene
                        .number_hover
                        .insert(number.index(), (row, shop_numbers(value, false, true)));
                }
            }
            if let Some(need) = missing_level {
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:lv"),
                    SHOP,
                    1,
                    [x + 76, top + 19],
                )?;
                scene.add_control(
                    Control::new(
                        format!("{key}:need"),
                        [x + 114, top + 23],
                        Parameters::NumberSet(shop_numbers(need.try_into()?, true, false)),
                    )?,
                    assets,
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
        // 98B154..98B326 按公共按钮的画布尺寸在底边居中排列。
        let [width, height] = frame.size;
        window::bottom_pair(
            scene,
            assets,
            font,
            [x, y, width, height],
            [("learn:mode", 0x5244), ("learn:exit", 0x5245)],
        )?;
        frame.finish(scene, w.handle.generation, focused)
    }
}

/// 确认前只持有预览，退出学习时同时收回弹窗和计划，不能提前写入角色技能。
#[test]
fn pending_skill_purchase() -> Result<()> {
    let mut ui = GameUi::default();
    let plan = Learned { sp: 20, slot: 0, id: 5, level: 1 };
    let position = [120, 80];
    crate::global::window::requestBuySkill(&mut ui, plan, position)?;
    let handle = ui.manager.find(CONFIRM).context("missing confirmation")?;
    assert_eq!(ui.manager.window(handle)?.position, position);
    assert_eq!(ui.learning.pending, Some(plan));
    assert!(ui.data.skill_info.is_none());
    ui.close_learning()?;
    assert!(ui.manager.find(CONFIRM).is_none());
    assert!(ui.learning.pending.is_none());
    assert!(ui.data.skill_info.is_none());
    Ok(())
}
