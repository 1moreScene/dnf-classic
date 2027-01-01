//! 21 邮箱、22 阅读与 115 寄信确认共用同一批邮件和草稿。
use crate::global::window::SetEnableControl;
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
pub(crate) struct CNRDMailWindow {
    pub(crate) recipients: Vec<String>,
    unloaded: u16,
    editing_body: bool,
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
    /// 4A3803..4A3863 按已加载、通知与待翻页的数量判断邮箱头顶图标。
    pub(super) fn overhead_counts(&self) -> (usize, usize) {
        (self.rows.len() + usize::from(self.unloaded), usize::from(self.remaining))
    }

    /// 已保存的信件与收件箱分开，最近收到的排在上方。
    fn letters(&self) -> Vec<&Mail> {
        self.rows
            .values()
            .rev()
            .filter(|m| (m.state == 3) == (self.tab == 2))
            .collect()
    }
    /// 9FE680 的取消会重置编辑区及暂存槽，保留邮箱窗口。
    fn reset_draft(&mut self) {
        self.clear_attachment();
        self.draft = Draft::default();
        self.gold.clear();
        self.editing_body = false;
    }

    /// 9FF57F、9FB2C1 以收件人文字判定公会群发，手输和下拉选择共用附件限制。
    fn set_recipient(&mut self, name: String, assets: &Assets) -> Result<()> {
        if name == assets.strings.getStr(6586)? {
            self.clear_attachment();
            self.draft.gold = 0;
            self.gold.clear();
        }
        self.draft.to = name;
        Ok(())
    }

    /// BB52C0 与 9FBCF1 都从同一缓冲区取当前正文。首次编辑前用 23016。
    fn outgoing(&self, assets: &Assets, guild_id: u32) -> Result<Draft> {
        let mut d = self.draft.clone();
        if d.to == assets.strings.getStr(6586)? {
            d.guild_id = guild_id;
        }
        if !self.editing_body && d.text.is_empty() {
            d.text = assets.strings.getStr(23016)?.to_owned();
        }
        Ok(d)
    }

    /// 9FFE92 的公会项在 9FFD53 的十个历史项之前，全部交给可编辑组合框管理。
    fn recipient_combo(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        use dnf_pvf::ui::parameters::{Button, ComboBox, ListBox};
        let id = scene.add_control(
            Control::new(
                "mail:to",
                [x + 57, y + 46],
                Parameters::BasicComboBox(ComboBox {
                    list: ListBox {
                        width: 170,
                        rows: 11,
                        alignment: 0,
                        scroll_bar: false,
                        selection: -1,
                    },
                    editable: true,
                    max_units: 12,
                }),
            )?,
            assets,
        )?;
        let guild = assets.strings.getStr(6586)?.to_owned();
        scene.set_items(
            id,
            std::iter::once(guild)
                .chain(self.recipients.iter().cloned())
                .enumerate()
                .map(|(index, text)| crate::scene::Item {
                    text,
                    value: index as i64,
                    enabled: true,
                })
                .collect(),
        )?;
        // 9FF09D 箭头与 9FFE8C 首行使用同一个窗口原点，9FCAC1 文字向内偏移四像素。
        scene.states[id.index()].combo_skin = Some(std::sync::Arc::new(crate::scene::ComboSkin {
            edit_border: true,
            clear_on_click: false,
            arrow: Button {
                path: layout::COMMON.into(),
                frames: [59, 60, 61, 62],
            },
            arrow_offset: [170 - 16, 43 - 46],
            row: Button {
                path: IMG.into(),
                frames: [27, 28, 28, 27],
            },
            list_offset: [53 - 57, 59 - 46],
            text_offset: [4, 4],
        }));
        scene.set_edit_color(id, [255, 227, 171, 255])?;
        scene.set_text(id, &self.draft.to, font)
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
    if name == "mail:text" {
        // 9FEE8A 指定七行，9FEE7D 指定行间隔。按代码页计算容量，保留整字。
        scene.set_edit_color(id, [255; 4])?;
        scene.set_edit_scrollable(id)?;
        scene.set_size(id, [w, 7 * font.height + 6 * 3])?;
        let edit = scene.states[id.index()]
            .editor
            .as_mut()
            .context("mail text")?;
        edit.multiline = Some((font.height + 3, 7));
        edit.gbk_limit = Some(limit as usize);
    } else {
        scene.set_edit_color(id, [255, 227, 171, 255])?;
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
    /// 9FEA36 选中条目和 9FF862 提交时必须分别检查本人的公会和职级。
    fn can_mail_guild(&self) -> bool {
        self.data.guild_id != 0 && self.guild_manager()
    }

    /// 434330 与 436ED9 共用 423170 更新未加载邮件数，拍卖结果有独立的聊天提示。
    pub(super) fn update_mail_count(&mut self, count: i16) {
        self.mail.unloaded = count.max(0) as u16;
    }

    /// 4342E7 读取未加载的邮件数，正数另向聊天栏提交 2065。
    pub(crate) fn mail_notification(&mut self, assets: &Assets, body: &[u8]) -> Result<()> {
        let count = i16::from_le_bytes(body.try_into()?);
        self.update_mail_count(count);
        if count > 0 {
            self.chatting.system_notice_color(
                31,
                assets.strings.getStr(2065)?.to_owned(),
                Some(0xff4e78ff_u32.to_le_bytes()),
            );
        }
        Ok(())
    }

    /// A50B26 查询已加载邮件与未加载数，位置由公共提示栏决定。
    pub(super) fn mail_notice(&self) -> bool {
        self.mail.unloaded > 0
            || self.mail.remaining > 0
            || self.mail.rows.values().any(|m| m.state == 1 || m.attached())
    }

    /// 邮件在角色选择时随 GameUi 重建，关窗时保留已同步页面。
    pub(crate) fn mail_open(&self) -> bool {
        self.manager.find(INBOX).is_some()
    }
    /// 数量框仅在寄信页向草稿回填。
    pub(super) fn mail_choosing(&self) -> bool {
        self.mail_open() && self.mail.tab == 1
    }
    /// 临时容器只占用当前实例。背包、宠物、装扮和快捷栏共用剩余数量。
    pub(super) fn reserved_mail_item(&self, assets: &Assets) -> Result<Option<(ItemAddress, u32)>> {
        let d = &self.mail.draft;
        if !self.mail_choosing() || d.item == 0 {
            return Ok(None);
        }
        let source = ItemAddress {
            space: d.space,
            slot: d.slot,
            id: d.item,
        };
        let remaining = if assets
            .equipped_catalog()?
            .1
            .stackables
            .contains_key(&d.item)
        {
            self.data
                .inventory
                .item(d.space, d.slot)
                .map_or(0, |i| i.additional.saturating_sub(d.count))
        } else {
            0
        };
        Ok(Some((source, remaining)))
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
            self.mail.reset_draft();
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
    /// 邮箱、未读提示和社区菜单共用大区与收件箱初始化。
    pub(crate) fn open_mail(&mut self, assets: &Assets, channel: Option<&dnf_protocol::channel::ChannelInfo>) -> Result<()> {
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
        Ok(())
    }
    /// 收件箱、寄信和保存页的事件。仓库与赠礼不能同时选取相同物品。
    pub(crate) fn mail_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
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
                    .any(|e| {
                        e.name == "hud:mail"
                            || scene
                                .town_npcs
                                .iter()
                                .find(|n| n.control == e.control)
                                .is_some_and(|n| n.post_box)
                    })
            {
                self.open_mail(assets, channel)?;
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
                && let EventKind::ItemDropped {
                    source: a,
                    destination,
                } = e.kind
                && destination.space == super::emblem::TEMP_SPACE
                && a.id != 0
            {
                if self.mail.draft.to == assets.strings.getStr(6586)? {
                    return Ok((true, None));
                }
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
                            action: super::stack_number::StackAction::Mail(a),
                            pointer: scene.pointer.unwrap_or_default(),
                            maximum: i.additional,
                            text: i.additional.to_string(),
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
                EventKind::Focus(true) if name == "mail:text" => {
                    self.mail.editing_body = true;
                    continue;
                }
                EventKind::TextChanged(t) => {
                    match name {
                        "mail:to" => self.mail.set_recipient(t.clone(), assets)?,
                        "mail:gold" if self.mail.draft.to != assets.strings.getStr(6586)? => {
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
                EventKind::Selection(index) if name == "mail:to" => {
                    // 9FEA36 首行为全体公会成员，仅会长和副会长可选。
                    if *index == 0 {
                        if self.can_mail_guild() {
                            self.mail.set_recipient(assets.strings.getStr(6586)?.to_owned(), assets)?;
                        } else {
                            let id = scene.find(name)?;
                            if let Some(editor) = &mut scene.states[id.index()].editor {
                                editor.replace(&self.mail.draft.to);
                            }
                            *modal = Some(notice(6585)?);
                        }
                    } else if let Some(recipient) = self.mail.recipients.get((*index - 1) as usize)
                    {
                        self.mail.set_recipient(recipient.clone(), assets)?;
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
                "mail:close" => self.close_mail()?,
                "mail:leave" => self.mail.reset_draft(),
                "mail:cancel" | "letter:close" | "confirm:close" => self.close_letter()?,
                "mail:inbox" | "mail:saved" => {
                    self.mail.tab = if name == "mail:inbox" { 0 } else { 2 };
                    self.mail.scroll = 0;
                    request = Some(Request::Open);
                }
                "mail:send" | "mail:reply" => {
                    if name == "mail:reply" {
                        self.mail.set_recipient(self.mail.rows[&self.mail.selected].sender.clone(), assets)?;
                        self.close_letter()?;
                    }
                    self.mail.tab = 1;
                    self.manager.open(WindowKind::Resident(0), [334, 40])?;
                }
                "mail:more" => self.mail.line += 1,
                "mail:back" => self.mail.line = self.mail.line.saturating_sub(1),
                "mail:submit" | "mail:accept" => {
                    if name == "mail:accept" {
                        self.close_letter()?;
                    }
                    let d = self.mail.outgoing(assets, self.data.guild_id)?;
                    if d.to == assets.strings.getStr(6586)? && !self.can_mail_guild() {
                        *modal = Some(notice(6585)?)
                    } else if d.to.is_empty() {
                        *modal = Some(notice(2053)?)
                    } else if d.text.contains('%') {
                        *modal = Some(notice(2082)?)
                    } else if !d.valid() {
                        *modal = Some(notice(2054)?)
                    } else if d.gold + d.fee(assets.guild_rules()?.mail) > self.data.inventory.currency(0).unwrap_or(0) {
                        *modal = Some(notice(2060)?)
                    } else if d.guild_id != 0 || name == "mail:accept" {
                        // 9FF7E8..9FF985 公会纯文字信不进入附件确认框。
                        request = Some(Request::Send(d));
                    } else {
                        self.manager.open(CONFIRM, [206, 170])?;
                    }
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
                    self.mail.unloaded = 0;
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
                Request::Send(sent) => {
                    // 9FE7E5..9FE819 跳过 6586，历史联系人只记录单独写信的角色。
                    if sent.guild_id == 0 {
                        self.mail.recipients.retain(|n| *n != sent.to);
                        self.mail.recipients.insert(0, sent.to);
                        self.mail.recipients.truncate(10);
                    }
                    self.mail.reset_draft();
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
                    (5490, b.draft.fee(assets.guild_rules()?.mail).to_string()),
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
                accessory: 5,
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
                let label = assets.strings.label(id)?.to_owned();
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
            b.recipient_combo(scene, assets, font, [x, y])?;
            editor(
                scene,
                assets,
                font,
                "mail:text",
                &d.text,
                [x + 8, y + 70, 207],
                255,
            )?;
            let body = scene.find("mail:text")?;
            let outgoing = b.outgoing(assets, self.data.guild_id)?;
            let guild = d.to == assets.strings.getStr(6586)?;
            // 9FC3B2、9FCFB4 根据当前文字选邮费，职级和公会编号另在实际提交时验证。
            let guild_fee = assets.guild_rules()?.mail;
            let fee = if guild { guild_fee } else { outgoing.fee(guild_fee) };
            let edit = scene.states[body.index()]
                .editor
                .as_mut()
                .context("mail text")?;
            if !b.editing_body && d.text.is_empty() {
                edit.placeholder = Some(outgoing.text.clone());
            }
            let count = encoding_rs::GBK.encode(&outgoing.text).0.len();
            let counter = format!("({count}/255)");
            layout::text(
                scene,
                assets,
                font,
                "mail:length",
                &counter,
                [x + 170, y + 174, 56, 14],
                LABEL,
            )?;
            editor(
                scene,
                assets,
                font,
                "mail:gold",
                &b.gold,
                [x + 60, y + 197, 120],
                20,
            )?;
            let gold = scene.find("mail:gold")?;
            SetEnableControl(scene, gold, !guild)?;
            let left = self
                .data
                .inventory
                .currency(0)
                .unwrap_or(0)
                .checked_sub(d.gold)
                .and_then(|gold| gold.checked_sub(fee));
            if let Some(left) = left {
                layout::text(
                    scene,
                    assets,
                    font,
                    "mail:balance",
                    &currency_number(left),
                    [x + 29, y + 216, 104, 15],
                    LABEL,
                )?;
            } else {
                let message = assets.strings.getStr(2066)?.to_owned();
                layout::text(
                    scene,
                    assets,
                    font,
                    "mail:balance",
                    &message,
                    [x + 53, y + 198, 130, 15],
                    LABEL,
                )?;
            }
            layout::text(
                scene,
                assets,
                font,
                "mail:fee",
                &currency_number(fee),
                [x + 162, y + 216, 65, 15],
                LABEL,
            )?;
            let pos = [x + 196, y + 197];
            let slot = hit(
                scene,
                assets,
                font,
                "mail:extract",
                "",
                [pos[0] - 2, pos[1] - 2, 32, 32],
            )?;
            let mut item = self
                .data
                .inventory
                .item(d.space, d.slot)
                .filter(|i| d.item != 0 && i.id == d.item)
                .cloned();
            SetEnableControl(scene, slot, !guild)?;
            if let Some(i) = &mut item {
                item_icon(scene, assets, "mail:item", i.id, [x + 195, y + 196])?;
                if assets.equipped_catalog()?.1.stackables.contains_key(&i.id) {
                    i.additional = d.count;
                }
            }
            scene.item_slot(
                slot,
                pos,
                super::item_info::MAIL_ITEM,
                super::emblem::TEMP_SPACE,
                0,
                item.as_ref(),
            );
            scene.item_route(
                slot,
                super::emblem::TEMP_SPACE,
                None,
                assets.equipped_catalog()?,
            );
            scene.register_help_at(
                slot,
                [0, 0, 32, 32],
                crate::help::HelpAnchor::AboveLeft([2, 2]),
                assets.strings.getStr(5494)?.to_owned(),
            )?;
            let submit = layout::numbered_button(
                scene,
                assets,
                font,
                "mail:submit",
                21113,
                [x + 59, y + 238],
                12,
            )?;
            SetEnableControl(
                scene,
                submit,
                !(left.is_none()
                    || !outgoing.valid()
                    || (d.item != 0 && item.is_none())))?;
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
