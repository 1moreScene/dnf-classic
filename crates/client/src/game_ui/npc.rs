//! MAP 与同伴召唤共用 NPC 拾取、原菜单和物品店。只在确认后提交耐久事务。
use crate::global::window::{GetStateCashShop, IsPopupWindowOpened, OpenPopupWindow, SetEnableControl};
use super::{
    GameUi, IRDWindow, WindowKind, item_info::ItemAddress, item_inventory::item_icon,
    stack_number::{CNRDStackNumberSet, StackAction}, window,
};
use crate::{
    active_character::ActiveCharacter,
    cursor::CursorAction,
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::{
    character::equipment::RepairQuote,
    inventory::commerce::{TradeQuote, price},
};
use dnf_protocol::inventory::{Item, RepairTarget};
use dnf_protocol::{commerce::Trade, production::Production};
use dnf_pvf::recipe::CompoundRecipe;
use dnf_pvf::{
    npc::{ItemShop, Npc},
    town::tutorial::DialogWindowImageIndex,
    ui::{Control, Parameters, TextStyle, parameters::Button},
};

const SHOP: WindowKind = WindowKind::Resident(7);
const REPAIR: WindowKind = WindowKind::Popup(37);

/// A75773、A75808 分别打开购买与出售确认，两者使用相同的按钮和文字布局。
fn trade_window(trade: Trade) -> WindowKind {
    match trade {
        Trade::Buy { .. } => WindowKind::Popup(34),
        Trade::Sell { .. } => WindowKind::Popup(35),
    }
}

#[derive(Clone, Debug)]
struct Menu {
    sera: bool,
    quests:bool,
    guild:Option<bool>,
    agit:[bool;2],
    power:Option<i32>,
    power_state:u8,
    power_manager:bool,
    manage:[bool;2],
    giveup:Option<i32>,
    index: u32,
    point: [i32; 2],
    title: String,
    face: Option<(String, i32)>,
    shop: Option<i32>,
    skills: Vec<u8>,
    product: Option<i32>,
    convert: bool,
    disjoint: bool,
    recover: bool,
    upgrade: bool,
    amplify: bool,
    move_town: Option<u8>,
    dialog: Option<(String, i32, String)>,
    machine: Option<u32>,
    gift: Option<u16>,
    farewell: String,
}

#[derive(Clone, Debug)]
struct CNRDItemShopWindow {
    title: String,
    production: bool,
    owner: u32,
    id: u32,
    mode: CursorAction,
    script: ItemShop,
    scroll: usize,
}

#[derive(Clone, Debug, Default)]
pub(super) struct NpcWindows {
    pub(super) cash: Option<super::cash_shop::Shop>,
    pub(super) service:Option<super::power::Service>,
    pub(super) expert_scroll:usize,
    pub(super) material_scroll:usize,
    pub(super) amount:Option<String>,
    pub(super) making:Option<(u64,u64)>,
    menu: Option<Menu>,
    pub(super) travel: Option<u8>,
    shop: Option<CNRDItemShopWindow>,
    pub(super) recipe: Option<(dnf_protocol::production::Production, Item)>,
    trade: Option<TradeConfirmation>,
    pub(super) repair: Option<RepairQuote>,
}

/// 952090、952175 和 A757FF 保存出售入口，确认时只恢复原店铺的出售操作。
#[derive(Clone, Debug)]
struct TradeConfirmation {
    quote: TradeQuote,
    resume_sell: Option<window::WindowHandle>,
}

impl Scene {
    /// 4A47CC、4A2F7A 取首帧高度，4A2D10 单独划分脚点与头顶区域。
    pub(crate) fn register_npc(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        id: ControlId,
        index: u32,
        npc: &Npc,
        key: &str,
    ) -> Result<()> {
        let [x, y] = self.state(id)?.position;
        let b = assets
            .animation(&npc.animation)?
            .frames
            .first()
            .context("empty NPC animation")?
            .bounds(assets, 1.)?;
        let mut skills = 0;
        for (job, ids) in &npc.skills {
            if !ids.is_empty()
                && let Some(i) = dnf_pvf::equipment::JOBS
                    .iter()
                    .position(|tag| job.eq_ignore_ascii_case(tag))
            {
                skills |= 1 << i;
            }
        }
        self.town_npcs.push(crate::town::NpcTarget {
            control: id,
            index: Some(index),
            rect: [x - 100, y - 200, 200, 210],
            head: y - b.top - 13,
            skills,
            post_box: npc.role("[post box]").is_some(),
            quest_cursor: false,
            mark_rect: None,
        });
        if let Some(field) = &npc.field_name
            && let Some(label) = assets.optional_script_text(field)?
            && !label.is_empty()
        {
            let width = font.width(&label)?;
            layout::styled_text(
                self,
                assets,
                font,
                &format!("{key}:name"),
                &label,
                [x - width / 2, y - b.top - 16],
                TextStyle {
                    string_id: 0,
                    width: u16::MAX,
                    alignment: 0,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: 0xff9bc8e6_u32.to_le_bytes(),
                },
            )?;
        }
        Ok(())
    }
}

impl Menu {
    /// A70FE5..A72232 依次登记可用命令，位置取决于此前实际登记的行数。
    fn rows(&self) -> impl Iterator<Item = (&'static str, i32)> + Clone {
        let power = matches!(self.power, Some(2 | 3)) && self.power_manager;
        let war = matches!(
            (self.power, self.power_state),
            (Some(2 | 4), 1 | 3) | (Some(3 | 5), 2 | 4)
        );
        [
            self.dialog.as_ref().map(|_| ("npc:talk", 47)),
            self.shop.map(|_| ("npc:shop", 44)),
            (!self.skills.is_empty()).then_some(("npc:learn", if self.guild.is_some() { 29 } else { 128 })),
            self.quests.then_some(("npc:quest", 41)),
            self.recover.then_some(("npc:stamina", 168)),
            self.sera.then_some(("npc:cash", 181)),
            self.guild.map(|member| ("npc:guild", if member { 196 } else { 193 })),
            self.upgrade.then_some(("npc:upgrade", 190)),
            self.amplify.then_some(("npc:amplify", 122)),
            self.agit[0].then_some(("npc:create-agit", 132)),
            self.agit[1].then_some(("npc:delete-agit", 135)),
            self.disjoint.then_some(("npc:disjoint", 204)),
            self.convert.then_some(("npc:convert", 119)),
            self.product.map(|_| ("npc:production", 207)),
            power.then_some(("npc:power", 0)),
            war.then_some(("npc:power-war", 0)),
            self.move_town.map(|_| ("npc:travel", 112)),
            self.manage[0].then_some(("npc:repair-machine", 138)),
            self.manage[1].then_some(("npc:upgrade-machine", 141)),
            // A70D8A..A70DBB 的 +158h 按钮从 145 开始，前一帧是礼物横幅。
            self.giveup.map(|_| ("npc:giveup", 145)),
            // 项目扩展只在风振的原有命令末尾追加一项，保留原菜单顺序。
            (self.index == super::training::MASTER).then_some(("npc:training", 128)),
        ]
        .into_iter()
        .flatten()
    }

    /// A6FFF8、A7003A 的四态按钮，标题与玩家菜单共用 103。
    fn draw(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        let path = "interface/popup.img";
        let rows = self.rows();
        let [x, y, _, height] = layout::command_rect(self.point, rows.clone().count());
        scene.begin_modal();
        layout::image(scene, assets, "npc:menu", path, 103, [x, y])?;
        if let Some((path, index)) = &self.face {
            layout::image(scene, assets, "npc:face", path, *index, [x + 2, y + 2])?;
        }
        layout::text(
            scene,
            assets,
            font,
            "npc:title",
            &self.title,
            [x + 20, y + 6, i32::from(u16::MAX), 13],
            [255; 4],
        )?;
        for (i, (name, start)) in rows.enumerate() {
            if name == "npc:training" {
                // 沿用学习技能行的图标、透明背景、悬停及按下帧。标题由原字体绘制。
                let button = Button { path: path.into(), frames: [start, start+1, start+2, start] };
                let id = scene.add_control(Control::new(name, [x,y+21*(i as i32+1)],
                    Parameters::TextButton { button, string_id: 0 })?, assets)?;
                scene.states[id.index()].command_caption = true;
                scene.set_text(id,super::training::TITLE,font)?;
                scene.set_button_audio(id, "COMMAND_SELECT", None)?;
                continue;
            }
            let button=if matches!(name,"npc:power"|"npc:power-war") {
                super::power::menu_button(assets, name=="npc:power-war",self.power_state)?
            }else{
                Button {
                        path: if matches!(name,"npc:create-agit"|"npc:delete-agit") || (name=="npc:learn"&&self.guild.is_some()) || matches!(name, "npc:repair-machine" | "npc:upgrade-machine" | "npc:giveup" | "npc:amplify" | "npc:travel" | "npc:convert") {
                            "interface/popup02.img"
                        } else {
                            path
                        }
                        .into(),
                        frames: [start, start + 1, start + 2, start],
                }
            };
            let id=scene.add_control(Control::new(name,[x,y+21*(i as i32+1)],Parameters::Button(button))?,assets)?;
            scene.set_button_audio(id, "COMMAND_SELECT", None)?;
        }
        scene.register_window(
            scene.id(scene.modal_start)?,
            self.index.into(),
            [x, y, 100, height],
            [0; 4],
            true,
        )
    }

    /// A12A70 先检查职业、等级、完成记录与虚弱条件。当前版本的 191 条对白职业字段全为 -1。
    fn eligible_dialog(row:&dnf_pvf::npc::Dialog,level:i32,ui:&GameUi)->bool {
        let [_,low,high,job,weak,any]=row.conditions;
        // A11CD0 无条件直接通过，多项完成记录任一命中即可。8FAED3 循环读取的第一项也是编号。
        let completed=row.quests.is_empty() || row.quests.iter().any(|&id|u16::try_from(id).is_ok_and(|id|ui.completed_quests.contains(&id)));
        let level_ok=(low..=high).contains(&level);
        let stamina=weak==0 || super::stamina::current(&ui.data).is_some();
        if any!=0 {
            job == -1 || level_ok || completed || stamina
        }else{
            job == -1 && level_ok && completed && stamina
        }
    }

    /// A17119 从通过筛选的台词中按 92B830(0) 的余数选取，保留后续说话者及换行。
    fn load(
        assets: &Assets,
        index: u32,
        point: [i32; 2],
        level: i32,
        scene: &mut Scene,
        ui: &GameUi,
    ) -> Result<Option<Self>> {
        let npc = Npc::load(&assets.pvf, index)?;
        let common = dnf_pvf::npc::favor::FavorSettings::load(&assets.pvf)?;
        let gift = (level >= i32::from(common.begin) && common.ids.contains(&(index as u16)))
            .then_some(index as u16);
        let mut dialog = None;
        if !npc.dialogs.is_empty() {
            let images =
                DialogWindowImageIndex::parse(&assets.pvf.read("etc/dialogwindowimageindex.etc")?)?;
            let mut lines = Vec::new();
            for row in &npc.dialogs {
                if !Self::eligible_dialog(row,level,ui) {continue;}
                if let Some(raw) = assets.optional_script_text(&row.text)?
                    && let Ok((path, frame, _)) = images.npc_line(&raw)
                {
                    lines.push((path.to_owned(), frame, raw));
                }
            }
            if !lines.is_empty() {
                let index=assets.particle_random.clone().next_value() as usize % lines.len();
                dialog = Some(lines.swap_remove(index));
            }
        }
        if dialog.is_none()
            && gift.is_some()
            && let Some(line) = &npc.first_favor
            && let Some(raw) = assets.optional_script_text(line)?
            && let Ok((path, frame, _)) =
                DialogWindowImageIndex::parse(&assets.pvf.read("etc/dialogwindowimageindex.etc")?)?
                    .npc_line(&raw)
        {
            dialog = Some((path.into(), frame, raw));
        }
        let shop = npc.role("[item shop]").or_else(|| {
            npc.role("[itemshop]").filter(|&id| {
                u32::try_from(id)
                    .ok()
                    .and_then(|key| ItemShop::load(&assets.pvf, key).ok())
                    .is_some_and(|s| s.npc as u32 == index)
            })
        });
        let skills = npc
            .skills
            .iter()
            .filter(|(job, _)| {
                job == "[common]"
                    || dnf_pvf::equipment::JOBS
                        .get(usize::from(scene.npc_job))
                        .is_some_and(|tag| job.eq_ignore_ascii_case(tag))
            })
            .flat_map(|(_, ids)| ids.iter())
            .filter_map(|v| u8::try_from(*v).ok())
            .filter(|v| *v < 200 || (200..=211).contains(v))
            .collect::<Vec<_>>();
        let product = npc.role("[product item]");
        let convert = npc.role("[convert avatar]").is_some();
        let disjoint = npc.role("[disjoint item]").is_some();
        let recover = npc.role("[recover stamina]").is_some();
        let upgrade = npc.role("[upgrade item]").is_some();
        let amplify = npc.role("[amplify item]").is_some();
        let move_town = npc.role("[move town]").map(u8::try_from).transpose()?;
        let machine = npc
            .role("[coin vending machine]")
            .and_then(|v| u32::try_from(v).ok())
            .and_then(|v| v.checked_add(1));
        let sera=npc.role("[sera shop]").is_some();
        if !sera && machine.is_none()
            && !ui.has_visit(index) && !ui.has_npc_quests(index)
            && shop.is_none()
            && skills.is_empty()
            && product.is_none()
            && !convert
            && !recover
            && dialog.is_none()
            && !upgrade
            && !amplify
            && move_town.is_none()
            && npc.role("[job change]").is_none()
            && npc.role("[guild]").is_none()
        {
            return Ok(None);
        }
        let title = assets.script_text(npc.name.as_ref().context("missing NPC name")?)?;
        let manage=[npc.role("[disjoint repair]").is_some(),npc.role("[disjoint upgrade]").is_some()];
        let giveup=npc.role("[job change]");
        let guild=npc.role("[guild]").map(|_|false);
        let agit=[npc.role("[create guild agit]").is_some(),npc.role("[delete guild agit]").is_some()];
        let power=npc.role("[power war]");
        let [hello, farewell] = npc.popup_wav;
        if !hello.is_empty() {
            scene.audio.play(&hello);
        }
        Ok(Some(Self {
            quests:false,
            guild,manage,giveup,
            sera,agit,power, power_state:0,power_manager:false,
            index,
            point,
            title,
            skills,
            product,
            convert,
            disjoint,
            recover,
            upgrade,
            amplify,
            move_town,
            face: npc.faces[2].clone(),
            shop,
            dialog,
            machine,
            gift,
            farewell,
        }))
    }
}

impl GameUi {
    /// 只接受来自当前风振菜单的命令，已失效的控件和其他 NPC 不可代发。
    pub(crate) fn training_selected(&self, events: &[UiEvent]) -> bool {
        self.selected_npc() == Some(super::training::MASTER)
            && events.iter().any(|event| {
                event.name == "npc:training" && matches!(event.kind, EventKind::Clicked)
                    && event.window_generation == Some(super::training::MASTER.into())
            })
    }

    /// 554E5D 读取当前弹出菜单的场地对象，关闭后不再接受迟到的对白。
    pub(crate) fn selected_npc(&self) -> Option<u32> {
        self.npc.menu.as_ref().map(|m|m.index)
    }

    /// 在菜单、对话和店内消费移动与战斗输入，松键仍交还原持有者。
    pub(crate) fn npc_active(&self) -> bool {
        self.navigation.map.is_some() || self.blocks_movement()
    }
    /// 城镇图只截获鼠标和窗口热键，继续按其他窗口的实际状态判定角色能否移动。
    pub(crate) fn blocks_movement(&self) -> bool {
        self.npc_dialog.is_some() || self.other_movement_blocked()
    }
    /// 只有开场教学的操作提示让出角色按键，普通对话和其他窗口继续拦截。
    pub(crate) fn dungeon_input_blocked(&self, tutorial: bool) -> bool {
        self.navigation.map.is_some()
            || self.other_movement_blocked()
            || (self.npc_dialog.is_some() && !(tutorial && self.tutorial_practice()))
    }
    /// 城镇和副本共用对话以外的窗口输入限制。
    fn other_movement_blocked(&self) -> bool {
        self.convert.active
            || self.mail_open()
            || self.vending.is_some()
            || self.gift_active()
            || self.npc_modal_without_map()
            || self.disjoint.visiting()
            || self.expert_open()
            || self.learning_open()
            || self.shop_open()
            || self.upgrade_active()
    }
    /// 副职业、数量和公会编辑框需要处理原生文本与输入法事件。
    pub(crate) fn editing_npc(&self) -> bool {
        self.repeating()
            || GetStateCashShop(self)
            || self.npc.service.is_some()
            || self.guild_window.open
            || self.disjoint.modal()
            || self.npc.amount.is_some()
    }
    /// NPC 菜单和装备修理弹窗阻断下层窗口操作。
    pub(crate) fn npc_modal(&self) -> bool {
        self.navigation.map.is_some() || self.npc_modal_without_map()
    }
    /// 角色输入与界面命中共同检查的业务弹窗。
    fn npc_modal_without_map(&self) -> bool {
        self.repeating()
            || self.quest.confirm_giveup.is_some()
            || self.convert_modal()
            || IsPopupWindowOpened(&self.manager, 55)
            || IsPopupWindowOpened(&self.manager, 58)
            || IsPopupWindowOpened(&self.manager, 179)
            || self.mail_modal()
            || IsPopupWindowOpened(&self.manager, 100)
            || self.gift.pending.is_some()
            || self.disjoint.modal()
            || GetStateCashShop(self)
            || self.npc.service.is_some()
            || self.guild_window.open
            || self.quest.owner.is_some()
            || self.npc.menu.is_some()
            || self.npc.travel.is_some()
            || self.learning.pending.is_some()
            || self.npc.recipe.is_some()
            || self.npc.trade.is_some()
            || self.npc.repair.is_some()
            || self.upgrade_confirming()
    }
    /// 常驻物品店和右侧物品栏同步显示。
    pub(crate) fn shop_open(&self) -> bool {
        self.manager.find(SHOP).is_some()
    }
    /// 确认框单独关闭，不回收当前物品店。
    pub(super) fn close_repair(&mut self) -> Result<()> {
        self.npc.material_scroll=0;
        self.manager.close_popup_type(49)?;
        self.npc.amount=None;
        self.npc.making=None;
        self.npc.recipe = None;
        self.manager.close_popup_type(188)?;
        self.manager.close_popup_type(34)?;
        self.manager.close_popup_type(35)?;
        self.npc.trade = None;
        self.npc.repair = None;
        self.manager.close_popup_type(37)?;
        self.manager.proc();
        Ok(())
    }
    /// 97AB63 在离开店铺时取消未提交的修理，切图不保留场地指针。
    pub(crate) fn close_npc(&mut self) -> Result<()> {
        self.disjoint.cancel();
        self.navigation.map=None;
        self.npc.cash=None;
        self.close_service()?;
        self.guild_window.open=false;
        if self.quest.owner.is_some() && self.npc_dialog.is_some() {
            self.advance_dialog(true)?;
        }
        self.close_quests();
        self.close_expert()?;
        self.close_convert(true)?;
        self.close_mail()?;
        self.close_vending()?;
        self.cancel_gift()?;
        self.close_learning()?;
        self.close_upgrade()?;
        self.npc.menu = None;
        self.close_travel()?;
        self.close_repair()?;
        self.npc.shop = None;
        if matches!(self.inventory.stack_number.as_ref().map(|n| &n.action), Some(StackAction::Sell { .. })) {
            self.cancel_stack_number();
        }
        if let Some(h) = self.manager.find(SHOP) {
            self.manager.close(h)?;
            if let Some(h) = self.manager.find(self.inventory_kind()) {
                self.manager.close(h)?;
            }
            self.manager.proc();
        }
        Ok(())
    }
    /// 只回收乘船创建的 142 号窗，不能关闭附魔使用的同类窗口。
    fn close_travel(&mut self) -> Result<()> {
        if self.npc.travel.take().is_some() {
            self.manager.close_popup_type(142)?;
            self.manager.proc();
        }
        Ok(())
    }
    /// 只消费当前代际的确认。B1E680 的回调在确认后才构造命令 38。
    pub(crate) fn travel_events(
        &mut self,
        events: &[UiEvent],
        actor: u16,
    ) -> Result<(bool, Option<dnf_protocol::town::AreaState>)> {
        let Some(town) = self.npc.travel else {
            return Ok((false, None));
        };
        for e in events {
            if matches!(e.kind, EventKind::Clicked)
                && self
                    .manager
                    .find(WindowKind::Popup(142))
                    .is_some_and(|h| Some(h.generation) == e.window_generation)
                && matches!(&*e.name, "travel:close" | "travel:accept" | "travel:cancel")
            {
                self.close_travel()?;
                if e.name == "travel:accept"
                    && self
                        .completed_quests
                        .contains(&dnf_game::town::travel::REQUIRED_QUEST)
                {
                    return Ok((true, dnf_game::town::travel::arrival(actor, town)));
                }
                break;
            }
        }
        Ok((true, None))
    }
    /// 对话、确认与商店逐层退出，不让同一次 Escape 调出系统菜单。
    pub(super) fn npc_key(&mut self, key: &str) -> Result<bool> {
        if key=="Escape" && self.disjoint.escape(){return Ok(true)}
        if GetStateCashShop(self){
            if key=="Escape"{self.escape_cash();}
            return Ok(true)
        }
        if self.npc.service.is_some(){
            if key=="Escape"{self.close_service()?;}
            return Ok(true)
        }
        if self.guild_window.open{if key=="Escape"{self.escape_guild()}return Ok(true)}
        if self.quest.owner.is_some(){if key=="Escape"{self.escape_quest()}return Ok(true)}
        if self.convert.active {
            if key == "Escape" {
                self.close_convert(!self.convert_modal())?;
            }
            return Ok(true);
        }
        if self.vending_key(key)? {
            return Ok(true);
        }
        if self.gift_key(key)? {
            return Ok(true);
        }
        if self.npc.travel.is_some() {
            if key == "Escape" {
                self.close_travel()?;
            }
            return Ok(true);
        }
        // 952EAA 的动作 48 统一关闭常驻窗，学习窗不单独拦截 Escape。
        if (self.learning.pending.is_some() && key != "Escape") || self.upgrade_key(key)? {
            return Ok(true);
        }
        if self.npc.amount.is_some() && key=="Escape"{
            self.npc.amount=None;
            return Ok(true)
        }
        if self.npc.recipe.is_some() || self.npc.trade.is_some() || self.npc.repair.is_some() {
            if key == "Escape" {
                self.close_repair()?;
            }
            return Ok(true);
        }
        if self.npc.menu.is_some() {
            if key == "Escape" {
                self.npc.menu = None;
            }
            return Ok(true);
        }
        if self.shop_open()
            && (key == "Escape"
                || super::options::index(key).and_then(|k| self.options.current.keys.action(k))
                    == Some(11))
        {
            if self.shop_cursor() != CursorAction::Normal && key == "Escape" {
                self.clear_shop_action();
            } else {
                self.close_npc()?;
            }
            return Ok(true);
        }
        Ok(false)
    }
    /// A6F00E 菜单外按下即回收，消费本次按下防止穿透。
    pub(crate) fn npc_pointer(&mut self, scene: &mut Scene) -> bool {
        if scene.dismiss_popup && self.guild_window.dismiss_menu() {
            scene.dismiss_popup=false;
            return true;
        }
        if scene.dismiss_popup
            && let Some(menu) = self.npc.menu.take()
        {
            scene.dismiss_popup = false;
            if !menu.farewell.is_empty() {
                scene.audio.play(&menu.farewell);
            }
            return true;
        }
        false
    }
    /// A71043 查询角色表；选择对话后复用 107 号窗口，物品店经 SHP 找到实际店主与类型。
    fn select_npc(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        menu: Menu,
        choice: &str,
    ) -> Result<()> {
        use dnf_protocol::production::*;
        if choice=="npc:repair-machine"{self.open_manage(assets,REPAIR_DISJOINT_MACHINE)?;}
        else if choice=="npc:upgrade-machine"{self.open_manage(assets,UPGRADE_DISJOINT_MACHINE)?;}
        else if choice=="npc:giveup"{self.open_manage(assets,GIVEUP_EXPERT_JOB)?;}
        else if choice=="npc:guild"{
            self.open_guild()?;
            self.guild_upgrade_prompt(assets)?;
        }else if choice=="npc:quest"{self.close_npc()?;self.quest.owner=Some(menu.index);}
        else if choice == "npc:convert" {
            self.open_convert()?;
        } else if choice == "npc:learn" {
            self.open_learning(assets, scene.npc_job, menu.skills,
                menu.index == dnf_game::skill::learning::STEAL_TEACHER)?;
        } else if matches!(choice, "npc:upgrade" | "npc:amplify") {
            self.open_upgrade(choice == "npc:amplify")?;
        } else if choice == "npc:stamina" {
            self.open_recovery(assets)?;
        } else if choice == "npc:disjoint" {
            self.open_disjoint(assets, menu.index)?;
        } else if matches!(choice, "npc:shop" | "npc:production")
            && let Some(id) = if choice == "npc:production" {
                menu.product
            } else {
                menu.shop
            }
        {
            let script = ItemShop::load(&assets.pvf, id.try_into()?)?;
            self.close_storage()?;
            self.close_emblem()?;
            self.close_npc()?;
            self.manager.open(SHOP, [78, 153])?;
            self.manager.open(WindowKind::Resident(0), [334, 40])?;
            self.npc.shop = Some(CNRDItemShopWindow {
                id: id.try_into()?,
                production: choice == "npc:production",
                owner: menu.index,
                mode: match choice {
                    "npc:production" => CursorAction::Produce,
                    _ => CursorAction::Normal,
                },
                title: menu.title,
                script,
                scroll: 0,
            });
        } else if let Some((_, _, raw)) = menu.dialog
            && self.open_dialog_lines(assets,&raw,menu.index,scene.elapsed_ms,None)? {
            self.gift.dialog = menu.gift;
        }
        Ok(())
    }
    /// 9521C0 依据可修数量、耐久上限与余额决定提示或开启确认框。
    fn quote_repair(
        &mut self,
        assets: &Assets,
        active: &ActiveCharacter,
        target: RepairTarget,
        point: [i32; 2],
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let gold = self.data.inventory.currency(0).context("missing gold")?;
        let message = match active
            .equipment_rules
            .repair_quote(&active.catalog, &self.data, target)
        {
            Err(_) => assets.strings.getStr(403)?.to_owned(),
            Ok(q) if q.changes.is_empty() => assets
                .strings
                .getStr(if target == RepairTarget::ALL {
                    406
                } else {
                    405
                })?
                .to_owned(),
            Ok(q) if q.cost > gold => {
                assets
                    .strings
                    .getStr(407)?
                    .replacen("%d", &(q.cost - gold).to_string(), 1)
            }
            Ok(quote) => {
                self.manager.open(REPAIR, point)?;
                self.npc.repair = Some(quote);
                return Ok(());
            }
        };
        *modal = Some(Modal::Notice { message });
        Ok(())
    }
    /// 97ADF3 进入单件修理，97AE2C 进入全修。确认前重新核对装备，拒绝过期的报价。
    pub(crate) fn npc_events(
        &mut self,
        assets: &mut Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        active: &ActiveCharacter,
        modal: &mut Option<Modal>,
    ) -> Result<(bool, Option<RepairQuote>)> {
        let point = scene.pointer.unwrap_or_default();
        for e in events {
            let click = matches!(e.kind, EventKind::Clicked);
            if let Some(q) = &self.npc.repair {
                if click
                    && self
                        .manager
                        .find(REPAIR)
                        .is_some_and(|h| Some(h.generation) == e.window_generation)
                {
                    if e.name == "repair:accept" {
                        let target = q.target;
                        let valid = active
                            .equipment_rules
                            .repair_quote(&active.catalog, &self.data, target)
                            .as_ref()
                            == Ok(q);
                        let request = self.npc.repair.take();
                        self.close_repair()?;
                        if valid {
                            return Ok((true, request));
                        }
                        self.quote_repair(assets, active, target, point, modal)?;
                    } else if matches!(e.name.as_str(), "repair:cancel" | "repair:close") {
                        self.close_repair()?;
                    }
                }
                continue;
            }
            if self.npc.menu.is_some() {
                if click
                    && matches!(
                        e.name.as_str(),
                        "npc:create-agit" | "npc:delete-agit" | "npc:power" | "npc:power-war" | "npc:repair-machine" | "npc:upgrade-machine" | "npc:giveup" | "npc:learn" | "npc:quest" | "npc:guild"
                            | "npc:stamina"
                            | "npc:production"
                            | "npc:disjoint"
                            | "npc:convert"
                            | "npc:shop" | "npc:cash"
                            | "npc:talk"
                            | "npc:upgrade"
                            | "npc:amplify"
                            | "npc:travel"
                    )
                    && let Some(menu) = self.npc.menu.take()
                {
                    if e.name=="npc:cash" && menu.sera {
                        self.open_cash_shop(assets,scene.npc_job)?;
                    } else if matches!(e.name.as_str(),"npc:create-agit"|"npc:delete-agit"|"npc:power"|"npc:power-war"){
                        self.open_service(assets,modal,&e.name,point)?;
                    } else if e.name == "npc:travel" {
                        // A6E6C9 检查任务 4414，未完成时显示 19055。
                        if !self
                            .completed_quests
                            .contains(&dnf_game::town::travel::REQUIRED_QUEST)
                        {
                            *modal = Some(Modal::Notice {
                                message: assets.strings.getStr(19055)?.to_owned(),
                            });
                        } else if let Some(town) = menu.move_town {
                            self.close_enchant()?;
                            OpenPopupWindow(&mut self.manager, 142, point)?;
                            self.npc.travel = Some(town);
                        }
                    } else {
                        self.select_npc(assets, scene, menu, &e.name)?;
                    }
                    return Ok((true, None));
                }
                continue;
            }
            if click
                && !self.shop_open()
                && !self.gift_active()
                && !self.upgrade_active()
                && let Some(target) = scene
                    .town_npcs
                    .iter()
                    .find(|n| n.control == e.control)
                    .copied()
                && let Some(index) = target.index
            {
                let level = i32::from(active.player.runtime.level);
                let quests=self.has_quests(assets,index)?;
                if let Some(mut menu) = Menu::load(assets, index, point, level, scene, self)? {
                    let job=self.data.current.as_ref().map_or(0,|c|i32::from(c.expert_job));
                    if job!=3{menu.manage=[false;2];}
                    if job==0||menu.giveup!=Some(job){menu.giveup=None;}
                    if menu.guild.is_some(){menu.guild=Some(self.data.guild.is_some())}
                    if let Some(g)=&self.data.guild {
                        menu.agit[0]&=g.master&&!g.agit;
                        menu.agit[1]&=g.master&&g.agit;
                        menu.power_manager=g.master||self.data.guild_grade==Some(2);
                        menu.power_state=g.power;
                    } else {menu.agit=[false;2];}
                    menu.quests=quests;
                    // A710CB..A710E4 阿尔伯特的技能指令依赖任务 355。
                    if index == dnf_game::skill::learning::STEAL_TEACHER
                        && !self.completed_quests.contains(&dnf_game::skill::learning::STEAL_QUEST) {
                        menu.skills.clear();
                    }
                    // 4A3CC1 → A79470。教学在普通菜单前分派，使用同一学习窗、物品店和 107。
                    if let Some(module) = self.npc_tutorial(index) {
                        match module {
                            dnf_protocol::town::LEARN_SKILL_TUTORIAL => self.select_npc(assets, scene, menu, "npc:learn")?,
                            51 => self.select_npc(assets, scene, menu, "npc:shop")?,
                            _ => unreachable!(),
                        }
                        self.open_tutorial(assets, i32::from(module), scene.elapsed_ms)?;
                    } else if let Some(machine) = menu.machine {
                        self.open_vending(assets, machine)?;
                    } else {
                        if target.overhead(point[1]) && !self.quest.in_dungeon
                            && let Some(mark) = self.npc_mark(target)
                        {
                            use super::quest::overhead::Mark;
                            if let Some(id) = mark.direct() {
                                self.open_npc_quest_detail(assets, index, id, scene.elapsed_ms)?;
                                return Ok((true, None));
                            }
                            if matches!(mark, Mark::Change | Mark::List) && quests {
                                self.select_npc(assets, scene, menu, "npc:quest")?;
                                // 4A4448..4A4453 在转职列表打开后尝试教学 64，沿用已读检查。
                                if mark == Mark::Change {
                                    self.open_tutorial(assets, i32::from(dnf_protocol::town::JOB_CHANGE_TUTORIAL), scene.elapsed_ms)?;
                                }
                                return Ok((true, None));
                            }
                            if mark == Mark::Teacher && !menu.skills.is_empty() {
                                self.select_npc(assets, scene, menu, "npc:learn")?;
                                return Ok((true, None));
                            }
                        }
                        self.visit_quest_npc(index);
                        // A7429D..A743B9 仅在非空菜单弹出时播放，独立于 NPC 的 [popup wav]。
                        if menu.rows().next().is_some() {
                            self.npc.menu = Some(menu);
                            scene.audio.play("COMMAND_SHOW");
                        }
                    }
                }
                return Ok((true, None));
            }
            if !self.shop_open() {
                continue;
            }
            let Some(shop) = self.npc.shop.as_mut() else {
                continue;
            };
            if shop.mode == CursorAction::Repair
                && let EventKind::ItemPicked(item) = e.kind
            {
                shop.mode = CursorAction::Normal;
                self.quote_repair(
                    assets,
                    active,
                    RepairTarget {
                        space: item.space,
                        slot: item.slot,
                    },
                    point,
                    modal,
                )?;
                return Ok((true, None));
            }
            if !self
                .manager
                .find(SHOP)
                .is_some_and(|h| Some(h.generation) == e.window_generation)
            {
                continue;
            }
            match (&*e.name, &e.kind) {
                ("shop:scroll", EventKind::ValueChanged(value)) => {
                    shop.scroll = (*value).try_into()?
                }
                ("game-window:shop:close", EventKind::Clicked) => self.close_npc()?,
                ("shop:repair", EventKind::Clicked) if shop.script.kind == "[weapon shop]" => {
                    shop.mode = CursorAction::Repair;
                }
                ("shop:all", EventKind::Clicked) if shop.script.kind == "[weapon shop]" => {
                    shop.mode = CursorAction::Normal;
                    self.quote_repair(assets, active, RepairTarget::ALL, point, modal)?;
                }
                _ => continue,
            }
            return Ok((true, None));
        }
        Ok((self.npc_modal(), None))
    }
    /// 在 HUD 与常驻窗口之后绘制拾取菜单。
    pub(super) fn npc_menu(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if self.npc_dialog.is_none() {
            self.draw_quests(scene, assets, font)?;
        }
        self.draw_guild(scene,assets,font)?;
        self.draw_store(scene,assets,font)?;
        if let Some(menu) = &self.npc.menu {
            menu.draw(scene, assets, font)?;
        }
        Ok(())
    }
    /// 召唤的店主到期后，回收依附在该场地实例上的窗口。
    pub(crate) fn check_shop_owner(&mut self, scene: &Scene) -> Result<()> {
        let owner = self
            .npc
            .shop
            .as_ref()
            .map(|s| s.owner)
            .or_else(|| self.npc.menu.as_ref().map(|s| s.index));
        if let Some(id) = owner
            && !scene.town_npcs.iter().any(|n| n.index == Some(id))
        {
            self.close_npc()?;
        }
        Ok(())
    }

    /// 97AB63、953DED 结束商店操作，保留店铺和窗口的滚动位置。
    pub(super) fn clear_shop_action(&mut self) {
        if let Some(shop) = &mut self.npc.shop {
            shop.mode = CursorAction::Normal;
        }
    }

    /// 商店的操作、指针和取消共用同一个类型。
    pub(super) fn shop_cursor(&self) -> CursorAction {
        self.npc.shop.as_ref().map_or(CursorAction::Normal, |shop| shop.mode)
    }

    /// 9BB28C、9BB419 取技能和材料段，展示图纸对应的实际产物。
    pub(super) fn production_message(&self, assets: &Assets) -> Result<String> {
        let (req, target) = self
            .npc
            .recipe
            .as_ref()
            .context("missing production target")?;
        let catalog = assets.equipped_catalog()?;
        let name = |id| -> Result<String> {
            let f = catalog.item_info(&assets.pvf, id)?;
            assets.script_text(
                f.field("[name]")
                    .and_then(|v| v.text.as_ref())
                    .context("missing item name")?,
            )
        };
        let text = |n| assets.strings.getStr(n);
        let fields = catalog.item_info(&assets.pvf, target.id)?;
        let recipe = if matches!(req, Production::Expert { .. } | Production::Learn { .. }) {
            CompoundRecipe::expert(&fields)?
        } else {
            CompoundRecipe::parse(&fields)?
        };
        let count=if let Production::Expert{count,..}=req{u32::from(*count)}else{1};
        let line = |id, n: u32| -> Result<String> {
            Ok(text(949)?
                .replace("%s", &name(id)?)
                .replace("%d", &(u64::from(count)*u64::from(n)).to_string()))
        };
        let mut lines = vec![text(927)?.to_owned()];
        if let Production::Expert{recipe,count}=req && *count>self.expert_max(assets,*recipe)? {
            lines.push(text(44076)?.to_owned());
        }
        if recipe.gold > 0 {
            lines.push(text(935)?.replace("%d", &(u64::from(count)*u64::from(recipe.gold)).to_string()));
        }
        for (id, n) in recipe.materials {
            lines.push(line(id, n)?);
        }
        lines.push(text(934)?.to_owned());
        for (id, n) in recipe.products {
            lines.push(line(id, n)?);
        }
        Ok(lines.join("\n"))
    }

    /// 9BB819 的两种合成来源。只在确认后发送槽位或 NPC 配方。
    pub(crate) fn production_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
    ) -> Result<(bool, Option<Production>)> {
        let handled = (true, None);
        let popup = WindowKind::Popup(if self.npc.making.is_some(){188}else{49});
        if self.upgrade_active()
            || self.storage_open()
            || self.npc.repair.is_some()
            || self.npc.trade.is_some()
            || self.npc.menu.is_some()
        {
            return Ok((false, None));
        }
        for e in events {
            if self.npc.amount.is_some(){
                if self.manager.find(popup).is_some_and(|h|Some(h.generation)==e.window_generation){
                    self.expert_amount_event(assets,e)?;
                    if self.npc.amount.is_none() && self.npc.recipe.is_some() && matches!(e.kind, EventKind::Submitted(_)|EventKind::Clicked) && e.name!="stack-number:cancel" {
                        self.begin_production(scene)?;
                        return Ok(handled);
                    }
                }
                continue
            }
            if let Some((req, item)) = &self.npc.recipe {
                if e.name=="production:scroll" && let EventKind::ValueChanged(v)=e.kind
                    && self.manager.find(popup).is_some_and(|h|Some(h.generation)==e.window_generation){
                    self.npc.material_scroll=v as usize;
                }
                if matches!(e.kind, EventKind::Clicked)
                    && self
                        .manager
                        .find(popup)
                        .is_some_and(|h| Some(h.generation) == e.window_generation)
                {
                    let valid = match req {
                        Production::Expert { recipe, .. } => {
                            self.data.expert_recipes.contains(recipe)
                        }
                        Production::Learn { .. } => {
                            self.data.inventory.item(0, item.slot) == Some(item)
                        }
                        Production::Compound { npc: true, .. } => {
                            self.npc.shop.as_ref().is_some_and(|s| s.production)
                        }
                        Production::Compound { .. } => {
                            self.data.inventory.item(0, item.slot) == Some(item)
                        }
                        // 分解机只经 38 号确认窗启动，生产窗不能提交装备。
                        Production::Disjoint { .. } => false,
                    };
                    let order = (valid && e.name == "production:accept").then_some(*req);
                    if let Some(Production::Expert{recipe,count})=order {
                        if self.npc.making.is_none() && count<=self.expert_max(assets,recipe)?{
                            self.npc.amount=Some(count.to_string());
                        }
                        return Ok(handled);
                    }
                    if matches!(
                        e.name.as_str(),
                        "production:cancel" | "production:close" | "production:accept"
                    ) {
                        self.close_repair()?;
                        return Ok((true, order));
                    }
                }
                continue;
            }
            let catalog = assets.equipped_catalog()?;
            if self.expert_open() && let Some(order)=self.expert_event(assets,e)? {
                if let Some(recipe)=order {
                    self.manager.open(popup,scene.pointer.unwrap_or_default())?;
                    self.npc.recipe=Some((Production::Expert{recipe,count:1},Item{id:recipe,..Default::default()}));
                }
                return Ok(handled);
            }
            let (req, item) = match e.kind {
                EventKind::ShopItem(slot, id)
                    if self.npc.shop.as_ref().is_some_and(|s| {
                        s.production && s.script.items.get(usize::from(slot)) == Some(&(id as i32))
                    }) =>
                {
                    (
                        Production::Compound {
                            source: id,
                            npc: true,
                            count: 1,
                        },
                        Item {
                            id,
                            slot,
                            ..Default::default()
                        },
                    )
                }
                EventKind::ItemRightClicked(a)
                    if a.space == 0
                        && self.inventory_visible()
                        && !self.shop_open()
                        && self.inventory.enchant.is_none()
                        && self.inventory.item_box.is_none()
                        && self.inventory.inlay.is_none()
                        && catalog
                            .1
                            .stackables
                            .get(&a.id)
                            .is_some_and(|m| m.kind == "[recipe]") =>
                {
                    let Some(m) = self.data.inventory.item(0, a.slot) else {
                        continue;
                    };
                    if m.id != a.id {
                        continue;
                    }
                    let job = self.data.current.as_ref().map_or(0, |v| v.expert_job);
                    let req = if catalog
                        .1
                        .expert_job(job)
                        .is_some_and(|v| v.items.contains_key(&m.id))
                    {
                        if CompoundRecipe::expert(&catalog.item_info(&assets.pvf, m.id)?).is_err() {
                            continue;
                        }
                        if self.data.expert_recipes.contains(&m.id) {
                            Production::Expert {
                                recipe: m.id,
                                count: 1,
                            }
                        } else {
                            Production::Learn {
                                recipe: m.id,
                                slot: a.slot,
                            }
                        }
                    } else {
                        Production::Compound {
                            source: a.slot.into(),
                            npc: false,
                            count: 1,
                        }
                    };
                    (req, m.clone())
                }
                _ => continue,
            };
            if matches!(req, Production::Compound { .. })
                && CompoundRecipe::parse(&catalog.item_info(&assets.pvf, item.id)?).is_err()
            {
                continue;
            }
            self.manager
                .open(popup, scene.pointer.unwrap_or_default())?;
            self.npc.recipe = Some((req, item));
            return Ok(handled);
        }
        Ok((self.npc.recipe.is_some(), None))
    }

    /// A75390、A757ED 复核物品与店铺后，以选定的件数重新计价，尚不发包。
    pub(super) fn confirm_sale_amount(
        &mut self,
        assets: &Assets,
        source: ItemAddress,
        shop: window::WindowHandle,
        resume_sell: bool,
        amount: u32,
        pointer: [i32; 2],
    ) -> Result<()> {
        if self.manager.find(SHOP) != Some(shop)
            || !self.npc.shop.as_ref().is_some_and(|s| !s.script.only_buy)
        {
            return Ok(());
        }
        let trade = Trade::Sell {
            space: source.space,
            slot: source.slot,
            count: amount.try_into()?,
        };
        if let Ok(q) = price(assets.equipped_catalog()?, &assets.pvf, &self.data.inventory, trade)
            && q.item.id == source.id
        {
            self.manager.open(trade_window(trade), pointer)?;
            self.npc.trade = Some(TradeConfirmation {
                quote: q,
                resume_sell: resume_sell.then_some(shop),
            });
        }
        Ok(())
    }

    /// 9A7E4F..9A7F7D 的购买确认。9AA0BD、9AA0E9 按物品种类选择出售模板。
    pub(super) fn trade_message(&self, assets: &Assets) -> Result<String> {
        let q = &self.npc.trade.as_ref().context("no trade")?.quote;
        let name = |id| -> Result<String> {
            let f = assets.equipped_catalog()?.item_info(&assets.pvf, id)?;
            assets.script_text(
                f.field("[name]")
                    .and_then(|v| v.text.as_ref())
                    .context("missing item name")?,
            )
        };
        let text = |n| assets.strings.getStr(n);
        let target = name(q.item.id)?;
        Ok(match q.trade {
            Trade::Sell { count, .. } if assets.equipped_catalog()?.1.stackables.contains_key(&q.item.id) => {
                text(1111)?
                    .replacen("%d", &count.to_string(), 1)
                    .replacen("%d", &q.gold.to_string(), 1)
                    .replace("%s", &target)
            }
            Trade::Sell { .. } => text(1110)?
                .replace("%s", &target)
                .replace("%d", &q.gold.to_string()),
            Trade::Buy { count, .. } => {
                let mut cost = vec![];
                if q.gold > 0 {
                    cost.push(text(180)?.replace("%d", &q.gold.to_string()));
                }
                if q.points > 0 {
                    cost.push(text(181)?.replace("%d", &q.points.to_string()));
                }
                if let Some((id, n)) = q.material {
                    cost.push(
                        text(949)?
                            .replace("%s", &name(id)?)
                            .replace("%d", &n.to_string()),
                    );
                }
                format!(
                    "{}{}{}{}",
                    text(949)?
                        .replace("%s", &target)
                        .replace("%d", &count.to_string()),
                    text(950)?,
                    cost.join("\n"),
                    text(951)?
                )
            }
        })
    }

    /// 物品店和背包的格子分别送入购买和出售。确认时重读 SHP 与原槽位。
    pub(crate) fn trade_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<(bool, Option<Trade>)> {
        let handled = (true, None);
        let catalog = assets.equipped_catalog()?;
        for e in events {
            let clicked = matches!(e.kind, EventKind::Clicked);
            if let Some(pending) = &self.npc.trade {
                let q = &pending.quote;
                if clicked
                    && self
                        .manager
                        .find(trade_window(q.trade))
                        .is_some_and(|h| Some(h.generation) == e.window_generation)
                {
                    if e.name == "trade:accept" {
                        let trade = q.trade;
                        let resume_sell = pending.resume_sell;
                        let valid = price(catalog, &assets.pvf, &self.data.inventory, trade)
                            .ok()
                            .as_ref()
                            == Some(q);
                        self.close_repair()?;
                        // 9AA3AD..9AA3C3 提交后即恢复类型 5，取消和拖入商店均不恢复。
                        if valid && let Some(handle) = resume_sell
                            && self.manager.find(SHOP) == Some(handle)
                            && let Some(shop) = &mut self.npc.shop
                        {
                            shop.mode = CursorAction::Sell;
                        }
                        return Ok((true, valid.then_some(trade)));
                    }
                    if matches!(e.name.as_str(), "trade:cancel" | "trade:close") {
                        self.close_repair()?;
                    }
                }
                continue;
            }
            let Some(shop) = &mut self.npc.shop else {
                break;
            };
            if clicked
                && self
                    .manager
                    .find(SHOP)
                    .is_some_and(|h| Some(h.generation) == e.window_generation)
            {
                match e.name.as_str() {
                    "shop:buy" if shop.production => shop.mode = CursorAction::Produce,
                    "shop:buy" => shop.mode = CursorAction::Buy,
                    "shop:sell" if !shop.script.only_buy => shop.mode = CursorAction::Sell,
                    _ => continue,
                }
                return Ok(handled);
            }
            let trade = match (shop.mode, &e.kind) {
                (CursorAction::Normal | CursorAction::Buy, EventKind::ShopItem(slot, id))
                    if shop.script.items.get(usize::from(*slot)) == Some(&(*id as i32)) =>
                {
                    Trade::Buy {
                        shop: shop.id,
                        id: *id,
                        count: 1,
                    }
                }
                (CursorAction::Sell, EventKind::ItemPicked(a))
                | (CursorAction::Normal, EventKind::ShopDrop(a)) if !shop.script.only_buy => {
                    if !self.data.inventory.item(a.space, a.slot).is_some_and(|i| i.id == a.id) {
                        return Ok(handled);
                    }
                    Trade::Sell { space: a.space, slot: a.slot, count: 1 }
                }
                _ => continue,
            };
            let resume_sell = shop.mode == CursorAction::Sell;
            match price(catalog, &assets.pvf, &self.data.inventory, trade) {
                Ok(q) => {
                    shop.mode = CursorAction::Normal;
                    let Some(handle) = self.manager.find(SHOP) else {
                        return Ok(handled);
                    };
                    let pointer = scene.pointer.unwrap_or_default();
                    // 9520A4..952160 仅堆叠数大于一时打开模式 3，A74F07 默认全选。
                    if let Trade::Sell { space, slot, .. } = trade
                        && catalog.1.stackables.contains_key(&q.item.id)
                        && q.item.additional > 1
                    {
                        let source = ItemAddress { space, slot, id: q.item.id };
                        let maximum = q.item.additional.min(u32::from(u16::MAX));
                        self.inventory.stack_number = Some(CNRDStackNumberSet {
                            action: StackAction::Sell { source, shop: handle, resume_sell },
                            pointer,
                            maximum,
                            text: maximum.to_string(),
                        });
                    } else {
                        self.manager.open(trade_window(trade), pointer)?;
                        self.npc.trade = Some(TradeConfirmation {
                            quote: q,
                            resume_sell: resume_sell.then_some(handle),
                        });
                    }
                }
                Err(_) => {
                    // 952052..95206A 拒绝不可出售的物品时未进入确认流程，保留原出售模式。
                    if !resume_sell {
                        shop.mode = CursorAction::Normal;
                    }
                    *modal = Some(Modal::Notice {
                        message: assets
                            .strings
                            .getStr(if matches!(trade, Trade::Sell { .. }) {
                                402
                            } else {
                                1657
                            })?
                            .to_owned(),
                    })
                }
            }
            return Ok(handled);
        }
        Ok((self.npc.trade.is_some(), None))
    }

    /// 97BA0A 设 19×20 单元，97B01C 和 97AA51 以原列表下标在七列内绘制。
    pub(super) fn shop_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        let shop = self.npc.shop.as_ref().context("missing item shop")?;
        let [x, y] = window.position;
        let focused = self.manager.focused(window.handle);
        let frame = window::frame(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: "game-window:shop",
                cells: [19, 20],
                accessory: 0,
                title: &shop.title,
            },
            focused,
        )?;
        let list = &shop.script.items;
        let max = list.len().div_ceil(7).saturating_sub(7);
        let start = shop.scroll.min(max);
        for i in 0..49 {
            let slot = start * 7 + i;
            let pos = [x + 3 + 30 * (i % 7) as i32, y + 19 + 30 * (i / 7) as i32];
            layout::image(
                scene,
                assets,
                &format!("shop:slot:{slot}"),
                layout::COMMON,
                57,
                [pos[0] - 1, pos[1] - 1],
            )?;
            let Some(id) = list.get(slot).and_then(|&id| u32::try_from(id).ok()) else {
                continue;
            };
            if assets.equipped_catalog()?.icon(id).is_err() {
                continue;
            }
            item_icon(scene, assets, &format!("shop:item:{slot}"), id, pos)?;
            let item = Item {
                id,
                slot: slot.try_into()?,
                durability: assets
                    .equipped_catalog()?
                    .0
                    .get(&id)
                    .and_then(|e| e.max_durability)
                    .unwrap_or_default()
                    .try_into()?,
                ..Default::default()
            };
            scene.item_slot(frame.first, pos, super::item_info::SHOP_ITEM, 0, item.slot, Some(&item));
        }
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "shop:scroll",
                [x + 3, y + 19, 225, 210],
                max.try_into()?,
                start,
            )?;
        }
        if shop.production {
            layout::numbered_button(
                scene,
                assets,
                font,
                "shop:buy",
                21270,
                [x + 57, y + 20 * 13 - 23],
                12,
            )?;
            return frame.finish(scene, window.handle.generation, focused);
        }
        let weapon = shop.script.kind == "[weapon shop]";
        for (i, key) in ["sell", "buy", "repair", "all"]
            .iter()
            .take(if weapon { 4 } else { 2 })
            .enumerate()
        {
            let id = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("shop:{key}"),
                21070 + i as i32,
                [x + 57 * (i as i32 + i32::from(!weapon)), y + 20 * 13 - 23],
                12,
            )?;
            SetEnableControl(scene, id, !(i == 0 && shop.script.only_buy))?;
        }
        frame.finish(scene, window.handle.generation, focused)
    }
}

/// 逐个登记项使用实际客户端的动画解码、菜单和商品图标消费者，避开桌面与账号。
#[test]
fn registered_npc_windows() -> Result<()> {
    use dnf_pvf::{
        appearance::numbered_paths,
        ui::{Control, Document},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.mount("item-summon-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut count = 0;
    let mut menus = Vec::new();
    let mut giveup_menus = Vec::new();
    let favor = dnf_pvf::npc::favor::FavorSettings::load(&assets.pvf)?;
    let mut gifts = 0;
    let mut missing = std::collections::BTreeSet::new();
    for (index, path) in numbered_paths(&assets.pvf.read("npc/npc.lst")?)? {
        if assets.pvf.read(&format!("npc/{path}")).is_err() {
            continue;
        }
        let npc = Npc::load(&assets.pvf, index)?;
        let mut scene = Scene::from_document(
            &path,
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        let id = scene.add_control(
            Control::new(
                "npc",
                [320, 240],
                Parameters::Animation {
                    path: npc.animation.clone(),
                },
            )?,
            &mut assets,
        )?;
        scene
            .register_npc(&mut assets, &mut font, id, index, &npc, "npc")
            .with_context(|| path.clone())?;
        if favor.ids.contains(&(index as u16)) {
            let m = Menu::load(&assets, index, [320, 240], favor.begin.into(), &mut scene, &GameUi::default())?
                .with_context(|| path.clone())?;
            assert_eq!(m.gift, Some(index as u16));
            let (face, n, _) = m
                .dialog
                .with_context(|| format!("missing gift dialog {path}"))?;
            assets.sprite(&face, n)?;
            gifts += 1;
        }
        if index == 1 {
            // 林纳斯的多发言者台词列出了两个完成编号，任意一项都可激活。
            let row=npc.dialogs.iter().find(|r|r.quests==[1,219]).context("missing Lin dialogue")?;
            let mut ui=GameUi::default();
            assert!(!Menu::eligible_dialog(row,1,&ui));
            for id in [1,219] {
                ui.completed_quests.insert(id);
                assert!(Menu::eligible_dialog(row,1,&ui));
                assert!(!Menu::eligible_dialog(row,0,&ui));
                ui.completed_quests.clear();
            }
            // 对照 test_native_npc，最上方命中的一个像素走主体指针。
            let target = scene.town_npcs.last().context("missing teacher")?;
            let top = target.rect[1];
            assert!(!target.teaches(0, top));
            assert!(target.teaches(0, top + 1));
            assert!(target.teaches(0, target.head - 1));
            assert!(!target.teaches(0, target.head));
        }
        for frame in &assets.animation(&npc.animation)?.frames {
            if let Some((image, frame)) = &frame.image {
                assets
                    .sprite(image, *frame)
                    .with_context(|| format!("{path} {image} {frame}"))?;
            }
        }
        count += 1;
        if let Some(menu) =
            Menu::load(&assets, index, [320, 240], 1, &mut scene, &GameUi::default()).with_context(|| path.clone())?
        {
            if let Some(machine) = menu.machine {
                dnf_pvf::npc::vending::VendingGroup::load(&assets.pvf, machine, 1)?;
                continue;
            }
            menu.draw(&mut scene, &mut assets, &mut font)
                .with_context(|| path.clone())?;
            // 直接检查建好的控件，覆盖登录角色不一定有资格显示的副职业和公会操作。
            for (i, control) in scene.document().controls.iter().enumerate().skip(scene.modal_start) {
                let Parameters::Button(button) = scene.parameters(scene.id(i)?)? else {
                    continue;
                };
                for frame in button.frames {
                    let sprite = assets.sprite(&button.path, frame)?;
                    assert_eq!(
                        (sprite.width, sprite.height), (100, 21),
                        "{path} {} {} [{frame}]", control.name, button.path
                    );
                }
                if control.name == "npc:giveup" {
                    assert_eq!(button.path, "interface/popup02.img");
                    assert_eq!(button.frames, [145, 146, 147, 145]);
                    giveup_menus.push(index);
                }
            }
            menus.push(index);
            for key in [menu.shop, menu.product].into_iter().flatten() {
                let shop = ItemShop::load(&assets.pvf, key.try_into()?)?;
                for item in shop.items.into_iter().filter_map(|n| u32::try_from(n).ok()) {
                    if assets.equipment()?.icon(item).is_err()
                        || assets.missing_item_icons.contains(&item)
                    {
                        missing.insert(item);
                        continue;
                    }
                    item_icon(
                        &mut scene,
                        &mut assets,
                        &format!("item:{item}"),
                        item,
                        [0, 0],
                    )?;
                }
            }
        }
    }
    assert!(missing.is_empty(), "missing items {missing:?}");
    assert_eq!(menus.len(), 51);
    giveup_menus.sort_unstable();
    assert_eq!(giveup_menus, [10, 12, 13, 28]);
    assert_eq!(count, 64);
    assert_eq!(gifts, favor.ids.len());
    assert!(menus.contains(&1000) && menus.contains(&1001) && menus.contains(&1005));
    Ok(())
}

/// 逐个登记号和职业检查最终按钮坐标。以 EXE 中定位控件的调用地址独立核对顺序。
#[test]
fn registered_npc_command_order() -> Result<()> {
    use dnf_pvf::{appearance::numbered_paths, ui::Document};
    use std::collections::BTreeSet;

    // A70EB0 的 NPC 分支每追加一行都先调用 BC9630。同一命令的互斥分支取首个调用点。
    let calls = [
        ("npc:talk", 0xA71018), ("npc:shop", 0xA7108E), ("npc:learn", 0xA71160),
        ("npc:quest", 0xA71256), ("npc:stamina", 0xA712CA), ("npc:cash", 0xA7133E),
        ("npc:guild", 0xA713DA), ("npc:upgrade", 0xA71520), ("npc:amplify", 0xA71590),
        ("npc:create-agit", 0xA716CD), ("npc:delete-agit", 0xA71775),
        ("npc:disjoint", 0xA71A67), ("npc:convert", 0xA71AD7), ("npc:production", 0xA71B4B),
        ("npc:power", 0xA71C26), ("npc:power-war", 0xA71D10), ("npc:travel", 0xA71E91),
        ("npc:repair-machine", 0xA72072), ("npc:upgrade-machine", 0xA72123),
        ("npc:giveup", 0xA72213),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut seen = BTreeSet::new();
    let mut menus = BTreeSet::new();
    let ui = GameUi::default();
    for (index, path) in numbered_paths(&assets.pvf.read("npc/npc.lst")?)? {
        if index == 16 {
            continue; // 本版归档缺少 board_pub.npc。
        }
        for job in 0..dnf_pvf::equipment::JOBS.len() {
            for (quests, agit) in [(false, None), (true, Some(false)), (true, Some(true))] {
                let doc = Document { encoding: "utf-8-bom", controls: vec![] };
                let mut scene = Scene::from_document(&path, doc, &mut assets)?;
                scene.npc_job = job as u8;
                let Some(mut menu) = Menu::load(&assets, index, [320, 100], 1, &mut scene, &ui)? else {
                    continue;
                };
                if menu.machine.is_some() {
                    continue;
                }
                // 只测试排列。分别插入任务及管理命令，不把这些测试条件当成实际角色资格。
                menu.quests = quests;
                menu.guild = menu.guild.map(|_| agit.is_some());
                menu.agit[0] &= agit == Some(false);
                menu.agit[1] &= agit == Some(true);
                menu.power_manager = agit.is_some();
                if agit.is_some() {
                    menu.power_state = match menu.power {
                        Some(2 | 4) => 1,
                        Some(3 | 5) => 2,
                        _ => 0,
                    };
                } else {
                    menu.manage = [false; 2];
                    menu.giveup = None;
                }
                menu.draw(&mut scene, &mut assets, &mut font).with_context(|| path.clone())?;
                let mut previous = 0;
                let mut rows = Vec::new();
                for (i, control) in scene.document().controls.iter().enumerate().skip(scene.modal_start) {
                    let id = scene.id(i)?;
                    if !matches!(scene.parameters(id)?, Parameters::Button(_)) {
                        continue;
                    }
                    let &(name, address) = calls.iter().find(|(name, _)| *name == control.name)
                        .with_context(|| format!("{path} {}", control.name))?;
                    assert!(previous < address, "{path} {job} {rows:?} -> {name}");
                    previous = address;
                    seen.insert(name);
                    rows.push(name);
                    assert_eq!(scene.state(id)?.position, [320, 100 + 21 * rows.len() as i32],
                               "{path} {job} {name}");
                }
                assert!(!rows.is_empty(), "{path} {job}");
                menus.insert(index);
                println!("{index}\t{path}\t{job}\t{agit:?}\t{}", rows.join(" "));
            }
        }
    }
    assert_eq!(menus.len(), 51, "{menus:?}");
    assert_eq!(seen.len(), calls.len(), "{seen:?}");
    Ok(())
}
