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

/// 提交清场失败不移动，重发确认后的 5000 毫秒边界和末层均不换房。
#[test]
fn apc_tower_progress() {
    let mut state = Tower::default();
    assert_eq!(state.stage(false), Some(vec![1]));
    assert_eq!(state.stage(true), None);
    state.reply(true, 0);
    assert_eq!(state.stage(false), None);
    state.attacks = [3, 0, 5, 12];
    assert_eq!(
        DeathTowerStage::parse(&state.stage(true).unwrap()).unwrap(),
        DeathTowerStage::Clear(state.attacks)
    );
    state.reply(false, 10);
    assert!(state.movement((1, 2), [1, 0], [30, 40], 6000).is_none());
    assert!(state.stage(true).is_some());
    state.reply(true, 6100);
    state.reply(true, 6200);
    assert!(state.movement((1, 2), [1, 0], [30, 40], 11100).is_none());
    assert!(state.movement((2, 2), [0, 0], [30, 40], 11101).is_none());
    let msg = state.movement((1, 2), [1, 0], [30, 40], 11101).unwrap();
    assert_eq!(msg.position, [1, 0]);
    assert_eq!(msg.values_54, state.attacks);
    assert_eq!(msg.actor_position, [30, 40]);
    assert!(state.movement((1, 2), [1, 0], [30, 40], 11200).is_none());
}

impl DungeonScene {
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

/// 遍历正式 DGN 的 140 条中文词条与发言者。分别检查超时、手动结束、清场和重入。
#[test]
fn apc_tower_dialogues() -> Result<()> {
    use crate::game_ui::GameUi;
    use dnf_pvf::town::dungeon::DungeonScript;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut ui = GameUi::default();
    for (index, last) in [(11000, 45), (11001, 25)] {
        let script = DungeonScript::load(&assets.pvf, index)?;
        for n in 1..=last {
            let mut s = Tower::default();
            assert!(s.dialogue(&mut ui, &assets, &script, n, false, 0, false)?);
            assert!(!ui.npc_dialog.as_ref().unwrap().message.is_empty());
            assert!(s.dialogue(&mut ui, &assets, &script, n, false, 10000, false)?);
            if n % 2 == 1 {
                ui.advance_dialog(true)?;
            }
            assert!(!s.dialogue(&mut ui, &assets, &script, n, false, 10001, false)?);
            assert!(ui.npc_dialog.is_none());
            assert!(!s.dialogue(&mut ui, &assets, &script, n, true, 11000, false)?);
            assert!(!ui.npc_dialog.as_ref().unwrap().message.is_empty());
            assert!(!s.dialogue(&mut ui, &assets, &script, n, true, 16001, false)?);
            assert!(ui.npc_dialog.is_none() && ui.tutorial_flag.is_none());
            assert_eq!(s.recovery(false, 0), None);
            assert_eq!(s.recovery(true, 3000), Some(3000));
            assert_eq!(s.recovery(true, 4000), None);
        }
    }
    Ok(())
}
