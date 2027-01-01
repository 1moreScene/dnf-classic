//! 练习决斗的扩展设置只保留到退房。角色、地图、战斗对象独立于等待室。
use super::*;
use crate::game_ui::options;
use dnf_protocol::{nudp::RESEND_MS, pvp::PvpRoomInfo};

// 角色公共入口依次接收浮空、倒地、站立、硬直和回避。菜单按平推到倒地的顺序排版。
const SWITCHES: [(usize, &str, &str); 5] = [
    (2, "practice:standing", "站立保护"),
    (0, "practice:air", "浮空保护"),
    (1, "practice:down", "倒地保护"),
    (3, "practice:recovery", "硬直保护"),
    (4, "practice:stuck", "回避率保护"),
];
const SLIDER: &str = "practice:delay";

#[derive(Clone, Copy)]
pub(super) struct Settings {
    protection: [bool; 5],
    pub(super) delay_ms: u32,
}

impl Default for Settings {
    /// 首次进入与正式场的五项受击规则一致，模拟延迟从零开始。
    fn default() -> Self {
        Self {
            protection: [true; 5],
            delay_ms: 0,
        }
    }
}

/// 取游戏选项原音量滑杆范围，数值上限和现有本机决斗延迟共用 NUDP 重传周期。
fn track(assets: &Assets) -> Result<i32> {
    let width = assets.option_sd.int("volume r edge")? - assets.option_sd.int("volume l edge")?;
    ensure!(width > 0, "invalid volume track");
    Ok(width)
}

impl CharacterFlow {
    /// 右边沿留给原训练菜单，扩展面板沿用窗口九宫格、复选框和游戏设置滑杆。
    pub(super) fn draw_practice_options(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        left: i32,
    ) -> Result<[i32; 4]> {
        assets.mount_options()?;
        let width = track(assets)?;
        let w = width + options::THUMB_WIDTH + 32;
        let x = left - w - 4;
        let y = 90;
        let rect = [x, y, w, 208];
        layout::panel(scene, assets, "practice:panel", rect, layout::COMMON, 0)?;
        layout::panel(
            scene,
            assets,
            "practice:rules",
            [x + 9, y + 9, w - 18, 135],
            layout::COMMON,
            97,
        )?;
        let settings = self.pvp.practice_options;
        for (row, (index, key, label)) in SWITCHES.into_iter().enumerate() {
            let checked = settings.protection[index];
            let top = y + 19 + row as i32 * 25;
            let id = scene.add_control(
                Control::new(key, [x + 23, top], P::BasicCheckBox { checked })?,
                assets,
            )?;
            scene.set_size(id, [w - 46, 18])?;
            layout::text(
                scene,
                assets,
                font,
                &format!("{key}-label"),
                label,
                [x + 44, top + 1, w - 58, 16],
                if checked {
                    YELLOW
                } else {
                    [182, 170, 148, 255]
                },
            )?;
        }
        let value = format!("{} ms", settings.delay_ms);
        let size = font.width(&value)?;
        layout::text(
            scene,
            assets,
            font,
            "practice:delay-label",
            "模拟延迟",
            [x + 17, y + 152, w - 34 - size, 16],
            YELLOW,
        )?;
        layout::text(
            scene,
            assets,
            font,
            "practice:delay-value",
            &value,
            [x + w - size - 17, y + 152, size, 16],
            [255; 4],
        )?;
        let offset = (settings.delay_ms * width as u32 + RESEND_MS / 2) / RESEND_MS;
        options::draw_slider(
            scene,
            assets,
            SLIDER,
            [x + 16, y + 175],
            width,
            offset as i32,
        )?;
        Ok(rect)
    }

    /// 点击及拖动共用滑块中心。菜单展开时只调整当前练习局，不触碰开发版网络延迟。
    pub(super) fn practice_options_events(
        &mut self,
        events: &[crate::scene::UiEvent],
        scene: &Scene,
        assets: &Assets,
    ) -> Result<bool> {
        if !self.pvp.practicing()
            || self.state.pending
            || self.pvp.in_battle() && !self.pvp.practice_expanded()
        {
            return Ok(false);
        }
        let settings = &mut self.pvp.practice_options;
        let mut handled = false;
        let mut slider = scene
            .pressed
            .map(|(id, _)| id)
            .filter(|&i| i >= scene.modal_start && scene.document().controls[i].name == SLIDER);
        for e in events {
            if e.control.index() < scene.modal_start {
                continue;
            }
            match e.kind {
                EventKind::Checked(checked) => {
                    if let Some(&(index, _, _)) = SWITCHES.iter().find(|v| e.name == v.1) {
                        settings.protection[index] = checked;
                        handled = true;
                    }
                }
                EventKind::Clicked if e.name == SLIDER => slider = Some(e.control.index()),
                _ => {}
            }
        }
        if let Some(id) = slider
            && let Some([px, _]) = scene.pointer
        {
            let width = track(assets)?;
            let dx = (px - scene.states[id].position[0] - options::THUMB_WIDTH / 2).clamp(0, width);
            settings.delay_ms = (dx as u32 * RESEND_MS + width as u32 / 2) / width as u32;
            handled = true;
        }
        if handled {
            if let (Some(battle), Some(actor)) = (&mut self.dungeon, &mut self.active) {
                battle.practice_settings(actor, settings.protection, settings.delay_ms)?;
            }
            self.dirty = true;
        }
        Ok(handled)
    }

    /// A9BBF5…A9BC30 不发送普通开战命令。先装好双方与地图，再替换正在使用的场景。
    pub(super) fn start_pvp_practice(
        &mut self,
        assets: &mut Assets,
        scene: &Scene,
        info: PvpRoomInfo,
        map: u16,
        ai: u32,
        active: bool,
    ) -> Result<()> {
        ensure!(
            info.practice() && self.pvp.practicing(),
            "not a practice room"
        );
        let entry = self
            .pvp
            .practice_entry()
            .or_else(|| self.town.as_ref().map(|town| &town.entry))
            .context("missing practice return location")?
            .clone();
        let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
        if self.maps.is_none() {
            self.maps = Some(MapCatalog::load(&assets.pvf)?);
        }
        let maps = self.maps.as_ref().context("missing PVP maps")?;
        let (_, mut actor) = self.training_actor(assets, now)?;
        actor.player.usage.has_inventory = false;
        let mut battle = DungeonScene::load_pvp(
            assets,
            maps,
            &mut actor,
            &self.party.characters,
            &self.game_ui.data,
            info,
            map,
            0,
            now as i32,
        )?;
        battle.install_practice(assets, maps, &mut actor, ai, active, now as i32)?;
        let settings = self.pvp.practice_options;
        battle.practice_settings(&mut actor, settings.protection, settings.delay_ms)?;
        // 同一 MAP 的场景重建保留 elapsed_ms。沿用当前时基，避免把切换前的时间重复计入。
        let same_map = scene.path == battle.world.map_path;
        if same_map && self.pvp.in_battle() && !self.pvp.practice_expanded() {
            battle.resume_practice(&mut actor, now as i32)?;
        }
        self.game_ui.clear_item_keys();
        self.pad.discard();
        self.active = Some(actor);
        self.dungeon = Some(battle);
        self.pvp.begin_practice(entry);
        self.game_ui.reopen_dungeon_map = false;
        self.enter_dungeon(now)?;
        if same_map {
            self.session_elapsed = now.wrapping_sub(scene.elapsed_ms);
        }
        Ok(())
    }

    /// B1B7D0 按原地图库和双方身份恢复出生区域，废弃上一次练习的抓取、物件及未到达的接触。
    pub(super) fn reset_practice_positions(
        &mut self,
        assets: &mut Assets,
        scene: &Scene,
    ) -> Result<()> {
        let (info, map, index, ai) = self
            .dungeon
            .as_ref()
            .and_then(DungeonScene::practice_round)
            .context("no practice round")?;
        self.start_pvp_practice(assets, scene, info, map, index, ai)
    }

    /// 结束练习后仍在单人房，继续选择对手或通过房间退出按钮离开。
    pub(super) fn end_pvp_practice(&mut self, assets: &mut Assets, scene: &Scene) -> Result<()> {
        let entry = self
            .pvp
            .end_practice()
            .context("no practice return location")?;
        self.game_ui.clear_item_keys();
        self.pad.discard();
        self.restore_pvp_waiting(assets, scene, entry)
    }
}
