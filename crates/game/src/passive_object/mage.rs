//! CNMage 生产者提供的原生物件附加数据；每类在完成原入口验证后接入同一受检入口。
use crate::global::attack::{
    GetCurrentAttackeDamageAct, SetCurrentAttackBonusRate, SetCurrentAttackPower,
    SetCurrentAttackeDamageAct,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::skill::{GetLevelData, GetSkill};
use super::*;
use crate::{character::runtime::CharacterRuntime,skill::SkillModifierChain};
#[cfg(test)]
#[path = "mage/mage_test.rs"]
mod tests;
mod flame;
mod storm;
pub(crate) mod devices;
pub(super) use devices::{Device,DeviceDefinition};
mod potions;
pub(super) use potions::{PotionDefinition,Potion};
pub(super) use storm::{StormDefinition,StormObject};
mod awakening;
pub(super) use awakening::{Shower,ShowerDefinition};
mod halloween;
mod enhanced;
mod battle_chaser;
pub(crate) use battle_chaser::CNChaser;
pub(super) use battle_chaser::ChaserDefinition;
mod projectiles;
mod dark;
mod summoner_support;
pub(super) use dark::{BlackHole,BlackHoleDefinition,SunBurstDefinition};
pub(super) use projectiles::{BlackCatDefinition,FrostDefinition,ProjectileState};
pub(super) use enhanced::{Enhanced,EnhancedDefinition};
pub(super) use halloween::{Halloween,HalloweenDefinition,HalloweenSubDefinition};
pub(super) use flame::{Flame,FlameDefinition};

impl PassiveObject {
    /// 5F4A20 在human armor目标前置回调暂改倒地反应，5F4A60在攻击后置恢复。
    pub(crate) fn contact_human_armor(&mut self, human: bool, before: bool) {
        if !human
            || !(matches!(self.definition.class, factory::Class::LaunchFluorescent)
                || self.mage_shower.as_ref().is_some_and(|s| !s.finisher))
        {
            return;
        }
        if let Some(attack) = &mut self.attack {
            if before {
                self.mage_reaction = Some(GetCurrentAttackeDamageAct(attack));
                SetCurrentAttackeDamageAct(attack, 0);
            } else if let Some(reaction) = self.mage_reaction.take() {
                SetCurrentAttackeDamageAct(attack, reaction);
            }
        }
    }
    /// 94500B 将原附加字节交派生类；来源技能、装备和AI修正共用正式数据读取入口。
    pub(crate) fn install_mage_parameters(&mut self,source:&CharacterRuntime,modifier:&mut SkillModifierChain,data:&[u8])->Result<()> {
        match self.definition.class {
            factory::Class::LaunchJol { .. } => self.install_mage_jol(source, modifier, data),
            factory::Class::LaunchFrostHead(_) | factory::Class::LaunchBlackCat(_) =>
                self.install_elemental_projectile(source,modifier,data),
            factory::Class::LaunchFluorescent=>self.install_fluorescent(source,modifier,data),
            factory::Class::CNTargetItBall=>{ensure!(data.is_empty(),"unexpected TargetItBall parameters");Ok(())}
            factory::Class::CNSingleIceWave(..)=>self.install_summoner_water(data),
            factory::Class::FireExplosion(_) if matches!((self.definition.index,data.len()),(30550,27)|(30551,21))=>self.apply_creation_data(data),
            factory::Class::TemporaryHit if self.definition.index==48011=>self.bind_temporary_contact(data),
            factory::Class::Void=>self.apply_creation_data(data),
            factory::Class::FireExplosion(_) if matches!(self.definition.index,23038|23039)=>self.apply_creation_data(data),
            factory::Class::SunBurst(_)=>self.install_sunburst(source,modifier,data),
            factory::Class::BlackHole(_)=>self.install_black_hole(data),
            factory::Class::FlameStrike(_)=>self.install_flame(source,modifier,data),
            factory::Class::Storm(_)=>self.install_storm(source,data),
            factory::Class::Device(_)=>self.install_device(source,modifier,data),
            factory::Class::FireExplosion(_) if matches!(self.definition.index,23059|23060) && data.len()==3=>self.apply_creation_data(&data[..2]),
            factory::Class::FireExplosion(_) if (devices::ANTI_GRAVITY_STARTER..=devices::FUSION_END).contains(&self.definition.index)=>self.apply_creation_data(data),
            factory::Class::CNElementalShower(_)=>self.install_shower(data,source.skills.skills[&crate::jobs::constants::mage::ELEMENTAL_SHOWER].shake_screen(-1)),
            factory::Class::HalloweenBuster(_)|factory::Class::HalloweenBusterSub(_)=>self.install_halloween(source,modifier,data),
            factory::Class::EnhancedMagicMissile(_)=>self.install_enhanced(data),
            // 74A115 的唯一实参是冲击固定攻击力，构造器已写入，未附加字节。
            factory::Class::BroomSpinCrash(_) if data.is_empty()=>Ok(()),
            factory::Class::CNChaser(_)|factory::Class::CNChasersExplosion(_)=>self.install_chaser(source,modifier,data),
            factory::Class::ProvocationDollCreater(_)=>self.install_doll_parameters(source,modifier,data),
            factory::Class::Potion(_)=>self.install_potion(data),
            factory::Class::Decoy(_)=>self.install_decoy_parameters(source,modifier,data),
            _=>anyhow::bail!("CNMage object {} native parameters are not implemented",self.definition.index),
        }
    }

    /// 5F4AA0 先插值百分比和固定伤害，再以原百分比归一化固定值，最后叠元素精通。
    fn install_fluorescent(
        &mut self,
        source: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        let mut bytes = dnf_protocol::Reader::new(data);
        let fraction = i32::from(bytes.u16()?);
        bytes.finish()?;
        ensure!((0..=1000).contains(&fraction), "invalid fluorescent charge");
        let skill = GetSkill(&source.skills, crate::jobs::constants::mage::LAUNCH_FLUORESCENT).context("missing fluorescent skill")?;
        let rank = self.level;
        let percent = GetUniformVelocity(
            skill.damage_data(0, rank, false, Some(modifier)) as f32,
            skill.damage_data(1, rank, false, Some(modifier)) as f32,
            fraction,
            1000,
        );
        let fixed = GetUniformVelocity(
            skill.damage_data(6, rank, true, Some(modifier)) as f32,
            skill.damage_data(7, rank, true, Some(modifier)) as f32,
            fraction,
            1000,
        );
        ensure!(percent != 0, "invalid fluorescent percentage");
        let scale = (crate::random::interpolate_range(
            GetLevelData(skill, 4, rank, Some(modifier)) as f32,
            GetLevelData(skill, 5, rank, Some(modifier)) as f32,
            fraction,
            1000,
        ) * f64::from(0.001_f32)) as f32;
        let bonus = crate::skill::SkillSource {
            skills: &source.skills,
            modifier,
        }
        .element_mastery(3, 17, percent.wrapping_sub(100));
        let attack = self.attack.as_mut().context("missing fluorescent attack")?;
        SetCurrentAttackBonusRate(attack, bonus);
        SetCurrentAttackPower(
            attack,
            (f64::from(fixed as f32) * 100. / f64::from(percent)) as f32,
        );
        self.scale_motion(scale)?;
        for layer in &mut self.attached {layer.scale=scale;}
        Ok(())
    }
}
