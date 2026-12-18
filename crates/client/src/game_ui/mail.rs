//! 21 邮箱、22 阅读与 115 寄信确认共用同一批邮件和草稿。
use super::{
    GameUi, IRDWindow, WindowKind,
    item_info::ItemAddress,
    item_inventory::{currency_number, item_icon},
    stack_number::CNRDStackNumberSet,
    window,
};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::{
    Frame,
    mail::{Draft, MAILBOX_LIST, Mail, Request},
};
use dnf_pvf::ui::{Control, Parameters, parameters::EditBox};

const IMG: &str = "interface/mailwindow2.img";
const NEW_MAIL: &str = "interface/newwindowui/mailwindow.img";
const LABEL: [u8; 4] = [221, 197, 147, 255];
const ROWS: usize = 5;
const INBOX: WindowKind = WindowKind::Popup(21);
const READ: WindowKind = WindowKind::Popup(22);
const CONFIRM: WindowKind = WindowKind::Popup(115);
#[derive(Default, Debug, Clone)]
pub(super) struct CNRDMailWindow {
    rows: std::collections::BTreeMap<u32, Mail>,
    gm_senders: std::collections::BTreeSet<String>,
    tab: usize,
    scroll: usize,
    remaining: u16,
    selected: u32,
    draft: Draft,
    gold: String,
    line: usize,
}
impl CNRDMailWindow {
    /// 已保存的信件与收件箱分开，最近收到的排在上方。
    fn letters(&self) -> Vec<&Mail> {
        self.rows
            .values()
            .rev()
            .filter(|m| (m.state == 3) == (self.tab == 2))
            .collect()
    }
    /// 解除附件选择不触及角色的真实物品栏。
    fn clear_attachment(&mut self) {
        self.draft.item = 0;
        self.draft.slot = 0;
        self.draft.space = 0;
        self.draft.count = 0;
    }
}
/// 数字和普通字符串共用客户端编辑控件，切图及数量框打开时不转移焦点。
pub(super) fn editor(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    value: &str,
    [x, y, w]: [i32; 3],
    limit: u32,
) -> Result<()> {
    let id = scene.add_control(
        Control::new(
            name,
            [x, y],
            Parameters::EditBox(EditBox {
                background: None,
                size: [w, font.height],
                max_units: limit,
                text_width_limit: w as u32,
                string_id: 0,
            }),
        )?,
        assets,
    )?;
    scene.set_edit_color(id, [255, 227, 171, 255])?;
    if name == "mail:text" {
        scene.set_edit_scrollable(id)?;
    } else {
        scene.set_edit_skin(
            id,
            Some(crate::edit::EditSkin {
                path: layout::COMMON.into(),
                frames: [63, 64, 65],
            }),
            assets,
        )?;
    }
    scene.set_text(id, value, font)?;
    scene.states[id.index()]
        .editor
        .as_mut()
        .context("mail edit")?
        .digits_only = matches!(name, "mail:gold" | "disjoint:fee" | "expert:count");
    Ok(())
}
/// 邮件列表和附件的命中范围按底图整行注册。
fn hit(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    value: &str,
    rect: [i32; 4],
) -> Result<crate::scene::ControlId> {
    let id = layout::text(scene, assets, font, name, value, rect, LABEL)?;
    scene.activation_rects.insert(id.index(), rect);
    Ok(id)
}
/// 金币与物品可能同时出现，品质种子不能按堆叠数量绘制。
fn contents(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    [x, y]: [i32; 2],
    m: &Mail,
) -> Result<()> {
    let label = assets.strings.getStr(5492)?.to_owned();
    layout::text(
        scene,
        assets,
        font,
        "mail:enclosure",
        &label,
        [x + 3, y + 2, 172, 15],
        LABEL,
    )?;
    if m.item.id != 0 {
        item_icon(scene, assets, "mail:item", m.item.id, [x + 194, y + 10])?;
        if dnf_game::inventory::destination(assets.equipped_catalog()?, &assets.pvf, m.item.id)?
            .stackable
        {
            layout::text(
                scene,
                assets,
                font,
                "mail:quantity",
                &m.item.additional.to_string(),
                [x + 194, y + 26, 32, 14],
                [255; 4],
            )?;
        }
    }
    layout::image(scene, assets, "mail:money", IMG, 15, [x + 5, y + 20])?;
    hit(
        scene,
        assets,
        font,
        "mail:attachment",
        &currency_number(m.gold),
        [x + 28, y + 19, 150, 18],
    )?;
    hit(scene, assets, font, "mail:extract", "", [x, y, 227, 42])?;
    Ok(())
}
impl GameUi {
    /// 邮件在角色选择时随 GameUi 重建，关窗时保留已同步页面。
    pub(crate) fn mail_open(&self) -> bool {
        self.manager.find(INBOX).is_some()
    }
    /// 数量框仅在寄信页向草稿回填。
    pub(super) fn mail_choosing(&self) -> bool {
        self.mail_open() && self.mail.tab == 1
    }
    /// 阅读或寄信确认时禁止操作底层列表。
    pub(super) fn mail_modal(&self) -> bool {
        self.manager.find(READ).is_some() || self.manager.find(CONFIRM).is_some()
    }
    /// 取消阅读或发送确认。
    fn close_letter(&mut self) -> Result<()> {
        self.manager.close_popup_type(22)?;
        self.manager.close_popup_type(115)?;
        self.manager.proc();
        Ok(())
    }
    /// 关窗时清除未发出的正文和槽位。
    pub(super) fn close_mail(&mut self) -> Result<()> {
        if self.mail_open() {
            self.cancel_stack_number();
            self.close_letter()?;
            self.manager.close_popup_type(21)?;
            self.manager.proc();
            self.mail.draft = Draft::default();
            self.mail.gold.clear();
            self.mail.tab = 0;
            self.mail.scroll = 0;
        }
        Ok(())
    }
    /// 优先关闭上层窗口。
    pub(crate) fn mail_escape(&mut self) -> Result<()> {
        if self.mail_modal() {
            self.close_letter()
        } else {
            self.close_mail()
        }
    }
    /// 数量框完成时保留服务器需要复核的编号与槽位。
    pub(super) fn attach_mail(&mut self, a: ItemAddress, count: u32) {
        self.mail.draft.space = a.space;
        self.mail.draft.slot = a.slot;
        self.mail.draft.item = a.id;
        self.mail.draft.count = count;
    }
    /// 收件箱、寄信和保存页的事件。仓库与赠礼不能同时选取相同物品。
    pub(crate) fn mail_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
        channel: Option<&dnf_protocol::channel::ChannelInfo>,
    ) -> Result<(bool, Option<Request>)> {
        let notice = |id| -> Result<Modal> {
            Ok(Modal::Notice {
                message: assets.strings.getStr(id)?.into(),
            })
        };
        if !self.mail_open() {
            if !self.npc_active()
                && events
                    .iter()
                    .filter(|e| matches!(e.kind, EventKind::Clicked))
                    .filter_map(|e| {
                        scene
                            .town_npcs
                            .iter()
                            .find(|n| n.control == e.control)?
                            .index
                    })
                    .any(|id| {
                        dnf_pvf::npc::Npc::load(&assets.pvf, id)
                            .is_ok_and(|n| n.role("[post box]").is_some())
                    })
            {
                // 42389F 保存 CHANNELINFO 大区字节，9FC7D0 对零及越界值使用首组。
                let groups = &dnf_protocol::channel::GROUPS;
                let number = channel.context("missing mailbox channel")?.group;
                let group = groups
                    .get(usize::from(number.saturating_sub(1)))
                    .unwrap_or(&groups[0]);
                self.mail.gm_senders = dnf_pvf::channel::gm_senders(&assets.pvf, group)?;
                self.close_storage()?;
                self.close_emblem()?;
                self.close_npc()?;
                self.manager.open(INBOX, [78, 153])?;
                return Ok((true, Some(Request::Open)));
            }
            return Ok((false, None));
        }
        let active = if self.manager.find(CONFIRM).is_some() {
            CONFIRM
        } else if self.manager.find(READ).is_some() {
            READ
        } else {
            INBOX
        };
        let h = self.manager.find(active).context("missing mail window")?;
        for e in events {
            if active == INBOX
                && self.mail_choosing()
                && let EventKind::ItemPicked(a) | EventKind::ItemRightClicked(a) = e.kind
            {
                let cat = assets.equipped_catalog()?;
                if let Some(i) = self
                    .data
                    .inventory
                    .item(a.space, a.slot)
                    .filter(|i| i.id == a.id)
                    && self.data.item_lock(a.space, a.slot).is_none()
                    && let Ok(dst) = dnf_game::inventory::destination(cat, &assets.pvf, a.id)
                    && dst.accepts(a.space, a.slot)
                    && !(a.space == 0 && dst.slots.start == 105)
                    && dnf_game::inventory::transferable(&cat.item_info(&assets.pvf, a.id)?, i)
                {
                    if dst.stackable && i.additional > 1 {
                        self.inventory.stack_number = Some(CNRDStackNumberSet {
                            source: a,
                            destination: None,
                            pointer: scene.pointer.unwrap_or_default(),
                            maximum: i.additional,
                            text: i.additional.to_string(),
                            discard: None,
                        });
                    } else {
                        self.attach_mail(a, 1)
                    }
                } else {
                    *modal = Some(notice(2062)?);
                }
                return Ok((true, None));
            }
            if e.window_generation != Some(h.generation) {
                continue;
            }
            let name = e.name.as_str();
            match &e.kind {
                EventKind::TextChanged(t) => {
                    match name {
                        "mail:to" => self.mail.draft.to = t.clone(),
                        "mail:gold" => {
                            self.mail.gold = t.clone();
                            self.mail.draft.gold = if t.is_empty() {
                                0
                            } else {
                                t.parse().unwrap_or(u32::MAX)
                            }
                        }
                        "mail:text" => self.mail.draft.text = t.clone(),
                        _ => {}
                    }
                    continue;
                }
                EventKind::ValueChanged(v) if name == "mail:scroll" => {
                    let max = self.mail.letters().len().saturating_sub(ROWS);
                    self.mail.scroll = usize::try_from(*v)?.min(max);
                    if self.mail.scroll == max && self.mail.remaining > 0 {
                        return Ok((true, Some(Request::Open)));
                    }
                    continue;
                }
                EventKind::WindowMoved(p) => {
                    self.manager.move_window(h, *p)?;
                    continue;
                }
                EventKind::WindowActivated { raise } => {
                    self.manager.focus(h)?;
                    if *raise {
                        self.manager.raise(h)?
                    }
                    continue;
                }
                EventKind::Clicked => {}
                _ => continue,
            }
            let mut request = None;
            match name {
                "mail:close" | "mail:leave" => self.close_mail()?,
                "mail:cancel" | "letter:close" | "confirm:close" => self.close_letter()?,
                "mail:inbox" | "mail:saved" => {
                    self.mail.tab = if name == "mail:inbox" { 0 } else { 2 };
                    self.mail.scroll = 0;
                    request = Some(Request::Open);
                }
                "mail:send" | "mail:reply" => {
                    if name == "mail:reply" {
                        self.mail.draft.to = self.mail.rows[&self.mail.selected].sender.clone();
                        self.close_letter()?;
                    }
                    self.mail.tab = 1;
                    self.manager.open(WindowKind::Resident(0), [334, 40])?;
                }
                "mail:more" => self.mail.line += 1,
                "mail:back" => self.mail.line = self.mail.line.saturating_sub(1),
                "mail:submit" => {
                    let d = &self.mail.draft;
                    if d.to.is_empty() {
                        *modal = Some(notice(2053)?)
                    } else if d.text.contains('%') {
                        *modal = Some(notice(2082)?)
                    } else if !d.valid() {
                        *modal = Some(notice(2054)?)
                    } else if d.gold + d.fee() > self.data.inventory.currency(0).unwrap_or(0) {
                        *modal = Some(notice(2060)?)
                    } else {
                        self.manager.open(CONFIRM, [206, 170])?;
                    }
                }
                "mail:accept" => {
                    self.close_letter()?;
                    request = Some(Request::Send(self.mail.draft.clone()));
                }
                "mail:extract" | "mail:attachment" if active == INBOX => {
                    self.mail.clear_attachment()
                }
                "mail:extract" | "mail:attachment" => {
                    let id = self.mail.selected;
                    if self.mail.rows[&id].attached() {
                        request = Some(Request::Extract(id))
                    }
                }
                "mail:save" | "mail:delete" => {
                    let id = self.mail.selected;
                    if self.mail.rows[&id].attached() {
                        *modal = Some(notice(5495)?)
                    } else {
                        request = Some(Request::Change(id, if name == "mail:save" { 3 } else { 0 }))
                    }
                }
                _ if name.starts_with("mail:row:") => {
                    let id = name[9..].parse()?;
                    self.mail.selected = id;
                    self.mail.line = 0;
                    self.manager.open(READ, [206, 135])?;
                    if self.mail.rows[&id].state == 1 {
                        request = Some(Request::Change(id, 2))
                    }
                }
                _ => continue,
            }
            return Ok((true, request));
        }
        if self.mail_choosing() && !self.mail_modal() {
            self.events(events, scene, assets)?;
        }
        Ok((true, None))
    }
    /// 列表来自通知，状态变更只在同编号成功应答后反映到窗口。
    pub(crate) fn mail_result(
        &mut self,
        assets: &Assets,
        req: Request,
        result: Result<u16, u8>,
        frames: &[Frame],
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let mut message = None;
        match result {
            Err(e) => {
                message = Some(match e {
                    4 => 2057,
                    7 => 2071,
                    10 => 2060,
                    19 => 2059,
                    23 => 2062,
                    _ => 2061,
                })
            }
            Ok(left) => match req {
                Request::Open => {
                    for f in frames
                        .iter()
                        .filter(|f| f.kind == 0 && f.opcode == MAILBOX_LIST)
                    {
                        let (append, _, rows) = Mail::read(&f.body, |id| {
                            Ok(assets
                                .equipped_catalog()?
                                .0
                                .get(&id)
                                .is_some_and(|i| i.avatar.is_some()))
                        })?;
                        if !append {
                            self.mail.rows.clear()
                        }
                        let now = dnf_game::inventory::unix_seconds() as u32;
                        self.mail.rows.extend(rows.into_iter().map(|(key, mut m)| {
                            if m.time == 0 && m.seconds > 0 {
                                m.time = now.saturating_sub(
                                    dnf_protocol::mail::RETENTION.saturating_sub(m.seconds),
                                );
                            }
                            (key, m)
                        }));
                    }
                    self.mail.remaining = left;
                }
                Request::Extract(id) => {
                    if let Some(m) = self.mail.rows.get_mut(&id) {
                        m.item = Default::default();
                        m.gold = 0;
                        if m.text.is_empty() {
                            self.mail.rows.remove(&id);
                            self.close_letter()?;
                        }
                    }
                }
                Request::Change(id, action) => {
                    if action == 0 {
                        self.mail.rows.remove(&id);
                    } else if let Some(m) = self.mail.rows.get_mut(&id) {
                        m.state = action;
                    }
                    if action != 2 {
                        self.close_letter()?
                    }
                }
                Request::Send(_) => {
                    self.mail.draft = Draft::default();
                    self.mail.gold.clear();
                    message = Some(2063);
                }
            },
        }
        self.mail.scroll = self
            .mail
            .scroll
            .min(self.mail.letters().len().saturating_sub(ROWS));
        if let Some(id) = message {
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(id)?.into(),
            })
        }
        Ok(())
    }
    /// 9FEBD8 的三个页签和收件纸张，9FA8D2 的阅读框。
    pub(super) fn mail_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let [x, y] = w.position;
        let generation = w.handle.generation;
        let b = &self.mail;
        if w.kind != INBOX {
            scene.begin_modal();
            let read = w.kind == READ;
            let title = assets
                .strings
                .getStr(if read { 21118 } else { 21113 })?
                .to_owned();
            let frame = window::frame(
                scene,
                assets,
                font,
                w,
                window::FrameStyle {
                    name: if read { "letter" } else { "confirm" },
                    cells: if read { [19, 15] } else { [19, 10] },
                    accessory: 0,
                    title: &title,
                },
                true,
            )?;
            if read {
                let m = b.rows.get(&b.selected).context("selected mail missing")?;
                let label = format!("{} {}", assets.strings.getStr(5491)?, m.sender);
                layout::text(
                    scene,
                    assets,
                    font,
                    "mail:sender",
                    &label,
                    [x + 4, y + 9, 220, 14],
                    LABEL,
                )?;
                layout::image(scene, assets, "mail:paper", NEW_MAIL, 1, [x - 1, y + 4])?;
                let lines = layout::lines(font, &m.text, 219)?;
                for (j, l) in lines.iter().skip(b.line).take(5).enumerate() {
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("mail:line:{j}"),
                        l,
                        [x + 4, y + 36 + 15 * j as i32, 218, 15],
                        [255, 227, 171, 255],
                    )?;
                }
                if b.line > 0 {
                    layout::button(scene, assets, font, "mail:back", "<", [x + 116, y + 93], 12)?;
                }
                if b.line + 5 < lines.len() {
                    layout::button(scene, assets, font, "mail:more", ">", [x + 172, y + 93], 12)?;
                }
                if m.attached() {
                    contents(scene, assets, font, [x, y + 130], m)?;
                }
                for (j, (name, id)) in [
                    ("reply", 21115),
                    ("save", 21116),
                    ("delete", 21117),
                    ("cancel", 21108),
                ]
                .into_iter()
                .enumerate()
                {
                    layout::numbered_button(
                        scene,
                        assets,
                        font,
                        &format!("mail:{name}"),
                        id,
                        [x + j as i32 * 57, y + 171],
                        12,
                    )?;
                }
            } else {
                for (n, (id, val)) in [
                    (5487, b.draft.to.clone()),
                    (5488, b.draft.gold.to_string()),
                    (5490, b.draft.fee().to_string()),
                ]
                .into_iter()
                .enumerate()
                {
                    let s = format!("{} {}", assets.strings.getStr(id)?, val);
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("mail:check:{n}"),
                        &s,
                        [x + 5, y + 18 + n as i32 * 18, 216, 16],
                        [255; 4],
                    )?;
                }
                if b.draft.item != 0 {
                    item_icon(
                        scene,
                        assets,
                        "mail:confirm-item",
                        b.draft.item,
                        [x + 175, y + 53],
                    )?;
                }
                layout::numbered_button(
                    scene,
                    assets,
                    font,
                    "mail:accept",
                    21113,
                    [x + 52, y + 97],
                    12,
                )?;
                layout::numbered_button(
                    scene,
                    assets,
                    font,
                    "mail:cancel",
                    21108,
                    [x + 125, y + 97],
                    12,
                )?;
            }
            return frame.finish(scene, generation, true);
        }
        // 9FFA6B 至 9FFACA 设置 21114 号标题、19×20 格和类型 5。
        let title = assets.strings.getStr(21114)?.to_owned();
        let focused = self.manager.focused(w.handle);
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "mail",
                cells: [19, 20],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        // 9FFB52 至 9FFC2A 使用 WindowCommon 的 86..89，每隔 70 像素一个页签。
        let mut tabs = Vec::new();
        for (j, name) in ["inbox", "send", "saved"].iter().enumerate() {
            let button = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("mail:{name}"),
                21110 + j as i32,
                [x + 2 + 70 * j as i32, y + 17],
                86,
            )?;
            tabs.push(crate::tabs::Tab {
                button,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, b.tab)?;
        layout::image(scene, assets, "mail:divider", NEW_MAIL, 2, [x - 2, y + 35])?;
        if b.tab == 1 {
            let d = &b.draft;
            // 9FD109 至 9FD12C 的寄信纸，收件人与金额框取 9FEC1F、9FEC72。
            layout::image(scene, assets, "mail:body-bg", NEW_MAIL, 0, [x - 1, y + 63])?;
            for (key, id, dx, dy) in [
                ("to", 5487, 3, 46),
                ("gold", 5488, 4, 198),
                ("balance", 5489, 4, 216),
                ("fee", 5490, 137, 216),
            ] {
                let label = assets.strings.getStr(id)?.to_owned();
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("mail:label:{key}"),
                    &label,
                    [x + dx, y + dy, 56, 15],
                    LABEL,
                )?;
            }
            editor(
                scene,
                assets,
                font,
                "mail:to",
                &d.to,
                [x + 57, y + 46, 170],
                12,
            )?;
            editor(
                scene,
                assets,
                font,
                "mail:text",
                &d.text,
                [x + 4, y + 171, 217],
                512,
            )?;
            let mut lines = layout::lines(font, &d.text, 217)?;
            // 当前正在编辑的那一行已有光标和文字，预览只显示此前折行。
            lines.pop();
            for (j, l) in lines.iter().skip(lines.len().saturating_sub(6)).enumerate() {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("mail:preview:{j}"),
                    l,
                    [x + 4, y + 69 + j as i32 * 15, 217, 15],
                    [255, 227, 171, 255],
                )?;
            }
            editor(
                scene,
                assets,
                font,
                "mail:gold",
                &b.gold,
                [x + 60, y + 197, 120],
                20,
            )?;
            let left = self
                .data
                .inventory
                .currency(0)
                .unwrap_or(0)
                .saturating_sub(d.gold)
                .saturating_sub(d.fee());
            layout::text(
                scene,
                assets,
                font,
                "mail:balance",
                &left.to_string(),
                [x + 48, y + 216, 85, 15],
                LABEL,
            )?;
            layout::text(
                scene,
                assets,
                font,
                "mail:fee",
                &d.fee().to_string(),
                [x + 174, y + 216, 53, 15],
                LABEL,
            )?;
            if d.item != 0 {
                item_icon(scene, assets, "mail:item", d.item, [x + 195, y + 196])?;
                layout::text(
                    scene,
                    assets,
                    font,
                    "mail:count",
                    &d.count.to_string(),
                    [x + 195, y + 210, 30, 14],
                    [255; 4],
                )?;
            }
            hit(
                scene,
                assets,
                font,
                "mail:extract",
                "",
                [x + 191, y + 191, 36, 36],
            )?;
            layout::numbered_button(
                scene,
                assets,
                font,
                "mail:submit",
                21113,
                [x + 59, y + 238],
                12,
            )?;
            layout::numbered_button(
                scene,
                assets,
                font,
                "mail:leave",
                0x5399,
                [x + 116, y + 238],
                12,
            )?;
        } else {
            let letters = b.letters();
            let max = letters.len().saturating_sub(ROWS);
            let scroll = b.scroll.min(max);
            // 9FFCEC、9FDD94、9FDDAD 从页签区域顶部开始排列五个固定邮件格。
            for j in 0..ROWS {
                let position = [x, y + 46 + 43 * j as i32];
                mail_row(
                    scene,
                    assets,
                    font,
                    j,
                    position,
                    letters.get(scroll + j).copied(),
                    &b.gm_senders,
                )?;
            }
            // 9FDD09 设置横向偏移 219，轨道 186 像素，两端按钮各 13 像素。
            layout::vertical_scroll(
                scene,
                assets,
                "mail:scroll",
                [x, y + 46, 228, 212],
                max.try_into()?,
                scroll,
            )?;
        }
        frame.finish(scene, generation, focused)
    }
}

/// 9FB760 至 9FBA6D。保存页用本地日期，收件页依次降为日、时、分。
fn deadline(assets: &Assets, m: &Mail) -> Result<(i32, String, [u8; 4])> {
    use dnf_protocol::mail::RETENTION;
    let now = dnf_game::inventory::unix_seconds();
    if m.state == 3 {
        let offset = time::UtcOffset::from_hms(8, 0, 0)?;
        let date = time::OffsetDateTime::from_unix_timestamp(i64::from(m.time))?.to_offset(offset);
        return Ok((
            169,
            format!(
                "{:02}/{:02}/{:02}",
                date.year() - 2000,
                u8::from(date.month()),
                date.day()
            ),
            [255; 4],
        ));
    }
    let seconds = if m.time != 0 {
        (i64::from(m.time) + i64::from(RETENTION) - now).clamp(1, RETENTION.into()) as u32
    } else {
        m.seconds
    };
    let amber = 0xff00b1ffu32.to_le_bytes();
    let red = 0xff3232ffu32.to_le_bytes();
    let (id, value, color) = match seconds {
        0 => (2070, 0, [255; 4]),
        86400..=u32::MAX => (2050, seconds / 86400, [255; 4]),
        3600..=86399 => (
            2051,
            seconds / 3600,
            if seconds / 3600 > 5 { [255; 4] } else { amber },
        ),
        _ => (
            2052,
            (seconds / 60).max(1),
            if seconds / 60 > 30 { amber } else { red },
        ),
    };
    Ok((
        176,
        assets.strings.getStr(id)?.replace("%d", &value.to_string()),
        color,
    ))
}

/// 9FD350 先绘制格底和图标凹槽，再分别绘制附件、两行文字、期限及悬停叠加。
fn mail_row(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    j: usize,
    [x, y]: [i32; 2],
    row: Option<&Mail>,
    gm_senders: &std::collections::BTreeSet<String>,
) -> Result<()> {
    let base = layout::image(
        scene,
        assets,
        &format!("mail:slot:{j}"),
        layout::COMMON,
        26,
        [x, y],
    )?;
    layout::image(
        scene,
        assets,
        &format!("mail:socket:{j}"),
        layout::COMMON,
        57,
        [x + 5, y + 5],
    )?;
    let Some(m) = row else { return Ok(()) };
    let pos = [x + 6, y + 6];
    if m.item.id != 0 {
        item_icon(scene, assets, &format!("mail:icon:{j}"), m.item.id, pos)?;
        scene.item_slot(
            base,
            pos,
            12,
            super::emblem::TEMP_SPACE,
            j as u16,
            Some(&m.item),
        );
    } else {
        // 9FAE3A 与 9FCE0D 共用物品指针。仅有金币时仍画信封，金币图标在第二行。
        layout::image(scene, assets, &format!("mail:letter:{j}"), IMG, 29, pos)?;
    }
    let color = 0xff93c5d3u32.to_le_bytes();
    // 9FCD07 的标识与文字分开绘制，9FCD3D 将发件人移到标识右侧。
    let sender_rect = if gm_senders.contains(&m.sender) {
        layout::image(
            scene,
            assets,
            &format!("mail:gm:{j}"),
            IMG,
            31,
            [x + 42, y + 6],
        )?;
        [x + 108, y + 9, 216 - 108, 14]
    } else {
        [x + 42, y + 6, 130, 14]
    };
    layout::text(
        scene,
        assets,
        font,
        &format!("mail:from:{j}"),
        &m.sender,
        sender_rect,
        color,
    )?;
    if !m.text.is_empty() || m.item.id != 0 {
        let text = if !m.text.is_empty() {
            m.text.lines().next().unwrap_or_default().to_owned()
        } else {
            let catalog = assets.equipped_catalog()?;
            let f = catalog.item_info(&assets.pvf, m.item.id)?;
            let part = catalog.0.get(&m.item.id).map(|e| e.slot);
            super::item_info::instance_name(assets, &f, part, m.item.attribute)?
        };
        layout::text(
            scene,
            assets,
            font,
            &format!("mail:subject:{j}"),
            &text,
            [x + 41, y + 24, 130, 14],
            color,
        )?;
    } else if m.gold > 0 {
        layout::image(
            scene,
            assets,
            &format!("mail:gold:{j}"),
            IMG,
            15,
            [x + 42, y + 19],
        )?;
        layout::text(
            scene,
            assets,
            font,
            &format!("mail:amount:{j}"),
            &currency_number(m.gold),
            [x + 61, y + 21, 110, 14],
            color,
        )?;
    }
    let (offset, limit, color) = deadline(assets, m)?;
    layout::text(
        scene,
        assets,
        font,
        &format!("mail:expiry:{j}"),
        &limit,
        [x + offset, y + 16, 216 - offset, 14],
        color,
    )?;
    let id = hit(
        scene,
        assets,
        font,
        &format!("mail:row:{}", m.id),
        "",
        [x, y, 216, 40],
    )?;
    scene.activation_hover.insert(
        id.index(),
        dnf_pvf::ui::parameters::Image {
            sprite: dnf_pvf::ui::parameters::SpriteRef {
                path: layout::COMMON.into(),
                frame: 27,
            },
            effect: 2,
        },
    );
    Ok(())
}
