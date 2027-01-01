//! 97FE40 的交易窗口与 45、91 号问答。临时栏只投影已确认的报价，库存由 13/14 更新。
use super::{
    GameUi, IRDWindow, WindowKind,
    item_info::ItemAddress,
    item_inventory::{currency_number, item_icon},
    stack_number::{CNRDStackNumberSet, StackAction},
    window,
};
use crate::{
    assets::Assets,
    audio::SceneAudio,
    dialog,
    font::Font,
    global::window::{AddMessage, SetEnableControl},
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::{InventoryWeight, destination, item_grams, transferable};
use dnf_protocol::{
    Character, Frame, Reader,
    avatar::Cell,
    booster::PackageReward,
    exchange::*,
    inventory::Item,
    party::{ACCEPTED, REQUEST},
};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WINDOW: WindowKind = WindowKind::Resident(3);
const IMAGE: &str = "interface/tradewindow.img";
const ALERT_DURATION: Duration = Duration::from_millis(4000);
// A23FC8 将 45 号窗口自身的倒计时设为 10000 毫秒，不取频道的组队邀请期限。
const INVITATION_DURATION: Duration = Duration::from_millis(10000);

/// 980160 从低位向前插入 6375..6380 的十百千万亿兆，最后保留一个空格和 5486。
fn gold_description(assets: &Assets, mut value: u32) -> Result<String> {
    let mut text = format!(" {}", assets.strings.getStr(5486)?);
    let mut position = 0;
    loop {
        let digit = value % 10;
        let unit = match position {
            0 => None,
            n if n % 4 == 0 => Some(6377 + n / 4),
            n if digit != 0 => Some(6375 + (n - 1) % 4),
            _ => None,
        };
        if let Some(id) = unit {
            text.insert_str(0, assets.strings.getStr(id)?);
        }
        if digit != 0 || value == 0 {
            text.insert_str(0, &digit.to_string());
        }
        value /= 10;
        if value == 0 {
            return Ok(text);
        }
        position += 1;
    }
}

#[derive(Clone, Debug)]
struct Peer {
    actor: u16,
    who: Character,
    weight: i32,
    created: u32,
}

impl Peer {
    /// A23B28、425D78、48D016 在邀请、接受和两方锁定时分别检查，恰满一周仍提醒。
    fn new_character(&self) -> Result<bool> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        Ok(now.wrapping_sub(u64::from(self.created)) <= 0x93a80)
    }

    /// A2323F、425DD9 读取公开资料对应的黑名单档位，与通知 8 的信用字节无关。
    fn blacklist_warning(&self, assets: &Assets) -> Result<Option<String>> {
        let Some(grade) = assets.title_overrides.blacklist_grade(self.actor) else {
            return Ok(None);
        };
        let title = assets.strings.getStr(21021 + i32::try_from(grade)?)?;
        Ok(Some(
            assets
                .strings
                .getStr(21020)?
                .replacen("%s", &self.who.name, 1)
                .replacen("%s", title, 1),
        ))
    }

    /// 邀请和最终确认用括号内短句 6650，接受后的独立提示用 6651。
    fn warning(&self, assets: &Assets, id: i32) -> Result<String> {
        Ok(assets
            .strings
            .getStr(id)?
            .replace("%s", &self.who.name)
            .replace("%d", "1")
            .replace("\\n", "\n"))
    }
}

#[derive(Clone, Debug, Default)]
struct Side {
    locked: bool,
    gold: u32,
    items: BTreeMap<u16, Item>,
    averages: BTreeMap<u16, u32>,
}

impl Side {
    /// 物品清空使用 FFFFFFFFh。金币依旧是独立的零号槽。
    fn change(&mut self, item: Item, average: u32) {
        if item.slot == 0 {
            self.gold = item.additional;
        } else if item.id == u32::MAX {
            self.items.remove(&item.slot);
            self.averages.remove(&item.slot);
        } else {
            self.averages.insert(item.slot, average);
            self.items.insert(item.slot, item);
        }
    }

    /// 48CE96 只对物品重量为正的报价进行负重检查。
    fn weight(&self, assets: &Assets) -> Result<i64> {
        let catalog = assets.equipped_catalog()?;
        self.items.values().try_fold(0i64, |n, v| {
            Ok(n + i64::from(item_grams(catalog, v.id, v.additional)?))
        })
    }
}

#[derive(Default, Debug, Clone)]
pub(crate) struct CNRDItemTradeWindow {
    invitation: Option<(Peer, Instant, String)>,
    accepting: Option<Peer>,
    peer: Option<Peer>,
    own: Side,
    other: Side,
    sources: BTreeMap<u16, ItemAddress>,
    sent: bool,
    cancelling: bool,
    message: Option<String>,
    blacklist_notice: Option<String>,
    /// 414768、41478F 在撤销通知前也可能收到，不能随交易栏一起清空。
    failure: Option<String>,
    confirmation: Option<String>,
    waiting: String,
    gold_changed: Option<Instant>,
    offer_changed: Option<Instant>,
    gold_alert: Option<Instant>,
    item_alert: Option<(u16, Instant)>,
    hovered: bool,
    /// 48 号弹窗的收件人标题和礼包标题共用同一窗口实例。
    pub(super) received_from: Option<Character>,
}

/// 48CE03 和 A233DC 均读取当前负重余量，不能使用背包格数替代。
pub(crate) fn remaining(
    active: &crate::active_character::ActiveCharacter,
    ui: &GameUi,
) -> Result<u32> {
    let w =
        InventoryWeight::calculate(&active.catalog, &ui.data, &active.player.runtime.attributes)?;
    Ok(w.maximum.wrapping_sub(w.current) as u32)
}

impl CNRDItemTradeWindow {
    /// 询问窗口优先于背包与角色控制。
    pub(crate) fn asking(&self) -> bool {
        self.invitation.is_some()
            || self.message.is_some()
            || self.blacklist_notice.is_some()
            || self.failure.is_some()
            || self.own.locked && self.other.locked && !self.sent
    }

    /// 交易随房间和选角会话销毁。
    pub(crate) fn open(&self) -> bool {
        self.peer.is_some()
    }

    /// 交易金额暂存在空间 4，背包货币区只绘制剩余部分。
    pub(super) fn gold(&self) -> u32 {
        self.own.gold
    }

    /// 只改变列表显示数量，同一格的多次追加按回执合并。
    pub(super) fn reservations(
        &self,
        data: &dnf_protocol::player::PlayerData,
        catalog: &dnf_pvf::equipment::Catalog,
    ) -> Vec<(ItemAddress, u32)> {
        self.sources
            .iter()
            .filter_map(|(slot, src)| {
                let item = data.inventory.item(src.space, src.slot)?;
                let offered = self.own.items.get(slot)?;
                if item.id != src.id {
                    return None;
                }
                Some((
                    *src,
                    if catalog.1.stackables.contains_key(&item.id) {
                        item.additional.saturating_sub(offered.additional)
                    } else {
                        0
                    },
                ))
            })
            .collect()
    }

    /// 48D085 和 9A2E70 在两边锁定时生成固定的确认正文，之后的重绘不改变内容。
    fn confirmation(&self, assets: &Assets) -> Result<String> {
        let peer = self.peer.as_ref().context("缺少交易对象")?;
        if peer.new_character()? {
            Ok(format!(
                "{}\n{}\n{}",
                assets.strings.getStr(6652)?,
                peer.warning(assets, 6650)?,
                assets.strings.getStr(6653)?
            ))
        } else {
            Ok(assets.strings.getStr(2005)?.replace("\\n", "\n"))
        }
    }
}

impl GameUi {
    /// 对方变动只影响当前临时栏，不提前修改背包或金币。
    pub(crate) fn exchange_notice(
        &mut self,
        frame: &Frame,
        actor: u16,
        assets: &Assets,
        users: &BTreeMap<u16, Character>,
        audio: &mut SceneAudio,
    ) -> Result<()> {
        if frame.kind == 1 {
            // 另一侧确认时满栏也会收到 26 的失败回执。参考服拒绝扩展 83h
            // 在 411F26 → 414C6E → 41CD8A 的原版路径没有弹窗或聊天。
            if frame.opcode == SET_TRADE_STATE && frame.body == [0, 4] {
                self.exchange.failure = Some(assets.strings.getStr(753)?.to_owned());
            }
            return Ok(());
        }
        let mut r = Reader::new(&frame.body);
        match frame.opcode {
            REQUEST | ACCEPTED => {
                let id = r.u16()?;
                ensure!(r.u8()? == 1);
                let weight = r.u32()? as i32;
                if frame.opcode == ACCEPTED {
                    r.u8()?;
                }
                let created = r.u32()?;
                r.finish()?;
                let Some(who) = users.get(&id).cloned() else {
                    return Ok(());
                };
                let peer = Peer {
                    actor: id,
                    who,
                    weight,
                    created,
                };
                if frame.opcode == REQUEST {
                    if self.exchange.open() || self.exchange.invitation.is_some() {
                        return Ok(());
                    }
                    let mut text = assets
                        .strings
                        .getStr(1140)?
                        .replace("%s", &peer.who.name)
                        .replace("\\n", "\n");
                    if peer.new_character()? {
                        text.push('\n');
                        text.push_str(&peer.warning(assets, 6650)?);
                    }
                    self.exchange.invitation = Some((peer, Instant::now(), text));
                    self.manager.open(WindowKind::Popup(45), [0; 2])?;
                    audio.play("POP_UP");
                } else {
                    self.chatting.system_notice(
                        25,
                        assets.strings.getStr(625)?.replace("%s", &peer.who.name),
                    );
                    // 425D9F 只有发起人收到通知 8 时才另外弹出 6651。
                    self.begin_exchange(peer, assets, true)?;
                }
            }
            CANCEL => {
                if self.exchange.open() {
                    self.end_exchange()?;
                    AddMessage(self, assets, 31, 643)?;
                }
            }
            UPDATE if self.exchange.open() => {
                let catalog = assets.equipped_catalog()?;
                let (item, average) = read_offer(&frame.body, |id| {
                    catalog.0.get(&id).is_some_and(|e| e.avatar.is_some())
                })?;
                // 428314、42835A 给 59DE80 的第八参均为 1，交易格从附着类型恢复封装。
                let item = super::item_info::offered_item(assets, item)?;
                // 42820B 与 4282BD 只在同一格原有同编号物品时触发 97FD00。
                if item.slot == 0 && item.additional != self.exchange.other.gold {
                    self.exchange.gold_alert = Some(Instant::now());
                } else if self
                    .exchange
                    .other
                    .items
                    .get(&item.slot)
                    .is_some_and(|i| i.id == item.id)
                {
                    self.exchange.item_alert = Some((item.slot, Instant::now()));
                }
                self.exchange.other.change(item, average);
                self.reset_exchange_locks()?;
                audio.play("CHANGE_ALERT");
            }
            STATE if self.exchange.open() => {
                let who = r.u16()?;
                let state = r.u8()?;
                r.finish()?;
                if who == actor {
                    self.exchange.own.locked = state == 1;
                    if state == 1 {
                        // 48CFC4 即便对方还没锁定，本人锁定也立即收起数量输入。
                        self.cancel_stack_number();
                    }
                } else if self.exchange.peer.as_ref().is_some_and(|p| p.actor == who) {
                    self.exchange.other.locked = state == 1;
                } else {
                    return Ok(());
                }
                if state == 0 {
                    if self.exchange.sent {
                        self.exchange.message = None;
                    }
                    self.exchange.sent = false;
                    self.exchange.confirmation = None;
                    self.manager.close_popup_type(91)?;
                    self.manager.proc();
                } else if self.exchange.own.locked
                    && self.exchange.other.locked
                    && !self.exchange.sent
                    && self.manager.find(WindowKind::Popup(91)).is_none()
                {
                    self.cancel_stack_number();
                    self.exchange.confirmation = Some(self.exchange.confirmation(assets)?);
                    self.manager.open(WindowKind::Popup(91), [0; 2])?;
                }
            }
            COMPLETE if self.exchange.open() => {
                let mut rows = Vec::new();
                let total = r.u16()?;
                ensure!(usize::from(total) <= SLOTS.len() + 1);
                for _ in 0..total {
                    let slot = r.u16()?;
                    let _destination = r.u16()?;
                    if slot == 0 {
                        rows.push(PackageReward {
                            item: 0,
                            count: self.exchange.other.gold,
                        });
                    } else if let Some(i) = self.exchange.other.items.get(&slot) {
                        let stack = assets.equipped_catalog()?.1.stackables.contains_key(&i.id);
                        rows.push(PackageReward {
                            item: i.id,
                            count: if stack { i.additional } else { 1 },
                        });
                    }
                }
                r.finish()?;
                let from = self.exchange.peer.as_ref().map(|p| p.who.clone());
                self.end_exchange()?;
                if !rows.is_empty() {
                    self.open_trade_result(rows)?;
                    self.exchange.received_from = from;
                }
                AddMessage(self, assets, 25, 644)?;
                audio.play("TRADE_OK");
            }
            _ => {}
        }
        Ok(())
    }

    /// 97F400 打开物品栏并绑定当前对象。保留现有背包栏页切换机制。
    fn begin_exchange(&mut self, peer: Peer, assets: &Assets, initiator: bool) -> Result<()> {
        self.close_npc()?;
        self.close_storage()?;
        self.close_emblem()?;
        self.cancel_stack_number();
        self.manager.close_popup_type(45)?;
        self.manager.proc();
        self.manager.open(WindowKind::Resident(0), [334, 40])?;
        self.manager.open(WINDOW, [70, 125])?;
        let message = if initiator && peer.new_character()? {
            Some(peer.warning(assets, 6651)?)
        } else {
            None
        };
        // 425DD9..425EA4 在新角色 6651 之后独立请求 43 号警告。
        let blacklist_notice = if initiator {
            peer.blacklist_warning(assets)?
        } else {
            None
        };
        self.exchange = CNRDItemTradeWindow {
            blacklist_notice,
            peer: Some(peer),
            message,
            waiting: assets.strings.getStr(2006)?.to_owned(),
            ..Default::default()
        };
        Ok(())
    }

    /// 97F240 收回交易栏与数量框。已提交的结果由 48 单独拥有。
    fn end_exchange(&mut self) -> Result<()> {
        self.cancel_stack_number();
        self.manager.close_popup_type(91)?;
        if let Some(handle) = self.manager.find(WINDOW) {
            self.manager.close(handle)?;
        }
        self.manager.proc();
        self.exchange = CNRDItemTradeWindow {
            failure: self.exchange.failure.take(),
            ..Default::default()
        };
        Ok(())
    }

    /// 任一方更改报价，撤销两人的锁定，关闭先前的最终确认。
    fn reset_exchange_locks(&mut self) -> Result<()> {
        // 412E19、412EA9 的本人回执和 4283C9 的对方通知都调用 40FC00。
        self.exchange.offer_changed = Some(Instant::now());
        self.exchange.own.locked = false;
        self.exchange.other.locked = false;
        self.exchange.confirmation = None;
        if self.exchange.sent {
            self.exchange.message = None;
        }
        self.exchange.sent = false;
        self.manager.close_popup_type(91)?;
        self.manager.proc();
        Ok(())
    }

    /// 仅成功回执改变本方临时栏；目标格和原物品格由服务器映射。
    pub(crate) fn exchange_reply(
        &mut self,
        cmd: Command,
        f: &Frame,
        assets: &Assets,
    ) -> Result<()> {
        if f.body.first() != Some(&1) {
            self.exchange.accepting = None;
            let code = f.body.get(1).copied().unwrap_or_default();
            match (cmd, code) {
                // 411AD9..411BE1 和 411DEE..411EFB 经 41AD2F 写入聊天的不同类别。
                (Command::Invite(..), 3) => AddMessage(self, assets, 22, 698)?,
                (Command::Invite(..), 18) => AddMessage(self, assets, 22, 702)?,
                (Command::Invite(..), 19) => AddMessage(self, assets, 25, 705)?,
                (Command::Accept(..), 3) => AddMessage(self, assets, 22, 707)?,
                (Command::Accept(..), 18) => AddMessage(self, assets, 25, 711)?,
                (Command::Accept(..), 19) => AddMessage(self, assets, 25, 714)?,
                // 412F05..412F99 的 17、18、19、23 仅记日志，8、14 才打开 43。
                (Command::Move(_), 8 | 14) => {
                    let id = if code == 8 { 741 } else { 742 };
                    self.exchange.message = Some(assets.strings.getStr(id)?.to_owned());
                }
                // 414762..4147C7 经 41FFBF 打开 43。7、17、19 不显示 752。
                (Command::State(_), 1 | 4) => {
                    let id = if code == 1 { 752 } else { 753 };
                    self.exchange.failure = Some(assets.strings.getStr(id)?.to_owned());
                    if code == 1 && self.exchange.open() {
                        self.end_exchange()?;
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        match cmd {
            Command::Accept(id, _) => {
                let mut r = Reader::new(&f.body);
                ensure!(r.u8()? == 1 && r.u16()? == id && r.u8()? == 1);
                r.u8()?;
                r.finish()?;
                if let Some(peer) = self.exchange.accepting.take().filter(|p| p.actor == id) {
                    // 411D05..411D56 接受方读完 11 的信用字节后直接打开交易窗口。
                    self.begin_exchange(peer, assets, false)?;
                }
            }
            Command::Move(m) if self.exchange.open() => {
                let (target, avg) = m.check_reply(&f.body)?;
                if m.source.id == 0 {
                    let old = self.exchange.own.gold;
                    self.exchange.own.gold = if m.from == SPACE {
                        old.checked_sub(m.amount)
                    } else {
                        old.checked_add(m.amount)
                    }
                    .context("金币报价越界")?;
                } else if m.to == SPACE {
                    ensure!(SLOTS.contains(&target));
                    let mut item = self
                        .data
                        .inventory
                        .item(m.from, m.source.slot)
                        .filter(|v| v.id == m.source.id)
                        .context("交易来源变更")?
                        .clone();
                    if assets
                        .equipped_catalog()?
                        .1
                        .stackables
                        .contains_key(&item.id)
                    {
                        item.additional = self
                            .exchange
                            .own
                            .items
                            .get(&target)
                            .map_or(0, |v| v.additional)
                            .checked_add(m.amount)
                            .context("交易数量越界")?;
                    }
                    item.slot = target;
                    self.exchange.sources.insert(
                        target,
                        ItemAddress {
                            space: m.from,
                            slot: m.source.slot,
                            id: m.source.id,
                        },
                    );
                    self.exchange.own.change(item, avg);
                } else {
                    let slot = m.source.slot;
                    let v = self
                        .exchange
                        .own
                        .items
                        .get_mut(&slot)
                        .context("未知交易格")?;
                    if assets.equipped_catalog()?.1.stackables.contains_key(&v.id)
                        && v.additional > m.amount
                    {
                        v.additional -= m.amount;
                    } else {
                        self.exchange.sources.remove(&slot);
                        self.exchange.own.items.remove(&slot);
                        self.exchange.own.averages.remove(&slot);
                    }
                }
                self.reset_exchange_locks()?;
            }
            Command::State(2) if self.exchange.open() => self.exchange.cancelling = true,
            _ => {}
        }
        Ok(())
    }

    /// 97F240 在常驻窗口被其他窗口替换、或物品栏关闭时撤销交易。
    pub(crate) fn exchange_detached(&self) -> bool {
        self.exchange.open()
            && !self.exchange.cancelling
            && (self.manager.find(WINDOW).is_none()
                || (0..=2).all(|id| self.manager.find(WindowKind::Resident(id)).is_none()))
    }

    /// 邀请过期和按钮计时独立于网络包，期限到时只触发一次重绘。
    pub(crate) fn exchange_tick(&mut self, scene: &Scene) -> Result<bool> {
        let mut changed = false;
        if self.exchange.open() {
            let hovered = scene.hit().is_some_and(|(i, _)| {
                let name = &scene.document().controls[i].name;
                name.starts_with("game-window:exchange:body")
                    || name.starts_with("exchange:own:item:")
                    || name.starts_with("exchange:own:slot:")
            });
            changed |= std::mem::replace(&mut self.exchange.hovered, hovered) != hovered;
            changed |= self
                .exchange
                .gold_alert
                .take_if(|t| t.elapsed() >= ALERT_DURATION)
                .is_some();
            changed |= self
                .exchange
                .item_alert
                .take_if(|(_, t)| t.elapsed() >= ALERT_DURATION)
                .is_some();
        }
        if self
            .exchange
            .invitation
            .as_ref()
            .is_some_and(|(_, at, _)| at.elapsed() >= INVITATION_DURATION)
        {
            self.exchange.invitation = None;
            self.manager.close_popup_type(45)?;
            self.manager.proc();
            changed = true;
        }
        changed |= self
            .exchange
            .gold_changed
            .take_if(|t| t.elapsed().as_millis() > 2000)
            .is_some();
        changed |= self
            .exchange
            .offer_changed
            .take_if(|t| t.elapsed().as_millis() > 1000)
            .is_some();
        Ok(changed)
    }

    /// 鼠标和键盘统一按一次确认分派，等待确认时的提示框只负责关闭自身。
    pub(crate) fn exchange_answer(&mut self, yes: bool, weight: u32) -> Result<Option<Command>> {
        if self.exchange.failure.take().is_some()
            || self.exchange.message.take().is_some()
            || self.exchange.blacklist_notice.take().is_some()
        {
            return Ok(None);
        }
        if let Some((peer, at, _)) = self.exchange.invitation.take() {
            self.manager.close_popup_type(45)?;
            self.manager.proc();
            if at.elapsed() >= INVITATION_DURATION {
                return Ok(None);
            }
            let who = peer.actor;
            if yes {
                self.exchange.accepting = Some(peer);
                return Ok(Some(Command::Accept(who, weight)));
            }
            return Ok(Some(Command::Reject(who)));
        }
        if self.exchange.own.locked && self.exchange.other.locked && !self.exchange.sent {
            // 9A27E6..9A2803 发出确认后立即显示 43 号提示；9A269C 在本帧关闭 91。
            self.manager.close_popup_type(91)?;
            self.manager.proc();
            self.exchange.sent = true;
            self.exchange.confirmation = None;
            if yes {
                self.exchange.message = Some(self.exchange.waiting.clone());
            }
            return Ok(Some(Command::State(if yes { 3 } else { 4 })));
        }
        Ok((!yes && self.exchange.open()).then_some(Command::State(2)))
    }

    /// 97F8A7 与拖动、右键都借用原数量输入，数量确认时才请求 19。
    fn offer_amount(&mut self, mut m: Movement, max: u32, pointer: [i32; 2]) -> Option<Command> {
        if max == 0 && m.source.id != 0 {
            return None;
        }
        if max == 1 && m.source.id != 0 {
            m.amount = 1;
            return Some(Command::Move(m));
        }
        self.inventory.stack_number = Some(CNRDStackNumberSet {
            action: StackAction::Exchange(m),
            maximum: max,
            pointer,
            text: if m.source.id == 0 {
                // A74D0B → A74F2E → A74C0C 按 %d 写当前报价，初次也是数字 0。
                self.exchange.own.gold.to_string()
            } else {
                max.to_string()
            },
        });
        None
    }

    /// 45 与 91 复用公共问答控件名，核对本帧顶层窗口代际，防止其他弹窗的释放答复交易。
    fn exchange_prompt_generation(&self) -> Option<u64> {
        if self.exchange.message.is_some()
            || self.exchange.failure.is_some()
            || self.exchange.blacklist_notice.is_some()
        {
            return Some(0);
        }
        let id = if self.exchange.invitation.is_some() {
            45
        } else {
            91
        };
        self.manager
            .find(WindowKind::Popup(id))
            .map(|h| h.generation)
    }

    /// 在数量输入、NPC、系统菜单等模态关闭前，询问保持待处理，不能抢占键鼠。
    pub(crate) fn exchange_prompt_shown(&self, scene: &Scene) -> bool {
        self.exchange.asking()
            && scene.control_windows.iter().any(|w| {
                w.first == scene.modal_start
                    && Some(w.generation) == self.exchange_prompt_generation()
            })
    }

    /// 97FB10 检查交易来源，临时栏和物品栏共用同一物品地址与 PVF 资格。
    pub(crate) fn exchange_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        scene: &mut Scene,
        weight: u32,
    ) -> Result<(bool, Option<Command>)> {
        let pos = scene.pointer.unwrap_or_default();
        if self.exchange.asking() {
            if !self.exchange_prompt_shown(scene) {
                return Ok((false, None));
            }
            for e in events.iter().filter(|e| {
                matches!(e.kind, EventKind::Clicked)
                    && e.window_generation == self.exchange_prompt_generation()
            }) {
                if matches!(
                    e.name.as_str(),
                    "dialog-ok" | "dialog-cancel" | "dialog-close"
                ) {
                    return Ok((true, self.exchange_answer(e.name == "dialog-ok", weight)?));
                }
            }
            return Ok((true, None));
        }
        if !self.exchange.open() {
            return Ok((false, None));
        }
        for e in events {
            if let Some(g) = e.window_generation
                && !self.manager.visible().any(|w| w.handle.generation == g)
            {
                continue;
            }
            let empty = Cell { slot: 0, id: 0 };
            let source = match e.kind {
                EventKind::Clicked
                    if matches!(
                        e.name.as_str(),
                        "game-window:exchange:close"
                            | "exchange:cancel"
                            | "game-window:inventory:close"
                    ) =>
                {
                    return Ok((true, Some(Command::State(2))));
                }
                EventKind::Clicked
                    if e.name == "exchange:lock"
                        && !self.exchange.own.locked
                        && self.exchange.offer_changed.is_none() =>
                {
                    let own = self.exchange.own.weight(assets)?;
                    let free = i64::from(self.exchange.peer.as_ref().unwrap().weight)
                        + self.exchange.other.weight(assets)?;
                    if own > 0 && free < own {
                        self.exchange.message = Some(crate::help::format_numbers(
                            assets.strings.getStr(419)?,
                            &[(own - free) as f64 * f64::from(0.001_f32)],
                        )?);
                        return Ok((true, None));
                    }
                    return Ok((true, Some(Command::State(1))));
                }
                EventKind::Clicked
                    if e.name == "exchange:gold"
                        && !self.exchange.own.locked
                        && self.exchange.gold_changed.is_none() =>
                {
                    let max = self.data.inventory.currency(0).unwrap_or_default();
                    let m = Movement {
                        from: 0,
                        to: SPACE,
                        source: empty,
                        destination: empty,
                        amount: 0,
                    };
                    self.offer_amount(m, max, pos);
                    return Ok((true, None));
                }
                EventKind::ItemRightClicked(src) if e.name != "exchange:panel" => src,
                EventKind::ItemDropped {
                    source,
                    destination,
                } if source.space == SPACE || destination.space == SPACE => source,
                EventKind::ItemDropped { .. } | EventKind::ItemDiscarded(_) => {
                    return Ok((true, None));
                }
                EventKind::Clicked if e.name == "inventory:sort" => return Ok((true, None)),
                _ => continue,
            };
            if self.exchange.own.locked || self.exchange.sent {
                return Ok((true, None));
            }
            let (slot, id) = (source.slot, source.id);
            let src = Cell { slot, id };
            let catalog = assets.equipped_catalog()?;
            if source.space == SPACE {
                let Some(dest) = self.exchange.sources.get(&slot).filter(|i| i.id == id) else {
                    return Ok((true, None));
                };
                let max = if catalog.1.stackables.contains_key(&id) {
                    self.exchange.own.items[&slot].additional
                } else {
                    1
                };
                let m = Movement {
                    from: SPACE,
                    to: dest.space,
                    source: src,
                    destination: Cell {
                        slot: dest.slot,
                        id: self
                            .data
                            .inventory
                            .item(dest.space, dest.slot)
                            .map_or(0, |i| i.id),
                    },
                    amount: 0,
                };
                return Ok((true, self.offer_amount(m, max, pos)));
            }
            let Some(i) = self
                .data
                .inventory
                .item(source.space, slot)
                .filter(|i| i.id == id && id != 0)
            else {
                return Ok((true, None));
            };
            let Ok(dst) = destination(catalog, &assets.pvf, id) else {
                return Ok((true, None));
            };
            if !dst.accepts(source.space, slot)
                || self.data.item_lock(source.space, slot).is_some()
                || !transferable(&catalog.item_info(&assets.pvf, id)?, i)
            {
                // 97FBE7、97FCD2 的穿戴栏和库存错误都用单按钮窗口 43。
                let id = if source.space == 3 { 423 } else { 422 };
                self.exchange.message = Some(assets.strings.getStr(id)?.to_owned());
                return Ok((true, None));
            }
            let max = self
                .exchange
                .reservations(&self.data, catalog)
                .into_iter()
                .find(|(v, _)| v == &source)
                .map_or(if dst.stackable { i.additional } else { 1 }, |(_, n)| n);
            let m = Movement {
                from: source.space,
                to: SPACE,
                source: src,
                destination: empty,
                amount: 0,
            };
            return Ok((true, self.offer_amount(m, max, pos)));
        }
        Ok((false, None))
    }

    /// 金币编辑值是最终报价，写入命令的数量是相对已确认值的差额。
    pub(super) fn exchange_amount(&mut self, mut m: Movement, n: u32) -> Option<Command> {
        if !self.exchange.open() || self.exchange.own.locked {
            return None;
        }
        m.amount = n;
        if m.source.id == 0 {
            let before = self.exchange.own.gold;
            m.amount = before.abs_diff(n);
            if n < before {
                std::mem::swap(&mut m.from, &mut m.to);
            }
            // 48D399、48D60E 在发出金额变化时启动计时器，回执延迟不能延长冷却。
            if m.amount != 0 {
                self.exchange.gold_changed = Some(Instant::now());
            }
        }
        (m.amount > 0).then_some(Command::Move(m))
    }

    /// 45 号交易询问和 91 号最终确认只建一层模态，使用真实窗口代际隔离鼠标释放。
    pub(super) fn exchange_dialog(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if scene.modal_start != 0
            || self.options.modal()
            || self.npc_dialog.is_some()
            || self.setting_stack_number()
            || self.choosing_avatar()
            || self.navigation.map.is_some()
        {
            return Ok(());
        }
        if let Some(text) = self
            .exchange
            .failure
            .as_ref()
            .or(self.exchange.message.as_ref())
            .or(self.exchange.blacklist_notice.as_ref())
        {
            scene.begin_modal();
            return dialog::message(scene, assets, font, text);
        }
        let (id, text) = if let Some((_, _, text)) = &self.exchange.invitation {
            (45, text)
        } else if let Some(text) = &self.exchange.confirmation {
            (91, text)
        } else {
            return Ok(());
        };
        if let Some(handle) = self.manager.find(WindowKind::Popup(id)) {
            scene.begin_modal();
            let warning = match &self.exchange.invitation {
                Some((peer, _, _)) => peer.blacklist_warning(assets)?,
                None => None,
            };
            dialog::trade_question(
                scene,
                assets,
                font,
                text,
                handle.generation,
                id == 45,
                warning.as_deref(),
            )?;
        }
        Ok(())
    }

    /// 9805F0 绘制、97F4A0 命中。对方在上且只读，本人在下可移回物品栏。
    pub(super) fn exchange_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        character: &Character,
    ) -> Result<()> {
        let Some(peer) = &self.exchange.peer else {
            return Ok(());
        };
        let [x, y] = window.position;
        let focused = self.manager.focused(window.handle);
        let title = assets.strings.getStr(40013)?.to_owned();
        let frame = window::frame(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: "game-window:exchange",
                cells: [20, 24],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        let panel = layout::image(scene, assets, "exchange:panel", IMAGE, 0, [x - 2, y + 18])?;
        layout::image(scene, assets, "exchange:top", IMAGE, 9, [x - 10, y - 110])?;
        for (prefix, index, side, who) in [
            ("other", 1, &self.exchange.other, &peer.who),
            ("own", 0, &self.exchange.own, character),
        ] {
            let dy = if index == 1 { 0 } else { 144 };
            crate::characters::user_face(
                scene,
                assets,
                who,
                &format!("exchange:{prefix}:face"),
                [x + 2, y + dy + 21, 27, 24],
            )?;
            // 97FF53..97FFC5 的两个格式块分别为居中 90 像素、右对齐 120 像素。
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("exchange:{prefix}:name"),
                &who.name,
                [x + 30, y + dy + 35],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 90,
                    alignment: 1,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: [255; 4],
                },
            )?;
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("exchange:{prefix}:money"),
                &currency_number(side.gold),
                [x + 108, y + dy + 28],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 120,
                    alignment: 2,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: [249, 233, 190, 255],
                },
            )?;
            for slot in SLOTS {
                let n = i32::from(slot - SLOTS.start);
                let pos = [x + 1 + n % 8 * 30, y + 191 - index * 143 + n / 8 * 30];
                super::item_inventory::slot_background(
                    scene,
                    assets,
                    &format!("exchange:{prefix}:slot:{slot}"),
                    [pos[0] - 1, pos[1] - 1],
                )?;
                let item = side.items.get(&slot);
                if let Some(item) = item {
                    item_icon(
                        scene,
                        assets,
                        &format!("exchange:{prefix}:item:{slot}"),
                        item.id,
                        pos,
                    )?;
                }
                scene.item_slot(
                    if index == 0 { frame.first } else { panel },
                    pos,
                    4,
                    SPACE,
                    slot,
                    item,
                );
            }
            if side.locked {
                layout::image(
                    scene,
                    assets,
                    &format!("exchange:{prefix}:ready"),
                    IMAGE,
                    4 - index,
                    [x + 115 - index * 44, y + 143 - index * 7],
                )?;
                layout::additive_image(
                    scene,
                    assets,
                    &format!("exchange:{prefix}:shade"),
                    IMAGE,
                    2 - index,
                    [x - 1, y + 142 - index * 122],
                )?;
            }
        }
        if !self.exchange.own.locked {
            scene.item_route(frame.first, SPACE, None, assets.equipped_catalog()?);
        }
        let gold = scene.add_control(
            Control::new(
                "exchange:gold",
                [x + 117, y + 165],
                Parameters::Button(Button {
                    path: "interface/newiteminventory.img".into(),
                    frames: [7, 8, 9, 10],
                }),
            )?,
            assets,
        )?;
        SetEnableControl(
            scene,
            gold,
            !self.exchange.own.locked && self.exchange.gold_changed.is_none(),
        )?;
        let trade = layout::numbered_button(
            scene,
            assets,
            font,
            "exchange:lock",
            40012,
            [x + 64, y + 289],
            12,
        )?;
        SetEnableControl(
            scene,
            trade,
            !self.exchange.own.locked && self.exchange.offer_changed.is_none(),
        )?;
        layout::numbered_button(
            scene,
            assets,
            font,
            "exchange:cancel",
            40003,
            [x + 122, y + 289],
            12,
        )?;
        for (button, id, path, frame) in [
            (gold, 229, "interface/newiteminventory.img", 7),
            (trade, 230, layout::COMMON, 12),
        ] {
            let [w, h] = assets.sprite(path, frame)?.canvas;
            scene.register_help_text(
                button,
                [0, 0, w, h],
                [0, 0],
                assets.strings.getStr(id)?.replace("\\n", "\n"),
            )?;
        }
        // 9809E0..980B0A 的两项提示各自计时，悬停金额使用 980C3D 的普通皮肤。
        if self.exchange.gold_alert.is_some() {
            let text = assets.strings.getStr(15000)?.replace("%s", &peer.who.name);
            super::balloon::MessageBalloon::draw_label(
                scene,
                assets,
                font,
                "exchange:gold-alert",
                &text,
                [x + 205, y + 24],
                Some(5),
            )?;
        }
        if let Some((slot, _)) = self.exchange.item_alert {
            let text = assets.strings.getStr(15001)?.replace("%s", &peer.who.name);
            let slot = i32::from(slot);
            super::balloon::MessageBalloon::draw_label(
                scene,
                assets,
                font,
                "exchange:item-alert",
                &text,
                [x + slot % 8 * 30 - 82, y + slot / 8 * 30 + 48],
                Some(5),
            )?;
        }
        if self.exchange.hovered {
            for (id, side, who, dy) in [
                ("own", &self.exchange.own, character, 144),
                ("other", &self.exchange.other, &peer.who, 0),
            ] {
                // 98045C..9805E4 将 EAECF8 的等级和角色名插在金额前，两行同时显示。
                let amount = gold_description(assets, side.gold)?;
                let text = format!("Lv.{} {}\n{amount}", who.level, who.name);
                super::balloon::MessageBalloon::draw_label(
                    scene,
                    assets,
                    font,
                    &format!("exchange:{id}:amount"),
                    &text,
                    [x + 175, y + dy + 20],
                    Some(0),
                )?;
            }
        }
        frame.finish(scene, window.handle.generation, focused)
    }
}
