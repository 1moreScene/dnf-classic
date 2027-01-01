//! 169 的两次提交和 54F6AB 的移图各自等待频道答复，换层时随 RoomCombat 一起重置。
use super::*;

/// 保存本层已经确认的阶段。短时丢失控制权时保留已经开始的清场计时。
#[derive(Default)]
pub(super) struct Tower {
    opened: Option<i32>,
    pub(super) attacks: [u16; 4],
    recovered: bool,
    shown: [bool; 2],
    dialog: Option<(bool, u64)>,
    started: bool,
    cleared: Option<i32>,
    pending: Option<DeathTowerStage>,
    last_move: Option<i32>,
}

impl Tower {
    /// A17B85 → A13380 → A16120。发言者和头像来自原台词，计时由 A0F16C、A0F198 严格比较。
    fn dialogue(
        &mut self,
        ui: &mut crate::game_ui::GameUi,
        assets: &Assets,
        script: &dnf_pvf::town::dungeon::DungeonScript,
        floor: u16,
        complete: bool,
        elapsed: u64,
        finished: bool,
    ) -> Result<bool> {
        if let Some((clear, start)) = self.dialog {
            let limit = if clear { 5000 } else { 10000 };
            if ui.npc_dialog.is_some() && !finished && elapsed.saturating_sub(start) <= limit {
                return Ok(!clear);
            }
            if ui.npc_dialog.is_some() {
                ui.advance_dialog(true)?;
            }
            self.dialog = None;
        }
        if finished {
            return Ok(false);
        }
        // 开场窗关闭才发送阶段一。清场时阶段二与对话同时进行，不阻止拾取。
        for clear in [false, true] {
            if self.shown[usize::from(clear)] || (clear && !complete) {
                continue;
            }
            if ui.npc_dialog.is_some() {
                return Ok(!clear);
            }
            self.shown[usize::from(clear)] = true;
            if let Some(text) = script.tower_dialog(floor, clear)
                && ui.open_dialog_lines(assets, &assets.script_text(text)?, 0, elapsed, None)?
            {
                self.dialog = Some((clear, elapsed));
                return Ok(!clear);
            }
        }
        Ok(false)
    }

    /// 54F1D1 每个客户端在首次清场时执行一次，复用房间时钟，不跟随队长重发 169。
    pub(super) fn recovery(&mut self, open: bool, now: i32) -> Option<i32> {
        let start = *self.opened.get_or_insert(now);
        if !open || self.recovered {
            return None;
        }
        self.recovered = true;
        Some(now.wrapping_sub(start))
    }

    /// A0EF46、A17AAE。清场消息由本机接到击杀确认后提交，拒绝后允许按当前房间状态重试。
    pub(super) fn stage(&mut self, open: bool) -> Option<Vec<u8>> {
        if self.pending.is_some() || self.cleared.is_some() {
            return None;
        }
        let stage = if !self.started {
            DeathTowerStage::Start
        } else if open {
            // A17AE9 与 MOVE_MAP 取同一组四席 +54。
            DeathTowerStage::Clear(self.attacks)
        } else {
            return None;
        };
        let body = stage.body();
        self.pending = Some(stage);
        Some(body)
    }

    /// 失败不会提前启动倒计时。重复的确认不能使已开始的倒计时重新计时。
    pub(super) fn reply(&mut self, success: bool, now: i32) {
        let pending = self.pending.take();
        if success {
            match pending {
                Some(DeathTowerStage::Start) => self.started = true,
                Some(DeathTowerStage::Clear(_)) => self.cleared = Some(now),
                None => {}
            }
        }
    }

    /// 54F131、54F63F 和 48FEFB。无方向时发当前格；最后一层不会再发 MOVE_MAP。
    pub(super) fn movement(
        &mut self,
        floor: (u16, u16),
        position: [u8; 2],
        local: [i32; 2],
        now: i32,
    ) -> Option<MoveMap> {
        if floor.0 >= floor.1
            || now.wrapping_sub(self.cleared?) <= 5000
            || self.last_move.is_some_and(|t| now.wrapping_sub(t) < 1000)
        {
            return None;
        }
        self.last_move = Some(now);
        Some(MoveMap {
            position,
            actor_position: local.map(|v| v as u32),
            value_490033: 0,
            values_54: self.attacks,
            values_6c: Default::default(),
            random: rand::random(),
        })
    }
}

impl DungeonScene {
    /// 供频道与离屏回放识别两塔通知进度，普通副本及尚未结算的楼层不返回通知。
    pub(crate) fn tower_result_notification(&self) -> Option<u16> {
        self.combat.tower_window.as_ref().map(result::TowerWindow::notification)
    }

    /// 离屏回放等待频道实际确认的层号和阶段。收到 155 后到 30 之前不报告就绪。
    pub(crate) fn tower_progress(&self) -> Option<(u16, u8)> {
        let (floor, _) = self.entry.tower_floor()?;
        let tower = &self.combat.tower;
        let stage = if tower.cleared.is_some() { 2 } else { u8::from(tower.started) };
        self.ready().then_some((floor, stage))
    }

    /// 107 号窗口跟随本层存活记录。下一层重新读取 DGN，不沿用上一层窗口或计时。
    pub(in crate::dungeon) fn tower_dialogue(
        &mut self,
        ui: &mut crate::game_ui::GameUi,
        assets: &Assets,
        elapsed: u64,
    ) -> Result<bool> {
        let Some((floor, _)) = self.entry.tower_floor() else {
            return Ok(false);
        };
        if !self.ready() || floor == 0 {
            return Ok(false);
        }
        let c = &mut self.combat;
        c.tower.dialogue(
            ui,
            assets,
            self.entry.script(),
            floor,
            c.battle.open(),
            elapsed,
            c.tower_window.is_some(),
        )
    }
}

#[cfg(test)]
include!("tower_test.rs");
