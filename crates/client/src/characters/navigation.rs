//! 导航只分派已经命中的命令，网络请求沿用各窗口原有的会话入口。
use super::{CharacterFlow, Page, Request};
use crate::{
    assets::Assets,
    game_ui::navigation::Menu,
    scene::{Scene, UiEvent},
};
use anyhow::Result;

impl CharacterFlow {
    /// A4E930 按组与行检查可用性，再执行一次并隐藏菜单。
    pub(super) fn navigation_click(
        &mut self,
        menu: Menu,
        event: &UiEvent,
        scene: &mut Scene,
        assets: &mut Assets,
    ) -> Result<()> {
        let name = event.name.as_str();
        let dungeon = self.state.page == Page::Dungeon;
        if name.ends_with(":dismiss")
            && scene
                .pointer
                .is_some_and(|p| crate::input::contains(menu.screen_rect(scene), p))
        {
            return Ok(());
        }
        if !name.ends_with(":dismiss") && !menu.enabled(name, &self.game_ui, dungeon) {
            return Ok(());
        }
        self.game_ui.options.menu = None;
        self.navigation_command(name, scene, assets)
    }

    /// 点击与账号键位共用同一个窗口或会话请求。
    pub(super) fn navigation_command(
        &mut self,
        name: &str,
        scene: &mut Scene,
        assets: &mut Assets,
    ) -> Result<()> {
        self.dirty = true;
        if name != "myinfo:map" && let Some(town) = &mut self.town {
            town.clear_input();
        }
        match name {
            "contents:war" if self.war_store_open() => {
                self.state.modal = Some(super::Modal::Notice {
                    message: assets.strings.getStr(1901)?.to_owned(),
                });
            }
            "contents:war" => self.open_war(),
            "system:town" if self.war.joined() => self.leave_war()?,
            "myinfo:map" if self.war.joined() => {}
            "contents:auction" => self.game_ui.toggle_auction(assets, &mut self.state.modal)?,
            "contents:pvp" => self.send_pvp(dnf_protocol::pvp::Command::Channels)?,
            "system:town" if self.pvp.in_battle() && self.pvp.practicing() => {
                self.end_pvp_practice(assets, scene)?;
            }
            "system:town" if self.pvp.in_battle() => self.pvp_action("close")?,
            "myinfo:map" if self.pvp.in_battle() => {}
            "system:town" if self.practice.is_some() => self.leave_training(assets, scene)?,
            "system:town" => self.send(Request::GiveupGame)?,
            "system:character" => self.send(Request::Return)?,
            "system:channel" => {
                self.channels.open_after_roster = true;
                self.send(Request::Return)?;
            }
            "system:exit" => self.state.close_requested = true,
            "community:party" => self.party.toggle_list(),
            "community:mail" => {
                self.game_ui
                    .open_mail(assets, self.state.channel.as_ref())?;
                self.send(Request::Mail(dnf_protocol::mail::Request::Open))?;
            }
            "myinfo:map" => {
                if let Some(room) = &self.dungeon {
                    self.game_ui.toggle_dungeon_map(room)?;
                } else if self.town.is_some() {
                    self.game_ui.toggle_town_map(assets)?;
                }
            }
            _ if name.ends_with(":dismiss") => {}
            _ => self.game_ui.open_navigation(name, assets, scene.npc_job)?,
        }
        Ok(())
    }
}
