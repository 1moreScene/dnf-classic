//! 70C423、718FB8 枪手施法按原技能号认领，准备时校验各自的参数，出手沿用已安装阶段。
use crate::character::casting::args as cast_arg;
use super::{
    Actions, ammo, heavy, launcher_satellite,
    mechanic::{air, commands, gseries},
    ordnance, spitfire, spitfire_squad,
};
use crate::{
    character::{
        action_entry::ActionEntryRequest,
        casting::{Casting, PreparedCast},
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
    },
    global::skill::GetSkill,
    jobs::{at_gunner::at_spitfire, player::PlayerEffects},
    passive_object::ObjectWorld,
};
use anyhow::{Context, Result, ensure};

impl Actions {
    /// 只查询原状态、技能实例和已装入的职业资源。弹药支援独立核对目标，其他入口仅允许单项出手。
    pub(in crate::jobs) fn resolve_cast(
        &self, r: &CharacterRuntime, args: &[i32], env: &mut PlayerSkillEnvironment,
    ) -> Result<PreparedCast> {
        let id = Casting::skill_id(r, args)?;
        let learned = || GetSkill(&r.skills, id)
            .filter(|s| s.level > 0 && !r.hp.dead)
            .context("gunner casting skill unavailable");
        match id {
            launcher_satellite::LASER if self.satellite.is_some() => {
                let s = learned()?;
                ensure!(args == [cast_arg::CASTING] || args == launcher_satellite::arguments(s, env), "卫星射线施法参数错误");
            }
            heavy::URANIUM => self.heavy.as_ref().context("missing heavy weapons")?
                .validate_uranium(r, args, &mut env.modifier)?,
            spitfire_squad::ROSE => self.spitfire_squad.as_ref().context("missing squad")?
                .validate_rose(r, args, &mut env.modifier)?,
            spitfire::C4 | spitfire::NIEL | spitfire::FLASH => {
                self.tactical.as_ref().context("missing tactical skills")?
                    .validate_cast(r, args, id, &mut env.modifier)?;
                if id == spitfire::NIEL {
                    return Ok(Casting::resolve_channel(r, args)?.into());
                }
            }
            gseries::CORONA..=gseries::RAPTOR if self.gseries.is_some() => {
                let s = learned()?;
                ensure!(args == [cast_arg::CASTING] || args == gseries::args(s, env), "invalid G casting arguments");
            }
            air::AIR | air::SPARROW if self.mechanic_air.is_some() => {
                let s = learned()?;
                ensure!(args == [cast_arg::CASTING] || args == air::arguments(s, env), "invalid mechanic parameters");
            }
            _ if self.ordnance.is_some() && commands::SKILLS.contains(&id) => {
                let s = learned()?;
                ensure!(args == [cast_arg::CASTING] || args == commands::arguments(s, env), "invalid command cast");
            }
            _ if ordnance::GRENADE_SKILLS.contains(&id) => {
                self.ordnance.as_ref().context("missing ordnance")?.validate_grenade(r, args, id, env)?;
            }
            at_spitfire::EMP => self.emp_storm.as_ref().context("missing EMP Storm")?
                .validate_cast(r, args, env)?,
            _ if ammo::AMMUNITION.contains(&id) => return ammo::resolve_cast(r, args, id, env),
            _ => anyhow::bail!("unknown or unloaded gunner cast"),
        }
        Ok(Casting::resolve_job(r, args)?.into())
    }

    /// 4E8AED 后按已确认的技能进入实际消费者，不再按旧施法或原报文重新选择阶段。
    #[allow(non_snake_case)]
    pub(super) fn onSetState_Casting(
        &mut self, r: &mut CharacterRuntime, entry: ActionEntryRequest, prepared: PreparedCast,
        env: &mut PlayerSkillEnvironment, fx: &mut PlayerEffects, w: &mut ObjectWorld, quality: usize,
    ) -> Result<()> {
        let cast = prepared.cast.apply(r, entry)?;
        match cast.skill {
            launcher_satellite::LASER => self.satellite.as_mut().context("missing satellite")?
                .enter(r, cast, env, fx, w),
            heavy::URANIUM => self.heavy.as_mut().context("missing heavy weapons")?
                .cast_uranium(r, cast, &mut env.modifier, w),
            spitfire_squad::ROSE => self.spitfire_squad.as_mut().context("missing squad")?
                .enter_rose(r, cast, &mut env.modifier, fx, w),
            spitfire::C4 | spitfire::NIEL | spitfire::FLASH => self.tactical.as_mut()
                .context("missing tactical skills")?.enter_cast(r, cast, env, w, fx, quality),
            gseries::CORONA..=gseries::RAPTOR => self.gseries.as_mut().context("missing G series")?
                .enter(r, cast, env, w),
            air::AIR | air::SPARROW => self.mechanic_air.as_mut().context("missing air skills")?
                .enter(r, cast, env, w),
            at_spitfire::EMP => self.emp_storm.as_mut().context("missing EMP Storm")?
                .enter(r, cast, env, w),
            id if ammo::AMMUNITION.contains(&id) => ammo::cast(r, cast, prepared.target, env),
            _ => self.ordnance.as_mut().context("missing ordnance")?.enter_cast(r, cast, env, w),
        }
    }
}
