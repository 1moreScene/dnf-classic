//! 游戏内窗口公共生命周期、原类型目录和 HUD；业务数据来自原生会话通知。
use dnf_game::jobs::constants::job;
use crate::global::window::{GetStateCashShop, IsPopupWindowOpened};
mod balloon;
mod emoticon;
pub use balloon::MessageBalloon;
mod active_status;
pub(crate) use active_status::ChangeStatusIconInfo;
mod avatar_inventory;
mod creature_inventory;
pub(crate) use creature_inventory::{charge_ring as creature_charge, draw_creature_charge};
mod avatar_drill;
mod catalog;
mod chatting;
pub(crate) use chatting::CNRDChatting;
mod mission_alarm;
pub(crate) mod emblem;
mod enchant;
mod item_attr;
mod trade_result;
pub(crate) mod lottery;
pub use lottery::LotteryPreview;
mod loot;
mod hud;
mod mobile_hud;
pub(crate) mod navigation;
pub(crate) use active_status::{ActiveStatusHud, BlindMask, TouchStatus};
mod info;
pub(crate) use info::draw_active_status_popup;
mod inventory_move;
pub(crate) use inventory_move::InventoryCommand;
mod use_feedback;
pub(crate) mod item_info;
mod item_inventory;
mod touch_inventory;
mod avatar_ability;
mod item_claim;
mod npc;
pub(crate) mod training;
mod learning;
pub(crate) use learning::requestBuySkill;
mod expert;
pub(crate) mod quest;
mod class_change;
mod guild;
mod guild_notice;
#[cfg(test)]
mod guild_integration_test;
mod blacklist;
mod friends;
mod mentor;
mod social;
pub(crate) use social::PlayerCommand;
mod power;
mod power_result;
mod event_message;
mod cash_shop;
mod disjoint;
mod npc_dialog;
mod tutorial_keys;
mod convert;
mod cursor;
mod mail;
pub(crate) mod auction;
pub(crate) mod exchange;
pub(crate) mod private_store;
mod gift;
mod vending;
mod upgrade;
pub(crate) mod options;
mod personal;
pub(crate) mod quickslot;
pub(crate) mod skill_info;
mod skill_level;
mod skill_inventory;
mod status;
mod stack_number;
mod discard;
mod stamina;
pub(crate) mod storage;
mod guild_storage;
mod window;
use crate::{
    assets::Assets,
    font::Font,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Result, ensure};
pub use catalog::POPUP_TYPES;
use dnf_protocol::{Character, player::PlayerData};
use serde::Serialize;
pub(crate) use window::{FrameStyle, frame as popup_window_frame};
pub use window::{
    CNRDInterfaceManager, IRDPopupWindow, IRDWindow, WindowHandle, WindowKind, WindowLayer,
};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct WindowTypeInfo {
    pub id: u16,
    pub class_name: Option<&'static str>,
    pub capacity: usize,
}

pub use hud::CNRDBaseInterface;
pub(crate) use hud::{GaugeHistory, GaugeValue, interpolate};
pub use item_info::render_item_info;
pub use item_inventory::CNRDItemInventoryWindow;
pub use npc_dialog::CNRDNewNPCDialogWindow;
pub use personal::CNRDNewMyInfoPopUpWindow;
pub use status::PlayerStatus;

/// 只读会话投影供各窗口共享，不复制角色资料或为窗口单独缓存 HP/MP。
#[derive(Clone, Copy)]
pub struct PlayerView<'a> {
    pub character: &'a Character,
    pub data: &'a PlayerData,
    pub status: Option<&'a PlayerStatus<'a>>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct GameUi {
    #[serde(skip)]
    power_result: Option<power_result::PowerWarResult>,
    #[serde(skip)]
    event_message: Option<dnf_protocol::guild::power::EventMessage>,
    #[serde(skip)]
    class_change: Option<class_change::CNRDClassChangeWindow>,
    #[serde(skip)]
    pub(crate) minimap_value: u32,
    #[serde(skip)]
    pub(crate) reopen_dungeon_map: bool,
    pub options: options::CNRDOptionWindow,
    #[serde(skip)]
    pub(crate) navigation: navigation::Windows,
    /// 33 号无焦点提示由 HUD 跨帧持有，末次命中确定后绘制，不参与可操作窗口的捕获和音效。
    #[serde(skip)]
    pub(crate) skill_info: skill_info::SkillInfoWindow,
    pub skill_page: usize,
    #[serde(skip)]
    pub(crate) command_mode: Option<bool>,
    #[serde(skip)]
    pub(crate) item_info: item_info::ItemInfoWindow,
    pub chatting: chatting::CNRDChatting,
    #[serde(skip)]
    mission_alarm: mission_alarm::CNRDMissionAlarmWindow,
    /// 两个物品冷却表由本机角色持有，窗口关闭及重建不清空。
    #[serde(skip)]
    pub item_effects: std::collections::BTreeMap<u32, i32>,
    #[serde(skip)]
    pub stackable_cool_times: dnf_game::character::item_cool_time::StackableCoolTimes,
    pub manager: CNRDInterfaceManager,
    pub npc_dialog: Option<CNRDNewNPCDialogWindow>,
    pub(crate) completed_modules: std::collections::BTreeSet<u8>,
    #[serde(skip)]
    pub(crate) tutorial_flag: Option<dnf_protocol::town::ChangeTutorialFlag>,
    pub(crate) tutorial_rewards: Vec<[u32; 2]>,
    #[serde(skip)]
    dialog_queue: std::collections::VecDeque<CNRDNewNPCDialogWindow>,
    #[serde(skip)]
    dialog_clock: u64,
    #[serde(skip)]
    dialog_listener: Option<(WindowHandle, CNRDNewNPCDialogWindow)>,
    #[serde(skip)]
    dialog_sound: Option<&'static str>,
    #[serde(skip)]
    pub(crate) dialog_player: String,
    #[serde(skip)]
    npc: npc::NpcWindows,
    /// 赛丽亚商城和地下城倒计时共用本次选角加载的原商品表，关窗不丢失单枚报价。
    #[serde(skip)]
    cash_rules: Option<std::sync::Arc<dnf_pvf::cash_shop::CashShopRules>>,
    #[serde(skip)]
    gift: gift::GiftWindow,
    #[serde(skip)]
    pub(crate) mail: mail::CNRDMailWindow,
    #[serde(skip)]
    pub(crate) exchange: exchange::CNRDItemTradeWindow,
    #[serde(skip)]
    pub(crate) auction: auction::CNRDAuctionWindow,
    #[serde(skip)]
    pub(crate) convert: convert::AvatarConvert,
    #[serde(skip)]
    vending: Option<vending::CNRDCoinVendingMachineWindow>,
    #[serde(skip)]
    pub(crate) guild_window:guild::GuildWindow,
    #[serde(skip)]
    pub(crate) blacklist: blacklist::Blacklist,
    #[serde(skip)]
    pub(crate) friends: friends::Friends,
    #[serde(skip)]
    pub(crate) mentor: mentor::Mentor,
    #[serde(skip)]
    guild_notices: std::collections::VecDeque<String>,
    #[serde(skip)]
    pub(crate) disjoint:disjoint::Stores,
    #[serde(skip)]
    pub(crate) private_store: private_store::Stores,
    #[serde(skip)]
    pub(crate) quest: quest::QuestWindow,
    #[serde(skip)]
    pub(crate) completed_quests: std::collections::BTreeSet<u16>,
    #[serde(skip)]
    learning: learning::SkillShop,
    #[serde(skip)]
    upgrade: upgrade::UpgradeWindow,
    pub inventory: CNRDItemInventoryWindow,
    #[serde(skip)]
    item_claim: item_claim::ItemClaim,
    #[serde(skip)]
    avatar_ability: Option<avatar_ability::CNRDAvatarAbilitySettingPopupWindow>,
    pub personal: CNRDNewMyInfoPopUpWindow,
    #[serde(skip)]
    another: Option<Box<personal::CNRDAnotherUserPopUpWindow>>,
    pub hud: CNRDBaseInterface,
    #[serde(skip)]
    stamina: Option<stamina::CNRDStaminaRecoverConfirmWindow>,
    pub data: PlayerData,
}
impl GameUi {
    /// 只使用原版词条。错误时不预测材料及装备变化。
    pub(crate) fn inventory_notice(&mut self, assets: &Assets, id: i32) -> Result<()> {
        crate::global::window::AddMessage(self, assets, 16, id)
    }

    /// 按明确功能清单挂载当前消费者素材；Base 和公共控件继续复用既有挂载。
    pub fn mount(assets: &mut Assets) -> Result<()> {
        crate::cursor::CNRDCursor::mount(assets)?;
        assets.mount_options()?;
        assets.mount("navigation-resources.json")?;
        assets.mount("town-map-resources.json")?;
        assets.mount("appearance-resources.json")?;
        assets.mount("game-ui-resources.json")?;
        assets.mount("emblem-window-resources.json")?;
        assets.mount("avatar-iconslot-resources.json")?;
        assets.mount("item-box-resources.json")?;
        assets.mount("disjoint-shop-resources.json")?;
        assets.mount("private-store-resources.json")?;
        assets.mount("common-window-resources.json")?;
        assets.mount("exchange-resources.json")?;
        assets.mount("compound-resources.json")?;
        assets.mount("upgrade-resources.json")?;
        assets.mount("storage-resources.json")?;
        assets.mount("npc-resources.json")?;
        assets.mount("npc-overhead-resources.json")?;
        assets.mount("npc-service-resources.json")?;
        assets.mount("cash-shop-resources.json")?;
        assets.mount("cash-shop-preview.json")?;
        assets.mount("cash-shop-tags.json")?;
        assets.mount("cash-shop-digit.json")?;
        assets.mount("cash-shop-level.json")?;
        assets.mount("cash-shop-language.json")?;
        assets.mount("avatar-ability-resources.json")?;
        assets.mount("mail-resources.json")?;
        assets.mount("npc-skill-resources.json")?;
        assets.mount("town-guide-resources.json")?;
        assets.mount("quest-dialog-resources.json")?;
        assets.mount("class-change-video-resources.json")?;
        assets.mount("quest-slot-resources.json")?;
        assets.mount("quest-selection-resources.json")?;
        assets.mount("item-info-resources.json")?;
        assets.mount("item-icon-resources.json")?;
        assets.mount("item-count-resources.json")?;
        assets.mount("game-ui-profile-resources.json")?;
        assets.mount("creature-resources.json")?;
        assets.mount("creature-hud-resources.json")?;
        assets.mount("skill-quickslot-resources.json")
    }
    /// 把已接收的角色数据绑定至同一界面所有者，窗口切换不另造物品或货币副本。
    pub fn bind(&mut self, data: PlayerData) {
        // DefaultGameSettings +0x38 及 428D22 的扩展槽开关。
        self.data = data;
        self.update_extension();
    }
    /// 428D22 已分配扩展技能时强制保留第二排。
    pub(crate) fn update_extension(&mut self) {
        self.hud.extended_skill_slots = self.data.skill_info.as_ref().is_some_and(|info| {
            self.options.preview().game.0[14] != 0 || info.skills.iter().any(|row| row[0] >= 216)
        });
    }
    /// 在地图内容后依管理器次序创建窗口控件，所有控件沿用公共 Scene 的输入和绘制。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        character: &Character,
        status: Option<&PlayerStatus<'_>>,
    ) -> Result<()> {
        self.build_with_dungeon(scene, assets, font, character, status, None, |_, _, _| Ok(()))
    }

    /// 副本窗口按管理器层级读取本次房间，不在界面对象中另存一份迷宫。
    pub(crate) fn build_with_dungeon(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        character: &Character,
        status: Option<&PlayerStatus<'_>>,
        dungeon: Option<&crate::dungeon::DungeonScene>,
        resident: impl FnOnce(&mut Scene, &mut Assets, &mut Font) -> Result<()>,
    ) -> Result<()> {
        scene.npc_job = character.job;
        self.draw_npc_marks(scene,assets)?;
        scene.cursor_action = self.cursor_action();
        scene.set_cursor(crate::cursor::CNRDCursor::new(
            self.manager
                .visible()
                .any(|window| matches!(window.kind, WindowKind::Resident(_))),
        ));
        // 成绩表和个人结果覆盖其他窗口，底部 HUD 和五个导航按钮仍由同一条路径绘制。
        let result = dungeon.is_some_and(|d| d.pvp_result_room().is_some());
        if !result && GetStateCashShop(self) {
            scene.items.bind(self, character, status);
            if !self.options.modal() {
                scene.items.window = Some(self.item_info.clone());
            }
            return self.draw_cash_shop(scene, assets, font, character);
        }
        if self.options.hidden {
            if i32::from(character.job) == job::MAGE && !scene.touch_controls {
                scene.bellatrix_commands = Some(quickslot::BellatrixCommands::new(scene, true));
            }
            self.clear_info_input();
            return Ok(());
        }
        if !result {
            scene.items.reserved_items.extend(self.private_store.reserved());
            scene.items.reserved = self.reserved_mail_item(assets)?.or(self.reserved_auction_item(assets)?);
            if self.exchange.open() {
                scene.items.reserved_items.extend(self.exchange.reservations(&self.data, assets.equipped_catalog()?));
            }
            // 移动端在地图和操作栏之间画原插图，左右翻转时都给技能环、攻击键和摇杆留出前景。
            if scene.touch_controls && let Some(battle) = dungeon {
                battle.draw_skill_cutscene(scene, assets)?;
            }
        }
        scene.hud_layout.first = scene.states.len();
        #[cfg(not(mobile_platform))]
        if !scene.touch_controls {
            // 旧的 640 像素离屏画布不裁掉两端，正式桌面窗口按 16:9 留出放大空间。
            let fit = if scene.mobile_wide {
                crate::town::mobile::width() * 100 / crate::town::VIEW_WIDTH
            } else {
                100
            };
            scene.hud_layout.percent = self.options.hud_percent().min(fit as u8);
        }
        if scene.touch_controls {
            scene.hud_layout.near_exit = false;
            self.hud.touch_statuses(scene, assets, font, &self.item_effects)?;
        }
        let configure_skills = self.data.skill_info.is_some()
            && self.manager.find(WindowKind::Resident(5)).is_some() && !result;
        self.hud.build(scene, assets, font, &self.data, status, configure_skills)?;
        if scene.touch_controls && CNRDBaseInterface::show_personal_status(scene) {
            scene.touch_portrait(assets, font, character)?;
        }
        if scene.touch_controls || result || self.options.menu.is_none() {
            navigation::Menu::buttons(scene, assets, !result)?;
        }
        // 553B10 检查在途任务，地下城也保留达成提示。成绩表沿用原有的虚弱显示条件。
        self.hud.draw_notices(
            scene,
            assets,
            dungeon.is_none() && self.mail_notice(),
            stamina::current(&self.data),
            !result && self.quest.active.values().any(|&remaining| remaining == 0),
        )?;
        // 桌面以此结束底栏缩放，移动端在这里画触控，之后的面板和弹窗保持在上层。
        scene.hud_layout.end = scene.states.len();
        self.hud.draw_durability(scene, assets, &self.data)?;
        if i32::from(character.job) == job::MAGE && !scene.touch_controls {
            scene.bellatrix_commands = Some(quickslot::BellatrixCommands::new(scene, false));
        }
        if result {
            self.clear_info_input();
            return Ok(());
        }
        // 常驻场景面板在快捷栏上方，聊天、可移动窗口和模态对话框继续按原次序接收输入。
        resident(scene, assets, font)?;
        if !scene.touch_controls && let Some(battle) = dungeon {
            battle.draw_skill_cutscene(scene, assets)?;
        }
        self.chatting.build(scene, assets, font)?;
        scene.items.bind(self, character, status);
        if self.npc_dialog.is_none() && !self.options.modal() && self.navigation.map.is_none()
            && self.learning.pending.is_none()
        {
            self.skill_info.borrow_mut().inventory(&self.data);
            scene.skill_info = Some(self.skill_info.clone());
            scene.items.window = Some(self.item_info.clone());
        } else {
            self.clear_info_input();
        }
        if self.private_store.active() && !self.private_store.placing {
            scene.begin_item_modal();
        }
        for window in self.manager.visible() {
            match window.kind {
                // 个人商店在右侧物品栏之后绘制，防止标价、购买确认被其遮挡。
                WindowKind::Resident(10) => {}
                WindowKind::Resident(3) => self.exchange_window(scene, assets, font, window, character)?,
                WindowKind::Popup(45 | 91) => {}
                WindowKind::Popup(109) => self.mission_alarm.draw(scene,assets)?,
                WindowKind::Popup(21 | 22 | 115) => self.mail_window(scene,assets,font,window)?,
                WindowKind::Popup(24) => self.storage_window(scene, assets, font, window)?,
                WindowKind::Popup(92) => {
                    if let Some(room) = dungeon {
                        room.draw_dungeon_map(
                            scene, assets, self.minimap_value, window,
                            self.manager.focused(window.handle),
                        )?;
                    }
                }
                WindowKind::Popup(63) => self.stamina_window(scene,assets,font,window)?,
                WindowKind::Popup(130) => self.avatar_ability_window(scene, assets, font, window)?,
                WindowKind::ItemClaim => self.item_claim.build(
                    scene, assets, font, window, self.manager.focused(window.handle),
                )?,
                WindowKind::Popup(60) => self.options.build(
                    scene,
                    assets,
                    font,
                    window,
                    self.manager.focused(window.handle),
                )?,
                WindowKind::Popup(142) if self.npc.travel.is_some() => {
                    self.inventory_confirmation(scene, assets, font, window)?
                }
                WindowKind::Popup(142) if self.service_open() => self.power_dialog(scene,assets,font,window)?,
                WindowKind::Popup(141 | 142) => self.enchant_window(scene, assets, font, window)?,
                WindowKind::Popup(23 | 43 | 82) => self.item_attr_window(scene, assets, font, window)?,
                WindowKind::Resident(18) | WindowKind::Popup(74..=77) => self.draw_auction(scene, assets, font, window)?,
                WindowKind::Popup(48) => self.trade_result_window(scene, assets, font, window)?,
                WindowKind::Popup(55 | 58 | 179) => {}
                WindowKind::Popup(148|150|164..=168|170)=>self.power_dialog(scene,assets,font,window)?,
                WindowKind::Popup(159 | 160) => self.drill_window(scene,assets,font,window)?,
                WindowKind::Popup(156) => self.converted(scene,assets,font,window)?,
                WindowKind::Popup(98) => self.creature_rename_window(scene, assets, font, window)?,
                WindowKind::Popup(32 | 34 | 35 | 36 | 37 | 40 | 41 | 49 | 100 | 155 | 188) => {
                    self.inventory_confirmation(scene, assets, font, window)?
                }
                WindowKind::Resident(20 | 23) => self.expert_window(scene,assets,font,window)?,
                WindowKind::Resident(19) => self.vending_window(scene, assets, font, window)?,
                WindowKind::Resident(4) => {
                    self.learning_window(scene, assets, font, window, character)?
                }
                WindowKind::Resident(5) => {
                    // 默认位置向上让出扩展技能栏，玩家手动拖动后的窗口仍按管理器位置绘制。
                    let mut placed = window.clone();
                    if scene.touch_controls && configure_skills && self.hud.extended_skill_slots
                        && placed.position == Self::SKILL_POSITION
                    {
                        placed.position[1] -= 36;
                        if !self.learning_open() {
                            placed.position[0] = 204;
                        }
                    }
                    self.skill_inventory(scene, assets, font, &placed, character, dungeon.is_none())?
                }
                WindowKind::Resident(11) => self.upgrade_window(scene, assets, font, window)?,
                WindowKind::Popup(38 | 39) => self.disjoint_popup(scene, assets, font, window)?,
                WindowKind::Popup(85) => self.upgrade_result_window(scene,assets,font,window)?,
                WindowKind::Popup(84) => {
                    self.inventory_confirmation(scene, assets, font, window)?
                }
                WindowKind::Resident(7) => self.shop_window(scene, assets, font, window)?,
                WindowKind::Resident(0..=2) if self.touch_bag_visible(scene) => {
                    self.touch_inventory(scene, assets, font, window, status, dungeon.is_none())?
                }
                WindowKind::Resident(0) => self.inventory.build(
                    scene,
                    assets,
                    font,
                    window,
                    self.manager.focused(window.handle),
                    &self.data,
                    status,
                )?,
                WindowKind::Resident(1 | 2) => {
                    self.scroll_inventory_window(scene, assets, font, window, character, status)?
                }
                WindowKind::Popup(157 | 158) => self.emblem_window(scene, assets, font, window)?,
                WindowKind::Popup(26) => {
                    if let Some(other) = &self.another {
                        other.build(scene, assets, font, window, self.manager.focused(window.handle), dungeon)?;
                    }
                }
                WindowKind::Popup(27) => self.personal.build(
                    scene,
                    assets,
                    font,
                    window,
                    self.manager.focused(window.handle),
                    PlayerView {
                        character,
                        data: &self.data,
                        status,
                    },
                )?,
                WindowKind::Popup(107) => {
                    self.build_dialog_window(scene,assets,font,window)?;
                }
                WindowKind::Popup(129) => {
                    self.tutorial_question(scene, assets, font, window)?;
                }
                // NPC 委托会在常驻窗口之后建立模态层，右栏随左栏一起绘制。
                WindowKind::Resident(14) if self.quest.owner.is_some() => {}
                kind if navigation::Windows::name(kind).is_some() => {
                    self.draw_navigation_window(scene,assets,font,window)?;
                }
                _ => ensure!(false, "window has no business renderer: {:?}", window.kind),
            }
        }
        if self.disjoint_working() {
            scene.begin_modal();
        }
        self.npc_menu(scene, assets, font)?;
        self.draw_private_store(scene, assets, font)?;
        self.blacklist.draw(scene, assets, font)?;
        self.draw_friends(scene, assets, font)?;
        self.draw_repeat(scene, assets, font)?;
        self.draw_giveup(scene, assets, font)?;
        // 55 遮挡仍有其他委托的 NPC 目录，命中层与绘制顺序一致。
        if let Some(w)=self.manager.visible().find(|w|w.kind==WindowKind::Popup(55)) {
            self.draw_quest_reward(scene,assets,font,w)?;
        }
        if let Some(w)=self.manager.visible().find(|w|w.kind==WindowKind::Popup(58)) {
            self.draw_class_change(scene,assets,font,w)?;
        }
        if let Some(menu) = self.options.menu {
            menu.build(scene, assets, font, self, dungeon.is_some())?;
        }
        if let Some(pending) = &self.inventory.stack_number {
            pending.build(scene, assets, font)?;
        }
        if let Some(w) = self.manager.visible().find(|w| w.kind == WindowKind::Popup(179)) {
            self.draw_tutorial_reward(scene, assets, font, w)?;
        }
        self.exchange_dialog(scene, assets, font)?;
        self.mentor.draw(scene, assets, font)?;
        Ok(())
    }
    /// 三个同侧常驻窗口互斥，事件以当前真实代际为准。
    fn inventory_kind(&self) -> WindowKind {
        (0..3)
            .map(WindowKind::Resident)
            .find(|&k| self.manager.find(k).is_some())
            .unwrap_or(WindowKind::Resident(0))
    }
    /// 原 I/M 入口对应常驻物品栏与编号二十七个人信息，输入法编辑由调用方先行拦截。
    pub fn key(&mut self, key: &str) -> Result<bool> {
        if let Some((_, handle)) = self.creature_popup() {
            if key == "Escape" {
                self.close_creature_popup(handle)?;
            }
            return Ok(true);
        }
        if IsPopupWindowOpened(&self.manager, 58) {
            if matches!(key, "Enter" | "Escape") { self.close_class_change()?; }
            return Ok(true);
        }
        if IsPopupWindowOpened(&self.manager, 179) {
            if matches!(key, "Enter" | "Escape") {
                self.close_tutorial_reward()?;
            }
            return Ok(true);
        }
        if IsPopupWindowOpened(&self.manager, 55) {
            if matches!(key,"Enter"|"Escape") { self.close_quest_reward()?; }
            return Ok(true);
        }
        if self.repeating() {
            if key == "Escape" { self.cancel_repeat(); }
            return Ok(true);
        }
        if key == "Escape" && self.command_mode.take().is_some() && !self.learning_open() {
            return Ok(true);
        }
        if self.npc_dialog.is_some() {
            if IsPopupWindowOpened(&self.manager, 129) {
                if matches!(key, "Escape" | "Enter") {
                    self.answer_tutorial_skip(key == "Enter")?;
                }
            } else if key == "Escape" && self.can_skip_tutorial() {
                self.ask_tutorial_skip()?;
            } else if matches!(key, "Escape" | "Enter" | "Space") {
                self.advance_dialog(key == "Escape")?;
            }
            return Ok(true);
        }
        if matches!(key, "Escape" | "Enter") && IsPopupWindowOpened(&self.manager, 48) {
            self.close_trade_result()?;
            return Ok(true);
        }
        if self.npc_key(key)? {
            return Ok(true);
        }
        if self.stamina_key(key)? || self.item_attr_key(key)? {
            return Ok(true);
        }
        if self.inventory.enchant.is_some() && key == "Escape" {
            self.close_enchant()?;
            return Ok(true);
        }
        if self.inventory.inlay.is_some() && key == "Escape" {
            self.close_emblem()?;
            return Ok(true);
        }
        if IsPopupWindowOpened(&self.manager, 158) {
            return Ok(true);
        }
        if self.option_key(key)? {
            return Ok(true);
        }
        self.toggle_action(options::index(key).and_then(|k| self.options.current.keys.action(k)))
    }
    /// 键盘与导航共用实际窗口代际、同侧替换和仓库关闭处理。
    fn toggle_action(&mut self, action: Option<usize>) -> Result<bool> {
        let kind = match action {
            Some(10) => WindowKind::Resident(5),
            Some(11) => self.inventory_kind(),
            Some(9) => WindowKind::Popup(27),
            Some(14) => WindowKind::Resident(1),
            Some(17) => WindowKind::Resident(2),
            _ => return Ok(false),
        };
        if let Some(handle) = self.manager.find(kind) {
            if kind == WindowKind::Resident(5) { self.command_mode = None; }
            if kind == self.inventory_kind() && self.storage_open() {
                self.close_storage()?;
                return Ok(true);
            }
            if kind == WindowKind::Resident(1) {
                self.close_emblem()?;
            }
            self.manager.close(handle)?;
        } else {
            let position = match kind {
                WindowKind::Resident(5) => {
                    self.command_mode = None;
                    Self::SKILL_POSITION
                }
                WindowKind::Resident(_) => [334, 40],
                WindowKind::Popup(_) | WindowKind::ItemClaim => [42, 88],
            };
            self.manager.open(kind, position)?;
        }
        self.manager.proc();
        if self.manager.find(WindowKind::Resident(5)).is_none() {
            self.command_mode = None;
        }
        Ok(true)
    }
    /// 公共控件事件交给所属窗口；页签状态保存在窗口实例中，地图重建不会重置选择。
    pub fn events(&mut self, events: &[UiEvent], scene: &Scene, assets: &Assets) -> Result<bool> {
        if self.npc_dialog.is_some() {
            if let Some(changed) = self.class_change_video_events(events, scene) {
                return Ok(changed);
            }
            if let Some(handle) = self.manager.find(WindowKind::Popup(129)) {
                for e in events {
                    if matches!(e.kind, EventKind::Clicked)
                        && e.window_generation == Some(handle.generation)
                        && matches!(e.name.as_str(), "tutorial:accept" | "tutorial:cancel" | "tutorial:close")
                    {
                        self.answer_tutorial_skip(e.name == "tutorial:accept")?;
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            if self.can_skip_tutorial() && events.iter().any(|e| {
                e.name == "npc-dialog:skip" && matches!(e.kind, EventKind::Clicked)
            }) {
                self.ask_tutorial_skip()?;
                return Ok(true);
            }
            if self.dialog_gift_events(events)? {return Ok(true);}
            let clicked = events
                .iter()
                .any(|e| e.name == "npc-dialog:advance" && matches!(e.kind, EventKind::Clicked));
            if clicked {
                self.advance_dialog(false)?;
            }
            return Ok(clicked);
        }
        let modal = self.options.modal();
        let mut changed = self.option_events(events, scene, assets)?;
        if modal || self.options.modal() {
            return Ok(changed);
        }
        for event in events {
            if scene.touch_controls && matches!(event.kind, EventKind::Clicked) {
                if self.hud.touch_status_click(&event.name)? {
                    changed = true;
                    continue;
                }
                changed |= self.hud.status_detail.take().is_some();
                if event.name == "hud:inventory" {
                    self.open_navigation("myinfo:inventory", assets, scene.npc_job)?;
                    changed = true;
                    continue;
                }
            }
            // A52354 只有按钮完成一次点击才切换，不影响头顶的等级显示选项。
            if event.name == "hud:level-toggle" && matches!(event.kind, EventKind::Clicked) {
                self.hud.duel_level = !self.hud.duel_level;
                changed = true;
                continue;
            }
            // A50332 通知 0 与进行中的任务快捷键共用常驻窗口 14。
            if event.name == "hud:quest-complete" && matches!(event.kind, EventKind::Clicked) {
                self.open_navigation("myinfo:active", assets, scene.npc_job)?;
                changed = true;
                continue;
            }
            changed |= crate::global::window::GetGlobalChatControl(self).event(event)?;
            if self.storage_open()
                && matches!(
                    event.kind,
                    EventKind::ItemPicked(_)
                        | EventKind::ItemRightClicked(_)
                        | EventKind::ItemDropped { .. }
                )
            {
                changed = true;
            }
            changed |= self.inventory.inlay.is_some()
                && matches!(
                    event.kind,
                    EventKind::ItemDropped { .. } | EventKind::EmblemRemoved(_)
                );
            let kind =
                if let Some(kind) = navigation::Windows::kind(&event.name) {
                    Some(kind)
                } else if event.name.starts_with("quest:choice:pick:") && self.manager.find(WindowKind::Resident(9)).is_some(){
                    Some(WindowKind::Resident(9))
                } else if event.name.starts_with("game-window:exchange:") || event.name.starts_with("exchange:") {
                    Some(WindowKind::Resident(3))
                } else if event.name.starts_with("game-window:expert:") || event.name.starts_with("expert:") {
                    Some(WindowKind::Resident(if self.manager.find(WindowKind::Resident(23)).is_some() { 23 } else { 20 }))
                } else if event.name.starts_with("game-window:disjoint:") {
                    Some(WindowKind::Resident(11))
                } else if event.name.starts_with("game-window:shop:") || event.name.starts_with("shop:") {
                    Some(WindowKind::Resident(7))
                } else if event.name.starts_with("game-window:skills:") || event.name.starts_with("skills:") {
                    Some(WindowKind::Resident(5))
                } else if event.name.starts_with("game-window:learn:")
                    || event.name.starts_with("learn:skill:")
                    || event.name.starts_with("learn:page:")
                    || matches!(&*event.name, "learn:scroll" | "learn:mode" | "learn:exit")
                {
                    Some(WindowKind::Resident(4))
                } else if event.name.starts_with("game-window:storage:")
                    || event.name.starts_with("storage:")
                {
                    Some(WindowKind::Popup(24))
                } else if event.name.starts_with("stamina:") {
                    Some(WindowKind::Popup(63))
                } else if event.name.starts_with("game-window:dungeon-map:") {
                    Some(WindowKind::Popup(92))
                } else if event.name.starts_with("ability:")
                    || event.name.starts_with("game-window:ability:")
                {
                    Some(WindowKind::Popup(130))
                } else if event.name.starts_with("game-window:inventory:")
                    || event.name.starts_with("inventory:")
                {
                    Some(self.inventory_kind())
                } else if event.name.starts_with("game-window:claim:")
                    || event.name.starts_with("claim:")
                {
                    Some(WindowKind::ItemClaim)
                } else if event.name.starts_with("jewel:confirm:") {
                    Some(WindowKind::Popup(158))
                } else if event.name.starts_with("jewel:")
                    || event.name.starts_with("game-window:jewel:")
                {
                    Some(WindowKind::Popup(157))
                } else if event.name.starts_with("trade-result:") {
                    Some(WindowKind::Popup(48))
                } else if event.name.starts_with("item-lock:") {
                    Some(WindowKind::Popup(43))
                } else if event.name.starts_with("item-confirm:") {
                    Some(WindowKind::Popup(82))
                } else if event.name.starts_with("item-box:") {
                    Some(WindowKind::Popup(23))
                } else if event.name.starts_with("enchant:") {
                    changed = true;
                    Some(WindowKind::Popup(
                        if IsPopupWindowOpened(&self.manager, 142) {
                            142
                        } else {
                            141
                        },
                    ))
                } else if event.name.starts_with("discard:") {
                    Some(WindowKind::Popup(36))
                } else if event.name.starts_with("creature-rename:") {
                    Some(WindowKind::Popup(98))
                } else if event.name.starts_with("seal:") {
                    Some(WindowKind::Popup(40))
                } else if event.name.starts_with("game-window:another:")
                    || event.name.starts_with("another:")
                {
                    Some(WindowKind::Popup(26))
                } else if event.name.starts_with("game-window:personal:")
                    || event.name.starts_with("personal:")
                {
                    Some(WindowKind::Popup(27))
                } else if event.name.starts_with("game-window:option:") {
                    Some(WindowKind::Popup(60))
                } else {
                    None
                };
            if self.choosing_avatar() && kind != Some(WindowKind::Popup(130)) {
                continue;
            }
            if let Some(generation) = event.window_generation {
                let current = kind.and_then(|kind| self.manager.find(kind));
                if current.is_none_or(|handle| handle.generation != generation) {
                    continue;
                }
            }
            if let Some(handle) = kind.and_then(|kind| self.manager.find(kind)) {
                match event.kind {
                    EventKind::ItemInspected(address) if scene.touch_controls => {
                        self.inventory.touch_selection = Some((handle.generation, address));
                        self.inventory.detail_scroll = 0;
                        changed = true;
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "inventory:detail-scroll" => {
                        self.inventory.detail_scroll = value.try_into()?;
                        changed = true;
                        continue;
                    }
                    EventKind::WindowActivated { raise } => {
                        self.manager.focus(handle)?;
                        if raise {
                            self.manager.raise(handle)?;
                        }
                        changed = true;
                        continue;
                    }
                    // 968A50 在按住穿戴装扮时按物品类型切回装扮页，保留同一窗口捕获。
                    EventKind::ItemPicked(source)
                        if kind == Some(WindowKind::Resident(1))
                            && self.inventory.inlay.is_none()
                            && source.space == 3
                            && self.inventory.avatar_page != 0 =>
                    {
                        self.inventory.avatar_page = 0;
                        changed = true;
                        continue;
                    }
                    EventKind::ItemPicked(source)
                        if kind == Some(WindowKind::Resident(0))
                            && source.space == 3
                            && self.inventory.page != 0 =>
                    {
                        self.inventory.page = 0;
                        changed = true;
                        continue;
                    }
                    EventKind::WindowMoved(position) => {
                        self.manager.move_window(handle, position)?;
                        changed = true;
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "storage:scroll" => {
                        self.inventory.storage_scroll = value.try_into()?;
                        changed = true;
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "trade-result:scroll" => {
                        self.inventory.trade_result.scroll = value.try_into()?;
                        changed = true;
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "inventory:creature-scroll" => {
                        self.inventory.creature_scroll[self.inventory.creature_page] =
                            value.try_into()?;
                        changed = true;
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "inventory:avatar-scroll" => {
                        self.inventory.avatar_scroll[self.inventory.avatar_page] =
                            value.try_into()?;
                        changed = true;
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "personal:favor-scroll" => {
                        self.personal.favor_scroll = value.try_into()?;
                        changed = true;
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "another:attribute-scroll" => {
                        if let Some(other) = &mut self.another {
                            other.panel.attribute_scroll = value.try_into()?;
                            changed = true;
                        }
                        continue;
                    }
                    EventKind::ValueChanged(value) if event.name == "personal:attribute-scroll" => {
                        self.personal.attribute_scroll = usize::try_from(value)?;
                        changed = true;
                        continue;
                    }
                    _ => {}
                }
            }
            if let Some(kind) = kind.filter(|&k| navigation::Windows::name(k).is_some()) {
                changed |= self.navigation_window_event(kind,event,assets,scene.elapsed_ms)?;
                self.friends.place_menu(scene);
                continue;
            }
            if kind == Some(WindowKind::Popup(130)) {
                changed |= self.avatar_ability_event(event)?;
                continue;
            }
            if kind == Some(WindowKind::ItemClaim) {
                changed |= self.claim_event(event, scene, assets)?;
                continue;
            }
            if !matches!(event.kind, EventKind::Clicked) {
                continue;
            }
            if matches!(
                event.name.as_str(),
                "trade-result:accept" | "trade-result:close"
            ) {
                self.close_trade_result()?;
                changed = true;
            } else if event.name == "storage:upgrade" && self.storage_open() {
                self.open_cargo_upgrade(assets, scene.npc_job)?;
                return Ok(true);
            } else if event.name == "storage:deposit" || event.name == "storage:withdraw" {
                self.inventory.storage_action = Some(if event.name == "storage:deposit" {
                    crate::cursor::CursorAction::Deposit
                } else {
                    crate::cursor::CursorAction::Withdraw
                });
                changed = true;
            } else if event.name == "game-window:skills:close" {
                self.command_mode = None;
                if let Some(handle) = self.manager.find(WindowKind::Resident(5)) {
                    self.manager.close(handle)?;
                    changed = true;
                }
            } else if let Some(page) = event.name.strip_prefix("skills:page:") {
                let page = page.parse::<usize>()?;
                ensure!(page < 5, "invalid skill page");
                self.select_skill_page(page);
                changed = true;
            } else if matches!(event.name.as_str(), "skills:contract" | "skills:confirm") {
                self.command_mode = None;
                self.open_skill_contract(
                    assets,
                    scene.npc_job,
                    if event.name == "skills:confirm" {
                        dnf_pvf::equipment::LETHE_CONFIRM
                    } else {
                        194
                    },
                )?;
                return Ok(true);
            } else if matches!(event.name.as_str(), "skills:seal" | "skills:unseal") {
                self.learning.learn_mode = false;
                self.command_mode = Some(event.name == "skills:seal");
                changed = true;
            } else if event.name == "game-window:storage:close" {
                self.close_storage()?;
                changed = true;
            } else if event.name == "game-window:dungeon-map:close" {
                self.close_dungeon_map()?;
                changed = true;
            } else if event.name == "game-window:inventory:close" {
                self.close_emblem()?;
                self.close_npc()?;
                self.close_storage()?;
                changed=true;
                if let Some(handle) = kind.and_then(|k| self.manager.find(k)) {
                    self.manager.close(handle)?;
                    changed = true;
                }
            } else if event.name == "game-window:another:close" {
                changed |= self.close_inspection(None)?;
            } else if event.name == "game-window:personal:close" {
                if let Some(handle) = self.manager.find(WindowKind::Popup(27)) {
                    self.manager.close(handle)?;
                    changed = true;
                }
            } else if let Some(value) = event.name.strip_prefix("inventory:touch-page:") {
                self.touch_page(value.parse()?)?;
                changed = true;
            } else if let Some(value) = event.name.strip_prefix("inventory:kind:") {
                let next = WindowKind::Resident(value.parse()?);
                let position = self
                    .manager
                    .visible()
                    .find(|w| Some(w.kind) == kind)
                    .map(|w| w.position);
                if kind != Some(next)
                    && let Some(position) = position
                {
                    self.manager.open(next, position)?;
                    self.close_emblem()?;
                    changed = true;
                }
            } else if let Some(value) = event.name.strip_prefix("inventory:creature-page:") {
                self.inventory.creature_page = value.parse()?;
                self.inventory.touch_selection = None;
                self.inventory.detail_scroll = 0;
                changed = true;
            } else if let Some(value) = event.name.strip_prefix("inventory:avatar-page:") {
                self.inventory.avatar_page = value.parse()?;
                changed = true;
            } else if event.name.starts_with("jewel:") || event.name == "game-window:jewel:close" {
                changed = true;
            } else if let Some(value) = event.name.strip_prefix("inventory:page:") {
                self.inventory.select(value.parse()?)?;
                changed = true;
            } else if let Some(value) = event.name.strip_prefix("another:page:") {
                if let Some(other) = &mut self.another {
                    other.panel.select(value.parse()?)?;
                    changed = true;
                }
            } else if let Some(value) = event.name.strip_prefix("personal:page:") {
                self.personal.select(value.parse()?)?;
                changed = true;
            }
        }
        self.manager.proc();
        Ok(changed)
    }
}
