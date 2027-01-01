//! 离开当前房间或副本时依次清理和迁移物件。
use super::*;

impl PlayerCharacter {
    /// 停止当前房间的圣职者近战与抓取。换房时先解除持有，不能将已注销的对象身份交到下一房间。
    fn leave_priest_actions(&mut self, leaving: bool) -> Result<()> {
        for exit in crate::jobs::priest::Actions::SCENE_EXITS {
            if exit(&mut self.priest_actions, &mut self.runtime) {
                self.reset_to_standing()?;
            }
        }
        if leaving {
            crate::jobs::priest::evil::leave(&mut self.effects);
        }
        if self.priest_actions.clear_punch(&self.runtime, &mut self.skill_environment) {
            self.reset_to_standing()?;
        }
        Ok(())
    }

    /// 完整离开副本时同时清除装弹和投掷间隔。普通换房只保留装弹数。
    pub fn clear_object_effects(&mut self) -> Result<()> {
        self.priest_actions.leave_apparition(&mut self.runtime, &mut self.effects, true);
        self.leave_driver_scene(true)?;
        self.awakening_recipient = None;
        self.leave_priest_actions(true)?;
        self.objects.cancel_room_followers();
        self.gunner_actions.leave_scene(&mut self.runtime, &mut self.effects, &mut self.objects);
        if let Some(mage)=self.profession.mage_mut() {
            mage.clear_transformation(&mut self.runtime, &mut self.effects)?;
        }
        self.effects.camera_zoom = None;
        self.camera_return=None;
        self.effects.screen_animations.clear();
        if let Some(f) = self.profession.fighter_mut() {
            f.clear_object_effects(&mut self.runtime, &mut self.effects)?;
        }
        self.gunner_actions.reset_ordnance(&mut self.runtime, &mut self.effects, true);
        self.effects.recovery.clear();
        self.runtime.clear_object_effects()?;
        // 原 CommonSkills::clear 同时撤销未决的名单和复投，不将它们带进下次副本。
        if let Some(f) = self.profession.fighter_mut() {
            f.cancel_pending_buffs();
        }
        // 首房和决斗场将在此后重建实际属性，须先补回被清空的常驻行。
        self.refresh_job_passives();
        Ok(())
    }

    /// 5507D0 → 4EC6B0。塔内落点前退出旧动作，保留附加、技能和道具冷却。
    pub(crate) fn reset_tower_actor(&mut self, now: i32) -> Result<()> {
        let hp = self.runtime.hp.value;
        let mp = self.usage.mp.value;
        self.runtime.resources.now_ms = now;
        // 4BDB60 → +238 让两端都确认站立。旧的状态九可能已经失去抓取者。
        self.reset_to_standing()?;
        self.leave_driver_scene(true)?;
        self.runtime.end_floor_statuses()?;
        self.runtime.advance_defense_events(true)?;
        self.runtime.setEnableAttackBox(true);
        self.runtime.setEnableDamageBox(true);
        self.runtime.queue.setEnableChangeState(true);
        self.runtime.hit_enabled = true;
        self.runtime.skill_effects.ungrabbable = false;
        SetCustomDamageType(&mut self.runtime.resources.motions, None, now)?;
        self.held_impact = None;
        // 51F090 的单次场景动画与旧世界一同退出，持久附层由各自的附加状态管理。
        self.effects.following.clear();
        self.effects.stationary.clear();
        self.effects.flying.clear();
        self.effects.flying_objects.clear();
        self.effects.afterimages.clear();
        self.effects.recovery.clear();
        // 5507D0 后按重算的上限回写，不能用首层初始化覆盖上一层的损耗或恢复。
        self.refresh_attributes()?;
        self.runtime.assign_hp(hp, true);
        self.usage.mp.assign(mp.min(self.skill_environment.maximum_mp), true, &mut self.skill_environment);
        Ok(())
    }

    /// 房间物件销毁前先退出绑定旧目标或旧坐标的动作，角色与 APC 走同一清理路径。
    pub fn leave_room_objects(&mut self, now: i32) -> Result<()> {
        if self.priest_actions.leave_crusader_attack(&self.runtime) {
            self.reset_to_standing()?;
        }
        self.runtime.sync_baekho(false,now);
        self.awakening_recipient = None;
        if self.priest_actions.clear_blessings(&self.runtime, &mut self.effects) {
            self.reset_to_standing()?;
        }
        self.leave_priest_actions(false)?;
        if self.priest_actions.clear_exorcist(&self.runtime) {
            self.reset_to_standing()?;
        }
        self.objects.cancel_room_followers();
        if !self.runtime.hp.dead {
            self.objects.prepare_room_followers();
        }
        // 7012D0 → 7013FA 换房复位对等封印位，技能栏本人的 +338 保留，由 71AB36 再同步。
        self.runtime.skill_effects.overheat_sealed = false;
        if self.priest_actions.leave_apparition(&mut self.runtime, &mut self.effects, false) {
            self.reset_to_standing()?;
        }
        self.leave_driver_scene(false)?;
        for exit in crate::jobs::gunner::Actions::ROOM_EXITS {
            if exit(
                &mut self.gunner_actions, self.profession.gunner_mut(), &mut self.runtime,
                &mut self.skill_environment, &mut self.objects, &mut self.effects,
            )? {
                self.reset_to_standing()?;
            }
        }
        self.gunner_actions.leave_room_effects(&mut self.runtime, &mut self.effects);
        self.runtime.damage.brawler=Default::default();
        if let Some(f)=self.profession.fighter_mut(){f.leave_room_targets();}
        self.effects.camera_zoom=None;
        if let Some(f) = self.profession.fighter_mut() {
            f.leave_room_effects(&mut self.runtime, &mut self.skill_environment, &mut self.effects)?;
        }
        if self.priest_actions.casting(&self.runtime) {
            self.reset_to_standing()?;
        }
        if let Some(f) = self.profession.fighter_mut() {
            f.cancel_pending_buffs();
        }
        self.runtime.common_skills.leave_room();
        if let Some(mage) = self.profession.mage_mut()
            && mage.onEndMap_Mage(&mut self.runtime, &mut self.skill_environment, &mut self.effects, &mut self.objects)? {
            self.reset_to_standing()?;
        }
        if let Some(f) = self.profession.fighter_mut()
            && f.onEndMap_Fighter(&mut self.runtime, &mut self.skill_environment, &mut self.effects)? {
            self.reset_to_standing()?;
        }
        if let Some(f)=self.profession.fighter_mut() { f.finish_room_exit(&mut self.runtime); }
        if self.gunner_actions.onEndMap_Gunner(&mut self.runtime, &mut self.effects) {
            self.reset_to_standing()?;
        }
        self.effects.frame_afterimages=None;
        self.effects.flashes.clear();
        self.effects.screen_flashes.clear();
        self.effects.screen_animations.clear();
        self.effects.tails.clear();
        self.effects.bursts.clear();
        if let Profession::Swordman(s) = &self.profession && s.needs_room_exit(&self.runtime) {
            self.reset_to_standing()?;
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.onEndMap_Swordman(&mut self.runtime, &mut self.effects);
        }
        self.camera_return=None;
        if let Some(f)=self.profession.fighter_mut() { f.clear_room_projectiles(); }
        self.runtime.leave_room_objects(now)
    }
}
