//! 项目本机连发只向已有键盘分发入口提供按下与松开，不操作技能、物品或网络。
use crate::global::window::GetStateCashShop;
use super::*;
use dnf_game::input::keyboard_index;

// 用户指定每秒二十次，两个半周期分别交给角色采样按下与松开。
const PERIOD_MS: u64 = 50;

pub(super) type HeldKeys = BTreeMap<u16, HeldKey>;

pub(super) struct HeldKey {
    name: String,
    start: Option<u64>,
    down: bool,
}

impl HeldKey {
    /// 首次按下由平台立即派发。每帧至多翻转一次，卡顿时跳过已经过去的周期。
    fn advance(&mut self, now: u64) -> Option<bool> {
        let start = self.start.get_or_insert(now);
        let elapsed = now.saturating_sub(*start);
        if self.down && elapsed >= PERIOD_MS / 2 {
            self.down = false;
        } else if !self.down && elapsed >= PERIOD_MS {
            // 正常帧保留不足一个采样步的余量。若连下一次松键也已错过，从本帧重新计时。
            *start = if elapsed < PERIOD_MS + PERIOD_MS / 2 {
                *start + PERIOD_MS
            } else {
                now
            };
            self.down = true;
        } else {
            return None;
        }
        Some(self.down)
    }
}

impl CharacterFlow {
    /// 同时检查频道、房间及实际战场，禁止对等待、观战和结算中的角色合成按键。
    fn repeat_allowed(&self) -> bool {
        self.game_ui.options.repeat.enabled
            && self.game_keyboard()
            && self.active.is_some()
            && self.state.modal.is_none()
            && self.worldmap.is_none()
            && self.comic.is_none()
            && !self.party.blocked()
            && !self.game_ui.chatting.editing()
            && !self.game_ui.options.captures_keys()
            && !GetStateCashShop(&self.game_ui)
            && self.game_ui.manager.accepts_gameplay_input()
            && self.pvp_channel.is_none()
            && !self.pvp.showing_panel()
            && !self.pvp.in_battle()
            && !self.pvp.settling()
            && !self.pvp.blocked()
            && !self.war.joined() && !self.war.blocked()
            && !self.channels.duel(self.state.channel.as_ref())
            && match self.state.page {
                Page::Town => {
                    !self.game_ui.npc_active()
                        && self
                            .town
                            .as_ref()
                            .is_some_and(|town| !town.showing_cutscene())
                }
                Page::Dungeon => self.dungeon.as_ref().is_some_and(|room| {
                    room.pvp_room().is_none()
                        && room.ready()
                        && !room.fullscreen_result()
                        && !room.choosing_loot()
                        && !self.game_ui.dungeon_input_blocked(room.tutorial())
                }),
                _ => false,
            }
    }

    /// 仅真实设备沿能启动或停止计时。物理编号保留左右修饰键之分，动作仍走原改键映射。
    pub(super) fn track_repeat_key(&mut self, name: &str, down: bool) {
        let Some(id) = keyboard_index(name).and_then(|i| u16::try_from(i).ok()) else {
            return;
        };
        if !down {
            self.repeat_keys.remove(&id);
        } else if !self.state.pending
            && self.game_ui.options.repeat.keys.contains(&id)
            && self.repeat_allowed()
        {
            self.repeat_keys.entry(id).or_insert_with(|| HeldKey {
                name: name.to_owned(),
                start: None,
                down: true,
            });
        }
    }

    /// 在物品快捷栏和角色采样前分发。失去输入权后只清理按住状态，恢复时等待新按键。
    pub(super) fn advance_repeat_keys(&mut self, scene: &mut Scene, font: &mut Font, assets: &mut Assets) -> Result<()> {
        if self.repeat_keys.is_empty() {
            return Ok(());
        }
        let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
        let mut held = std::mem::take(&mut self.repeat_keys);
        let mut blocked = !scene.window_focused
            || scene.is_editing()
            || scene.is_composing()
            || scene.modal_start != 0
            || scene.fullscreen_cutscene
            || scene.dragged_item().is_some()
            || !self.repeat_allowed();
        // 使用物品等请求发出后会暂时停止角色采样。等待回执时不合成输入，松键照常生效。
        if !blocked && !self.state.pending {
            for key in held.values_mut() {
                if key.start.is_some_and(|t| now < t) {
                    blocked = true;
                    break;
                }
                if let Some(down) = key.advance(now)
                    && !self.key_state(&key.name, down)
                    && down
                {
                    self.key(&key.name, scene, font, assets)?;
                    // 一次快捷键可能已经打开聊天或菜单，后续键不得进入新控件。
                    if !self.repeat_allowed() || scene.is_editing() {
                        blocked = true;
                        break;
                    }
                    if self.state.pending {
                        break;
                    }
                }
            }
        }
        if blocked {
            for key in held.values().filter(|key| key.down) {
                self.key_state(&key.name, false);
            }
        } else {
            self.repeat_keys = held;
        }
        Ok(())
    }
}
