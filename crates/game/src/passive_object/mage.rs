//! CNMage 生产者提供的原生物件附加数据；每类在完成原入口验证后接入同一受检入口。
use super::*;
use crate::{character::runtime::CharacterRuntime,skill::SkillModifierChain};
#[cfg(test)]
mod tests;
mod flame;
mod halloween;
mod enhanced;
pub(super) use enhanced::{Enhanced,EnhancedDefinition};
pub(super) use halloween::{Halloween,HalloweenDefinition,HalloweenSubDefinition};
pub(super) use flame::{Flame,FlameDefinition};

impl PassiveObject {
    /// 5F4A20 在human armor目标前置回调暂改倒地反应，5F4A60在攻击后置恢复。
    pub(crate) fn contact_human_armor(&mut self,human:bool,before:bool) {
        if !matches!(self.definition.class,factory::Class::LaunchFluorescent) || !human {return;}
        if let Some(attack)=&mut self.attack {
            if before {self.mage_reaction=Some(attack.damage_reaction);attack.damage_reaction=0;}
            else if let Some(reaction)=self.mage_reaction.take() {attack.damage_reaction=reaction;}
        }
    }
    /// 94500B 将原附加字节交派生类；来源技能、装备和AI修正共用正式数据读取入口。
    pub(crate) fn install_mage_parameters(&mut self,source:&CharacterRuntime,modifier:&mut SkillModifierChain,data:&[u8])->Result<()> {
        match self.definition.class {
            factory::Class::LaunchJol { .. } => self.install_mage_jol(source, modifier, data),
            factory::Class::LaunchFluorescent=>self.install_fluorescent(source,modifier,data),
            factory::Class::FlameStrike(_)=>self.install_flame(source,modifier,data),
            factory::Class::HalloweenBuster(_)|factory::Class::HalloweenBusterSub(_)=>self.install_halloween(source,modifier,data),
            factory::Class::EnhancedMagicMissile(_)=>self.install_enhanced(data),
            factory::Class::ProvocationDollCreater=>self.install_doll_parameters(source,modifier,data),
            factory::Class::Decoy(_)=>self.install_decoy_parameters(source,modifier,data),
            _=>anyhow::bail!("CNMage object {} native parameters are not implemented",self.definition.index),
        }
    }

    /// 5F4AA0 先插值百分比和固定伤害，再以原百分比归一化固定值，最后叠元素精通。
    fn install_fluorescent(&mut self,source:&CharacterRuntime,modifier:&mut SkillModifierChain,data:&[u8])->Result<()> {
        let mut bytes=dnf_protocol::Reader::new(data);
        let fraction=i32::from(bytes.u16()?);bytes.finish()?;
        ensure!((0..=1000).contains(&fraction),"invalid fluorescent charge");
        let skill=source.skills.skills.get(&17).context("missing fluorescent skill")?;
        let rank=self.level;
        let percent=crate::numeric::truncate_i32(crate::random::interpolate_range(
            skill.damage_data(0,rank,false,Some(modifier)) as f32,
            skill.damage_data(1,rank,false,Some(modifier)) as f32,fraction,1000));
        let fixed=crate::numeric::truncate_i32(crate::random::interpolate_range(
            skill.damage_data(6,rank,true,Some(modifier)) as f32,
            skill.damage_data(7,rank,true,Some(modifier)) as f32,fraction,1000));
        ensure!(percent!=0,"invalid fluorescent percentage");
        let scale=(crate::random::interpolate_range(
            skill.level_data(4,rank,Some(modifier)) as f32,
            skill.level_data(5,rank,Some(modifier)) as f32,fraction,1000)*f64::from(0.001_f32)) as f32;
        let bonus=crate::skill::SkillSource{skills:&source.skills,modifier}.element_mastery(3,17,percent.wrapping_sub(100));
        let attack=self.attack.as_mut().context("missing fluorescent attack")?;
        attack.damage_bonus=bonus;
        attack.damage=(f64::from(fixed as f32)*100./f64::from(percent)) as f32;
        self.scale_motion(scale)?;
        for layer in &mut self.attached {layer.scale=scale;}
        Ok(())
    }
}
