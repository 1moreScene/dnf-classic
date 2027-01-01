//! 从风振进入本机修炼。频道仍在城镇，练习不使用地下城命令和队伍对等包。
use super::*;
use crate::{
    active_character::ActiveCharacter,
    game_ui::training::{Action, Training},
};

use crate::assets::PreparedManifest;

struct Resources {
    maps: Option<MapCatalog>,
    manifests: Vec<PreparedManifest>,
}

#[derive(Default)]
pub(super) struct Preparation {
    worker: Option<std::thread::JoinHandle<Result<Resources>>>,
    ready: bool,
    pub(super) entering: bool,
}

impl Preparation {
    /// 离开当前角色时撤销入场意图。预读的清单和地图与角色无关，可供下一个角色复用。
    pub(super) fn cancel(&mut self) {
        self.entering = false;
    }

    /// 选择道场后并行读取地图目录、场景和怪物。后台只读共享的 Script.pvf，不复制整份档案。
    fn begin(&mut self, assets: &Assets, need_maps: bool) -> Result<()> {
        if self.ready || self.worker.is_some() {
            return Ok(());
        }
        let [map, battle] = DungeonScene::training_manifests(assets);
        if !need_maps && map.is_empty() && battle.is_empty() {
            self.ready = true;
            return Ok(());
        }
        let root = assets.root.clone();
        let pvf = assets.pvf.clone();
        self.worker = Some(
            std::thread::Builder::new()
                .name("training-resources".into())
                .spawn(move || {
                    let read = |names: Vec<&str>| {
                        names
                            .into_iter()
                            .map(|name| PreparedManifest::read(&root, name))
                            .collect::<Result<Vec<_>>>()
                    };
                    std::thread::scope(|scope| {
                        // 两组清单只读各自的文件，提交时保持原来的挂载次序。
                        let stage = scope.spawn(|| read(map));
                        let combat = scope.spawn(|| read(battle));
                        let maps = need_maps.then(|| MapCatalog::load(&pvf)).transpose()?;
                        let mut manifests = stage
                            .join()
                            .map_err(|_| anyhow::anyhow!("loading training maps"))??;
                        manifests.extend(
                            combat
                                .join()
                                .map_err(|_| anyhow::anyhow!("loading training combat"))??,
                        );
                        Ok(Resources { maps, manifests })
                    })
                })?,
        );
        Ok(())
    }

    /// 只接收已完成的结果，等待期间城镇正常绘制和收包。
    fn poll(&mut self, assets: &mut Assets, maps: &mut Option<MapCatalog>) -> Result<()> {
        if self.worker.as_ref().is_some_and(|job| job.is_finished()) {
            let job = self.worker.take().context("missing resource worker")?;
            let loaded = job
                .join()
                .map_err(|_| anyhow::anyhow!("training resource worker stopped"))??;
            if maps.is_none() {
                *maps = loaded.maps;
            }
            for manifest in loaded.manifests {
                assets.install_manifest(manifest)?;
            }
            self.ready = true;
        }
        Ok(())
    }
}

pub(super) struct Session {
    pub ui: Training,
    return_at: dnf_protocol::town::AreaState,
    town_cool_times: dnf_game::character::item_cool_time::StackableCoolTimes,
    town_effects: BTreeMap<u32, i32>,
    next_id: u16,
    start: Option<u64>,
    pub elapsed: u64,
    pending: Option<Action>,
    held: [bool; 2],
}

impl Session {
    /// 失去焦点时丢弃待触发的快捷键。
    pub(super) fn reset_keys(&mut self) {
        self.held = [false; 2];
        self.pending = None;
    }

    /// Ins 和 Del 每次按下只处理一次，关闭快捷键后交回角色键位。
    pub fn shortcut(&mut self, key: &str, down: bool) -> bool {
        let (i, action) = match key {
            "Insert" => (0, Action::Summon),
            "Delete" => (1, Action::Clear),
            _ => return false,
        };
        if !down {
            self.held[i] = false;
            return false;
        }
        if !self.ui.shortcuts {
            return false;
        }
        if !self.held[i] {
            self.pending = Some(action);
        }
        self.held[i] = true;
        true
    }

    /// 未被其他窗口占用的返回键先收子面板，收起后让系统菜单继续处理。
    pub(super) fn escape(&mut self) -> bool {
        if self.ui.conditions {
            self.ui.conditions = false;
        } else if self.ui.analysis {
            self.ui.analysis = false;
        } else if self.ui.expanded {
            self.ui.expanded = false;
        } else {
            return false;
        }
        true
    }

    /// 定时器到期后固定最后的成绩，下一次召唤重新计时。
    fn tick(&mut self, room: &mut DungeonScene, now: u64, audio: &mut crate::audio::SceneAudio) {
        if let Some(start) = self.start {
            self.elapsed = now.saturating_sub(start);
            if self.ui.mode == 2 && self.elapsed >= self.ui.limit_ms() {
                self.elapsed = self.ui.limit_ms();
                room.clear_training_targets(audio);
                self.ui.analysis = true;
                self.ui.conditions = false;
                self.start = None;
            }
        }
    }
}

impl CharacterFlow {
    /// 风振修炼和练习决斗都从角色会话重建装备、技能、快捷栏和保存的键位。
    pub(super) fn training_actor(
        &self,
        assets: &mut Assets,
        now: u64,
    ) -> Result<(Character, ActiveCharacter)> {
        let mut ch = self
            .state
            .selected
            .and_then(|i| self.state.characters.get(i))
            .context("missing practice character")?
            .clone();
        let mut actor =
            ActiveCharacter::enter_session(assets, &mut ch, &self.game_ui.data, now as i32)?;
        CNRDConfigFile::for_character(&assets.root, &self.account, &ch)
            .restore(&mut actor.player.runtime)?;
        actor.player.skill_environment.bindings =
            dnf_game::character::input::CharacterInputBindings::configured(
                &self.saved_options.keys,
                self.game_ui.hud.extended_skill_slots,
            );
        Ok((ch, actor))
    }

    /// 切换风振修炼地图时弃掉旧房间的技能对象。
    fn training_map(&mut self, assets: &mut Assets, scene: &Scene, id: u16) -> Result<()> {
        let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
        let (ch, mut actor) = self.training_actor(assets, now)?;
        let mut room = DungeonScene::load_training(
            assets,
            self.maps.as_ref().context("missing practice maps")?,
            &mut actor,
            ch,
            id,
            now as i32,
        )?;
        room.start_actor_clocks(&mut actor, now as i32)?;
        // 切图当帧仍持有旧 Scene，普通战斗更新要到下一帧才执行。先安装已有档位。
        if let Some(session) = &self.practice {
            room.training_character(&assets.pvf, &mut actor, &session.ui, now as i32)?;
            // 副本换房保留同一部位的冷却截止时刻，手动切场景也不重开计时。
            if let Some(previous) = &mut self.dungeon {
                room.equipment_cool_times = std::mem::take(&mut previous.equipment_cool_times);
            }
        }
        self.repeat_keys.clear();
        self.game_ui.clear_item_keys();
        self.pad.discard();
        self.active = Some(actor);
        self.dungeon = Some(room);
        self.town = None;
        self.session_elapsed = now;
        self.state.page = Page::Dungeon;
        self.dirty = true;
        Ok(())
    }

    /// 本地地图不改变区域记录，离开时恢复风振面前的实际坐标。
    fn start_training(&mut self, assets: &mut Assets, scene: &Scene) -> Result<()> {
        let town = self.town.as_ref().context("missing training entrance")?;
        let mut return_at = town.entry.clone();
        return_at.position = town.player.position().map(|p| p as u16);
        let ui = Training::load(
            assets,
            self.maps.as_ref().context("missing training maps")?,
            self.selected_level()?,
        )?;
        self.game_ui.close_npc()?;
        self.game_ui.manager.close_all()?;
        self.game_ui.manager.proc();
        self.party.close_town_windows();
        self.training_map(assets, scene, ui.map_id())?;
        self.practice = Some(Session {
            ui,
            return_at,
            town_cool_times: std::mem::take(&mut self.game_ui.stackable_cool_times),
            town_effects: self.game_ui.item_effects.clone(),
            next_id: 1,
            start: None,
            elapsed: 0,
            pending: None,
            held: [false; 2],
        });
        Ok(())
    }

    /// 面板按钮和系统菜单共用回城入口，换装与技能配置仍取当前角色的最新数据。
    pub(super) fn leave_training(&mut self, assets: &mut Assets, scene: &Scene) -> Result<()> {
        let saved = self.practice.take().context("missing training session")?;
        self.game_ui.item_effects = saved.town_effects;
        self.game_ui.clear_item_keys();
        self.pad.discard();
        self.restore_town(assets, scene, saved.return_at)?;
        self.game_ui.stackable_cool_times = saved.town_cool_times;
        Ok(())
    }

    /// 只有切换场景才中止旧场景的事件分派。普通窗口和快捷栏继续走副本的公共流程。
    pub(super) fn training_events(
        &mut self,
        assets: &mut Assets,
        scene: &mut Scene,
        events: &[crate::scene::UiEvent],
    ) -> Result<bool> {
        let at_master = self.state.page == Page::Town
            && self.worldmap.is_none()
            && self.game_ui.selected_npc() == Some(crate::game_ui::training::MASTER);
        if at_master
            && !self.state.pending
            && self.state.modal.is_none()
            && !self.party.blocked()
            && !self.game_ui.options.modal()
            && self.game_ui.training_selected(scene, events)
        {
            self.training_load.begin(assets, self.maps.is_none())?;
            self.training_load.entering = true;
            self.waiting_cursor = true;
            self.dirty = true;
        }
        if self.training_load.entering {
            if !at_master || self.state.modal.is_some() || self.party.blocked() {
                self.training_load.cancel();
                self.waiting_cursor = false;
                self.dirty = true;
                return Ok(false);
            }
            self.training_load.poll(assets, &mut self.maps)?;
            if self.training_load.ready && !self.state.pending {
                self.training_load.cancel();
                self.waiting_cursor = false;
                self.start_training(assets, scene)?;
            }
            return Ok(true);
        }
        if self.state.pending || self.state.modal.is_some() {
            return Ok(false);
        }
        let Some(session) = &mut self.practice else {
            return Ok(false);
        };
        let Some(room) = &mut self.dungeon else {
            return Ok(false);
        };
        let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
        session.tick(room, now, &mut scene.audio);
        let action = events
            .iter()
            .find_map(|e| session.ui.event(e))
            .or(session.pending.take());
        if let Some(action) = action {
            self.dirty = true;
            match action {
                Action::Return => {
                    self.leave_training(assets, scene)?;
                    return Ok(true);
                }
                Action::Apply => {
                    let map = session.ui.map_id();
                    if room.training_map_id() != Some(map) {
                        session.start = None;
                        session.elapsed = 0;
                        session.next_id = 1;
                        session.ui.conditions = false;
                        self.training_map(assets, scene, map)?;
                        return Ok(true);
                    }
                }
                Action::Summon => {
                    if session.start.is_none() {
                        session.start = Some(now);
                        session.elapsed = 0;
                        room.analysis = Default::default();
                    }
                    let active = self.active.as_ref().context("missing training player")?;
                    room.summon_target(
                        assets,
                        active,
                        &mut session.ui,
                        session.next_id,
                        now as i32,
                    )?;
                    session.next_id = session.next_id.checked_add(1).unwrap_or(1);
                }
                Action::Clear => {
                    room.clear_training_targets(&mut scene.audio);
                    session.start = None;
                    session.elapsed = 0;
                    room.analysis = Default::default();
                }
                Action::Refresh => {}
            }
        }
        Ok(false)
    }
}
