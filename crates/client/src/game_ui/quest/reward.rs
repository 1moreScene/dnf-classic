//! CNRDQuestRewardWindow 由命令 36 的普通物品响应创建，生命周期独立于 NPC 窗口。
use crate::global::window::OpenPopupWindow;
use super::*;
use crate::game_ui::{IRDWindow, WindowKind, item_info, item_inventory::item_icon, window};
use dnf_protocol::quest::Reward;

impl GameUi {
    /// A3AD3D..A3AE12 和 A22090 复用同一槽位、品级色、金币图和物品数量格式。
    fn draw_reward_rows(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        prefix: &str,
        items: &[[u32; 2]],
    ) -> Result<i32> {
        let path = "interface/popup.img";
        let mut top = y + 62;
        for (i, &[key, count]) in items.iter().enumerate() {
            let bg = layout::image(
                scene,
                assets,
                &format!("{prefix}:slot:{i}"),
                path,
                90,
                [x + 18, top],
            )?;
            scene.set_alpha(bg, 0x33)?;
            let icon = format!("{prefix}:icon:{i}");
            let at = [x + 19, top + 1];
            let (name, color) = if key == 0 {
                layout::image(scene, assets, &icon, "interface/clearreward.img", 10, at)?;
                (
                    assets
                        .strings
                        .getStr(0x471)?
                        .replace("%d", &count.to_string()),
                    [255; 4],
                )
            } else {
                item_icon(scene, assets, &icon, key, at)?;
                let catalog = assets.equipped_catalog()?;
                let fields = catalog.item_info(&assets.pvf, key)?;
                let part = catalog.0.get(&key).map(|e| e.slot);
                let color = item_info::name_color(&fields, part).to_le_bytes();
                let mut name = item_info::instance_name(assets, &fields, part, 0)?;
                if part.is_none() && count > 1 {
                    name.push_str(&format!(" x{count}"));
                }
                (name, color)
            };
            let left = x + 6 + (228 - font.width(&name)?).max(0) / 2;
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:name:{i}"),
                &name,
                [left, top + 10, 228, 13],
                color,
            )?;
            top += 39;
        }
        Ok(top)
    }

    /// A3AFAB..A3AFDC 每个奖励占三行，教学没有额外的经验行。
    fn tutorial_reward_cells(&self) -> [i32; 2] {
        [20, 7 + 3 * self.tutorial_rewards.len() as i32]
    }

    /// 41F7CA → A77AF0。频道同步入库后才打开 179，确认按钮只负责关闭。
    pub(crate) fn open_tutorial_reward(&mut self, rows: Vec<[u32; 2]>) -> Result<()> {
        self.tutorial_rewards = rows;
        let [cols, rows] = self.tutorial_reward_cells();
        OpenPopupWindow(
            &mut self.manager,
            179,
            [(640 - cols * 12) / 2, (480 - rows * 13) / 2],
        )?;
        Ok(())
    }

    /// A3ABE0、A3AC20 将关闭交回教学管理器。只销毁本次弹窗及显示行。
    pub(in crate::game_ui) fn close_tutorial_reward(&mut self) -> Result<()> {
        self.manager.close_popup_type(179)?;
        self.manager.proc();
        self.tutorial_rewards.clear();
        Ok(())
    }

    /// 9943BE → 99E6F0 → A3AC30、A3ACD0。标题取 Popup02 第 131 帧，确认使用 21400。
    pub(in crate::game_ui) fn draw_tutorial_reward(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let focused = self.manager.focused(w.handle);
        scene.begin_modal();
        let first = crate::scene::ControlId(scene.document().controls.len());
        let rect = crate::dialog::popup_frame(
            scene,
            assets,
            font,
            "",
            self.tutorial_reward_cells(),
            w.position,
            "tutorial-result:close",
            "tutorial-result:window",
            focused,
        )?;
        let [x, y, width, _] = rect;
        layout::image(
            scene,
            assets,
            "tutorial-result:title",
            "interface/popup02.img",
            131,
            [x + 13, y + 16],
        )?;
        Self::draw_reward_rows(
            scene,
            assets,
            font,
            [x, y],
            "tutorial-result",
            &self.tutorial_rewards,
        )?;
        window::popup_buttons(
            scene,
            assets,
            font,
            rect,
            &[("tutorial-result:accept", 21400)],
        )?;
        scene.register_window(
            first,
            w.handle.generation,
            rect,
            [x, y - 25, width, 25],
            focused,
        )
    }

    /// A22500、A21FC0 和 A226E8。每个物品及经验各占三行，地狱资格占用经验位置。
    fn reward_cells(reward: &Reward) -> [i32; 2] {
        [20, 7 + 3 * (1 + reward.items.len() as i32)]
    }

    /// 416EDA 在职业分支之前只为线格式零创建 55。先装入快照，再允许后续窗口切换。
    pub(crate) fn open_quest_reward(&mut self, id: u16, reward: Reward) -> Result<()> {
        let [cols, rows] = Self::reward_cells(&reward);
        OpenPopupWindow(
            &mut self.manager,
            55,
            [(640 - cols * 12) / 2, (480 - rows * 13) / 2],
        )?;
        self.quest.closed_reward = None;
        self.quest.reward = Some((id, reward));
        Ok(())
    }

    /// 991AF0 → 950F4F。鼠标和键盘统一登记关闭回调，本次输入不能同时推进下一段对白。
    pub(crate) fn close_quest_reward(&mut self) -> Result<()> {
        self.manager.close_popup_type(55)?;
        self.manager.proc();
        self.quest.closed_reward = self.quest.reward.take().map(|(id, _)| id);
        Ok(())
    }

    /// A2236A..A2248D 只取当前章节紧邻的下一条，并以通知 21 更新后的可接主线为准。
    pub(crate) fn process_quest_reward_close(&mut self, assets: &Assets, now: u64) -> Result<bool> {
        let Some(id) = self.quest.closed_reward.take() else { return Ok(false) };
        if self.quest.in_dungeon || self.npc_dialog.is_some() || self.quest.active.contains_key(&id)
            || !self.quest.table.get(&id).is_some_and(|q| q.definition.grade == Some(Grade::Epic))
        {
            return Ok(false);
        }
        self.load_quest_episodes(assets)?;
        // 554940 给出从 1 开始的序号，恰为 5579B0 读取下一项的数组下标。
        let Some(&next) = dnf_pvf::quest::Episode::find(&self.quest.episodes, id)
            .and_then(|(episode, index)| episode.quests.get(index))
        else { return Ok(false) };
        let Some(q) = self.quest.table.get(&next) else { return Ok(false) };
        if q.definition.grade != Some(Grade::Epic) || self.completed_quests.contains(&next)
            || self.quest.active.contains_key(&next) || !self.data.acceptable_quests.contains(&next)
            || !self.quest_eligible(q)
        {
            return Ok(false);
        }
        let npc = q.npc;
        if self.quest.owner == Some(npc) {
            self.select_npc_quest(assets, next, now)?;
        } else {
            self.close_quests();
            let owner = [WindowKind::Resident(16), WindowKind::Resident(14)]
                .into_iter().find(|&kind| self.manager.find(kind).is_some());
            self.show_quest_detail(assets, npc, next, now, owner)?;
        }
        Ok(true)
    }

    /// A21F80..A21FBB 使用当前按钮。弹窗打开期间事件不能进入下层任务和 NPC。
    pub(crate) fn reward_events(&mut self, events: &[UiEvent]) -> Result<bool> {
        if self.class_change_events(events)? {
            return Ok(true);
        }
        if let Some(handle) = self.manager.find(WindowKind::Popup(179)) {
            if events.iter().any(|e| {
                matches!(e.kind, EventKind::Clicked)
                    && e.window_generation.is_none_or(|n| n == handle.generation)
                    && matches!(
                        e.name.as_str(),
                        "tutorial-result:accept" | "tutorial-result:close"
                    )
            }) {
                self.close_tutorial_reward()?;
            }
            return Ok(true);
        }
        let Some(handle) = self.manager.find(WindowKind::Popup(55)) else {
            return Ok(false);
        };
        if events.iter().any(|e| {
            matches!(e.kind, EventKind::Clicked)
                && e.window_generation.is_none_or(|n| n == handle.generation)
                && matches!(
                    e.name.as_str(),
                    "quest-result:accept" | "quest-result:close"
                )
        }) {
            self.close_quest_reward()?;
        }
        Ok(true)
    }

    /// A22090..A22309、A225D0..A226D4 绘制原图、实际物品品级色、数量和经验。
    pub(crate) fn draw_quest_reward(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let (id, result) = self.quest.reward.as_ref().context("missing quest reward")?;
        let focused = self.manager.focused(w.handle);
        scene.begin_modal();
        let first = crate::scene::ControlId(scene.document().controls.len());
        let rect = crate::dialog::popup_frame(
            scene,
            assets,
            font,
            "",
            Self::reward_cells(result),
            w.position,
            "quest-result:close",
            "quest-result:window",
            focused,
        )?;
        let [x, y, width, _] = rect;
        let path = "interface/popup.img";
        layout::image(
            scene,
            assets,
            "quest-result:title",
            path,
            124,
            [x + 13, y + 16],
        )?;
        let top =
            Self::draw_reward_rows(scene, assets, font, [x, y], "quest-result", &result.items)?;
        if result.experience != 0 {
            let bg = layout::image(
                scene,
                assets,
                "quest-result:exp-slot",
                path,
                90,
                [x + 18, top],
            )?;
            scene.set_alpha(bg, 0x33)?;
            item_icon(
                scene,
                assets,
                "quest-result:exp-icon",
                0x40c,
                [x + 19, top + 1],
            )?;
            let name = format!("{} Exp", result.experience);
            let left = x + 6 + (228 - font.width(&name)?).max(0) / 2;
            layout::text(
                scene,
                assets,
                font,
                "quest-result:exp",
                &name,
                [left, top + 10, 228, 13],
                [255; 4],
            )?;
        }
        if self
            .quest
            .table
            .get(id)
            .is_some_and(|q| q.definition.reward_type == RewardType::HellChallenge)
        {
            layout::image(
                scene,
                assets,
                "quest-result:hell",
                "interface/questreward.img",
                39,
                [x + 19, y + 57],
            )?;
        }
        window::popup_buttons(
            scene,
            assets,
            font,
            rect,
            &[("quest-result:accept", 0x5398)],
        )?;
        scene.register_window(
            first,
            w.handle.generation,
            rect,
            [x, y - 25, width, 25],
            focused,
        )
    }
}
