//! 触控随场景显示。模态窗口只截获输入，切换场景时不残留方向和长按。
use dnf_game::jobs::constants::job;
use crate::global::window::GetStateCashShop;
use super::{CharacterFlow, Controller, Page};
use crate::{
    font::Font,
    scene::Scene,
    touch_pad::{self, Mode},
};
use anyhow::{Context, Result};
use crate::window::TouchPhase;

impl CharacterFlow {
    /// 仅离开游戏画面、隐藏界面或换图时撤下布局，普通窗口和菜单沿用当前职业的控件。
    fn touch_mode(&self, scene: &Scene) -> Option<Mode> {
        let ui = &self.game_ui;
        if !scene.window_focused
            || scene.fullscreen_cutscene
            || self.state.pending
            || self.comic.is_some()
            || self.worldmap.is_some()
            || self.fullscreen_result()
            || self.war.blocked()
            || (self.war.joined() && !self.pad.editing() && self.war_covered())
            || GetStateCashShop(ui)
            || ui.options.hidden
        {
            return None;
        }
        match self.state.page {
            Page::Town => {
                let town = self.town.as_ref()?;
                if town.object_scene.observer
                    || town.showing_cutscene()
                    || scene.path != town.map_path
                {
                    return None;
                }
                Some(if self.pvp.waiting() {
                    Mode::Waiting
                } else {
                    Mode::Town
                })
            }
            Page::Dungeon => {
                let room = self.dungeon.as_ref()?;
                if !room.ready() || scene.path != room.world.map_path {
                    return None;
                }
                let job = self.state.characters.get(self.state.selected?)?.job;
                job::playable(job).then(|| {
                    if scene.touch_war.as_ref().and_then(|w| w.scores)
                        .is_some_and(|r| !scene.touch_clear_of_controls(r))
                    {
                        // 自定义按键占满可用区时，在玩家查看成绩期间撤下手柄，点面板即恢复。
                        Mode::Idle
                    } else if let Some(mode) = room.war_touch_mode(job) {
                        mode
                    } else if room.pvp_waiting() {
                        Mode::Reserve(job)
                    } else {
                        Mode::Battle(job)
                    }
                })
            }
            _ => None,
        }
    }

    /// 共用角色的业务输入门。普通窗口只拦截自身命中区，模态对话仍保留教学实操许可。
    pub(super) fn touch_blocked(&self, scene: &Scene) -> bool {
        let ui = &self.game_ui;
        if scene.is_editing()
            || scene.open_combo.is_some()
            || self.state.modal.is_some()
            || self.party.blocked()
            || self.pvp.blocked()
            || self.war.blocked()
            || ui.chatting.editing()
            || ui.options.captures_keys()
            || !ui.manager.accepts_gameplay_input()
        {
            return true;
        }
        match self.state.page {
            Page::Town => scene.modal_start != 0 || ui.npc_active(),
            Page::Dungeon => self.dungeon.as_ref().is_none_or(|room| {
                room.choosing_loot()
                    || ui.dungeon_input_blocked(room.tutorial())
                    // 实操许可由副本判断，后开的模态层会清除教学覆盖区，避免向下穿透。
                    || (scene.modal_start != 0 && scene.tutorial_cover.is_none())
            }),
            _ => true,
        }
    }

    /// 使用本帧视口同时更新绘制原点和圆形命中区。
    pub(super) fn sync_touch_layout(&mut self, scene: &Scene) {
        let mode = self.touch_mode(scene);
        let blocked = mode.is_none() || self.touch_blocked(scene);
        let job = self
            .state
            .selected
            .and_then(|i| self.state.characters.get(i))
            .map_or(0, |c| c.job);
        self.pad.prepare(scene, mode, blocked, job);
        if (matches!(mode, Some(Mode::Battle(_))) || self.pad.editing())
            && let Some(active) = self.active.as_mut()
        {
            let (order, geometry) = self.pad.ring_layout();
            self.pad.rings.sync(
                &mut active.player,
                self.game_ui.hud.extended_skill_slots,
                order,
                geometry,
            );
            self.pad.sync_context(
                scene, &mut active.player, self.game_ui.hud.extended_skill_slots,
            );
            let pet = self.dungeon.as_ref().and_then(|room| {
                room.creature_key(active, &self.game_ui.data)
            });
            self.pad.sync_creature(pet);
            self.pad.feedback();
        }
    }

    /// 在公共指令采样之前缓存本帧触点，同一事件只消费一次。
    pub(super) fn sample_touch(&mut self, scene: &Scene) {
        self.sync_touch_layout(scene);
        if let Some(room) = &self.dungeon && room.can_request_self_revival()
            && self.pad.take_revival_attack()
        {
            self.request_revival(room.revival_seat());
        }
        let mut input = self.pad.sample();
        if let Some(town) = &mut self.town {
            town.touch_input = if self.state.page == Page::Town {
                std::mem::take(&mut input)
            } else {
                Default::default()
            };
        }
        if let Some(room) = &mut self.dungeon {
            room.touch_input = if self.state.page == Page::Dungeon {
                input
            } else {
                Default::default()
            };
        }
    }
}

/// 离屏事件使用画布逻辑坐标，负数表示宽屏左边延展出来的可见区域。
pub(super) fn replay(
    flow: &mut CharacterFlow,
    mouse: &mut Option<u64>,
    scene: &mut Scene,
    font: &mut Font,
    event: &serde_json::Value,
) -> Result<()> {
    let id = event["id"].as_u64().context("missing touch id")?;
    let phase = match event["phase"].as_str() {
        Some("start") => TouchPhase::Started,
        Some("move") => TouchPhase::Moved,
        Some("end") => TouchPhase::Ended,
        Some("cancel") => TouchPhase::Cancelled,
        _ => anyhow::bail!("unknown touch phase"),
    };
    let point = Some([
        serde_json::from_value(event["x"].clone())?,
        serde_json::from_value(event["y"].clone())?,
    ]);
    if !flow.game_touch(scene, font, mouse.is_none(), id, phase, point)? {
        touch_pad::pointer(mouse, scene, font, id, phase, point)?;
    }
    Ok(())
}
