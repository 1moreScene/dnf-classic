//! 枪手快捷栏只预览已登记动作的续按、装填和蓄力；初次发动仍走公共仲裁。
use super::{
    Actions, Gunner, LAUNCHER_CANNON, NAPALM,
    mechanic::{commands, robots},
    ranger_rapid,
};
use crate::{
    character::{
        charge::SkillHold, player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime, skill_use::SkillShortcut,
    },
    global::{
        object::{GetObjectTime, GetState, getJob},
        skill::GetIntData,
    },
    jobs::at_gunner,
    passive_object::ObjectWorld,
    skill::CNRDSkill,
};

impl Actions {
    /// 56B360 已检查控制席、等级和允许位，只返回改变本次快捷键用途的职业分支。
    pub(in crate::jobs) fn shortcut(
        &self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        world: &ObjectWorld,
        gun: Option<&Gunner>,
        skill: &CNRDSkill,
        hold: Option<SkillHold>,
    ) -> Option<SkillShortcut> {
        let id = skill.index;
        // 703920、722D1B 触屏预览与输入都在已满时关闭新的设置，不中断本次蓄力。
        if self.ordnance.as_ref().is_some_and(|o| !o.can_set_robot())
            && super::mechanic::robots::SET_SKILLS.contains(&id)
        {
            return Some(SkillShortcut::Disabled);
        }
        // 724CB4 加农炮与发动入口共用手炮检查，切换武器后同步更新触屏快捷栏。
        if id == LAUNCHER_CANNON && gun.is_some() && hold.is_none() {
            return Some(SkillShortcut::Disabled);
        }
        // 726C34 缺少原机体时，桌面和触屏预览与实际 +78C 入口共用同一项检查。
        if id == at_gunner::at_mechanic::G0
            && getJob(env) == i32::from(crate::jobs::BasicJob::AtGunner.native_code())
            && self.g0_input_enabled(r, world) != Some(true)
        {
            return Some(SkillShortcut::Disabled);
        }
        if let Some(mode) = self
            .gseries
            .as_ref()
            .and_then(|g| g.shortcut(id, r.resources.now_ms, world))
        {
            return Some(mode);
        }
        if let Some(t) = &self.twin
            && let Some(action) = t.shortcut(r, id)
        {
            return Some(action);
        }
        // 72842B 登炮后再次匹配只增加连按次数，不检查首次施放的冷却和材料。
        if id == at_gunner::at_launcher::SKILL
            && GetState(&r.action) == at_gunner::at_launcher::state()
            && let Some(cannon) = &self.at_launcher
        {
            return Some(if cannon.firing(world) {
                SkillShortcut::InputOnly
            } else {
                SkillShortcut::Disabled
            });
        }
        // 723B68 已经存在队伍时 56B360 只提交集中火力，触控与桌面共用同一允许位。
        if id == super::spitfire_squad::ROSE
            && self.spitfire_squad.is_some()
            && world.black_rose_available()
        {
            return Some(SkillShortcut::InputOnly);
        }
        // 724133…72420C 已装填时只查 +3930 间隔，不再调用 +78C。空仓才走装填消耗。
        if self.ordnance.is_some()
            && let Some(load) = r.skill_effects.getSkillLoad(id)
            && load.getRemainLoadNumber() > 0
        {
            return Some(if !load.isCooling(GetObjectTime(r)) {
                SkillShortcut::InputOnly
            } else {
                SkillShortcut::Disabled
            });
        }
        if let Some(t) = self.tactical.as_ref()
            && let Some(shortcut) = t.shortcut(id, r.resources.now_ms, world)
        {
            return Some(shortcut);
        }
        if id == super::ranger_hawk::double::SKILL
            && self.ranger_hawk.is_some()
            && GetState(&r.action) == super::ranger_hawk::double::state()
        {
            return Some(SkillShortcut::InputOnly);
        }
        if id == super::ranger_awakening::DESPERADO
            && let Some(s) = &self.desperado
        {
            if s.can_repeat() {
                return Some(SkillShortcut::InputOnly);
            }
            if r.resources.gunner_weapon == Some(crate::character::weapon::GunnerWeapon::HandCannon)
            {
                return Some(SkillShortcut::Disabled);
            }
        }
        if id == ranger_rapid::WALK
            && let Some(rapid) = &self.ranger_rapid
            && rapid.walking()
        {
            return Some(SkillShortcut::InputOnly);
        }
        if id == ranger_rapid::MULTI
            && gun.is_some()
            && let Some(kind) = r.resources.gunner_weapon
            && GetIntData(
                skill,
                ranger_rapid::multi_column(kind),
                Some(&mut env.modifier),
            ) <= 0
        {
            return Some(SkillShortcut::Disabled);
        }
        if id == super::at_ranger_dance::ID
            && self.random_shoot.as_ref().is_some_and(|d| d.active())
            || id == super::heavy::GATLING
                && self.heavy.as_ref().is_some_and(|h| h.firing_gatling())
        {
            return Some(SkillShortcut::InputOnly);
        }
        None
    }

    /// 与动作过程共用枪种、当前状态、经过时间和已装配技能，预览不改变原发动键组。
    pub(in crate::jobs) fn skill_hold(
        &self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        world: &ObjectWorld,
        gun: Option<&Gunner>,
        id: i32,
    ) -> Option<SkillHold> {
        if let Some(t) = self.tactical.as_ref()
            && let Some(hold) = t.hold(id, r, world)
        {
            return Some(hold);
        }
        if id == LAUNCHER_CANNON
            && let Some(g) = gun
        {
            return g.cannon_hold(r);
        }
        if id == NAPALM {
            return gun?.napalm_hold(r);
        }

        if id == super::windmill::ID
            && r.common_skills.active(at_gunner::at_ranger::ID)
            && let Some(t) = &self.twin
        {
            return Some(t.hold(r));
        }
        if id == commands::DETONATION {
            return Some(commands::Commands::hold(r, &mut env.modifier));
        }
        if let Some(o) = &self.ordnance
            && id == robots::EZ8
        {
            return Some(o.mechanic.hold(r, &mut env.modifier));
        }
        if let Some(h) = &self.heavy
            && let Some(hold) = h.skill_hold(r, id)
        {
            return Some(hold);
        }

        None
    }
}
