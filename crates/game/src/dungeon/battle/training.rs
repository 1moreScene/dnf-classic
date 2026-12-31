//! 单人练习只设置怪物实例。普通 MAP、队伍、召唤物和决斗场不安装这些条件。
use crate::global::object::{IsBoss, IsNamed};
use super::*;

impl MapCatalog {
    /// 汇集所有 MAP 的精英、超级精英和领主，另收录 501350 识别的绿名模板。按 MOB 编号去重。
    pub fn training_targets(&self) -> Result<BTreeMap<u16, u8>> {
        let mut types = BTreeMap::<u16, u8>::new();
        for map in self.maps.values() {
            let rows = &map.map.dungeon;
            for row in rows.monsters.iter().chain(&rows.monster_condition) {
                let kind = map_monster_type(&row.monster_type.kind)?;
                if IsBoss(kind) || crate::combat::is_mob_champion(kind) {
                    let rank = types.entry(row.index.try_into()?).or_default();
                    *rank = (*rank).max(kind);
                }
            }
        }
        for &id in self
            .monster_resources
            .paths
            .keys()
            .filter(|&&id| IsNamed(id))
        {
            types.entry(id.try_into()?).or_insert(0);
        }
        Ok(types)
    }
}

impl Battle {
    /// 修炼道场的对手按 MAP 练习区域和 MOB 足迹落点，沿用动态地图怪物的等级、精英属性与控制权。
    pub fn spawn_training_monster(
        &mut self,
        pvf: &Archive,
        room: &Room,
        info: MapMonster,
        [px, py]: [i32; 2],
        step: i32,
        now: i32,
    ) -> Result<&mut Monster> {
        ensure!(
            self.monster_difficulty.dungeon_index.is_none() && self.monster_difficulty.basis > 0,
            "training inside dungeon"
        );
        ensure!(
            !self
                .monsters
                .iter()
                .any(|m| m.is_map_monster() && m.info.monster_unique_id == info.monster_unique_id),
            "duplicate training monster"
        );
        let seed = room
            .start
            .map_random_seed
            .wrapping_add(u32::from(info.monster_unique_id));
        let data = Template::load(
            pvf,
            &self.monster_resources.paths,
            &info,
            &self.tables,
            &self.monster_resources,
            Origin::Map(self.monster_difficulty, seed),
        )?;
        // 在当前朝向留出一个身位，出生区按脚底中心换算为外接矩形。
        let [w, h] = data.width;
        let area = [px + step + step.signum() * w - w / 2, py - h / 2, w, h];
        let [x, y] = room.spawn_seeded(seed, data.width, area)?;
        self.install_map_monster(data, info, [x, y, 0], now)?;
        self.monsters.last_mut().context("missing training target")
    }

    /// 已确认且动作结束的道场目标留到死亡特效取走后再释放。
    pub fn retire_training_targets(&mut self) {
        self.monsters
            .retain(|m| m.training.is_none() || !m.acknowledged || !m.death_ready());
    }
}

/// 被击条件来自道场面板。生命、状态、受击判定及防护在召唤时确定。
#[derive(Clone, Copy, Default, Debug)]
pub struct TrainingTarget {
    pub fixed: bool,
    pub ungrabbable: bool,
    pub unlimited_hp: bool,
    pub counter: bool,
    pub armor: bool,
    pub reaction: TrainingReaction,
    pub critical: bool,
    pub accurate: bool,
}

/// 基本使用原 ATK，浮空、倒地沿用公共受击动作的两个阶段。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum TrainingReaction {
    #[default]
    Normal,
    Airborne,
    Down,
}

impl Monster {
    /// 复用原类别变更、抓取许可和模板 HP，不修改共享模板及其技能。
    pub fn configure_training(&mut self, conditions: TrainingTarget, percent: u8) {
        if conditions.fixed {
            let position = self.position();
            self.data.display.change_category(
                &mut self.dynamic_display,
                &mut self.fixed_origin,
                position,
                24,
                true,
            );
        }
        if conditions.ungrabbable {
            crate::global::state::SetGrabable(&mut self.grab_disabled, false);
        }
        self.hp = (i64::from(self.max_hp()) * i64::from(percent.min(100)) / 100).max(1) as i32;
        self.training = Some(conditions);
    }

    /// 角色侧的暴击率和命中率随开关变化，已在场怪物的受击条件保持不变。
    pub fn training_rates(&mut self, critical: bool, accurate: bool) {
        if let Some(t) = &mut self.training {
            t.critical = critical;
            t.accurate = accurate;
        }
    }
}

impl Monster {
    /// 只在本地练习目标创建时调用，按怪物等级读取原异常参数，不发送施加状态的对等通知。
    pub fn training_status(
        &mut self,
        player: &crate::character::runtime::CharacterRuntime,
        kind: crate::character::active_status::ActiveStatus,
        now: i32,
    ) -> Result<()> {
        ensure!(self.training.is_some(), "status outside practice");
        let source = crate::character::active_status::ActiveStatusSource::character(player)?;
        let level = i32::from(self.info.monster_level);
        let states = self.monster_statuses(&player.resources.statuses);
        let slot = kind.parameters(&states.table, level, MONSTER);
        states.install_persistent_status(kind, &slot, source, now)
    }
}

#[cfg(test)]
include!("training_test.rs");
