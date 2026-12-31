//! 5FEB00/5FEB60的CNBroomSpinCrash：构造固定伤害与三个独立图形节点。
use crate::global::attack::SetCurrentAttackPower;
use super::*;

pub(super) struct Resources {crash:EffectClip,dust:EffectClip,over:EffectClip,under:EffectClip}
impl Resources {
    /// 原四个隐式路径来自5FEB60的常量表，Dust属于Crash附层，不另登记节点。
    pub(super) fn load(pvf:&Archive)->Result<Arc<Self>> {
        Ok(Arc::new(Self{crash:EffectClip::load(pvf,"passiveobject/character/mage/animation/broomspincrash/crash.ani")?,
            dust:EffectClip::load(pvf,"passiveobject/character/mage/animation/broomspincrash/dust.ani")?,
            over:EffectClip::load(pvf,"passiveobject/character/mage/animation/broomspincrash/over.ani")?,
            under:EffectClip::load(pvf,"passiveobject/character/mage/animation/broomspincrash/under.ani")?}))
    }
}
impl PassiveObject {
    /// 5EB930为构造参数写入固定伤害并将主体FLIP TYPE设三，不重新制造攻击或改变百分比倍率。
    pub(super) fn apply_native_damage_parameter(&mut self) {
        self.native_hit_pause = Some(false);
        if let Some(attack) = &mut self.attack {
            SetCurrentAttackPower(attack, self.level as f32);
        }
        if let Some(clock) = &mut self.animation {
            clock.set_flip_type(3);
        }
    }
    /// 三个图形各保留本身位置、朝向与时钟，父Floor销毁后仍继续到自身动画结束。
    pub(super) fn advance_broom_crash(&mut self,now:i32,effects:&mut Vec<WorldAnimation>)->Result<()> {
        let factory::Class::BroomSpinCrash(clips)=&self.definition.class else{return Ok(())};
        if self.class_emitted {return Ok(())}self.class_emitted=true;
        let mut crash=clips.crash.CreateDrawOnlyObject(now,self.position(),self.motion.right)?;crash.depth_offset=5;
        crash.attached.push(AttachedAnimation{offset:[0;2],scale:1.,ground:false,path:clips.dust.path.to_owned(),clock:clips.dust.start(now)?,layer:-1});
        effects.push(crash);
        for (clip,depth_offset) in [(&clips.over,15),(&clips.under,-15)] {
            let mut effect=clip.CreateDrawOnlyObject(now,self.position(),self.motion.right)?;
            effect.depth_offset=depth_offset;effect.animation.set_flip_type(1);effects.push(effect);
        }
        Ok(())
    }
}
