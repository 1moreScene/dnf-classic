//! CNHalloweenBuster及CNHalloweenBusterSub的来源参数、落地后继和公共图形发射器。
use crate::global::animation::IsEnd;
use crate::global::attack::GetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::skill::{GetLevelData, GetSkill};
use super::*;
use crate::particle_scene::{GraphicSource,MotionEmitter};

pub(in crate::passive_object) struct HalloweenDefinition {layers:[AttachedClip;2],fire:Arc<GraphicSource>,child:Arc<ObjectDefinition>}
pub(in crate::passive_object) struct HalloweenSubDefinition {particles:[Arc<GraphicSource>;3]}
pub(in crate::passive_object) struct Halloween {fraction:Option<u16>,pub(in crate::passive_object) scale:f32,emitted:bool}
impl HalloweenDefinition {
    /// 695460装ETC0/1到负一/正一层，并以500ms偏移启动原ShootingStarFire发射器。
    pub(in crate::passive_object) fn load(pvf:&Archive,owner:&str,names:&[String])->Result<Arc<Self>> {
        ensure!(names.len()==2,"invalid HalloweenBuster motions");
        Ok(Arc::new(Self{layers:[AttachedClip::load(pvf,owner,&names[0],0,-1)?,AttachedClip::load(pvf,owner,&names[1],0,1)?],
            fire:GraphicSource::load(pvf,"passiveobject/common/particle/shootingstarfire.ptl")?,
            child:ObjectDefinition::load(pvf,23014)?.into()}))
    }
}
impl HalloweenSubDefinition {
    /// 695550使用同一三份公共爆炸PTL，首个OBJ主体继续作为实际碰撞消费者。
    pub(in crate::passive_object) fn load(pvf:&Archive)->Result<Arc<Self>> {
        Ok(Arc::new(Self{particles:[crate::global::particle::CreateParticleCreater(pvf,"passiveobject/common/particle/shootingstarexpsmoke.ptl")?,
            crate::global::particle::CreateParticleCreater(pvf,"passiveobject/common/particle/shootingstarexp.ptl")?,
            crate::global::particle::CreateParticleCreater(pvf,"passiveobject/common/particle/shootingstarexpetc.ptl")?]}))
    }
}
impl PassiveObject {
    /// 派生构造先装资源，500ms是93D4E0的累计时间偏移，不是延迟到500ms再开始。
    pub(in crate::passive_object) fn start_halloween(&mut self)->Result<()> {
        match &self.definition.class {
            factory::Class::HalloweenBuster(definition)=>{
                for layer in &definition.layers {self.attached.push(layer.start(self.motion.spawn.at,0.)?);}
                let mut stream=MotionEmitter::new(&definition.fire,self.position(),1.,self.motion.spawn.at.wrapping_sub(500));
                stream.enabled=false;crate::global::particle::AddParticleObject(stream, &mut self.motion_emitters);
            }
            factory::Class::HalloweenBusterSub(definition)=>{
                for source in &definition.particles {
                    let mut stream=MotionEmitter::new(source,self.position(),1.,self.motion.spawn.at);
                    stream.enabled=false;crate::global::particle::AddParticleObject(stream, &mut self.motion_emitters);
                }
            }
            _=>return Ok(()),
        }
        self.mage_halloween=Some(Halloween{fraction:None,scale:1.,emitted:false});Ok(())
    }
    /// 694D70/694F70共用原WORD蓄力比例；主体、爆炸分别读取0/1与2/3伤害列。
    pub(in crate::passive_object) fn install_halloween(&mut self,source:&CharacterRuntime,modifier:&mut SkillModifierChain,data:&[u8])->Result<()> {
        let mut r=dnf_protocol::Reader::new(data);let fraction=r.u16()?;r.finish()?;
        ensure!(fraction<=1000,"invalid Halloween charge");
        let skill=GetSkill(&source.skills, crate::jobs::constants::mage::HALLOWEEN_BUSTER).context("missing Halloween skill")?;let rank=self.level;
        let sub=matches!(self.definition.class,factory::Class::HalloweenBusterSub(_));
        let column=if sub {2}else{0};
        let percent=GetUniformVelocity(skill.damage_data(column,rank,false,Some(modifier)) as f32,
            skill.damage_data(column+1,rank,false,Some(modifier)) as f32,fraction.into(),1000);
        let scale_column=if sub {6}else{4};
        let scale=crate::random::interpolate_range(GetLevelData(skill, scale_column,rank,Some(modifier)) as f32,
            GetLevelData(skill, scale_column+1,rank,Some(modifier)) as f32,fraction.into(),1000);
        let scale=if sub {crate::numeric::truncate_i32(scale) as f64}else{scale};
        let scale=(scale*f64::from(0.001_f32)) as f32;
        let initial=self.attack.as_ref().map_or(0,|a|GetCurrentAttackBonusRate(a));
        let bonus=if sub {percent.wrapping_sub(100)}else{initial.wrapping_add(percent.wrapping_sub(100))};
        let bonus=crate::skill::SkillSource{skills:&source.skills,modifier}.element_mastery(0,27,bonus);
        self.attack.as_mut().context("missing Halloween attack")?.damage_bonus=bonus;
        if let factory::Class::HalloweenBusterSub(definition)=&self.definition.class {
            let definition=definition.clone();self.motion_emitters.clear();
            for source in &definition.particles {
                let mut source=source.as_ref().clone();let doc=source.parameters();
                for axis in &mut doc.area[..2] {*axis=crate::numeric::truncate_i32(f64::from(*axis as f32)*f64::from(scale));}
                let mut stream=MotionEmitter::new(&Arc::new(source),self.position(),scale,self.motion.spawn.at);
                stream.enabled=false;crate::global::particle::AddParticleObject(stream, &mut self.motion_emitters);
            }
        }else {
            self.scale_motion(scale)?;for layer in &mut self.attached {layer.scale=scale;}
        }
        self.mage_halloween=Some(Halloween{fraction:Some(fraction),scale,emitted:false});Ok(())
    }
    /// 6952E5…695317 的 +2CC 转交 +81C/+820。怪物 ACT 没有附加数据，角色的零蓄力仍是两个字节。
    pub(in crate::passive_object) fn halloween_creation(&self)->Option<source_creation::Creation> {
        let factory::Class::HalloweenBuster(definition)=&self.definition.class else{return None};
        let state=self.mage_halloween.as_ref()?;let [x,y,_]=self.position();
        Some(source_creation::Creation{definition:definition.child.clone(),level:self.level,position:[x,y,0],direction:self.motion.right.into(),
            owner:self.peer_id,master:Some(self.candidate().key),controller:self.creation_controller.or(self.peer_id),
            data:state.fraction.map(|value| value.to_le_bytes().to_vec()).unwrap_or_default(),
            fixed_axes:[false,false,true],character_parameters:state.fraction.is_some()})
    }
    /// 6951D0只在Z大于30时推进火焰；落地先创建23014后注销。695340按主体结束位注销爆炸。
    pub(in crate::passive_object) fn advance_halloween(&mut self)->Result<()> {
        if !self.class_updates || self.dead {return Ok(());}
        if matches!(self.definition.class,factory::Class::HalloweenBuster(_)) {
            let position=self.position();
            let scale=self.mage_halloween.as_ref().context("missing Halloween parameters")?.scale;
            for stream in &mut self.motion_emitters {stream.enabled=position[2]>30;crate::global::particle::SetCNRDObjectParticlePos(stream, position);stream.scale=scale;}
            if position[2]<=0 && !self.mage_halloween.as_ref().context("missing Halloween parameters")?.emitted {
                if !self.remote || self.peer_id.is_none() {
                    self.source_children.push(self.halloween_creation().context("missing Halloween creation")?);
                }
                self.mage_halloween.as_mut().unwrap().emitted=true;
                self.outputs.push((self.id,position,self.motion.right,Command::Shake([4,400])));self.destroy()?;
            }
        } else if matches!(self.definition.class, factory::Class::HalloweenBusterSub(_)) {
            let position = self.position();
            for stream in &mut self.motion_emitters {
                stream.enabled = true;
                crate::global::particle::SetCNRDObjectParticlePos(stream, position);
            }
            if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                self.destroy()?;
            }
        }
        Ok(())
    }
}
