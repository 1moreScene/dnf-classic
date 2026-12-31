//! 上挑只借用本次动作的播放、附层和技能修正能力。
use crate::global::animation::{IsEnd, ProcAnimation, Rewind};
use crate::global::attack::SetCustomDamageType;
use super::{UpperSlashAnimation, UpperSlashEnvironment};
use crate::{
    jobs::player::PlayerEffects,
    skill::{SkillDataSource, SkillModifierChain, SkillValueModifier},
};
use anyhow::Result;
pub(in crate::jobs::swordman) struct EffectEnvironment<'a> {
    effects: &'a mut PlayerEffects,
    motions: &'a mut crate::character::motion_player::CharacterMotionPlayer,
    modifier: &'a mut SkillModifierChain,
    now_ms: i32,
    animation_percent: f32,
}
impl SkillValueModifier for EffectEnvironment<'_> {
    /// 攻击等级列和其它技能值共用所有者的实际修正链。
    fn modify(&mut self, value: i32, index: i32, source: SkillDataSource, skill: i32) -> i32 {
        self.modifier.modify(value, index, source, skill)
    }
}
impl UpperSlashEnvironment for EffectEnvironment<'_> {
    /// 两份原缓存 ANI 同时保留自己的缩放状态。
    fn set_effect_scale(&mut self, animation: UpperSlashAnimation, scale: f32) -> Result<()> {
        self.effects.animations[animation as usize].scale = scale;
        Ok(())
    }
    /// +2FC 的第二个参数是覆盖类别，独立于 +2DE0 的一次性防御。
    fn set_super_armor(&mut self, enabled: bool, parameter: bool) -> Result<()> {
        SetCustomDamageType(
            self.motions,
            enabled.then_some(i16::from(parameter)),
            self.now_ms,
        )
    }
    /// 原 attach 重置并启动同一缓存实例，末项一继承角色动画速度。
    fn attach_first_effect(&mut self, offset: [i32; 2]) -> Result<()> {
        let first = &mut self.effects.animations[UpperSlashAnimation::First as usize];
        first.attached = true;
        first.offset = offset;
        Rewind(&mut first.animation, self.now_ms)?;
        first
            .animation
            .setSpeedRate(self.animation_percent, self.now_ms)?;
        ProcAnimation(&mut first.animation, self.now_ms)?;
        Ok(())
    }
    /// 缓存结束位独立于当前是否仍在附加列表。
    fn first_effect_finished(&self) -> bool {
        IsEnd(&self.effects.animations[UpperSlashAnimation::First as usize].animation)
    }
    /// 移除不销毁缓存，下次上挑继续使用同一个实例。
    fn remove_effect(&mut self, animation: UpperSlashAnimation) -> Result<()> {
        self.effects.animations[animation as usize].attached = false;
        Ok(())
    }
}

impl<'a> EffectEnvironment<'a> {
    /// 从动作所在的时钟取时间和速度，沿用公共命中停顿处理。
    pub(in crate::jobs::swordman) fn new(
        r: &'a mut crate::character::runtime_resources::CharacterResources,
        effects: &'a mut PlayerEffects,
        modifier: &'a mut SkillModifierChain,
    ) -> Self {
        Self {
            effects,
            motions: &mut r.motions,
            modifier,
            now_ms: r.now_ms,
            animation_percent: r.animation_percent,
        }
    }
}
