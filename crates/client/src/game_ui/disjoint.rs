//! 分解商店的公开摊位、进入回执与交易确认分别管理，避免点击已失效的装备槽。
use crate::global::window::SetEnableControl;
use super::{GameUi, WindowKind, mail::editor};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
    town::TownScene,
};
use anyhow::{Context, Result};
use dnf_protocol::{
    disjoint::*,
    inventory::Item,
    production::{GIVEUP_EXPERT_JOB, REPAIR_DISJOINT_MACHINE, UPGRADE_DISJOINT_MACHINE},
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub(crate) struct Stores {
    shops: BTreeMap<u16, StoreInfo>,
    setup: bool,
    placing: bool,
    fee_focus: bool,
    animation: DisjointAnimation,
    // 97DEF0 的状态 1 持有尚未提交的装备，状态 2 只保留计时直至回执。
    work: Option<(u64, Option<Command>)>,
    opened: Option<u64>,
    selection: Option<crate::game_ui::item_info::ItemAddress>,
    title: String,
    fee: String,
    pending: bool,
    visit: Option<(u16, u8, u32, u32)>,
    confirm: Option<(Option<Command>, String)>,
    item: Option<Item>,
    income: u32,
}
impl Stores {
    /// 店主的收摊结算用 217 通知的余额差。
    pub(crate) fn income(&self) -> u32 {
        self.income
    }
    /// A33104 设置类型 17 后关闭输入窗，由下一次地图左键释放提交落点。
    pub(super) fn placing(&self) -> bool {
        self.placing
    }
    /// 访客选材期间允许背包命中，禁止城镇移动。
    pub(super) fn visiting(&self) -> bool {
        self.visit.is_some()
    }
    /// 只有选择物品时需保留背包命中。
    pub(super) fn modal(&self) -> bool {
        self.setup || self.confirm.is_some() || self.pending || self.work.is_some()
    }
    /// 收到收摊或离开该街道后不允许再提交旧确认。
    pub(super) fn cancel(&mut self) {
        if !self.pending {
            self.work = None;
            self.setup = false;
            self.placing = false;
            self.visit = None;
            self.selection = None;
            self.opened = None;
            self.confirm = None;
            self.item = None
        }
    }
    /// 取消二次确认时回到选择装备状态。
    pub(super) fn escape(&mut self) -> bool {
        if self.pending || self.work.is_some() {
            return true;
        }
        if self.confirm.take().is_some() {
            self.item = None;
            return true;
        }
        if self.setup || self.placing || self.visit.is_some() {
            self.cancel();
            return true;
        }
        false
    }
}
impl GameUi {
    /// 开店与收摊共用副职业键位。
    pub(super) fn toggle_store(&mut self, actor: u16) -> Result<()> {
        self.close_npc()?;
        let s = &mut self.disjoint;
        if s.shops.contains_key(&actor) {
            s.confirm = Some((Some(Command::Close), String::new()));
        } else {
            s.title.clear();
            s.fee.clear();
            s.setup = true;
            s.fee_focus = false;
        }
        Ok(())
    }
    /// 维修、升级与放弃显示从同一 EXJ 计算出的费用。
    pub(super) fn open_manage(&mut self, assets: &Assets, op: u16) -> Result<()> {
        self.close_npc()?;
        let Some(c) = &self.data.current else {
            return Ok(());
        };
        let Some(t) = assets.equipped_catalog()?.1.expert_job(c.expert_job) else {
            return Ok(());
        };
        let mut cmd = Some(Command::Manage(op));
        let (key, fee) = if op == GIVEUP_EXPERT_JOB {
            let Some(&fee) = t.giveup_cost.get(self.data.expert_giveups as usize) else {
                return Ok(());
            };
            (44093, fee)
        } else {
            let Some([lv, hp]) = self.data.expert_machine else {
                return Ok(());
            };
            let upgrade = op == UPGRADE_DISJOINT_MACHINE;
            let error = if self.disjoint.shops.contains_key(&c.actor_id) {
                Some(if upgrade { 44106 } else { 44107 })
            } else if let Some(&[_, full]) = t.machine.repair.get(lv.saturating_sub(1) as usize) {
                if upgrade && hp != full {
                    Some(44088)
                } else if upgrade && lv as usize >= t.machine.repair.len() {
                    Some(44089)
                } else if !upgrade && hp == full {
                    Some(44084)
                } else {
                    None
                }
            } else {
                return Ok(());
            };
            if let Some(key) = error {
                cmd = None;
                (key, 0)
            } else {
                match t.plan_machine(c.expert_experience, lv, hp, u32::MAX, upgrade) {
                    Ok((fee, _, _)) => (if upgrade { 44090 } else { 44086 }, fee),
                    Err(_) => {
                        cmd = None;
                        (44101, 0)
                    }
                }
            }
        };
        self.disjoint.confirm = Some((
            cmd,
            assets.strings.getStr(key)?.replace("%d", &fee.to_string()),
        ));
        Ok(())
    }
    /// 220 为全区标题。217 的第一项为店主的新余额而非单次收入。
    pub(crate) fn store_notice(&mut self, op: u16, body: &[u8]) -> Result<bool> {
        let s = &mut self.disjoint;
        match op {
            DISJOINT_STORE_INFO => {
                let info = StoreInfo::parse(body)?;
                if self
                    .data
                    .current
                    .as_ref()
                    .is_some_and(|c| c.actor_id == info.owner)
                {
                    s.income = 0
                }
                s.shops.insert(info.owner, info);
            }
            DISJOINT_STORE_CLOSED => {
                let actor = u16::from_le_bytes(body.try_into()?);
                s.shops.remove(&actor);
                if s.visit.is_some_and(|v| v.0 == actor) {
                    s.work = None;
                    s.visit = None;
                    s.selection = None;
                    s.opened = None;
                    s.item = None;
                    s.confirm = None
                }
                if self
                    .data
                    .current
                    .as_ref()
                    .is_some_and(|c| c.actor_id == actor)
                    && matches!(s.confirm, Some((Some(Command::Close), _)))
                {
                    s.confirm = None
                }
            }
            DISJOINT_STORE_RESULT if body.len() == 9 && body[0] == 1 => {
                let gold = u32::from_le_bytes(body[1..5].try_into()?);
                let hp = u32::from_le_bytes(body[5..].try_into()?);
                s.income = s.income.saturating_add(
                    gold.saturating_sub(self.data.inventory.currency(0).unwrap_or(gold)),
                );
                if let Some(m) = &mut self.data.expert_machine {
                    m[1] = hp
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 位置按当前街道镜头投影，切区后清理上一街道的商店。
    pub(crate) fn draw_shops(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        town: &TownScene,
    ) -> Result<()> {
        let s = &mut self.disjoint;
        s.shops
            .retain(|_, shop| (shop.town, shop.area) == (town.entry.town, town.entry.area));
        for shop in s.shops.values() {
            let [x, y] = town.world.screen_position(
                [shop.position[0].into(), shop.position[1].into(), 0],
                dnf_pvf::town::Layer::Normal,
            );
            let income = (shop.owner == town.entry.actor_id).then_some(s.income);
            Self::draw_booth(scene, assets, font, shop, [x, y], income)?;
        }
        Ok(())
    }
    /// 49E304 在店铺原点装入循环动画。49E827 按原图宽度居中并上移三倍图高。
    fn draw_booth(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        shop: &StoreInfo,
        [x, y]: [i32; 2],
        income: Option<u32>,
    ) -> Result<()> {
        use dnf_pvf::ui::{Control, Parameters};
        let id = shop.owner;
        let machine = scene.add_control(
            Control::new(
                &format!("disjoint:machine:{id}"),
                [x, y],
                Parameters::Animation {
                    path: "character/expertjob/disjointshop.ani".into(),
                },
            )?,
            assets,
        )?;
        scene.use_game_animation(machine, assets, false)?;
        let path = "character/common/privatestore/donkey/store.img";
        let [w, h] = assets.sprite(path, 4)?.canvas;
        let left = x - w / 2;
        let top = y - h * 3;
        let key = format!("disjoint:enter:{id}");
        let base = layout::image(scene, assets, &format!("{key}:base"), path, 4, [left, top])?;
        scene.set_alpha(base, 0x78)?;
        super::window::hover_hit(scene, assets, font, &key, [left, top, w, 3 * h], path, 1)?;
        for (n, line) in layout::lines(font, &shop.title, w - 16)?
            .into_iter()
            .take(2)
            .enumerate()
        {
            let width = font.width(&line)?;
            layout::text(
                scene,
                assets,
                font,
                &format!("disjoint:caption:{id}:{n}"),
                &line,
                [x - width / 2, top + 10 + 16 * n as i32, width, 16],
                [255, 177, 0, 255],
            )?;
        }
        if let Some(value) = income {
            let label = assets
                .strings
                .getStr(44071)?
                .replace("%s", &value.to_string());
            let width = font.width(&label)?;
            layout::text(
                scene,
                assets,
                font,
                "disjoint:income",
                &label,
                [x - width / 2, top + h - 18, width, 16],
                [255; 4],
            )?;
        }
        Ok(())
    }
    /// 只在确认时读取当前坐标并复核物品快照。
    pub(crate) fn store_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        position: Option<[i32; 2]>,
        now: u64,
        modal: &mut Option<Modal>,
    ) -> Result<(bool, Option<Command>)> {
        let s = &mut self.disjoint;
        if s.pending || s.work.is_some() {
            return Ok((true, None));
        }
        if s.placing {
            let Some([x, y]) = position else { return Ok((true, None)) };
            let cmd = Command::Create {
                title: s.title.clone(),
                fee: s.fee.parse()?,
                position: [x.try_into()?, y.try_into()?],
            };
            s.placing = false;
            s.pending = true;
            return Ok((true, Some(cmd)));
        }
        for e in events {
            let key = e.name.as_str();
            if matches!(e.kind, EventKind::Focus(true))
                && s.setup
                && matches!(key, "disjoint:title" | "disjoint:fee")
            {
                s.fee_focus = key == "disjoint:fee";
            }
            if let EventKind::TextChanged(v) = &e.kind
                && s.setup
            {
                match key {
                    "disjoint:title" => s.title = v.clone(),
                    "disjoint:fee" => s.fee = v.clone(),
                    _ => {}
                }
            }
            let pick = match e.kind {
                EventKind::ItemPicked(a) | EventKind::ItemRightClicked(a) => Some(a),
                EventKind::Clicked if key == "disjoint:use" => s.selection,
                _ => None,
            };
            if let Some((owner, _, fee, _)) = s.visit
                && s.confirm.is_none()
                && let Some(a) = pick
            {
                if matches!(a.space, 0 | 7)
                    && let Some(m) = self.data.inventory.item(a.space, a.slot)
                    && m.id == a.id
                    && assets.equipped_catalog()?.0.contains_key(&m.id)
                {
                    if matches!(e.kind, EventKind::ItemPicked(_)) {
                        s.selection = Some(a);
                        s.item = Some(m.clone());
                        return Ok((true, None));
                    }
                    if key == "disjoint:use" && s.item.as_ref() != Some(m) {
                        s.selection = None;
                        s.item = None;
                        return Ok((true, None));
                    }
                    s.selection = None;
                    let f = assets.equipped_catalog()?.item_info(&assets.pvf, m.id)?;
                    let name = assets.script_text(
                        f.field("[name]")
                            .and_then(|f| f.text.as_ref())
                            .context("missing EQU name")?,
                    )?;
                    let prompt = format!(
                        "{}\n{}\n{}",
                        name,
                        assets
                            .strings
                            .getStr(44072)?
                            .replace("%s", &fee.to_string()),
                        assets.strings.getStr(960)?
                    );
                    s.item = Some(m.clone());
                    s.confirm = Some((
                        Some(Command::Use {
                            owner,
                            slot: a.slot,
                            space: a.space,
                        }),
                        prompt,
                    ));
                }
                return Ok((true, None));
            }
            let key = match e.kind {
                EventKind::Submitted(_)
                    if s.setup && matches!(key, "disjoint:title" | "disjoint:fee") =>
                {
                    "disjoint:ok"
                }
                EventKind::Clicked => key,
                _ => continue,
            };
            // 玩家摊位只消费自己持有的窗口，未打开时把取消、关闭交给 NPC 的 38 号窗。
            let cmd = if matches!(
                key,
                "disjoint:cancel" | "disjoint:close" | "disjoint:visitor:close"
            ) && s.escape() {
                return Ok((true, None));
            } else if key == "disjoint:ok" && s.setup {
                let fee = s.fee.parse::<u32>().ok();
                let max = assets
                    .equipped_catalog()?
                    .1
                    .expert_job(3)
                    .context("missing EXJ")?
                    .machine
                    .limit;
                let err = if s.title.trim().is_empty() {
                    Some(44056)
                } else if s.title.encode_utf16().count() > 40 {
                    Some(44057)
                } else if s.fee.is_empty() {
                    Some(44058)
                } else if !fee.is_some_and(|v| v <= max) {
                    Some(44055)
                } else {
                    None
                };
                if let Some(k) = err {
                    *modal = Some(Modal::Notice {
                        message: assets.strings.getStr(k)?.to_owned(),
                    });
                    return Ok((true, None));
                }
                s.setup = false;
                s.placing = true;
                return Ok((true, None));
            } else if key == "disjoint:ok"
                && let Some((cmd, _)) = s.confirm.take()
            {
                let Some(cmd) = cmd else {
                    return Ok((true, None));
                };
                if let Command::Use { owner, space, slot } = cmd {
                    if s.visit.is_some_and(|v| v.0 == owner)
                        && s.item.is_some()
                        && s.item.as_ref() == self.data.inventory.item(space, slot)
                    {
                        s.work = Some((now, Some(cmd)));
                        s.opened = Some(now);
                    } else {
                        s.item = None;
                    }
                    return Ok((true, None));
                }
                cmd
            } else if !s.modal()
                && s.visit.is_none()
                && let Some(id) = key
                    .strip_prefix("disjoint:enter:")
                    .and_then(|k| k.parse().ok())
                && s.shops.contains_key(&id)
            {
                Command::Enter(id)
            } else {
                continue;
            };
            s.pending = true;
            return Ok((true, Some(cmd)));
        }
        Ok((s.modal(), None))
    }

    /// 只有进入回执确认后才开放背包选择。
    pub(crate) fn store_result(
        &mut self,
        assets: &Assets,
        cmd: Command,
        result: Result<Option<(u8, u32, u32)>, u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let s = &mut self.disjoint;
        s.pending = false;
        if matches!(cmd, Command::Use { .. }) {
            s.work = None;
            s.item = None;
            s.selection = None;
        }
        let text = match (cmd, result) {
            (Command::Enter(id), Ok(Some((lv, fee, hp)))) if s.shops.contains_key(&id) => {
                let fee = if self.data.current.as_ref().is_some_and(|c| c.actor_id == id) {
                    0
                } else {
                    fee
                };
                s.selection = None;
                s.opened = None;
                s.visit = Some((id, lv, fee, hp));
                if !self.inventory_visible() {
                    self.manager.open(WindowKind::Resident(0), [334, 40])?;
                }
                None
            }
            (Command::Use { owner, .. }, Ok(Some((_, _, hp)))) => {
                if let Some(v) = &mut s.visit
                    && v.0 == owner
                {
                    v.3 = hp
                }
                None
            }
            (Command::Create { .. }, Ok(_)) => {
                s.setup = false;
                None
            }
            (Command::Close, Ok(_)) => Some(
                assets
                    .strings
                    .getStr(44083)?
                    .replace("%s", &s.income.to_string()),
            ),
            (Command::Manage(op), Ok(_)) => Some(match op {
                GIVEUP_EXPERT_JOB => assets.strings.getStr(44094)?.to_owned(),
                REPAIR_DISJOINT_MACHINE => assets.strings.getStr(44098)?.to_owned(),
                _ => assets.strings.getStr(44092)?.replace(
                    "%d",
                    &self.data.expert_machine.context("missing machine")?[0].to_string(),
                ),
            }),
            (cmd, Err(e)) => Some(
                assets
                    .strings
                    .getStr(match (cmd, e) {
                        (Command::Create { .. }, 22) => 44102,
                        (Command::Create { .. }, 190) => 44081,
                        (Command::Create { .. }, 10) => 44055,
                        (Command::Manage(_), 22) => 44087,
                        (Command::Enter(_), _) => 44073,
                        (Command::Use { .. }, 10) => 44068,
                        (_, 21) => 44066,
                        (_, 23) => 1657,
                        _ => 44074,
                    })?
                    .into(),
            ),
            _ => None,
        };
        if let Some(message) = text {
            *modal = Some(Modal::Notice { message })
        }
        Ok(())
    }
    /// 交易确认在背包之上独占输入，选材阶段可切换背包标签页。
    pub(super) fn draw_store(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let s = &self.disjoint;
        if !s.setup && s.confirm.is_none() && s.visit.is_none() {
            return Ok(());
        }
        use super::window;
        if s.setup {
            scene.begin_modal();
            let [x, y] = [200, 150];
            let title = assets.strings.getStr(44049)?.to_owned();
            let rect = crate::dialog::popup_frame(
                scene,
                assets,
                font,
                &title,
                [20, 8],
                [x, y],
                "disjoint:close",
                "disjoint",
                true,
            )?;
            for (id, dx, dy) in [
                (44050, 0, 10),
                (44051, 5, 34),
                (44052, 5, 60),
                (44053, 220, 59),
            ] {
                let label = assets.strings.getStr(id)?.to_owned();
                let w = font.width(&label)?;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("disjoint:label:{id}"),
                    &label,
                    [x + dx, y + dy, w, 14],
                    [255; 4],
                )?;
            }
            editor(
                scene,
                assets,
                font,
                "disjoint:title",
                &s.title,
                [x + 41, y + 34, 194],
                40,
            )?;
            editor(
                scene,
                assets,
                font,
                "disjoint:fee",
                &s.fee,
                [x + 41, y + 60, 170],
                40,
            )?;
            window::popup_buttons(
                scene,
                assets,
                font,
                rect,
                &[("disjoint:ok", 44047), ("disjoint:cancel", 44048)],
            )?;
            scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)?;
            scene.focus = Some(scene.find(if s.fee_focus {
                "disjoint:fee"
            } else {
                "disjoint:title"
            })?);
            return Ok(());
        }
        if let Some((id, level, fee, hp)) = s.visit {
            let [x, y] = [78, 219];
            let title = assets.strings.getStr(44058 + i32::from(level))?.to_owned();
            let frame = window::frame_at(
                scene,
                assets,
                font,
                [x, y],
                true,
                window::FrameStyle {
                    name: "disjoint:visitor",
                    cells: [19, 11],
                    accessory: 0,
                    title: &title,
                },
                s.confirm.is_none(),
                None,
            )?;
            if s.work.is_some() {
                scene.begin_modal();
            }
            let working = s.work.is_some();
            let phase = if working { s.animation.phase } else { 0 };
            let shake = if working { s.animation.glow.0 - 15 } else { 0 };
            const STORE: &str = "interface/expertjob/privatedisjointshop.img";
            const TOOL: &str = "interface/disjointshopwindow.img";
            for (name, path, index, dx, dy) in [
                ("body", STORE, 0, 2, 35),
                ("price", STORE, 1, 1, 14),
                ("right", TOOL, 20 + phase, 201, 37),
                ("left", TOOL, 17 + phase, 3, 37),
                ("center", TOOL, 30, 30, 37),
                ("machine", STORE, 2, 5 - shake, 37),
                (
                    "level",
                    "common/etc/getgold.img",
                    i32::from(level),
                    27 - shake,
                    52,
                ),
                ("gear", TOOL, 34 + s.animation.phase, 56, 60),
            ] {
                layout::image(
                    scene,
                    assets,
                    &format!("disjoint:{name}"),
                    path,
                    index,
                    [x + dx, y + dy],
                )?;
            }
            s.animation.draw_light(scene, assets, [x, y], working)?;
            if !working && let Some(item) = &s.item {
                super::item_inventory::item_icon(
                    scene,
                    assets,
                    "disjoint:selected",
                    item.id,
                    [x + 102, y + 61],
                )?;
            }
            let price = assets
                .strings
                .getStr(44072)?
                .replace("%s", &super::item_inventory::currency_number(fee));
            layout::text(
                scene,
                assets,
                font,
                "disjoint:cost",
                &price,
                [x + 6, y + 19, 220, 14],
                0xff8dc5ddu32.to_le_bytes(),
            )?;
            layout::text(
                scene,
                assets,
                font,
                "disjoint:durability",
                &hp.to_string(),
                [x + 13 - shake, y + 94, 30, 14],
                0xff0ce3f0u32.to_le_bytes(),
            )?;
            let action = layout::numbered_button(
                scene,
                assets,
                font,
                "disjoint:use",
                40017,
                [x + 58, y + 122],
                12,
            )?;
            SetEnableControl(scene, action, !(s.selection.is_none() || s.pending))?;
            let cancel = layout::numbered_button(
                scene,
                assets,
                font,
                "disjoint:cancel",
                40003,
                [x + 115, y + 122],
                12,
            )?;
            SetEnableControl(scene, cancel, !(working))?;
            scene.register_window(
                frame.first,
                id.into(),
                [x, y, 228, 143],
                [0; 4],
                s.confirm.is_none(),
            )?;
        }
        if let Some((cmd, text)) = &s.confirm {
            let message = if matches!(cmd, Some(Command::Close)) {
                assets.strings.getStr(44082)?.to_owned()
            } else {
                text.replace("\\n", "\n")
            };
            let buttons = &[("disjoint:ok", 44047), ("disjoint:cancel", 44048)];
            window::question(
                scene,
                assets,
                font,
                &message,
                "disjoint",
                if cmd.is_some() {
                    buttons
                } else {
                    &buttons[..1]
                },
            )?;
        }
        Ok(())
    }

    /// A33170 的 Tab 只在两项输入之间循环，输入法合成期间由编辑控件处理。
    pub(crate) fn cycle_store(&mut self, scene: &mut Scene) -> Result<bool> {
        if !self.disjoint.setup || self.disjoint.pending {
            return Ok(false);
        }
        let title = scene.find("disjoint:title")?;
        let fee = scene.find("disjoint:fee")?;
        self.disjoint.fee_focus = scene.focus == Some(title);
        scene.focus(Some(if self.disjoint.fee_focus { fee } else { title }))?;
        Ok(true)
    }
    /// 97E262..97E323 在严格超过两秒后复核装备与手续费，再交给 4894F0。关店或替换物品不发送。
    pub(crate) fn submit_store(
        &mut self,
        assets: &Assets,
        now: u64,
        modal: &mut Option<Modal>,
        dirty: &mut bool,
    ) -> Result<Option<Command>> {
        let s = &mut self.disjoint;
        let Some((start, request)) = &mut s.work else {
            return Ok(None);
        };
        if now.saturating_sub(*start) <= 2000 || s.pending {
            return Ok(None);
        }
        let Some(cmd @ Command::Use { owner, space, slot }) = request.take() else {
            return Ok(None);
        };
        *dirty = true;
        let Some((id, _, fee, _)) = s.visit else {
            s.cancel();
            return Ok(None);
        };
        let error = if owner != id
            || !s.shops.contains_key(&id)
            || s.item.is_none()
            || s.item.as_ref() != self.data.inventory.item(space, slot)
        {
            0x67a
        } else if self.data.inventory.currency(0).unwrap_or_default() < fee {
            0xac22
        } else {
            s.pending = true;
            return Ok(Some(cmd));
        };
        s.work = None;
        s.item = None;
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(error)?.to_owned(),
        });
        Ok(None)
    }
    /// 97E9F4、97CD6A 的空闲帧每 300 毫秒推进一次，状态 1 和 2 改为 100 毫秒。
    pub(crate) fn tick_store(&mut self, ms: u64) -> bool {
        let s = &mut self.disjoint;
        if !s.visiting() {
            return false;
        }
        let t = ms.saturating_sub(*s.opened.get_or_insert(ms));
        s.animation.update(ms, s.work.is_some(), t)
    }
}

/// 97C730 和 97C960 共用的齿轮相位、工作层和光效。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct DisjointAnimation {
    pub(super) phase: i32,
    glow: (i32, u8),
}

impl DisjointAnimation {
    /// 97E9E7 的帧序号来自全局时钟，灯光包络来自单独的启动计时器。
    pub(super) fn update(&mut self, ms: u64, working: bool, elapsed: u64) -> bool {
        let step = (ms as u32) / if working { 100 } else { 300 };
        let next = Self {
            phase: (step % 3) as i32,
            glow: (
                15 + (step % 2) as i32,
                elapsed.min(2255u64.saturating_sub(elapsed)).min(255) as u8,
            ),
        };
        if *self == next {
            return false;
        }
        *self = next;
        true
    }

    /// 97C8A6..97C94D、97CD9F..97CE35 在机器中央按相同位置叠加两层光。
    pub(super) fn draw_light(
        &self, scene: &mut Scene, assets: &mut Assets, [x, y]: [i32; 2], working: bool,
    ) -> Result<()> {
        const TOOL: &str = "interface/disjointshopwindow.img";
        if working {
            layout::additive_image(
                scene, assets, "disjoint:work", TOOL, 31 + self.phase, [x + 52, y + 37],
            )?;
        }
        if self.glow.1 != 0 {
            let glow = layout::additive_image(
                scene, assets, "disjoint:glow", TOOL, self.glow.0, [x + 41, y + 37],
            )?;
            scene.set_alpha(glow, self.glow.1)?;
        }
        Ok(())
    }
}

/// 摊位控制与角色输入分离，重绘继承动画时钟，收摊撤销访客的未提交操作。
#[test]
fn common_skill_disjoint_booth() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let info = StoreInfo {
        owner: 42,
        title: assets.strings.getStr(44049)?.into(),
        town: 1,
        area: 0,
        position: [785, 158],
    };
    ui.store_notice(DISJOINT_STORE_INFO, &info.body()?)?;
    let mut scene = Scene::from_document(
        "disjoint",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    GameUi::draw_booth(
        &mut scene,
        &mut assets,
        &mut font,
        &info,
        [320, 280],
        Some(0),
    )?;
    let id = scene.find("disjoint:machine:42")?;
    scene.enable_wide_preview();
    let mut canvas = crate::canvas::Canvas::mobile()?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(
        scene.states[id.index()].animation.as_ref().unwrap().frame,
        0
    );
    scene.advance(120);
    scene.render(&mut assets, &mut font, &mut canvas)?;
    assert_eq!(
        scene.states[id.index()].animation.as_ref().unwrap().frame,
        1
    );
    let hit = scene.find("disjoint:enter:42")?;
    let idle = super::window::snapshot(&mut scene, &mut assets, &mut font, "booth")?;
    scene.pointer_move(Some([320, 279]), &mut font)?;
    let hover = super::window::snapshot(&mut scene, &mut assets, &mut font, "booth-hover")?;
    assert_ne!(idle, hover);
    assert_eq!(scene.hit(), Some((hit.index(), 0)));
    ui.disjoint.visit = Some((42, 1, 500, 300));
    let mut visitor = Scene::from_document(
        "visitor",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    ui.tick_store(0);
    assert!(ui.tick_store(300));
    ui.draw_store(&mut visitor, &mut assets, &mut font)?;
    super::window::snapshot(&mut visitor, &mut assets, &mut font, "visitor")?;
    assert!(visitor.states[visitor.find("disjoint:use")?.index()].disabled);
    let item = Item {
        slot: 9,
        id: 1,
        ..Default::default()
    };
    let request = Command::Use {
        owner: 42,
        space: 0,
        slot: 9,
    };
    let bag = ui.data.inventory.spaces.entry(0).or_default();
    bag.insert(
        0,
        Item {
            additional: 500,
            ..Default::default()
        },
    );
    bag.insert(item.slot, item.clone());
    let click = UiEvent {
        control: crate::scene::ControlId(0),
        name: "disjoint:ok".into(),
        kind: EventKind::Clicked,
        window_generation: None,
    };
    let mut modal = None;
    for (i, mode) in ["replace", "funds", "success", "closed"]
        .into_iter()
        .enumerate()
    {
        let now = 3000 * i as u64;
        let bag = ui.data.inventory.spaces.get_mut(&0).unwrap();
        bag.insert(item.slot, item.clone());
        bag.get_mut(&0).unwrap().additional = 500;
        ui.disjoint.item = Some(item.clone());
        ui.disjoint.confirm = Some((Some(request.clone()), String::new()));
        assert!(
            ui.store_events(
                &assets,
                std::slice::from_ref(&click),
                None,
                now,
                &mut modal
            )?
            .1
            .is_none()
        );
        assert!(ui.disjoint.modal() && ui.disjoint.work.is_some());
        for dt in [0, 100, 200] {
            ui.tick_store(now + dt);
            assert_eq!(ui.disjoint.animation.phase, (dt / 100) as i32);
            if i == 0 {
                let mut work = Scene::from_document(
                    "visitor",
                    dnf_pvf::ui::Document {
                        encoding: "utf-8-bom",
                        controls: vec![],
                    },
                    &mut assets,
                )?;
                ui.draw_store(&mut work, &mut assets, &mut font)?;
                work.find("disjoint:work")?;
                super::window::snapshot(&mut work, &mut assets, &mut font, &format!("work-{dt}"))?;
            }
        }
        assert!(
            ui.submit_store(&assets, now + 2000, &mut modal, &mut false)?
                .is_none()
        );
        match mode {
            "replace" => {
                ui.data
                    .inventory
                    .spaces
                    .get_mut(&0)
                    .unwrap()
                    .get_mut(&9)
                    .unwrap()
                    .id += 1
            }
            "funds" => {
                ui.data
                    .inventory
                    .spaces
                    .get_mut(&0)
                    .unwrap()
                    .get_mut(&0)
                    .unwrap()
                    .additional -= 1
            }
            "closed" => {
                ui.store_notice(DISJOINT_STORE_CLOSED, &42u16.to_le_bytes())?;
            }
            _ => {}
        }
        let sent = ui.submit_store(&assets, now + 2001, &mut modal, &mut false)?;
        assert_eq!(sent.is_some(), mode == "success");
        assert!(
            ui.submit_store(&assets, now + 2100, &mut modal, &mut false)?
                .is_none()
        );
        if let Some(cmd) = sent {
            ui.store_result(&assets, cmd, Ok(Some((1, 500, 299))), &mut modal)?;
        }
        assert!(ui.disjoint.work.is_none());
        modal = None;
    }
    assert!(!ui.disjoint.visiting() && ui.disjoint.shops.is_empty());
    Ok(())
}
