//! CNFlameStrike的地面预告、喷发主体、独立GBLA和两份PTL共用原动画及发射器。
use crate::global::animation::IsEnd;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttacknUpForce};
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetSkill};
use super::*;

pub(in crate::passive_object) struct FlameDefinition {
    ground:[AttachedClip;2],body:AttachedClip,glow:AttachedClip,dust:[AttachedClip;2],
    independent:[EffectClip;2],particles:[Arc<crate::particle_scene::GraphicSource>;2],
}
pub(in crate::passive_object) struct Flame {
    erupted:bool,started:bool,scale:f32,shake:Option<[i32;2]>,
}
impl FlameDefinition {
    /// 5FB5F0/68EF80使用四个ETC槽，68F1C0另加载四张ANI及两份PTL，目录来自原类。
    pub(in crate::passive_object) fn load(pvf:&Archive,owner:&str,names:&[String])->Result<Arc<Self>> {
        ensure!(names.len()==4,"invalid FlameStrike motions");
        let etc=|i:usize,layer|AttachedClip::load(pvf,owner,&names[i],0,layer);
        Ok(Arc::new(Self{ground:[etc(0,-2)?,etc(1,-1)?],body:etc(2,0)?,glow:etc(3,10)?,
            dust:[AttachedClip::load(pvf,owner,"Animation/FlameStrike/dust-normal.ani",0,-2)?,
                AttachedClip::load(pvf,owner,"Animation/FlameStrike/dust-dodge.ani",0,-1)?],
            independent:[EffectClip::load(pvf,"passiveobject/character/mage/animation/flamestrike/gbla-normal.ani")?,
                EffectClip::load(pvf,"passiveobject/character/mage/animation/flamestrike/gbla-dodge.ani")?],
            particles:[crate::global::particle::CreateParticleCreater(pvf,&relative(owner,"Particle/FlameStrikeParticle-1.ptl")?)?,
                crate::global::particle::CreateParticleCreater(pvf,&relative(owner,"Particle/FlameStrikeParticle-2.ptl")?)?]}))
    }
}
impl PassiveObject {
    /// 68EF80的地面两个附层使用+104第六参数，主体在喷发前为空。
    pub(in crate::passive_object) fn start_flame(&mut self)->Result<()> {
        let factory::Class::FlameStrike(definition)=&self.definition.class else{return Ok(())};
        for clip in &definition.ground {
            let mut layer=clip.start(self.motion.spawn.at,0.)?;layer.ground=true;self.attached.push(layer);
        }
        self.mage_flame=Some(Flame{erupted:false,started:false,scale:1.,shake:None});Ok(())
    }
    /// 68EFD0的+364从真实创建角色当前技能57安装百分比、范围和浮空力，不读创建等级替代技能等级。
    pub(in crate::passive_object) fn install_flame(
        &mut self,
        source: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        ensure!(data.is_empty(), "unexpected FlameStrike data");
        let skill = GetSkill(&source.skills, crate::jobs::constants::mage::FLAME_STRIKE)
            .filter(|s| s.level > 0)
            .context("FlameStrike not learned")?;
        let range = GetLevelData(skill, 1, skill.level, Some(modifier)) as u16;
        let scale = (f64::from(range) * f64::from(0.01_f32)) as f32;
        let bonus = GetAttackBonusRate(skill, 0, Some(modifier)).wrapping_sub(100);
        let lift = GetLevelData(skill, 2, skill.level, Some(modifier)) as u16;
        let shake = skill.shake_screen(-1);
        let bonus = crate::skill::SkillSource {
            skills: &source.skills,
            modifier,
        }
        .element_mastery(0, 57, bonus);
        let attack = self.attack.as_mut().context("missing FlameStrike attack")?;
        SetCurrentAttackBonusRate(attack, bonus);
        SetCurrentAttacknUpForce(attack, i32::from(lift));
        self.scale_motion(scale)?;
        for layer in &mut self.attached {layer.scale=scale;}
        let state=self.mage_flame.as_mut().context("missing FlameStrike instance")?;
        state.scale=scale;state.shake=shake;Ok(())
    }
    /// 68F1C0先走公共推进，以第一张地面ANI结束位喷发，随后只由主体结束位销毁。
    pub(in crate::passive_object) fn advance_flame(&mut self,now:i32,effects:&mut Vec<WorldAnimation>)->Result<()> {
        if !self.class_updates || self.dead {return Ok(());}
        let factory::Class::FlameStrike(definition)=&self.definition.class else{return Ok(())};
        let definition=definition.clone();
        let state=self.mage_flame.as_mut().context("missing FlameStrike instance")?;
        if !state.started {state.started=true;self.class_sound("FLAMES_FIRECIRCLE");}
        if !self.mage_flame.as_ref().unwrap().erupted {
            if self
                .attached
                .iter()
                .any(|a| a.path == definition.ground[0].path && !IsEnd(&a.clock))
            {
                return Ok(());
            }
            let state = self.mage_flame.as_mut().unwrap();
            state.erupted = true;
            let scale = state.scale;
            let shake = state.shake;
            self.attached
                .retain(|a| !definition.ground.iter().any(|c| c.path == a.path));
            self.install_motion(
                definition.body.path.clone(),
                Some(definition.body.clip.clone()),
                now,
            )?;
            self.scale_motion(scale)?;
            let mut glow=definition.glow.start(now,0.)?;glow.scale=scale;self.attached.push(glow);
            for clip in &definition.dust {self.attached.push(clip.start(now,0.)?);}
            let reference=self.peer_id.map(|id|GraphicReference{object:GraphicObject::Network(id),before:true});
            for clip in &definition.independent {
                let mut effect=clip.referenced(now,self.position(),true,reference)?;
                effect.animation.set_flip_type(2);effects.push(effect);
            }
            for source in &definition.particles {
                crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(source,self.position(),1.,now), &mut self.motion_emitters);
            }
            if let Some(shake)=shake {self.outputs.push((self.id,self.position(),self.motion.right,Command::Shake(shake)));}
            self.class_sound("FLAMES_EXPLOSION");
        } else if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
            self.destroy()?;
        }
        Ok(())
    }
}
