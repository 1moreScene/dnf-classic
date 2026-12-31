//! CNDarkSteelSteel/ CNDarkSteelDarkCloud的落地与独立预警，复用CNDarkCloud的八动作装配。
use crate::global::animation::IsEnd;
use crate::global::object::{GetXPos, GetYPos, GetZPos};
use super::*;
#[cfg(test)]
#[path = "darksteel/darksteel_test.rs"]
mod tests;
pub(super) struct Steel {ground:AttachedClip,dust:EffectClip}
impl Steel {
    /// 6079B0/6C6C60装入原ETC地面主体和隐式尘土图形，HP取int0。
    pub(super) fn load(pvf:&Archive,owner:&str,doc:&PassiveObjectDocument)->Result<Arc<Self>> {
        Ok(Arc::new(Self{ground:AttachedClip::load(pvf,owner,doc.motions.first().context("missing dark steel ground")?,0,0)?,
            dust:EffectClip::load(pvf,"passiveobject/monster/cosmofiend/animation/darksteelsteeldust.ani")?}))
    }
}
impl PassiveObject {
    /// 6C1CD0明确写+37C/+380，同一5000生命参与正式玩家与怪物攻击链。
    pub(super) fn darksteel_max_durability(&self)->Option<i32> {matches!(self.definition.class,factory::Class::CNDarkSteelSteel(_)).then(||self.definition.document.int_data[0])}
    /// 4AAA42先写新HP，4AAAAB才调6C1D00；新生命不大于本次伤害时两端均注销。
    pub(super) fn darksteel_hp_changed(&mut self,amount:i32)->Result<()> {
        if self.darksteel_max_durability().is_some() && self.hp.is_some_and(|v|v<=amount){self.destroy()?;}Ok(())
    }
    /// 钢片落地前保留PTL命中与伤害，第一次落地关+49C攻击位并换地面主体。
    pub(super) fn advance_darksteel_steel(&mut self,now:i32,effects:&mut Vec<WorldAnimation>,map:Option<&crate::world::CNRDMap>,bodies:&[MovementBody])->Result<()> {
        let factory::Class::CNDarkSteelSteel(r)=&self.definition.class else{return Ok(())};let r=r.clone();
        if self.class_emitted || GetZPos(self)>0{return Ok(())}self.class_emitted=true;self.attack_enabled=false;
        effects.push(r.dust.referenced(now,[GetXPos(self),GetYPos(self),0],true,
            Some(GraphicReference{object:GraphicObject::Network(self.local_identity()),before:false}))?);
        self.install_motion(r.ground.path.clone(),Some(r.ground.clip.clone()),now)?;
        self.outputs.push((self.id,self.position(),self.motion.right,Command::Shake([8,200])));
        if !self.can_move_to([GetXPos(self),GetYPos(self),0],map,bodies,&mut None) || GetZPos(self)<0 {self.destroy()?;}
        Ok(())
    }
    /// 6C5F60仅收同场30496钢片的矩形范围，原端点包含等号；不按敌人/睡眠过滤。
    fn steel_cloud_targets(&self)->Vec<Candidate> {
        let me=self.position();let n=&self.definition.document.int_data;
        self.scene.iter().filter(|c|matches!(c.kind,Kind::Passive(30496)) && crate::global::math::Abs(c.position[0].wrapping_sub(me[0]))<=n[1]
            && crate::global::math::Abs(c.position[1].wrapping_sub(me[1]))<=n[2]).copied().collect()
    }
    /// 6C60D0的两种随机分支：有钢片时抽3..8次，另一分支在创建者脚下搜索可通行雷击。
    pub(super) fn advance_darksteel_cloud(&mut self,now:i32,map:Option<&crate::world::CNRDMap>,bodies:&[MovementBody])->Result<()> {
        if self.dead{return Ok(())}let Some(s)=&self.cloud else{return Ok(())};let stage=s.stage;let checked=s.checked;let created=s.created;
        let finished=self.animation.as_ref().is_some_and(|a|IsEnd(a));
        match stage {
            0=>{self.motion.position[2]=self.definition.document.floating_height.unwrap_or(0) as f32;if finished {self.cloud_motion(1,now)?;}},
            1=>{
                let n=self.definition.document.int_data.clone();
                if now.wrapping_sub(checked)>=n[4] {
                    let targets=self.steel_cloud_targets();let random=|o:&mut PassiveObject|crate::random::next_time_random(None,&mut o.random,&mut ||now as u32) as i32;
                    if !targets.is_empty() && random(self)%2!=0 {
                        self.cloud_motion(2,now)?;let count=random(self)%n[8]+n[7];
                        if self.native_controls(){for _ in 0..count {let index=(random(self) as u32%targets.len() as u32) as usize;self.cloud.as_mut().unwrap().shots.push(targets[index]);}}
                    } else if let Some(mut source)=self.candidate().master.and_then(|key|self.scene.iter().find(|c|c.key==key)).copied() {
                        if let Some([x,y])=crate::global::motion::SimpleMoveToNearMovablePos([source.position[0],source.position[1]],60,|x,y|self.can_move_to([x,y,0],map,bodies,&mut None)) {
                            source.position=[x,y,0];self.cloud_motion(2,now)?;if self.native_controls(){self.cloud.as_mut().unwrap().shots.push(source);}
                        }
                    }
                    self.cloud.as_mut().unwrap().checked=now;
                }
                if now.wrapping_sub(created)>=self.definition.document.int_data[6]{self.cloud_motion(3,now)?;}
            },
            2 if finished=>self.cloud_motion(1,now)?,
            3 if finished && self.native_controls()=>self.destroy()?,_=>{}
        }Ok(())
    }
    /// 51F090派发+164，6C3F80只对本云直接创建的IRDPassiveObject新增通知重入发射动作。
    pub(super) fn darksteel_added(&mut self,target:Candidate,now:i32)->Result<()> {
        if !self.dead && matches!(self.definition.class,factory::Class::CNDarkSteelDarkCloud(_))
            && matches!(target.kind,Kind::Passive(_)) && target.master==Some(self.candidate().key) {self.cloud_motion(2,now)?;}
        Ok(())
    }
}
