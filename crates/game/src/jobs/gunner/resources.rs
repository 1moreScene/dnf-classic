//! 装配角色技能与场景覆盖段的资源，保持已登记动作和物件的所有权。
use super::{
    Actions, launcher_satellite,
    mechanic::gseries::{CORONA, RAPTOR, THUNDER},
    spitfire_squad,
};
use crate::{
    character::runtime::CharacterRuntime,
    global::skill::{GetSkill, GetSkillLevel},
    jobs::{BasicJob, at_gunner, player::PlayerEffects},
};
use anyhow::Result;
use dnf_pvf::Archive;

impl Actions {
    /// 场景重读和完整学习均在等级修正后装配弹药附层及双枪；重读不重新创建本职的其他动作。
    pub(in crate::jobs) fn reload_equipment(
        &mut self,
        archive: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        female: bool,
    ) -> Result<()> {
        super::ammo::load(archive, r, fx, female)?;
        if female && self.twin.is_none() && GetSkillLevel(&r.skills, at_gunner::at_ranger::ID) > 0 {
            self.twin = Some(Box::new(at_gunner::at_ranger::TwinGunblade::load(
                archive, r, fx,
            )?));
        }
        Ok(())
    }

    /// 完整学习按原顺序补装资源。部分动作只检查技能实例是否存在，其余仍要求生效等级为正。
    pub(in crate::jobs) fn load_skills(
        &mut self,
        archive: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        job: BasicJob,
        weapon_loaded: bool,
    ) -> Result<()> {
        let female = job == BasicJob::AtGunner;
        if weapon_loaded {
            self.reload_equipment(archive, r, fx, female)?;
        }
        // 首次学会 G 系才装载六个 OBJ 和 G1.ptl。刷新技能、装备时保持当前机体与计时器。
        if weapon_loaded
            && self.gseries.is_none()
            && [CORONA, THUNDER, RAPTOR]
                .into_iter()
                .any(|id| GetSkillLevel(&r.skills, id) > 0)
        {
            self.gseries = Some(Box::new(super::mechanic::gseries::GSeries::load(
                archive, female,
            )?));
        }
        // 没有学会 96 的角色无需分配 22269 的 69 个动作、子弹、烟迹和锁定贴图。
        if female
            && self.at_mechanic.is_none()
            && GetSkillLevel(&r.skills, at_gunner::at_mechanic::G0) > 0
        {
            self.at_mechanic = Some(Box::new(at_gunner::at_mechanic::AtMechanic::load(
                archive, r,
            )?));
        }
        if job == BasicJob::Gunner {
            self.load_awakening(archive, r)?;
        }
        if job == BasicJob::Gunner
            && self.satellite.is_none()
            && [launcher_satellite::LASER, launcher_satellite::RADAR]
                .into_iter()
                .any(|id| GetSkill(&r.skills, id).is_some())
        {
            self.satellite = Some(super::launcher_satellite::Satellite::load(archive, r, fx)?);
        }
        if GetSkill(&r.skills, spitfire_squad::CROSS).is_some()
            || (job == BasicJob::Gunner && GetSkill(&r.skills, spitfire_squad::ROSE).is_some())
        {
            if self.spitfire_squad.is_none() {
                self.spitfire_squad =
                    Some(super::spitfire_squad::Squad::load(archive, r, fx, female)?);
            }
            if job == BasicJob::Gunner
                && let Some(s) = &mut self.spitfire_squad
            {
                s.learn(archive, r, fx)?;
            }
        }
        if female
            && self.at_launcher.is_none()
            && GetSkillLevel(&r.skills, at_gunner::at_launcher::SKILL) > 0
        {
            self.at_launcher = Some(at_gunner::at_launcher::AncientTrigger::load(archive, r)?);
        }
        if female
            && self.emp_storm.is_none()
            && GetSkillLevel(&r.skills, at_gunner::at_spitfire::EMP) > 0
        {
            self.emp_storm = Some(at_gunner::at_spitfire::EmpStorm::load(archive)?);
        }
        if female
            && self.veiled_cut.is_none()
            && GetSkill(&r.skills, at_gunner::at_ranger_cut::SKILL).is_some()
        {
            self.veiled_cut = Some(at_gunner::at_ranger_cut::VeiledCut::load(archive)?);
        }

        Ok(())
    }
}
