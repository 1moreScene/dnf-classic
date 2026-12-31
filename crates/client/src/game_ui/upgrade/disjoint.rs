//! 常驻 11 的模式 1。只由 38 的确认启动计时，28 回执与背包通知分别负责展示和库存。
use crate::global::window::SetEnableControl;
use dnf_game::global::skill::GetSkill;
use super::{GameUi, IRDWindow, MACHINE, WindowKind, item_icon, window};
use crate::game_ui::item_info::ItemAddress;
use crate::{
    assets::Assets,
    characters::Modal,
    cursor::CursorAction,
    dialog,
    font::Font,
    game_ui::{disjoint::DisjointAnimation, item_info, trade_result::CNRDItemTradeResultWindow},
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::{
    booster::PackageReward,
    inventory::Item,
    player::PlayerData,
    production::{Production, ProductionReply},
};
use std::collections::VecDeque;

const CONFIRM: WindowKind = WindowKind::Popup(38);
const RESULT: WindowKind = WindowKind::Popup(39);
const WIDTH: i32 = 19 * 12;
const RESULT_HEIGHT: i32 = 15 * 13;

#[derive(Clone, Debug)]
enum State {
    Idle,
    Confirm {
        review: Option<usize>,
        scroll: usize,
    },
    Working,
    Waiting,
    Result(CNRDItemTradeResultWindow),
}

#[derive(Clone, Debug)]
struct Target {
    space: u8,
    item: Item,
    // 60093..60098 的品级序列，只有神器、史诗需要额外确认。
    warning: Option<i32>,
}

impl Target {
    /// 同名装备也按原始空间、槽位和实例分别选择。
    fn address(&self) -> ItemAddress {
        ItemAddress {
            space: self.space,
            slot: self.item.slot,
            id: self.item.id,
        }
    }

    /// 9A8E4C、97E196 在确认和发包前复核原槽，锁定等待中的实例也不能使用。
    fn valid(&self, data: &PlayerData) -> bool {
        data.inventory.item(self.space, self.item.slot) == Some(&self.item)
            && data.item_lock(self.space, self.item.slot).is_none()
    }
}

#[derive(Clone, Debug)]
pub(super) struct Machine {
    batch: bool,
    targets: VecDeque<Target>,
    rewards: Vec<PackageReward>,
    skill: i32,
    title: i32,
    state: State,
    started: Option<u64>,
    animation: DisjointAnimation,
}

impl Scene {
    /// 背包与宠物装备页在格子登记后叠加任务奖励遮罩，保留原图标命中。
    pub(in crate::game_ui) fn draw_disjoint_selection(
        &mut self,
        assets: &mut Assets,
        space: u8,
        slot: u16,
        item: Option<&Item>,
        position: [i32; 2],
    ) -> Result<()> {
        if let Some(item) = item
            && self.items.disjoint_selection.contains(&ItemAddress {
                space,
                slot,
                id: item.id,
            })
        {
            crate::game_ui::item_inventory::selection_mark(
                self,
                assets,
                &format!("disjoint:pick:{space}:{slot}"),
                position,
                false,
            )?;
        }
        Ok(())
    }
}

impl Machine {
    /// 退出多选时丢弃当前勾选，工作中的队列只能由回执消费。
    pub(super) fn cancel_batch(&mut self) {
        if matches!(self.state, State::Idle) {
            self.targets.clear();
            self.batch = false;
        }
    }

    /// 先确认整份清单，再按选择次序逐件确认神器、史诗。每次重开都换用新的窗口代次。
    fn confirm(
        &mut self,
        manager: &mut window::CNRDInterfaceManager,
        pointer: [i32; 2],
        review: Option<usize>,
    ) -> Result<()> {
        let [x, y] = pointer;
        let position = if review.is_some() {
            [(640 - WIDTH) / 2, (480 - 10 * 13) / 2]
        } else if self.targets.len() > 1 {
            [(640 - WIDTH) / 2, (480 - RESULT_HEIGHT) / 2]
        } else {
            [
                (x - 74).clamp(0, 640 - WIDTH),
                (y - 89).clamp(0, 480 - 8 * 13),
            ]
        };
        manager.open(CONFIRM, position)?;
        self.state = State::Confirm { review, scroll: 0 };
        Ok(())
    }

    /// 结束一次提交。出错时停止后续请求，已经由频道交付的材料仍显示在结果窗。
    fn finish(
        &mut self,
        manager: &mut window::CNRDInterfaceManager,
        scene: &mut Scene,
    ) -> Result<()> {
        self.targets.clear();
        self.state = State::Idle;
        if !self.rewards.is_empty() {
            manager.open(RESULT, [(640 - WIDTH) / 2, (480 - RESULT_HEIGHT) / 2])?;
            self.state = State::Result(CNRDItemTradeResultWindow {
                rows: std::mem::take(&mut self.rewards),
                scroll: 0,
            });
            scene.audio.play("DISSOLVE_ITEM");
        }
        Ok(())
    }
}

/// 414EE9..414F33 的错误码不走合成提示。
fn notice(assets: &Assets, modal: &mut Option<Modal>, id: i32) -> Result<()> {
    *modal = Some(Modal::Notice {
        message: assets.strings.getStr(id)?.replace("\\n", "\n"),
    });
    Ok(())
}

impl GameUi {
    /// A6EA50、97F156，按原版 NPC 取得机器标题，选材时才进入光标 7。
    pub(in crate::game_ui) fn open_disjoint(&mut self, assets: &Assets, npc: u32) -> Result<()> {
        // 484CA1、8AB11F 取分解表 [skill info] 首项，不能把技能编号当成 NPC 编号。
        let rules = dnf_pvf::equipment::ItemFields::parse(&assets.pvf.read("etc/disjoint.etc")?)?;
        let skill = rules
            .number("[skill info]")
            .context("missing disjoint skill")?;
        self.open_item_tool()?;
        self.upgrade.disjoint = Some(Machine {
            batch: false,
            targets: VecDeque::new(),
            rewards: Vec::new(),
            skill,
            title: match npc {
                13 => 40015,
                59 => 21165,
                _ => anyhow::bail!("unknown disjoint machine owner {npc}"),
            },
            state: State::Idle,
            started: None,
            animation: DisjointAnimation::default(),
        });
        Ok(())
    }

    /// 只将未发生变化的本机背包实例交给格子绘制器，切页不会清空选择。
    pub(in crate::game_ui) fn disjoint_selection(&self, out: &mut Vec<ItemAddress>) {
        out.clear();
        if let Some(m) = &self.upgrade.disjoint
            && m.batch
        {
            out.extend(
                m.targets
                    .iter()
                    .filter(|t| t.valid(&self.data))
                    .map(Target::address),
            );
        }
    }

    /// 取消确认保留已勾选的清单，重新提交仍需从第一层确认开始。
    fn dismiss_disjoint_popup(&mut self) -> Result<()> {
        let Some(machine) = &mut self.upgrade.disjoint else {
            return Ok(());
        };
        match machine.state {
            State::Confirm { .. } => self.manager.close_popup_type(38)?,
            State::Result(_) => self.manager.close_popup_type(39)?,
            _ => return Ok(()),
        }
        machine.state = State::Idle;
        if !machine.batch {
            machine.targets.clear();
        }
        self.manager.proc();
        Ok(())
    }

    /// 14 号通知可能先于确认到达，过期的确认不可继续提交。
    pub(super) fn refresh_disjoint_target(&mut self) -> Result<bool> {
        let Some(machine) = &mut self.upgrade.disjoint else {
            return Ok(false);
        };
        if machine.working() {
            return Ok(false);
        }
        let old = machine.targets.len();
        machine.targets.retain(|t| t.valid(&self.data));
        if old == machine.targets.len() {
            return Ok(false);
        }
        self.dismiss_disjoint_popup()?;
        Ok(true)
    }

    /// 工作或等待时独占输入，回车仅关闭结果，不替玩家确认销毁装备。
    pub(super) fn disjoint_key(&mut self, key: &str) -> Result<bool> {
        if key == "Escape" || (key == "Enter" && self.manager.find(RESULT).is_some()) {
            self.dismiss_disjoint_popup()?;
        }
        Ok(true)
    }

    /// 97DDCC 和操作 7 共用 952350 的装备检查，弹窗只响应当前窗口实例的按钮。
    pub(super) fn disjoint_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        active: &super::ActiveCharacter,
        modal: &mut Option<Modal>,
    ) -> Result<bool> {
        let machine = self
            .upgrade
            .disjoint
            .as_mut()
            .context("missing disjoint machine")?;
        for event in events {
            let current = |kind| {
                self.manager
                    .find(kind)
                    .is_some_and(|h| Some(h.generation) == event.window_generation)
            };
            let key = event.name.as_str();
            let click = matches!(event.kind, EventKind::Clicked);
            match &mut machine.state {
                State::Working | State::Waiting => return Ok(true),
                State::Result(result) => {
                    if !current(RESULT) {
                        continue;
                    }
                    if key == "disjoint-result:scroll"
                        && let EventKind::ValueChanged(v) = event.kind
                    {
                        result.scroll = (v as usize).min(result.rows.len().saturating_sub(3));
                    }
                    if click && matches!(key, "disjoint-result:close" | "disjoint-result:accept") {
                        self.dismiss_disjoint_popup()?;
                        return Ok(true);
                    }
                    continue;
                }
                State::Confirm { review, scroll } => {
                    if !current(CONFIRM) {
                        continue;
                    }
                    if key == "disjoint:scroll"
                        && let EventKind::ValueChanged(v) = event.kind
                    {
                        *scroll = (v as usize).min(machine.targets.len().saturating_sub(3));
                    }
                    if !click {
                        continue;
                    }
                    if matches!(key, "disjoint:cancel" | "disjoint:close") {
                        self.dismiss_disjoint_popup()?;
                        return Ok(true);
                    }
                    let accept = if review.is_some() {
                        "disjoint:valuable:accept"
                    } else {
                        "disjoint:accept"
                    };
                    if key != accept {
                        continue;
                    }
                    let start = review.map_or(0, |i| i + 1);
                    self.manager.close_popup_type(38)?;
                    self.manager.proc();
                    if machine.targets.is_empty()
                        || !machine.targets.iter().all(|t| t.valid(&self.data))
                    {
                        machine.targets.clear();
                        machine.state = State::Idle;
                        notice(assets, modal, 962)?;
                    } else if let Some(i) = (start..machine.targets.len())
                        .find(|&i| machine.targets[i].warning.is_some())
                    {
                        machine.confirm(
                            &mut self.manager,
                            scene.pointer.unwrap_or_default(),
                            Some(i),
                        )?;
                    } else {
                        machine.started = Some(scene.elapsed_ms);
                        machine.state = State::Working;
                        scene.audio.play("DISSOLVE_WORK");
                    }
                    return Ok(true);
                }
                State::Idle => {}
            }
            if current(MACHINE) && click {
                match key {
                    "game-window:disjoint:close" | "game-window:disjoint:cancel" => {
                        self.close_upgrade()?;
                        return Ok(true);
                    }
                    "disjoint:batch" => {
                        if machine.batch {
                            machine.cancel_batch();
                        } else {
                            machine.batch = true;
                        }
                        self.upgrade.selecting = machine.batch;
                        return Ok(true);
                    }
                    "disjoint:start" => {
                        if machine.batch {
                            if !machine.targets.is_empty() {
                                machine.confirm(
                                    &mut self.manager,
                                    scene.pointer.unwrap_or_default(),
                                    None,
                                )?;
                            }
                        } else {
                            self.upgrade.selecting = true;
                        }
                        return Ok(true);
                    }
                    _ => {}
                }
            }
            let source = match event.kind {
                EventKind::UpgradeDrop(a) if current(MACHINE) => a,
                EventKind::ItemPicked(a)
                    if self.upgrade.selecting && scene.cursor_action == CursorAction::Disjoint =>
                {
                    a
                }
                _ => continue,
            };
            if machine.batch
                && let Some(i) = machine.targets.iter().position(|t| t.address() == source)
            {
                machine.targets.remove(i);
                return Ok(true);
            }
            let (space, slot) = (source.space, source.slot);
            let Some(item) = self
                .data
                .inventory
                .item(space, slot)
                .filter(|i| i.id == source.id)
            else {
                notice(assets, modal, 962)?;
                return Ok(true);
            };
            let catalog = assets.equipped_catalog()?;
            let mut warning = None;
            let error = if !catalog.0.contains_key(&item.id) {
                Some(408)
            } else if self.data.item_lock(space, slot).is_some() {
                Some(0x523b)
            } else if (0x65d6..=0x65da).contains(&item.id) {
                // 97E12C..97E140 对这个编号区间另有禁止分解、丢弃的提示。
                Some(0x197c)
            } else {
                let fields = catalog.item_info(&assets.pvf, item.id)?;
                // 95239A..952413 读技能生效等级 +31C，比较装备 +1C 的 [grade]。
                let level = GetSkill(&active.player.runtime.skills, machine.skill)
                    .map_or(0, |skill| skill.levels().level);
                if !matches!(space, 0 | 7)
                    || !dnf_game::inventory::destination(catalog, &assets.pvf, item.id)
                        .is_ok_and(|route| route.accepts(space, slot))
                    || !dnf_game::inventory::can_disjoint(&fields, space)
                {
                    Some(409)
                } else if level == 0 {
                    Some(410)
                } else if fields.number("[grade]").unwrap_or_default() > level * 10 {
                    Some(411)
                } else {
                    warning = match fields.number("[rarity]") {
                        Some(3) => Some(60096),
                        Some(4) => Some(60097),
                        _ => None,
                    };
                    None
                }
            };
            if let Some(id) = error {
                notice(assets, modal, id)?;
                return Ok(true);
            }
            machine.targets.push_back(Target {
                space,
                item: item.clone(),
                warning,
            });
            if !machine.batch {
                machine.confirm(&mut self.manager, scene.pointer.unwrap_or_default(), None)?;
            }
            return Ok(true);
        }
        Ok(machine.modal())
    }

    /// 97E186..97E1DF 严格超过 2000 毫秒后发送一次，收到应答前保持工作帧。
    pub(crate) fn tick_disjoint(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        ready: bool,
        modal: &mut Option<Modal>,
        dirty: &mut bool,
    ) -> Result<Option<Production>> {
        let Some(machine) = &mut self.upgrade.disjoint else {
            return Ok(None);
        };
        let now = scene.elapsed_ms;
        let working = machine.working();
        let elapsed = machine.started.map_or(u64::MAX, |t| now.saturating_sub(t));
        *dirty |= machine.animation.update(now, working, elapsed);
        let State::Working = &machine.state else {
            return Ok(None);
        };
        if !ready || elapsed <= 2000 {
            return Ok(None);
        }
        *dirty = true;
        // 启动前、每次续发前都核对余下清单；即使后面的槽已变化，也不继续销毁前面的装备。
        if !machine.targets.iter().all(|t| t.valid(&self.data)) {
            machine.finish(&mut self.manager, scene)?;
            notice(assets, modal, 1658)?;
            return Ok(None);
        }
        let target = machine.targets.front().context("missing disjoint target")?;
        let order = Production::Disjoint {
            space: target.space,
            slot: target.item.slot,
        };
        machine.state = State::Waiting;
        Ok(Some(order))
    }

    /// 414D30、9BEB90 依交付顺序合并同编号的材料，已存在的堆只展示本次增量。
    pub(crate) fn disjoint_result(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        reply: &Result<ProductionReply, u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let Some(machine) = &mut self.upgrade.disjoint else {
            return Ok(());
        };
        if !matches!(machine.state, State::Waiting) {
            return Ok(());
        }
        match reply {
            Err(code) => {
                machine.finish(&mut self.manager, scene)?;
                notice(
                    assets,
                    modal,
                    match code {
                        17 => 760,
                        23 => 761,
                        22 => 762,
                        4 => 764,
                        _ => 763,
                    },
                )
            }
            Ok(ProductionReply::Disjoint(items)) => {
                let rows = &mut machine.rewards;
                for &(slot, id, total) in items {
                    let old = self
                        .data
                        .inventory
                        .item(0, slot)
                        .filter(|i| i.id == id)
                        .map_or(0, |i| i.additional);
                    let count = total.saturating_sub(old);
                    if let Some(row) = rows.iter_mut().find(|row| row.item == id) {
                        row.count = row.count.saturating_add(count);
                    } else {
                        rows.push(PackageReward { item: id, count });
                    }
                }
                machine.targets.pop_front();
                if machine.targets.is_empty() {
                    machine.finish(&mut self.manager, scene)?;
                } else {
                    // 先由 CharacterFlow 应用本次 14，再在同一轮更新末尾发下一件。
                    machine.state = State::Working;
                }
                Ok(())
            }
            _ => anyhow::bail!("unexpected disjoint reply"),
        }
    }
}

impl Machine {
    /// 选材时允许背包交互，确认、加工、等待及结果期间独占输入。
    pub(super) fn modal(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    /// 97E1DF 状态 2 与状态 1 使用相同的机械层。
    fn working(&self) -> bool {
        matches!(self.state, State::Working | State::Waiting)
    }

    /// 97C730..97C94D 的普通分解机，先画外壳和齿轮，再覆盖中央面板及发光层。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
        focused: bool,
    ) -> Result<()> {
        let [x, y] = w.position;
        let title = assets.strings.getStr(self.title)?.to_owned();
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "game-window:disjoint",
                cells: [19, 11],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        let help = if self.batch {
            format!("{} ({})", assets.strings.getStr(19161)?, self.targets.len())
        } else {
            assets.strings.getStr(40018)?.to_owned()
        };
        layout::text(
            scene,
            assets,
            font,
            "disjoint:hint",
            &help,
            [x + 3, y + 18, 224, 14],
            0xff8dc5ddu32.to_le_bytes(),
        )?;
        layout::image(
            scene,
            assets,
            "disjoint:machine",
            "interface/itemtoolwindow.img",
            0,
            [x + 2, y + 35],
        )?;
        let working = self.working();
        let phase = if working { self.animation.phase } else { 0 };
        for (part, index, dx, dy) in [
            ("right", 20 + phase, 201, 37),
            ("left", 17 + phase, 3, 37),
            ("gear", 34 + self.animation.phase, 56, 60),
            ("center", 30, 30, 37),
        ] {
            layout::image(
                scene,
                assets,
                &format!("disjoint:{part}"),
                "interface/disjointshopwindow.img",
                index,
                [x + dx, y + dy],
            )?;
        }
        self.animation.draw_light(scene, assets, [x, y], working)?;
        for (key, label, dx) in [
            ("disjoint:batch", if self.batch { 21401 } else { 19161 }, 29),
            ("disjoint:start", 40017, 86),
            ("game-window:disjoint:cancel", 40003, 143),
        ] {
            let button =
                layout::numbered_button(scene, assets, font, key, label, [x + dx, y + 122], 12)?;
            SetEnableControl(
                scene,
                button,
                !(working || (key == "disjoint:start" && self.batch && self.targets.is_empty())),
            )?;
        }
        if !self.modal() {
            scene.items.upgrade_drop = Some(frame.first);
        }
        frame.finish(scene, w.handle.generation, focused)
    }
}

/// 9A8F04 和 9BE801 的半透明底格、图标及按品级着色的物品名。
fn item_row(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    [x, y]: [i32; 2],
    id: u32,
    attribute: u8,
) -> Result<()> {
    let bg = layout::image(
        scene,
        assets,
        &format!("{key}:slot"),
        "interface/popup.img",
        90,
        [x, y],
    )?;
    scene.set_alpha(bg, 0x33)?;
    item_icon(scene, assets, &format!("{key}:icon"), id, [x + 1, y + 1])?;
    let catalog = assets.equipped_catalog()?;
    let fields = catalog.item_info(&assets.pvf, id)?;
    let slot = catalog.0.get(&id).map(|e| e.slot);
    let name = item_info::instance_name(assets, &fields, slot, attribute)?;
    layout::text(
        scene,
        assets,
        font,
        &format!("{key}:name"),
        &name,
        [x + 31, y + 10, 170, 14],
        item_info::name_color(&fields, slot).to_le_bytes(),
    )?;
    Ok(())
}

impl GameUi {
    /// 运行期间在左右两窗绘制完毕后才阻止点击，避免右侧背包仍可抓取。
    pub(in crate::game_ui) fn disjoint_working(&self) -> bool {
        self.upgrade.disjoint.as_ref().is_some_and(Machine::working)
    }

    /// 9A9059 的确认框为 19×8，9BE951 的结果框为 19×15，每页三项。
    pub(in crate::game_ui) fn disjoint_popup(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let machine = self
            .upgrade
            .disjoint
            .as_ref()
            .context("missing disjoint owner")?;
        let focused = self.manager.focused(w.handle);
        scene.begin_modal();
        let first = ControlId(scene.document().controls.len());
        let [x, y] = w.position;
        let rect = match &machine.state {
            State::Confirm { review, scroll } if w.kind == CONFIRM => {
                let many = review.is_none() && machine.targets.len() > 1;
                let height = if review.is_some() {
                    10
                } else if many {
                    15
                } else {
                    8
                };
                let rect = dialog::popup_frame(
                    scene,
                    assets,
                    font,
                    "",
                    [19, height],
                    w.position,
                    "disjoint:close",
                    "disjoint:window",
                    focused,
                )?;
                let mut question = assets.strings.getStr(960)?.to_owned();
                let (question_y, accept) = if let Some(i) = review {
                    let target = &machine.targets[*i];
                    let rarity = target.warning.context("missing disjoint rarity")?;
                    let title = assets.strings.getStr(rarity)?.to_owned();
                    dialog::centered(
                        scene,
                        assets,
                        font,
                        "disjoint:valuable:rarity",
                        &title,
                        [x, y + 9, WIDTH, 14],
                    )?;
                    item_row(
                        scene,
                        assets,
                        font,
                        "disjoint:valuable",
                        [x + 12, y + 30],
                        target.item.id,
                        target.item.attribute,
                    )?;
                    let warning = assets
                        .strings
                        .getStr(235)?
                        .lines()
                        .last()
                        .context("missing disjoint warning")?
                        .to_owned();
                    dialog::centered(
                        scene,
                        assets,
                        font,
                        "disjoint:valuable:warning",
                        &warning,
                        [x, y + 66, WIDTH, 14],
                    )?;
                    (84, "disjoint:valuable:accept")
                } else if many {
                    for (i, target) in machine.targets.iter().skip(*scroll).take(3).enumerate() {
                        item_row(
                            scene,
                            assets,
                            font,
                            &format!("disjoint:target:{i}"),
                            [x + 12, y + 12 + 39 * i as i32],
                            target.item.id,
                            target.item.attribute,
                        )?;
                    }
                    if machine.targets.len() > 3 {
                        layout::vertical_scroll(
                            scene,
                            assets,
                            "disjoint:scroll",
                            [x + 11, y + 12, 216, 118],
                            (machine.targets.len() - 3).try_into()?,
                            *scroll,
                        )?;
                    }
                    question = format!(
                        "{} ({})",
                        assets.strings.getStr(40017)?,
                        machine.targets.len()
                    );
                    (142, "disjoint:accept")
                } else {
                    let item = &machine
                        .targets
                        .front()
                        .context("empty disjoint confirmation")?
                        .item;
                    item_row(
                        scene,
                        assets,
                        font,
                        "disjoint:target",
                        [x + 12, y + 9],
                        item.id,
                        item.attribute,
                    )?;
                    (49, "disjoint:accept")
                };
                dialog::centered(
                    scene,
                    assets,
                    font,
                    "disjoint:question",
                    &question,
                    [x, y + question_y, WIDTH, 14],
                )?;
                window::popup_buttons(
                    scene,
                    assets,
                    font,
                    rect,
                    &[(accept, 0x5398), ("disjoint:cancel", 0x5399)],
                )?;
                rect
            }
            State::Result(result) if w.kind == RESULT => {
                return self.item_result_window(scene, assets, font, w, result);
            }
            _ => anyhow::bail!("invalid disjoint window state"),
        };
        scene.register_window(first, w.handle.generation, rect, [0; 4], focused)
    }
}
