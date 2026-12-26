//! 触屏只在本人能控制角色时显示。遮挡窗口优先获得输入，过场不残留方向和长按。
use super::{CharacterFlow, Controller, Page};
use crate::{
    font::Font,
    scene::Scene,
    touch_pad::{self, Layout, Mode},
};
use anyhow::{Context, Result};
use winit::event::TouchPhase;

impl CharacterFlow {
    /// 页面、业务窗口与角色状态共同决定触屏布局。教学实操沿用副本自己的输入许可。
    fn touch_mode(&self, scene: &Scene) -> Option<Mode> {
        let ui = &self.game_ui;
        if !scene.window_focused
            || scene.fullscreen_cutscene
            || scene.is_editing()
            || scene.open_combo.is_some()
            || self.state.pending
            || self.state.modal.is_some()
            || self.comic.is_some()
            || self.worldmap.is_some()
            || self.party.blocked()
            || self.pvp.blocked()
            || self.fullscreen_result()
            || ui.cash_open()
            || ui.chatting.editing()
            || ui.options.hidden
            || ui.options.captures_keys()
            || !ui.manager.accepts_gameplay_input()
            || ui.manager.top().is_some()
        {
            return None;
        }
        match self.state.page {
            Page::Town => {
                let town = self.town.as_ref()?;
                if town.object_scene.observer
                    || town.showing_cutscene()
                    || scene.path != town.map_path
                    || ui.npc_active()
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
                if !room.ready()
                    || room.choosing_loot()
                    || scene.path != room.world.map_path
                    || ui.dungeon_input_blocked(room.tutorial())
                {
                    return None;
                }
                let job = self.state.characters.get(self.state.selected?)?.job;
                (job < 6).then_some(Mode::Battle(job))
            }
            _ => None,
        }
    }

    /// 使用本帧视口同时更新绘制原点和圆形命中区。
    pub(super) fn sync_touch_layout(&mut self, scene: &Scene) {
        self.pad
            .layout(self.touch_mode(scene).map(|mode| Layout::new(scene, mode)));
    }

    /// 在公共指令采样之前缓存本帧触点，同一事件只消费一次。
    pub(super) fn sample_touch(&mut self, scene: &Scene) {
        self.sync_touch_layout(scene);
        let input = self.pad.sample();
        if let Some(town) = &mut self.town {
            town.touch_input = if self.state.page == Page::Town {
                input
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
