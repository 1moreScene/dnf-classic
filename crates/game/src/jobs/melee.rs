//! 单段近战的 CHR 动作与攻击资料。职业负责解释请求、选择技能列和驱动附层。
use super::basic;
use crate::{
    attack::AttackInfo,
    character::{
        action_entry::CommonActionState, motion_player::AttackSelection, runtime::CharacterRuntime,
    },
    global::skill::{GetAttackBonusRate, GetPower, GetSkill},
    skill::{CNRDSkill, SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;

/// 共用近战附层的动作在主体结束时有两种去向。两者切出时都要卸下非持久附层。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MeleeEnd {
    Standing,
    Job,
}

pub(super) struct MeleeMotion {
    motion: usize,
    attack: u32,
}

impl MeleeMotion {
    /// 794519、6F258D 与 70E6B3 分别使用本职业 CHR 的额外动作和攻击表下标。
    pub(super) fn load(
        archive: &Archive,
        r: &mut CharacterRuntime,
        motion: usize,
        attack: usize,
    ) -> Result<Self> {
        let res = &mut r.resources;
        res.motions.load_extra(archive, motion, res.now_ms)?;
        let attack = res
            .load_attack(archive, AttackSelection::Extra(attack))?
            .context("melee attack missing")?;
        Ok(Self { motion, attack })
    }

    /// 先安装本次攻击副本，再按所有者修正依次读取百分比和固伤。后续列继续借用同一技能。
    pub(super) fn begin<'a>(
        &self,
        r: &'a mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        id: i32,
        percent_column: i32,
        power_column: i32,
        additional: impl FnOnce(&SkillCollection, &mut SkillModifierChain, &mut AttackInfo),
    ) -> Result<&'a CNRDSkill> {
        basic::begin_motion(r, self.motion, self.attack)?;
        let skill = GetSkill(&r.skills, id).context("melee skill missing")?;
        let percent = GetAttackBonusRate(skill, percent_column, Some(modifier));
        let fixed = GetPower(skill, power_column, Some(modifier));
        basic::set_skill_damage(&mut r.resources.motions.attack, percent, fixed)?;
        // 跨动作倍率叠在已换算的攻击副本上，不能提前乘进百分比列参与固伤换算。
        additional(&r.skills, modifier, &mut r.resources.motions.attack);
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        Ok(skill)
    }
}
