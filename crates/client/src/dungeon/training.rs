//! 单人修炼使用副本首房的场景和通行区。场地保留地下城角色和装备数值。
use dnf_game::global::object::{GetDirection, GetMapIndex};
use super::*;
use crate::game_ui::training::Training;
use dnf_game::character::movement::MovementDirection;

impl DungeonScene {
    /// 后台预读与实际装载共用相同的战斗清单，新增图集只在原装载处登记。
    pub(crate) fn training_manifests(assets: &Assets) -> [Vec<&'static str>; 2] {
        let map = assets.missing_manifests(&[SHARED_MAP_RESOURCES, MAP_RESOURCES]);
        let mut battle = assets.missing_manifests(&[
            BATTLE_RESOURCES,
            combat::COMBAT_RESOURCES,
            &["town-area-resources.json", "passive-special-resources.json"],
        ]);
        battle.retain(|name| !map.contains(name));
        [map, battle]
    }

    /// 没有迷宫、没有决斗席位的本地练习场不进入频道结算。
    pub(crate) fn training(&self) -> bool {
        self.entry.is_arena() && self.pvp.is_none()
    }

    /// 用 MAP 的通行区安置角色，沿用普通战斗地图的预载与宽屏处理。
    pub(crate) fn load_training(
        assets: &mut Assets,
        catalog: &MapCatalog,
        active: &mut ActiveCharacter,
        character: Character,
        map_id: u16,
        now: i32,
    ) -> Result<Self> {
        // 角色只在这张练习地图内存在。沿用无库存的技能使用路径，保留无色技通知及 MP 消耗。
        active.player.usage.has_inventory = false;
        MapScene::mount_dungeon(assets)?;
        let map = catalog.maps.get(&map_id).context("missing practice map")?;
        // 只保留地形、场景动画和音乐，房门、可破坏物和任务机关不进入练习场。
        let mut stage = map.map.clone();
        stage.passive_objects.clear();
        stage.dungeon.special_passive_objects.clear();
        let mut world = MapScene::load(assets, map.path.clone(), stage, vec![], None)?;
        if crate::town::mobile::active() {
            world.enable_mobile_view(assets)?;
            world.prepare_trimmed_backdrop(assets)?;
        }
        // 练习从场地中部开始，避开原来靠近出口或底部快捷栏的入场点。实际落点由地图通行检查修正。
        let [w, h] = active.player.runtime.footprint;
        let middle = world.collision_map().tiles.len() as i32 * crate::town::TILE_WIDTH / 2;
        let area = [
            middle - w / 2,
            crate::town::WORLD_Y_OFFSET * 2 - h / 2,
            w,
            h,
        ];
        let entry = DungeonEntry::training(
            map_id,
            world.collision_map().clone(),
            area,
            character.level,
            world.shadow_type,
        );
        Self::load_battle(
            assets,
            entry,
            catalog,
            active,
            character,
            now,
            0,
            Some((None, world)),
        )
    }

    /// 返回已经装入的房间编号，区分下拉框预选与生效的地图。
    pub(crate) fn training_map_id(&self) -> Option<u16> {
        self.entry.room().map(|r| GetMapIndex(r))
    }

    /// 当前面板仅决定新对象的模板、等级、类型和出生生命，已在场的对象保持原值。
    pub(crate) fn summon_target(
        &mut self,
        assets: &Assets,
        active: &ActiveCharacter,
        ui: &mut Training,
        uid: u16,
        now: i32,
    ) -> Result<()> {
        ensure!(self.training(), "training target outside practice");
        let room = self.entry.room().context("missing practice room")?;
        let player = &active.player.runtime;
        let [x, y, _] = player.position();
        let step = if GetDirection(&player.resources) == MovementDirection::Left {
            -player.footprint[0]
        } else {
            player.footprint[0]
        };
        let target = self.combat.battle.spawn_training_monster(
            &assets.pvf,
            room,
            ui.target(uid),
            [x, y],
            step,
            now,
        )?;
        target.configure_training(ui.conditions(), ui.health_percent());
        if let Some(status) = ui.status {
            target.training_status(player, status, now)?;
            // 仅成功安装后消耗下一次召唤的选择，已有对象继续持有各自的异常槽。
            ui.status = None;
        }
        Ok(())
    }

    /// 清除敌方目标及头顶气泡、屏幕血条，保留角色和我方召唤物。
    pub(crate) fn clear_training_targets(&mut self, audio: &mut crate::audio::SceneAudio) {
        self.clear_hostile_targets(audio);
    }

    /// 训练清场和战场休战清理相同的怪物表现和目标，保留我方召唤物。
    pub(super) fn clear_hostile_targets(&mut self, audio: &mut crate::audio::SceneAudio) {
        // 清场不经过死亡动画，不会再由怪物提交停止命令。注销时只回收本实例一次。
        self.combat.battle.monsters.retain(|m| {
            if m.hostile {
                audio.stop_monster(m.identity());
            }
            !m.hostile
        });
        self.combat.battle.target_hit = None;
        self.combat.monster_balloons.clear();
        self.combat.gauge = None;
    }

    /// 练习时使用当前装备、属性和技能的上限，死亡后在本地恢复。
    pub(crate) fn training_character(
        &mut self,
        pvf: &dnf_pvf::Archive,
        actor: &mut ActiveCharacter,
        ui: &Training,
        wall: i32,
    ) -> Result<()> {
        if actor
            .projection
            .sync_training(&mut actor.player.runtime.attributes, ui.bonuses())?
        {
            actor.player.on_attributes_changed(true, false)?;
        }
        if actor.player.runtime.hp.dead {
            self.status_hud.reset_life();
            // 本地练习没有频道通知，优先消费本场临时药效，再沿用普通练习的自动重置。
            if actor.effects.holy_blessing_remaining(actor.player.runtime.resources.now_ms).is_some() {
                actor.revive_in_dungeon(pvf, self.revival.blast()?, self.local_seat.unwrap_or_default(), 3)?;
            } else {
                actor.player.revive(1)?;
            }
        }
        if ui.hp != 0 || ui.mp != 0 {
            let [hp, mp] = actor.status().gauges()?;
            if ui.hp != 0 {
                actor
                    .player
                    .runtime
                    .assign_hp(Training::gauge_value(hp.maximum, ui.hp), true);
            }
            if ui.mp != 0 {
                actor.player.usage.mp.value = Training::gauge_value(mp.maximum, ui.mp);
            }
        }
        if ui.cooldown {
            for skill in actor.player.runtime.skills.skills.values_mut() {
                skill.resetCurrentCoolTime(wall);
            }
        }
        for m in &mut self.combat.battle.monsters {
            m.training_rates(ui.critical, ui.accuracy);
        }
        Ok(())
    }

    /// 本机修炼和练习决斗共用本地回送。消耗、耐久、掉落和命中不发往频道或其他队员。
    pub(crate) fn finish_training_frame(
        &mut self,
        actor: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        if self.materials.take_request().is_some() {
            self.material_result(actor, pvf, true)?;
        }
        let mut packets = actor.drain_notifications();
        packets.append(&mut self.outgoing);
        self.submit_frame(actor, &mut packets)?;
        self.commands.clear();
        // 训练没有自然换房，已结束死亡表现的地图怪物不能长期占用模板、动画和身份。
        if self.training() { self.combat.battle.retire_training_targets(); }
        let states = &mut actor.player.runtime.resources.statuses;
        states.outgoing_shakes.clear();
        states.outgoing.clear();
        states.durability_requests.clear();
        Ok(())
    }
}

#[cfg(test)]
include!("training_test.rs");
