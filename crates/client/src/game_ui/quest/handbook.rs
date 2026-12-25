//! 554940、556D40。手册、任务详情和 NPC 复用同一份进度、条件与奖励。
use super::{GameUi, Grade, Quest, Request};
use crate::{
    assets::Assets,
    font::Font,
    game_ui::{WindowKind, window},
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_pvf::quest::Episode;

impl GameUi {
    /// 552293 → 914BFA。任务手册和奖励窗关闭回调共用同一份章节顺序。
    pub(in crate::game_ui) fn load_quest_episodes(&mut self, assets: &Assets) -> Result<()> {
        if self.quest.episodes.is_empty() {
            self.quest.episodes = Episode::load(&assets.pvf)?.into();
        }
        Ok(())
    }

    /// 973B30 初次打开时使最后一条可进行的主线可见。
    pub(in crate::game_ui) fn handbook_start(&self) -> usize {
        self.handbook_rows()
            .into_iter()
            .take_while(|q| self.quest.active.contains_key(&q.id) || self.quest_eligible(q))
            .count()
            .saturating_sub(5)
    }

    /// 988B30 根据进度使用委托人或交付人的 popup face。每位 NPC 在本角色会话只解析一次。
    pub(crate) fn load_quest_faces(&mut self, assets: &Assets) -> Result<()> {
        for id in self.quest.active.keys() {
            if let Some(q) = self.quest.table.get(id) {
                for npc in [q.npc, q.complete] {
                    if let std::collections::btree_map::Entry::Vacant(e) =
                        self.quest.faces.entry(npc)
                    {
                        let face = dnf_pvf::npc::Npc::load(&assets.pvf, npc)
                            .ok()
                            .and_then(|mut n| n.faces[2].take());
                        e.insert(face);
                    }
                }
            }
        }
        Ok(())
    }

    /// 989280 检查 1059A60 的追踪上限，用任务编号保留追踪顺序。
    pub(in crate::game_ui) fn track_quest(
        &mut self,
        assets: &Assets,
        id: u16,
        on: bool,
    ) -> Result<()> {
        if !self.quest.active.contains_key(&id) {
            return Ok(());
        }
        if !self
            .quest
            .table
            .get(&id)
            .is_some_and(|q| q.definition.searching_information != Some(false))
        {
            return Ok(());
        }
        let before = self.quest.tracked.len();
        if !on {
            self.quest.tracked.retain(|&v| v != id);
        } else if !self.quest.tracked.contains(&id) {
            if self.quest.tracked.len() >= super::TRACK_LIMIT {
                self.quest.notice = Some(42137);
            } else {
                self.prepare_quest_text(assets, id)?;
                self.quest.tracked.push(id);
            }
        }
        self.quest.tracking_changed |= before != self.quest.tracked.len();
        Ok(())
    }

    /// 9730CD、9730FA 分段读取可进行的主线和后续等级不足的任务。
    pub(in crate::game_ui) fn handbook_rows(&self) -> Vec<&Quest> {
        let mut current = Vec::new();
        let mut later = Vec::new();
        for q in self
            .quest
            .table
            .values()
            .filter(|q| q.definition.grade == Some(Grade::Epic))
        {
            if self.quest.active.contains_key(&q.id) || self.quest_eligible(q) {
                current.push(q);
            } else if let Some((episode, index)) = Episode::find(&self.quest.episodes, q.id)
                && index > 1
                && self.completed_quests.contains(&episode.quests[index - 2])
                && self
                    .data
                    .current
                    .as_ref()
                    .is_some_and(|actor| actor.level < q.levels[0])
                && self.quest_eligible_at(q, Some(q.levels[0]))
            {
                later.push(q);
            }
        }
        current.extend(later);
        current
    }

    /// 556D40 仅把每个任务都能查到完成记录的章节加入事件列表。
    pub(in crate::game_ui) fn completed_episodes(&self) -> impl Iterator<Item = (usize, &Episode)> {
        self.quest.episodes.iter().enumerate().filter(|(_, ep)| {
            ep.quests
                .iter()
                .all(|id| self.completed_quests.contains(id))
        })
    }

    /// 9735B9、9878BF。手册仅接受主线，NPC 直接入口还须匹配当前委托人。
    pub(in crate::game_ui) fn manual_can_accept(&self, id: u16) -> bool {
        !self.quest.active.contains_key(&id)
            && self
                .quest
                .table
                .get(&id)
                .is_some_and(|q| {
                    self.quest_eligible(q) && (self.npc_offer_detail(id, q.npc)
                        || (self.manager.find(WindowKind::Resident(16)).is_some()
                            && q.definition.grade == Some(Grade::Epic)))
                })
    }

    /// 987790 每次选择新任务重置滚动和可选奖励，未接受的主线同时打开 107 号对白。
    pub(in crate::game_ui) fn select_manual_quest(
        &mut self,
        id: u16,
        assets: &Assets,
        now: u64,
        dialog: bool,
    ) -> Result<()> {
        self.quest.choice = None;
        self.prepare_quest_text(assets, id)?;
        // 989767、553F84 从在途列表或提示选择进度为零的任务时，显示交付对白。
        if !dialog && self.quest.active.get(&id) == Some(&0) && self.quest.in_dungeon {
            self.quest.notice = Some(40033);
        } else if !self.quest.in_dungeon
            && (if dialog {
                self.manual_can_accept(id)
            } else {
                self.quest
                    .table
                    .get(&id)
                    .is_some_and(|q| self.manual_can_finish(q))
            })
        {
            self.open_quest_message(assets, id, now, true)?;
        }
        Ok(())
    }

    /// 553980 以确认的零剩余量进入交付，仍须核对物品、宠物和当前场景。
    pub(super) fn manual_can_finish(&self, q: &Quest) -> bool {
        !self.quest.in_dungeon && self.quest_ready(q)
    }

    /// 明确区分已接、未接与过期的按钮，仍由频道确认接受和放弃。
    pub(in crate::game_ui) fn manual_action(&mut self, id: u16, action: &str) -> bool {
        if self.quest.in_dungeon || self.quest.pending || self.quest.confirm_giveup.is_some() {
            return false;
        }
        match action {
            "accept" if self.manual_can_accept(id) => {
                self.quest.pending = true;
                self.quest.manual_request = Some(Request::Accept(id));
            }
            "finish"
                if self
                    .quest
                    .table
                    .get(&id)
                    .is_some_and(|q| self.manual_can_finish(q)) =>
            {
                let Some(req) = self.finish_order(id, self.quest.choice) else {
                    return self.quest.notice.is_some();
                };
                if !self.repeat_order(req) {
                    self.quest.pending = true;
                    self.quest.manual_request = Some(req);
                }
            }
            "giveup" if self.may_give_up(id) => self.quest.confirm_giveup = Some(id),
            _ => return false,
        }
        true
    }
    /// 与 NPC 详情共用禁止放弃和已完成进度的限制。
    pub(in crate::game_ui) fn may_give_up(&self, id: u16) -> bool {
        self.quest.active.get(&id).is_some_and(|&v| v != 0)
            && self
                .quest
                .table
                .get(&id)
                .is_some_and(|q| q.definition.cant_giveup != Some(true))
    }

    /// 54 号确认框使用原始 1136 号消息。确认前不改动已接列表。
    pub(in crate::game_ui) fn draw_giveup(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if let Some(id) = self.quest.confirm_giveup {
            let q = self.quest.table.get(&id).context("missing giveup quest")?;
            let message = window::title(assets, 1136, &assets.script_text(&q.name)?)?;
            window::question(
                scene,
                assets,
                font,
                &message,
                "quest-confirm",
                &[("quest-confirm:yes", 21403), ("quest-confirm:no", 21404)],
            )?;
        }
        Ok(())
    }

    /// 取消和 Esc 只收起确认框，确认时按任务编号再次检查进度。
    pub(crate) fn answer_giveup(&mut self, scene: &mut Scene, accept: bool) -> Option<Request> {
        let id = self.quest.confirm_giveup.take()?;
        if accept && !self.quest.pending && self.may_give_up(id) {
            self.quest.pending = true;
            // 9B0140..9B018B 在确认放弃时播放，频道应答不重复播放。
            scene.audio.play("QUEST_ABANDON");
            Some(Request::GiveUp(id))
        } else {
            None
        }
    }

    /// 确认框独占鼠标，避免命中后面的任务行。
    pub(crate) fn giveup_events(
        &mut self,
        scene: &mut Scene,
        events: &[UiEvent],
    ) -> Option<Request> {
        for event in events {
            if matches!(event.kind, EventKind::Clicked)
                && matches!(
                    event.name.as_str(),
                    "quest-confirm:yes" | "quest-confirm:no" | "quest-confirm:close"
                )
            {
                return self.answer_giveup(scene, event.name == "quest-confirm:yes");
            }
        }
        None
    }
}
