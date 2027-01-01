//! 项目公会仓库。4A41BC 请求的 171 在本版是空工厂，明确复用个人金库的格子、物品栏和数量窗。
use super::{
    GameUi, WindowKind,
    item_info::ItemAddress,
    stack_number::{CNRDStackNumberSet, StackAction},
};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    global::window::SetEnableControl,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::inventory;
use dnf_protocol::{
    avatar::Cell,
    guild::{
        Command,
        storage::{Action, Entry, GUILD_STORAGE, Snapshot, Transfer},
    },
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Contents {
    #[default]
    Personal,
    Guild,
    Log,
}

impl Contents {
    /// 金库原版每格三十像素，顶部十八、底部三排操作，滚动后最多显示八行。
    pub(super) fn rows(self, capacity: u16) -> i32 {
        if self == Self::Log {
            26
        } else {
            i32::from((18 + 30 * capacity.div_ceil(8).clamp(3, 8) + 80).div_ceil(13))
        }
    }
}

/// 按 21591..21593 的扩容用语显示本次新增格数。所需费用与基地使用同一组资源词条。
pub(super) fn quote(assets: &Assets, stage: u8) -> Result<String> {
    let [_, gold, points, tickets, slots] = assets
        .guild_rules()?
        .storage_upgrade(stage)
        .context("missing guild storage quote")?;
    let s = |id| assets.strings.getStr(id);
    Ok([
        s(21592)?.replace("%d", &slots.to_string()),
        String::new(),
        s(21593)?.to_owned(),
        s(21480)?.replace("%d", &points.to_string()),
        s(21481)?.replace("%d", &tickets.to_string()),
        format!("{} {}", gold, s(424)?),
    ]
    .join("\n"))
}

/// 21597、21598 沿用邮件的东八区日期。先替换格式参数再插入角色名，名称中的百分号不再参与解析。
fn log_line(assets: &Assets, entry: &Entry) -> Result<String> {
    let date = time::OffsetDateTime::from_unix_timestamp(i64::from(entry.timestamp))?
        .to_offset(time::UtcOffset::from_hms(8, 0, 0)?);
    let item = if entry.item == 0 {
        assets.strings.getStr(424)?.to_owned()
    } else {
        let fields = assets
            .equipped_catalog()?
            .item_info(&assets.pvf, entry.item)?;
        super::item_info::instance_name(assets, &fields, None, 0)?
    };
    let pattern = assets
        .strings
        .getStr(if entry.deposit { 21597 } else { 21598 })?
        .replacen("%04d", &format!("{:04}", date.year()), 1)
        .replacen("%02d", &format!("{:02}", u8::from(date.month())), 1)
        .replacen("%02d", &format!("{:02}", date.day()), 1)
        .replacen("%02d", &format!("{:02}", date.hour()), 1)
        .replacen("%02d", &format!("{:02}", date.minute()), 1)
        .replacen("%d", &entry.amount.to_string(), 1);
    let (prefix, rest) = pattern
        .split_once("%s")
        .context("missing guild storage log user")?;
    Ok(format!(
        "{prefix}{}{}",
        entry.name,
        rest.replacen("%s", &item, 1)
    ))
}

impl GameUi {
    /// 项目指定按 21595 排除新成员和普通成员，公会基地是仓库所属对象。
    pub(super) fn can_use_guild_storage(&self) -> bool {
        self.data.guild.as_ref().is_some_and(|g| g.agit) && matches!(self.guild_grade(), Some(1..=3))
    }

    /// 个人金库与公会仓库共用一种窗口，一次只有一个格子数据来源。
    pub(super) fn guild_storage_open(&self) -> bool {
        self.storage_open() && self.inventory.storage_contents != Contents::Personal
    }

    /// 关窗、移交、降职或删除基地后撤销旧数量框，跨成员刷新不会自动打开一个已关闭的窗口。
    pub(crate) fn refresh_guild_facilities(&mut self, opcode: u16) -> Result<bool> {
        let changed = self.refresh_facility_service()?;
        if !self.guild_storage_open() {
            return Ok(changed);
        }
        let Some(s) = self
            .data
            .guild_storage
            .as_ref()
            .filter(|s| s.guild_id == self.data.guild_id && self.can_use_guild_storage())
        else {
            self.close_storage()?;
            return Ok(true);
        };
        if opcode != GUILD_STORAGE {
            return Ok(changed);
        }
        if self.inventory.stack_number.as_ref().is_some_and(|n| matches!(n.action,
            StackAction::GuildStorage(_, _, r) | StackAction::GuildGold { revision: r, .. } if r != s.revision
        )) {
            self.cancel_stack_number();
        }
        self.fit_guild_storage()?;
        Ok(true)
    }

    /// 扩容和切换流水页时与 A26A10 的金库底边一致，避免挡住下方快捷栏。
    fn fit_guild_storage(&mut self) -> Result<()> {
        let Some(handle) = self.manager.find(WindowKind::Popup(24)) else {
            return Ok(());
        };
        let s = self
            .data
            .guild_storage
            .as_ref()
            .context("missing guild storage")?;
        let height = self.inventory.storage_contents.rows(s.capacity) * 13;
        let [x, y] = self.manager.window(handle)?.position;
        if y + height > 400 {
            self.manager.move_window(handle, [x, 400 - height])?;
        }
        Ok(())
    }

    /// 打开应答与快照全部收到后才切换仓库。余额和物品以通知为准，失败不修改库存。
    pub(super) fn guild_storage_result(
        &mut self,
        assets: &Assets,
        action: Action,
        error: Option<u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        if let Some(error) = error {
            let id = match error {
                100 => 19140,
                180 => 21496,
                178 => 21493,
                184 => 21494,
                185 => 1660,
                _ if matches!(action, Action::Upgrade(_)) => 21594,
                36 => 21595,
                23 if matches!(action, Action::Gold { .. }) => 658,
                23 => 2062,
                _ => 44013,
            };
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(id)?.to_owned(),
            });
            return Ok(());
        }
        let Some(s) = self
            .data
            .guild_storage
            .as_ref()
            .filter(|s| s.guild_id == self.data.guild_id && self.can_use_guild_storage())
        else {
            return Ok(());
        };
        match action {
            Action::Open => {
                let rows = Contents::Guild.rows(s.capacity);
                self.close_storage()?;
                self.open_storage_contents(Contents::Guild, rows)?;
            }
            Action::History(_) if self.guild_storage_open() => {
                self.inventory.storage_contents = Contents::Log;
                self.inventory.storage_scroll = 0;
                self.inventory.storage_action = None;
                self.fit_guild_storage()?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 共享空间使用原物品格和提示，底部按原词条分别提供物品、金币、仓库流水和扩容。
    pub(super) fn guild_storage_footer(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        s: &Snapshot,
    ) -> Result<()> {
        let top = y + Contents::Guild.rows(s.capacity) * 13 - 76;
        let count = assets
            .strings
            .getStr(21612)?
            .replacen("%d", &s.items.len().to_string(), 1)
            .replacen("%d", &s.capacity.to_string(), 1);
        let money = format!("{} {}", assets.strings.getStr(424)?, s.gold);
        let color = [230, 200, 155, 255];
        if s.stage == 0 {
            for (i, line) in quote(assets, 0)?.lines().enumerate() {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("storage:quote:{i}"),
                    line,
                    [x + 12, y + 22 + 14 * i as i32, 226, 14],
                    [255; 4],
                )?;
            }
        }
        layout::text(
            scene,
            assets,
            font,
            "storage:count",
            &count,
            [x + 10, top + 4, 130, 16],
            color,
        )?;
        layout::text(
            scene,
            assets,
            font,
            "storage:gold",
            &money,
            [x + 10, top + 29, 122, 16],
            color,
        )?;
        for (key, title, position, enabled) in [
            ("storage:history", 21599, [x + 151, top], true),
            (
                "storage:upgrade",
                21591,
                [x + 9, top + 50],
                self.data.guild.as_ref().is_some_and(|g| g.master)
                    && assets.guild_rules()?.storage_upgrade(s.stage).is_some(),
            ),
        ] {
            let button = layout::numbered_button(scene, assets, font, key, title, position, 90)?;
            SetEnableControl(scene, button, enabled)?;
        }
        let held = self.data.inventory.currency(0).unwrap_or_default();
        for (key, id, dx, enabled) in [
            ("deposit", 21610, 130, held > 0 && s.gold < u32::MAX),
            ("withdraw", 21611, 189, s.gold > 0 && held < u32::MAX),
        ] {
            let label = format!(
                "{}{}",
                assets.strings.getStr(id)?,
                assets.strings.getStr(424)?
            );
            let b = layout::button(
                scene,
                assets,
                font,
                &format!("storage:gold-{key}"),
                &label,
                [x + dx, top + 25],
                12,
            )?;
            SetEnableControl(scene, b, s.capacity > 0 && enabled)?;
            let b = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("storage:{key}"),
                id,
                [x + dx, top + 50],
                12,
            )?;
            SetEnableControl(scene, b, s.capacity > 0)?;
        }
        Ok(())
    }

    /// 日志页按服务端页号请求，页内滚动逐条前进。只解析可见行的物品名。
    pub(super) fn guild_storage_log(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        let s = self
            .data
            .guild_storage
            .as_ref()
            .context("missing guild storage log")?;
        let max = s.log.len().saturating_sub(7);
        let start = self.inventory.storage_scroll.min(max);
        for (i, entry) in s.log.iter().skip(start).take(7).enumerate() {
            let text = log_line(assets, entry)?;
            // 将 21597、21598 的时间戳单列一行，避免数量在首行末尾被截断。
            let (stamp, rest) = text.split_once(']').context("missing guild storage timestamp")?;
            let label = format!("{stamp}]\n{}", rest.trim_start());
            for (j, line) in layout::lines(font, &label, 220)?.iter().take(3).enumerate() {
                let id = layout::text(
                    scene,
                    assets,
                    font,
                    &format!("storage:log:{i}:{j}"),
                    line,
                    [x + 9, y + 20 + i as i32 * 41 + j as i32 * 13, 220, 13],
                    [255; 4],
                )?;
                scene.register_help_text(id, [0, 0, 220, 13], [110, 0], text.clone())?;
            }
        }
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "storage:scroll",
                [x + 2, y + 18, 249, 284],
                max.try_into()?,
                start,
            )?;
        }
        for (key, id, dx, enabled) in [
            ("prev", 6420, 38, s.page != 0),
            ("next", 6421, 98, s.more),
            ("back", 21243, 158, true),
        ] {
            let b = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("storage:{key}"),
                id,
                [x + dx, y + 309],
                12,
            )?;
            SetEnableControl(scene, b, enabled)?;
        }
        Ok(())
    }

    /// 仅截获当前金库代际的扩展操作。格子、标题、滚动、拖动和物品光标仍走统一分派。
    pub(crate) fn guild_storage_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<(bool, Option<Command>)> {
        if !self.guild_storage_open() || !self.can_use_guild_storage() {
            return Ok((false, None));
        }
        let Some(s) = &self.data.guild_storage else {
            return Ok((false, None));
        };
        let handle = self
            .manager
            .find(WindowKind::Popup(24))
            .context("missing guild storage window")?;
        let log = self.inventory.storage_contents == Contents::Log;
        for event in events.iter().filter(|e| {
            e.window_generation == Some(handle.generation) && matches!(e.kind, EventKind::Clicked)
        }) {
            let pointer = scene.pointer.unwrap_or_default();
            let cmd = match event.name.as_str() {
                "storage:history" if !log => Some(Action::History(0)),
                "storage:prev" if log && s.page > 0 => Some(Action::History(s.page - 1)),
                "storage:next" if log && s.more => Some(Action::History(s.page.saturating_add(1))),
                "storage:back" if log => {
                    // 仅对仍然贴底的日志页恢复仓库底边，用户拖走的窗口保留其位置。
                    let [x, y] = self.manager.window(handle)?.position;
                    if y + Contents::Log.rows(s.capacity) * 13 == 400 {
                        let height = Contents::Guild.rows(s.capacity) * 13;
                        self.manager.move_window(handle, [x, 400 - height])?;
                    }
                    self.inventory.storage_contents = Contents::Guild;
                    self.inventory.storage_scroll = 0;
                    None
                }
                "storage:upgrade" if !log => {
                    self.open_service(assets, modal, "storage:upgrade", pointer)?;
                    None
                }
                "storage:gold-deposit" | "storage:gold-withdraw" if !log && s.stage > 0 => {
                    let deposit = event.name == "storage:gold-deposit";
                    let maximum = self.guild_gold_limit(deposit, s);
                    if maximum > 0 {
                        self.inventory.stack_number = Some(CNRDStackNumberSet {
                            action: StackAction::GuildGold {
                                deposit,
                                revision: s.revision,
                            },
                            pointer,
                            maximum,
                            text: maximum.to_string(),
                        });
                    }
                    None
                }
                _ => continue,
            };
            scene.cancel_item_drag();
            self.inventory.storage_action = None;
            return Ok((true, cmd.map(Command::Storage)));
        }
        Ok((false, None))
    }

    /// 余额以两边互不溢出的最小值为界，角色实际金币上限仍由服务端校验。
    fn guild_gold_limit(&self, deposit: bool, storage: &Snapshot) -> u32 {
        let held = self.data.inventory.currency(0).unwrap_or_default();
        if deposit {
            held.min(u32::MAX - storage.gold)
        } else {
            storage.gold.min(u32::MAX - held)
        }
    }

    /// 金币确认时复核方向、版本与余额。旧快照对应的数量框不能操作另一次打开的仓库。
    pub(super) fn guild_storage_gold(
        &self,
        deposit: bool,
        amount: u32,
        revision: u32,
    ) -> Option<Action> {
        let s = self.data.guild_storage.as_ref()?;
        (self.can_use_guild_storage()
            && self.inventory.storage_contents == Contents::Guild
            && s.stage != 0
            && revision == s.revision
            && amount > 0
            && amount <= self.guild_gold_limit(deposit, s))
        .then_some(Action::Gold {
            deposit,
            amount,
            revision,
        })
    }

    /// 物品来源空间 2 只表示当前格子，公会实际行从独立快照取出。自动落点和手工拖放共用资格检查。
    pub(super) fn guild_storage_move(
        &mut self,
        assets: &Assets,
        from: ItemAddress,
        destination: Option<ItemAddress>,
        pointer: [i32; 2],
        selected: Option<(u32, u32)>,
    ) -> Result<Option<Action>> {
        if !self.can_use_guild_storage() || self.inventory.storage_contents != Contents::Guild {
            return Ok(None);
        }
        let Some(s) = self.data.guild_storage.as_ref().filter(|s| {
            s.stage > 0
                && s.guild_id == self.data.guild_id
                && selected.is_none_or(|(_, revision)| s.revision == revision)
        }) else {
            return Ok(None);
        };
        let src = if from.space == 2 {
            s.items.get(&from.slot)
        } else {
            self.data.inventory.item(from.space, from.slot)
        };
        let Some(item) = src.filter(|item| item.id == from.id) else {
            return Ok(None);
        };
        let Some(rule) = inventory::guild_cargo_item(assets.equipped_catalog()?, &assets.pvf, item)
        else {
            self.inventory_notice(assets, 2062)?;
            return Ok(None);
        };
        if from.space != 2
            && (!rule.accepts(from.space, from.slot)
                || self.data.item_lock(from.space, from.slot).is_some())
        {
            return Ok(None);
        }
        let to = destination.map_or(if from.space == 2 { rule.space } else { 2 }, |d| d.space);
        let kind = match (from.space, to) {
            (2, 2) => Transfer::Move,
            (_, 2) => Transfer::Push,
            (2, _) => Transfer::Pop,
            _ => return Ok(None),
        };
        let Some(target) = rule.cargo_target(to, s.capacity) else {
            return Ok(None);
        };
        let Some(bag) = (if to == 2 {
            Some(&s.items)
        } else {
            self.data.inventory.spaces.get(&to)
        }) else {
            return Ok(None);
        };
        let mut maximum = if target.stackable { item.additional } else { 1 };
        maximum = maximum.min(target.remaining_capacity(item.id, bag.values()));
        let swap = destination.is_some_and(|d| {
            kind == Transfer::Move && d.id != 0 && (d.id != item.id || !target.stackable)
        });
        if let Some(d) = destination {
            if !target.accepts(to, d.slot)
                || bag.get(&d.slot).map_or(0, |i| i.id) != d.id
                || (kind == Transfer::Move && d.slot == from.slot)
                || (to != 2 && self.data.item_lock(to, d.slot).is_some())
                || (!swap && d.id != 0 && (!target.stackable || d.id != item.id))
            {
                return Ok(None);
            }
            if !swap && let Some(dst) = bag.get(&d.slot) {
                maximum = maximum.min(target.stack_limit.saturating_sub(dst.additional));
            }
        }
        if maximum == 0 {
            self.inventory_notice(assets, 6222)?;
            return Ok(None);
        }
        if maximum > 1 && !swap && selected.is_none() {
            self.inventory.stack_number = Some(CNRDStackNumberSet {
                action: StackAction::GuildStorage(from, destination, s.revision),
                pointer,
                maximum,
                text: maximum.to_string(),
            });
            return Ok(None);
        }
        let amount = selected.map_or(maximum, |v| v.0);
        if amount == 0 || amount > maximum {
            return Ok(None);
        }
        let slot = if let Some(d) = destination {
            d.slot
        } else {
            let Some(plan) = inventory::try_plan_with_merge(&target, item, amount, bag, |slot| {
                Ok((to == 2 || self.data.item_lock(to, slot).is_none())
                    && bag
                        .get(&slot)
                        .is_some_and(|i| target.stack_limit.saturating_sub(i.additional) >= amount))
            })?
            else {
                self.inventory_notice(assets, 0x4a42)?;
                return Ok(None);
            };
            plan[0].slot
        };
        let to = Cell {
            slot,
            id: bag.get(&slot).map_or(0, |i| i.id),
        };
        if !swap && target.cargo_plan(item, amount, to, bag, true)?.is_none() {
            return Ok(None);
        }
        Ok(Some(Action::Item {
            kind,
            from: Cell {
                slot: from.slot,
                id: from.id,
            },
            to,
            amount,
            revision: s.revision,
        }))
    }
}
