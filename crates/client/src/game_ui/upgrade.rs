//! 97DA18 的常驻机器和 9B0D59 的卷轴共用背包选取，确认前复查原实例。
use crate::global::window::SetEnableControl;
mod disjoint;
use super::{
    GameUi, IRDWindow, WindowKind, item_info::ItemAddress, item_inventory::item_icon, window,
};
use crate::{
    active_character::ActiveCharacter,
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::character::equipment::{EquipmentRules, upgrade::Quote};
use dnf_protocol::{
    inventory::{EQUIPMENT_SLOTS, Item, QUICK_ITEM_SLOTS},
    upgrade::{Operation, Reply, Request},
};

const MACHINE: WindowKind = WindowKind::Resident(11);
const CONFIRM: WindowKind = WindowKind::Popup(84);
const RESULT: WindowKind = WindowKind::Popup(85);

// CFBB80..CFBBDF 的四段时间同时控制发光和命令 83 的发送。
const WIND_UP: u64 = 4000;
const FLASH_IN: u64 = 100;
const FLASH_HOLD: u64 = 300;
const FLASH_OUT: u64 = 1500;
const DURATION: u64 = WIND_UP + FLASH_IN + FLASH_HOLD + FLASH_OUT;

// 97D208..97D2ED 按盖板、右灯、左灯、双灯的顺序加色绘制，原点已扣除 (31, 90)。
const LIGHTS: [(&str, i32, i32, i32); 4] = [
    ("upgrade:flash", 7, 69, 37),
    ("upgrade:right-light", 55, 156, 64),
    ("upgrade:left-light", 54, 136, 64),
    ("upgrade:pair-light", 56, 136, 64),
];

#[derive(Clone, Debug)]
struct UpgradeResult {
    result: u8,
    amp: bool,
    rows: Vec<(u32, u32, u8)>,
    cells: [i32; 2],
}

#[derive(Clone, Debug, Default)]
pub(super) struct UpgradeWindow {
    disjoint: Option<disjoint::Machine>,
    operation: Option<Operation>,
    selecting: bool,
    scroll: Option<ItemAddress>,
    selected: Option<(Item, Quote)>,
    swap_lights: bool,
    running: Option<(Request, u64)>,
    waiting: bool,
    result: Option<UpgradeResult>,
    clock: u64,
    finishing: Option<u64>,
    frame: u64,
}

impl UpgradeWindow {
    /// 97D00A..97D1D2 按启动后的毫秒计时。前四秒逐段加速，随后两灯一起闪亮、保持、渐隐。
    fn light_alpha(&self) -> [u8; 4] {
        use std::f64::consts::TAU;
        let Some((_, start)) = self.running else {
            return [0; 4];
        };
        let t = self.clock.saturating_sub(start);
        let pulse = |ms: u64, period: u64| dnf_game::global::math::Sin(ms as f64 * TAU / period as f64);
        if t < WIND_UP {
            let interval = WIND_UP / 4;
            let band = t / interval;
            let wave = ((pulse(t, interval >> band) + 1.) * 127.) as u8;
            let other = (210 - 45 * band as u8).saturating_sub(wave);
            return if band > 0 && self.swap_lights {
                [0, other, wave, 0]
            } else {
                [0, wave, other, 0]
            };
        }
        let fade = |ms, period| ((1. - pulse(ms, period * 4)) * 255.) as u8;
        if t < WIND_UP + FLASH_IN {
            let flash = fade(t - WIND_UP + FLASH_IN, FLASH_IN);
            return [flash, 127, 127, flash];
        }
        let end = WIND_UP + FLASH_IN + FLASH_HOLD;
        let flash = if t < end {
            255
        } else if t <= DURATION {
            fade(t - end, FLASH_OUT)
        } else {
            0
        };
        [flash, 0, 0, flash]
    }

    /// 97D3FB..97D9B3 的三层加法绘制。符文用全局时钟，能量层与结束段分别从启动、发包时计时。
    fn amplify_light(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        image: &str,
        pos: [i32; 2],
    ) -> Result<()> {
        use dnf_game::{
            animation::triangle_phase,
            random::{interpolate_curve, interpolate_range},
        };
        let mut layer = |key: &str, index: i32, alpha: u8| -> Result<()> {
            let id = layout::additive_image(scene, assets, key, image, index, pos)?;
            scene.set_alpha(id, alpha)
        };
        let cycle = 4 + (self.frame % 7) as i32;
        let half = if self.running.is_some() { 500 } else { 1000 };
        let pulse = interpolate_range(
            64.,
            192.,
            triangle_phase(self.clock, half)? as i32,
            half as i32,
        ) as u8;
        let (runes, flash, energy) = if let Some(start) = self.finishing {
            let t = self.clock.saturating_sub(start).min(2500) as i32;
            if t < 500 {
                let a = interpolate_curve(192., 255., t, 500, false) as u8;
                (a, Some(a), Some((cycle, a)))
            } else if t < 1500 {
                (
                    255,
                    Some(255),
                    Some((
                        cycle,
                        interpolate_curve(255., 0., t - 500, 1000, false) as u8,
                    )),
                )
            } else {
                let a = interpolate_curve(255., 0., t - 1500, 1000, false) as u8;
                (a, Some(a), None)
            }
        } else if let Some((_, start)) = self.running {
            let t = self.clock.saturating_sub(start).min(3000) as i32;
            let band = interpolate_range(0., 2., t, 3000) as u64;
            let period = (3 - band) * 150;
            let step = interpolate_range(
                0.,
                3.,
                triangle_phase(self.clock, period)? as i32,
                period as i32,
            ) as i32;
            let alpha = interpolate_curve(0., 255., t, 3000, true) as u8;
            (
                pulse,
                None,
                Some((if t < 3000 { 4 + step } else { cycle }, alpha)),
            )
        } else {
            (pulse, None, None)
        };
        layer("upgrade:runes", 2, runes)?;
        if let Some(a) = flash {
            layer("upgrade:flash", 3, a)?;
        }
        if let Some((frame, a)) = energy {
            layer("upgrade:energy", frame, a)?;
        }
        Ok(())
    }
}

impl GameUi {
    /// 常驻机器与右键使用的卷轴共用操作类型，实际是否选择装备另由指针状态决定。
    pub(crate) fn upgrade_active(&self) -> bool {
        self.upgrade.operation.is_some() || self.upgrade.disjoint.is_some()
    }
    /// 97EEE8、97EF1D 和 58BB3C..58BCED，只有挑选目标阶段使用操作指针。
    pub(super) fn upgrade_cursor(&self) -> Option<crate::cursor::CursorAction> {
        use crate::cursor::CursorAction;
        if !self.upgrade.selecting || self.upgrade_confirming() || self.upgrade.running.is_some() || self.upgrade.waiting {
            return None;
        }
        if self.upgrade.disjoint.is_some() {
            return Some(CursorAction::Disjoint);
        }
        Some(match self.upgrade.operation? {
            Operation::Upgrade(false) => CursorAction::Upgrade,
            Operation::Upgrade(true) => CursorAction::Amplify,
            Operation::Purify => CursorAction::Purify,
            Operation::Invest(true) => CursorAction::Twist,
            Operation::Invest(false) => CursorAction::Invest,
        })
    }
    /// 右键只解除装备选择，卷轴没有常驻机器，直接退出本次使用。
    pub(super) fn cancel_upgrade_cursor(&mut self) -> Result<()> {
        if self.upgrade.scroll.is_some() {
            self.close_upgrade()?;
        } else {
            if let Some(machine) = &mut self.upgrade.disjoint {
                machine.cancel_batch();
            }
            self.upgrade.selecting = false;
        }
        Ok(())
    }
    /// 复用模态门，不能点穿确认窗。
    pub(super) fn upgrade_confirming(&self) -> bool {
        self.upgrade.result.is_some() || self.manager.find(CONFIRM).is_some()
            || self.upgrade.disjoint.as_ref().is_some_and(|machine| machine.modal())
    }
    /// 97D9D0 回收机器持有的槽位及其确认框。
    pub(super) fn close_upgrade(&mut self) -> Result<()> {
        self.upgrade = Default::default();
        self.manager.close_popup_type(38)?;
        self.manager.close_popup_type(39)?;
        self.manager.close_popup_type(85)?;
        self.manager.close_popup_type(84)?;
        if let Some(h) = self.manager.find(MACHINE) {
            self.manager.close(h)?;
            if let Some(h) = self.manager.find(self.inventory_kind()) {
                self.manager.close(h)?;
            }
        }
        self.manager.proc();
        Ok(())
    }
    /// 9B3548 取消确认后恢复原操作。丢弃旧报价，卷轴没有常驻窗口。
    fn cancel_upgrade(&mut self) -> Result<()> {
        if self.manager.find(MACHINE).is_none() {
            return self.close_upgrade();
        }
        self.upgrade.selected = None;
        self.manager.close_popup_type(84)?;
        self.manager.proc();
        Ok(())
    }
    /// 9B3AA6..9B3AC7 收到库存变化时撤销已失效的确认，不将同槽新装备当成原目标。
    pub(crate) fn refresh_upgrade_target(&mut self) -> Result<bool> {
        if self.upgrade.disjoint.is_some() {
            return self.refresh_disjoint_target();
        }
        if self.manager.find(CONFIRM).is_some()
            && let Some((item, _)) = &self.upgrade.selected
            && self.data.inventory.item(0, item.slot) != Some(item)
        {
            self.cancel_upgrade()?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Escape 依次取消确认和关店，避免后续处理切换系统菜单。
    pub(super) fn upgrade_key(&mut self, key: &str) -> Result<bool> {
        if !self.upgrade_active() {
            return Ok(false);
        }
        if self.upgrade.disjoint.is_some() && self.upgrade_confirming() {
            return self.disjoint_key(key);
        }
        if self.upgrade.running.is_some() || self.upgrade.waiting {
            return Ok(true);
        }
        if self.upgrade.result.is_some() {
            if matches!(key, "Escape" | "Enter") {
                self.dismiss_upgrade_result()?;
            }
            return Ok(true);
        }
        if self.upgrade_confirming() {
            if key == "Escape" {
                self.cancel_upgrade()?;
            }
            return Ok(true);
        }
        if key == "Escape"
            || super::options::index(key).and_then(|k| self.options.current.keys.action(k))
                == Some(11)
        {
            self.close_upgrade()?;
            return Ok(true);
        }
        Ok(false)
    }
    /// 97DA18、97F0F0，强化、增幅和分解共用常驻窗口 11，右侧开启装备页。
    fn open_item_tool(&mut self) -> Result<()> {
        self.close_storage()?;
        self.close_emblem()?;
        self.close_npc()?;
        self.manager.open(MACHINE, [78, 219])?;
        self.manager.open(WindowKind::Resident(0), [334, 40])?;
        self.inventory.select(0)?;
        Ok(())
    }
    /// A6E880、A6E8B8 分别进入强化和增幅模式。
    pub(super) fn open_upgrade(&mut self, amp: bool) -> Result<()> {
        self.open_item_tool()?;
        self.upgrade.operation = Some(Operation::Upgrade(amp));
        // 97F0F0 先用普通手形，97EEE8、97EF1D 在点击按钮后切换。
        self.upgrade.selecting = false;
        Ok(())
    }
    /// 433110..4331BB 仅对已知角色显示原文，物品名与确认窗共用 EQU 解析。
    pub(crate) fn upgrade_notice(
        &mut self,
        assets: &Assets,
        actor: &str,
        notice: dnf_protocol::upgrade::UpgradeNotice,
    ) -> Result<()> {
        let item = Self::item_definition_name(assets, notice.item)?;
        if notice.lottery {
            let text = assets.strings.getStr(if notice.level == 0 {4171} else {4170})?
                .replacen("%s", actor, 1)
                .replacen("%d", &notice.level.to_string(), 1)
                .replacen("%s", &item, 1);
            self.chatting.system_notice(20, text);
            return Ok(());
        }
        let level = u16::from(notice.level) + u16::from(!notice.success);
        let text = assets
            .strings
            .getStr(if notice.success { 1673 } else { 1674 })?
            .replacen("%s", actor, 1)
            .replacen("%d", &level.to_string(), 1)
            .replacen("%s", &item, 1);
        self.chatting.system_notice(31, text);
        Ok(())
    }

    /// 483830 查找正在操作的物品名，频道广播不要求本机持有装备。
    pub(super) fn item_definition_name(assets: &Assets, id: u32) -> Result<String> {
        let f = assets.equipped_catalog()?.item_info(&assets.pvf, id)?;
        assets.script_text(
            f.field("[name]")
                .and_then(|v| v.text.as_ref())
                .context("missing upgrade name")?,
        )
    }

    /// 选择主材料槽，普通材料不足一叠时由频道按槽位继续扣取。
    fn upgrade_request(&self) -> Result<Request, i32> {
        let (target, q) = self.upgrade.selected.as_ref().ok_or(1652)?;
        let bag = self.data.inventory.spaces.get(&0).ok_or(1657)?;
        if bag.get(&target.slot) != Some(target) {
            return Err(1657);
        }
        if self.data.item_lock(0, target.slot).is_some() {
            return Err(0x523b);
        }
        if self.data.inventory.currency(0).unwrap_or_default() < q.gold {
            return Err(1660);
        }
        let available = |m: &&dnf_protocol::inventory::Item| {
            m.id == q.material && m.additional > 0 && self.data.item_lock(0, m.slot).is_none()
        };
        let m = if let Some(scroll) = self.upgrade.scroll {
            if self.data.item_lock(0, scroll.slot).is_some() {
                return Err(0x523b);
            }
            bag.get(&scroll.slot)
                .filter(|m| m.id == scroll.id && m.additional >= q.count)
        } else {
            bag.values().find(available)
        }
        .ok_or(1661)?;
        if m.id != q.material
            || bag
                .values()
                .filter(available)
                .map(|i| u64::from(i.additional))
                .sum::<u64>()
                < u64::from(q.count)
        {
            return Err(1661);
        }
        Ok(Request {
            operation: q.operation,
            slot: target.slot,
            item: target.id,
            material_slot: m.slot,
            material: m.id,
        })
    }
    /// 只在当前代际确认后生成请求。右键卷轴自动切到装备页，后续点击不走穿戴和丢弃。
    pub(crate) fn upgrade_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        active: &ActiveCharacter,
        modal: &mut Option<Modal>,
    ) -> Result<(bool, Option<Request>)> {
        if self.upgrade.disjoint.is_some() {
            return Ok((self.disjoint_events(assets, scene, events, active, modal)?, None));
        }
        let handled = (true, None);
        if self.upgrade.result.is_some() {
            if events.iter().any(|e| {
                matches!(e.kind, EventKind::Clicked)
                    && matches!(
                        e.name.as_str(),
                        "upgrade-result:close" | "upgrade-result:confirm"
                    )
                    && self
                        .manager
                        .find(RESULT)
                        .is_some_and(|h| Some(h.generation) == e.window_generation)
            }) {
                self.dismiss_upgrade_result()?;
            }
            return Ok(handled);
        }
        if self.upgrade.running.is_some() || self.upgrade.waiting {
            return Ok(handled);
        }
        let rules = &active.equipment_rules;
        let mut notice = |n| -> Result<_> {
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(n)?.to_owned(),
            });
            Ok(handled)
        };
        for e in events {
            if let Some(confirm) = self.manager.find(CONFIRM) {
                if !matches!(e.kind, EventKind::Clicked)
                    || Some(confirm.generation) != e.window_generation
                {
                    continue;
                }
                if matches!(e.name.as_str(), "upgrade:close" | "upgrade:cancel") {
                    self.cancel_upgrade()?;
                    return Ok(handled);
                }
                if e.name != "upgrade:accept" {
                    continue;
                }
                // 9B35A0..9B3658 确认时才把目标交给机器。重查实例、金币和材料。
                let current = self.upgrade_request();
                if self.upgrade.scroll.is_some() {
                    self.close_upgrade()?;
                    return match current {
                        Ok(req) => Ok((true, Some(req))),
                        Err(id) => notice(id),
                    };
                }
                self.manager.close(confirm)?;
                self.manager.proc();
                let req = match current {
                    Ok(req) => req,
                    Err(id) => {
                        self.upgrade.selected = None;
                        return notice(id);
                    }
                };
                let Operation::Upgrade(amp) = req.operation else {
                    anyhow::bail!("invalid machine operation");
                };
                scene.audio.play(if amp { "EQUIP_STRENGTHEN2" } else { "EQUIP_STRENGTHEN" });
                self.upgrade.finishing = None;
                self.upgrade.clock = scene.elapsed_ms;
                self.upgrade.swap_lights = rand::random();
                self.upgrade.running = Some((req, scene.elapsed_ms));
                return Ok(handled);
            }
            if let EventKind::ItemRightClicked(a) = e.kind
                && a.space == 0
                && self.inventory_visible()
                && !self.storage_open()
                && self.inventory.enchant.is_none()
                && self.inventory.inlay.is_none()
                && self.inventory.item_box.is_none()
                && let Some(op) = rules.option_material(a.id).or_else(|| {
                    EquipmentRules::upgrade_ticket(a.id).map(|_| Operation::Upgrade(false))
                })
            {
                self.close_upgrade()?;
                if self.manager.find(WindowKind::Resident(0)).is_none() {
                    self.manager.open(WindowKind::Resident(0), [334, 40])?;
                }
                self.upgrade.operation = Some(op);
                self.upgrade.selecting = true;
                self.upgrade.scroll = Some(a);
                self.inventory.select(0)?;
                return Ok(handled);
            }
            let Some(op) = self.upgrade.operation else {
                continue;
            };
            if matches!(e.kind, EventKind::Clicked)
                && matches!(
                    e.name.as_str(),
                    "game-window:upgrade:close" | "game-window:upgrade:cancel"
                )
            {
                self.close_upgrade()?;
                return Ok(handled);
            }
            // 95293D、9525CC 记录选择来源，取消确认时只有按钮选择恢复操作指针。
            let from_machine = self.manager.find(MACHINE)
                .is_some_and(|h| Some(h.generation) == e.window_generation);
            let a = match e.kind {
                EventKind::Clicked if from_machine && e.name == "upgrade:start" => {
                    self.upgrade.selecting = true;
                    return Ok(handled);
                }
                EventKind::ItemPicked(a) if self.upgrade_cursor() == Some(scene.cursor_action) => a,
                EventKind::UpgradeDrop(a) if from_machine => a,
                _ => continue,
            };
            if a.space != 0 {
                return notice(match op {
                    Operation::Upgrade(false) => 1651,
                    Operation::Upgrade(true) => 21302,
                    Operation::Purify => 21322,
                    Operation::Invest(true) => 21323,
                    Operation::Invest(false) => 21324,
                });
            }
            // A4680B..A46951 的快捷栏错误按当前操作区分。
            if QUICK_ITEM_SLOTS.contains(&a.slot) {
                return notice(match op {
                    Operation::Upgrade(false) => 8005,
                    Operation::Upgrade(true) => 21303,
                    Operation::Purify => 21325,
                    Operation::Invest(true) => 21326,
                    Operation::Invest(false) => 21327,
                });
            }
            // 952531..952891 先区分装备与非装备，称号有独立的提示。
            let invalid = match op {
                Operation::Upgrade(false) => (1652, 1664),
                Operation::Upgrade(true) => (21331, 21335),
                Operation::Purify => (21332, 21336),
                Operation::Invest(true) => (21333, 21337),
                Operation::Invest(false) => (21334, 21338),
            };
            let Some(equ) = active
                .catalog
                .0
                .get(&a.id)
                .filter(|_| EQUIPMENT_SLOTS.contains(&a.slot))
            else {
                return notice(invalid.0);
            };
            if equ.slot == 10 {
                return notice(invalid.1);
            }
            let Some(target) = self
                .data
                .inventory
                .item(a.space, a.slot)
                .filter(|i| i.id == a.id)
            else {
                return notice(1657);
            };
            // 952586、9525B0、95272A、952758 分辨无选项和未净化状态。
            match (op, target.enhance_type) {
                (Operation::Upgrade(false), ty) if ty != 0 => return notice(19139),
                (Operation::Upgrade(true), 0) => return notice(19138),
                (Operation::Invest(true), 0) => return notice(19122),
                (Operation::Upgrade(true), ty) if dnf_game::inventory::is_unpurified(ty) => {
                    return notice(21304);
                }
                (Operation::Invest(true), ty) if dnf_game::inventory::is_unpurified(ty) => {
                    return notice(19136);
                }
                _ => {}
            }
            let q = match rules.upgrade_quote(
                &assets.pvf,
                &active.catalog,
                target,
                op,
                self.upgrade.scroll.map_or(0, |m| m.id),
            ) {
                Ok(q) => q,
                Err(code) => return notice(error(op, code)),
            };
            self.manager.open(CONFIRM, scene.pointer.unwrap_or_default())?;
            self.upgrade.selected = Some((target.clone(), q));
            return Ok(handled);
        }
        Ok((self.upgrade_confirming(), None))
    }
    /// CFBB80..CFBBDF 合计四段时长。97DE3B、97E40E 均严格超过总时长才复查并发包。
    pub(crate) fn tick_upgrade(
        &mut self,
        scene: &mut Scene,
        ready: bool,
        dirty: &mut bool,
    ) -> Option<Request> {
        self.upgrade.operation?;
        self.manager.find(MACHINE)?;
        let now = scene.elapsed_ms;
        self.upgrade.clock = now;
        if self
            .upgrade
            .finishing
            .is_some_and(|start| now.saturating_sub(start) >= 2500)
        {
            self.upgrade.finishing = None;
            *dirty = true;
        }
        let running = self.upgrade.running.is_some() || self.upgrade.finishing.is_some();
        let frame = now / if running { 100 } else { 300 };
        if self.upgrade.frame != frame {
            *dirty = true;
            self.upgrade.frame = frame;
        }
        let (request, start) = self.upgrade.running?;
        // 在两次外壳换帧之间仅改四个控件的透明度，避免每毫秒重建整套窗口。
        if !*dirty && let Some(lights) = scene.upgrade_lights {
            for (id, alpha) in lights.into_iter().zip(self.upgrade.light_alpha()) {
                scene.states[id.index()].alpha = alpha;
            }
        }
        if !ready || now.saturating_sub(start) <= DURATION {
            return None;
        }
        self.upgrade.running = None;
        *dirty = true;
        if self.upgrade_request() != Ok(request) {
            self.upgrade.selected = None;
            return None;
        }
        if request.operation == Operation::Upgrade(true) {
            self.upgrade.finishing = Some(now);
            scene.audio.play("EQUIP_STRENGTHEN2_FIN");
        }
        self.upgrade.waiting = true;
        Some(request)
    }

    /// 成功已由频道提交库存。原版对失败、降级和粉碎分别使用独立反馈。
    pub(crate) fn upgrade_result(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        operation: Operation,
        reply: Reply,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        self.upgrade.waiting = false;
        self.upgrade.finishing = None;
        let selection = self.upgrade.selected.take();
        let id = match reply {
            Reply::Rejected(code) => error(operation, code),
            Reply::Option { .. } => return Ok(()),
            Reply::Level {
                result,
                after,
                rewards,
                ..
            } => {
                scene.audio.play(match result {
                    0 => "STRENGTHEN_SUCCESS",
                    2 => "STRENGTHEN_ZERO",
                    _ => "STRENGTHEN_FAIL",
                });
                let Some((target, _)) = selection else {
                    return Ok(());
                };
                let rows = if result == 3 {
                    rewards.into_iter().map(|(_, id, n)| (id, n, 0)).collect()
                } else {
                    vec![(target.id, 1, after)]
                };
                let cells = [18, 5 + 3 * i32::try_from(rows.len())?];
                self.manager.open(
                    RESULT,
                    [(640 - cells[0] * 12) / 2, (480 - cells[1] * 13) / 2],
                )?;
                self.upgrade.result = Some(UpgradeResult {
                    result,
                    amp: operation == Operation::Upgrade(true),
                    rows,
                    cells,
                });
                return Ok(());
            }
        };
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(id)?.to_owned(),
        });
        Ok(())
    }
    /// 关闭 85 号结果窗只释放展示数据，背包已由 14 号通知更新。
    fn dismiss_upgrade_result(&mut self) -> Result<()> {
        self.manager.close_popup_type(85)?;
        self.manager.proc();
        self.upgrade.result = None;
        Ok(())
    }

    /// 9D89A0..9D8CE9 的结果按实际返还物品行数确定高度。粉碎不再读取已删除的目标槽。
    pub(super) fn upgrade_result_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        use super::item_info;
        let w = self
            .upgrade
            .result
            .as_ref()
            .context("missing upgrade result")?;
        let focused = self.manager.focused(window.handle);
        scene.begin_modal();
        let first = crate::scene::ControlId(scene.document().controls.len());
        let [x, y, width, height] = crate::dialog::popup_frame(
            scene,
            assets,
            font,
            "",
            w.cells,
            window.position,
            "upgrade-result:close",
            "upgrade-result:window",
            focused,
        )?;
        let path = "interface/popup.img";
        let n = match (w.result, w.amp) {
            (3, _) => 214,
            (0, true) => 235,
            (0, false) => 212,
            (_, true) => 236,
            (_, false) => 213,
        };
        layout::image(
            scene,
            assets,
            "upgrade-result:heading",
            path,
            n,
            [x + if w.result == 0 { 32 } else { 38 }, y + 13],
        )?;
        for (i, &(id, count, attr)) in w.rows.iter().enumerate() {
            let top = y + 37 + 39 * i as i32;
            let bg = layout::image(
                scene,
                assets,
                &format!("upgrade-result:slot:{i}"),
                path,
                90,
                [x + 12, top],
            )?;
            scene.set_alpha(bg, 0x33)?;
            item_icon(
                scene,
                assets,
                &format!("upgrade-result:icon:{i}"),
                id,
                [x + 13, top + 1],
            )?;
            let catalog = assets.equipped_catalog()?;
            let fields = catalog.item_info(&assets.pvf, id)?;
            let part = catalog.0.get(&id).map(|e| e.slot);
            let mut name = item_info::instance_name(assets, &fields, part, attr)?;
            if w.result == 3 {
                name = assets
                    .strings
                    .getStr(1655)?
                    .replace("%s", &name)
                    .replace("%d", &count.to_string());
            }
            let c = item_info::name_color(&fields, part).to_le_bytes();
            layout::text(
                scene,
                assets,
                font,
                &format!("upgrade-result:item:{i}"),
                &name,
                [x + 43, top + 11, width - 43, 14],
                [c[2], c[1], c[0], c[3]],
            )?;
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "upgrade-result:confirm",
            0x5398,
            [x + (width - 56) / 2, y + height - 23],
            12,
        )?;
        scene.register_window(
            first,
            window.handle.generation,
            [x, y, width, height],
            [x, y - 25, width, 25],
            focused,
        )
    }
    /// 用原编号文字展示目标名、实际费用、材料数量或选择的异次元属性。
    pub(super) fn upgrade_message(&self, assets: &Assets) -> Result<String> {
        let (item, q) = self
            .upgrade
            .selected
            .as_ref()
            .context("missing upgrade quote")?;
        let text = |n| assets.strings.getStr(n);
        let name = |id| Self::item_definition_name(assets, id);
        let message = match q.operation {
            Operation::Upgrade(amp) => {
                if q.ticket.is_some() {
                    format!("{}{}", text(8000)?, text(8001)?)
                } else {
                    let gold = text(180)?.replace("%d", &q.gold.to_string());
                    let material = text(1655)?
                        .replace("%s", &name(q.material)?)
                        .replace("%d", &q.count.to_string());
                    format!(
                        "{}\n{}\n{}",
                        text(if amp { 21328 } else { 1650 })?,
                        gold,
                        material
                    )
                }
            }
            Operation::Purify => text(21313)?.to_owned(),
            Operation::Invest(change) => {
                let option = |v: u8| {
                    text(match v {
                        1 => 19128,
                        2 => 19129,
                        3 => 19126,
                        _ => 19127,
                    })
                };
                let new = option(q.options[0].0)?;
                if change {
                    text(21321)?
                        .replacen("%s", option(item.enhance_type)?, 1)
                        .replacen("%s", new, 1)
                } else {
                    text(21317)?.replacen("%s", new, 1)
                }
            }
        };
        Ok(format!("{}\n{}", name(item.id)?, message))
    }
    /// 97CE9A、97D343 使用 ItemToolWindow，97ED1C、97ED7C 切换启动键。
    pub(super) fn upgrade_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        if let Some(machine) = &self.upgrade.disjoint {
            return machine.draw(scene, assets, font, window, self.manager.focused(window.handle));
        }
        let amp = self.upgrade.operation == Some(Operation::Upgrade(true));
        let [x, y] = window.position;
        let focused = self.manager.focused(window.handle);
        let title = assets
            .strings
            .getStr(if amp { 21311 } else { 40014 })?
            .to_owned();
        let frame = window::frame(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: "game-window:upgrade",
                cells: [19, 11],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        let help = assets
            .strings
            .getStr(if amp { 21310 } else { 40019 })?
            .to_owned();
        layout::text(
            scene,
            assets,
            font,
            "upgrade:hint",
            &help,
            [x + 3, y + 18, 224, 14],
            [221, 197, 141, 255],
        )?;
        let image = "interface/itemtoolwindow.img";
        layout::image(scene, assets, "upgrade:machine", image, 0, [x + 2, y + 35])?;
        if amp {
            layout::image(
                scene,
                assets,
                "upgrade:machine:amp",
                image,
                1,
                [x + 2, y + 35],
            )?;
        } else {
            // 97EC3B 的预装表第九项。97E9A7、97E9B7 在普通强化绘制前先减 31 和 90。
            let path = "interface/disjointshopwindow.img";
            let shift = if self.upgrade.running.is_some() && self.upgrade.frame % 2 == 1 {
                3
            } else {
                0
            };
            for (part, dx, index) in [
                ("left", 3, 1 + shift),
                ("right", 159, 3 + shift),
                ("center", 69, 5),
            ] {
                layout::image(
                    scene,
                    assets,
                    &format!("upgrade:{part}"),
                    path,
                    index,
                    [x + dx, y + 37],
                )?;
            }
        }
        if (self.upgrade.running.is_some() || self.upgrade.waiting)
            && let Some((item, _)) = &self.upgrade.selected
        {
            let pos = if amp {
                [x + 102, y + 61]
            } else {
                [x + 100, y + 64]
            };
            item_icon(scene, assets, "upgrade:target", item.id, pos)?;
        }
        if amp {
            self.upgrade
                .amplify_light(scene, assets, image, [x + 2, y + 34])?;
        } else {
            let path = "interface/disjointshopwindow.img";
            layout::additive_image(
                scene,
                assets,
                "upgrade:light",
                path,
                8 + (self.upgrade.frame % 7) as i32,
                [x + 82, y + 47],
            )?;
            layout::image(scene, assets, "upgrade:cover", path, 2, [x + 69, y + 37])?;
            if self.upgrade.running.is_some() {
                let mut lights = [frame.first; LIGHTS.len()];
                for (i, (name, index, dx, dy)) in LIGHTS.into_iter().enumerate() {
                    lights[i] = layout::additive_image(scene, assets, name, path, index, [x + dx, y + dy])?;
                }
                for (id, alpha) in lights.into_iter().zip(self.upgrade.light_alpha()) {
                    scene.set_alpha(id, alpha)?;
                }
                scene.upgrade_lights = Some(lights);
            }
        }
        let start = layout::numbered_button(
            scene,
            assets,
            font,
            "upgrade:start",
            if amp { 21300 } else { 40016 },
            [x + 58, y + 122],
            12,
        )?;
        SetEnableControl(
            scene,
            start,
            !(self.upgrade.running.is_some() || self.upgrade.waiting),
        )?;
        layout::numbered_button(
            scene,
            assets,
            font,
            "game-window:upgrade:cancel",
            0x9c43,
            [x + 115, y + 122],
            12,
        )?;
        if !self.upgrade_confirming() && self.upgrade.running.is_none() && !self.upgrade.waiting {
            scene.items.upgrade_drop = Some(frame.first);
        }
        frame.finish(scene, window.handle.generation, focused)
    }
}

/// 原编号表分别提供净化、扭转及机器错误文本。
fn error(op: Operation, code: u8) -> i32 {
    match (op, code) {
        (_, 199) => 0x523b,
        (_, 10) => 1660,
        (_, 13) => 1654,
        (_, 22) => 1661,
        (Operation::Purify, 17) => 13047,
        (Operation::Purify, _) => 13049,
        (Operation::Invest(_), 20) => 21315,
        (Operation::Invest(_), 21) => 21318,
        (Operation::Invest(_), 23) => 21320,
        (Operation::Invest(change), 18) => {
            if change {
                21319
            } else {
                21316
            }
        }
        (Operation::Invest(_), _) => 21314,
        (Operation::Upgrade(true), _) => 21312,
        _ => 1653,
    }
}
