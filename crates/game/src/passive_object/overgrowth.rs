//! CNOvergrowth 的植物原生类：实例阶段、直接召唤、拘束和 CNChangeStatus 使用同一对象生命周期。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::object::GetZPos;
use super::*;
use dnf_protocol::peer::SummonPacket;

#[cfg(test)]
#[path = "overgrowth/overgrowth_test.rs"]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    CNMonsterFlowerSummoner,
    CNOvergrowthSeed,
    CNOvergrowthSun,
    CNOvergrowthEntangle,
    CNOvergrowthBug,
}

pub(super) struct Resources {
    kind: Kind,
    motions: Vec<AttachedClip>,
    explosion: Option<Arc<crate::particle_scene::GraphicSource>>,
    hit: Option<Arc<ObjectDefinition>>,
}

pub(super) struct Instance {
    phase: i32,
    sound: bool,
    issued: bool,
    changed: i32,
    target: Option<Key>,
    offset: [i32; 3],
    pending: Option<SummonPacket>,
    shots: Vec<CNTemporaryHitData>,
}

impl Resources {
    /// 原工厂五种构造各取本类 ETC 槽；只有 Entangle 初始化自己的爆炸 PTL。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument, kind: Kind) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            kind,
            motions: d.motions.iter().map(|name| AttachedClip::load(pvf,owner,name,0,0)).collect::<Result<_>>()?,
            explosion: (kind==Kind::CNOvergrowthEntangle).then(||
                crate::global::particle::CreateParticleCreater(pvf,"passiveobject/monster/cosmofiend/particle/entangleexp.ptl")).transpose()?,
            hit: (kind==Kind::CNOvergrowthBug).then(||ObjectDefinition::load(pvf,48037).map(Arc::new)).transpose()?,
        }))
    }
}

impl factory::Class {
    /// 同族类只共享阶段与生命辅助，不把彼此不同的原构造参数合并成编号范围。
    fn overgrowth(&self) -> Option<&Arc<Resources>> {
        match self {
            Self::CNMonsterFlowerSummoner(r)|Self::CNOvergrowthSeed(r)|Self::CNOvergrowthSun(r)
            |Self::CNOvergrowthEntangle(r)|Self::CNOvergrowthBug(r)=>Some(r),
            _=>None,
        }
    }
}

impl ObjectWorld {
    /// 6C2C80 的周期伤害创建无图 CNTemporaryHit，保留十八字节和直接父对象，不改成裸扣血。
    pub(super) fn create_overgrowth_hits(&mut self,now:i32)->Result<()> {
        let mut requests=Vec::new();
        for o in &mut self.instances {
            let Some(s)=&mut o.overgrowth else {continue};
            let shots=std::mem::take(&mut s.shots);if shots.is_empty(){continue}
            let r=o.definition.class.overgrowth().unwrap();let def=r.hit.clone().context("missing bug temporary hit")?;
            let level=o.definition.document.int_data[2];let source=o.candidate();
            for shot in shots {requests.push((source,def.clone(),level,shot));}
        }
        for (source,definition,level,shot) in requests {
            self.native_stationary_data(source,definition,level,shot.contact.origin.map(|v|v as i32),true,shot.encode(),now)?;
        }
        Ok(())
    }

    /// 远端静止 15 只接受源类声明的工厂与参数，目标及接触框取自同一份十八字节。
    pub(crate) fn receive_overgrowth_temporary(&mut self,p:&dnf_protocol::peer::StationaryObjectPacket<18>,now:i32)->Result<Option<bool>> {
        let Some(source)=self.instances.iter().find(|o|Some(o.local_identity())==p.owner && o.overgrowth.is_some()) else {return Ok(None)};
        let Some(r)=source.definition.class.overgrowth().filter(|r|r.kind==Kind::CNOvergrowthBug) else {return Ok(None)};
        let def=r.hit.clone().context("missing bug hit declaration")?;
        if p.index as u32!=def.index {return Ok(None)}
        let data=CNTemporaryHitData::decode(&p.data)?;
        if !source.remote || source.dead || p.parameter!=source.definition.document.int_data[2]
            || p.identity[0]!=source.local_identity()[0] || p.identity[1]==u16::MAX
            || p.direction!=dnf_protocol::peer::ObjectDirection::Right
            || self.instances.iter().any(|o|o.peer_id==Some(p.identity))
            || data.target[0]!=0x111 || !data.reaction || data.contact.size!=[0.;3]
            || data.contact.origin.map(|v|v as i16)!=p.position {return Ok(Some(false))}
        let owner=source.candidate().key;
        let remote=std::mem::replace(&mut self.remote,true);
        let result=crate::global::projectile::AddObject(self, ObjectSpawn {definition:def,level:p.parameter,master:Some(owner)},None,
            ParticleMotion::new(crate::particle::Spawn {object:0,at:now,position:p.position.map(f32::from),
                rotation:[0.;3],variation:Default::default()},true),false,Some((p.identity[0],Some(p.identity[1]))));
        self.remote=remote;let handle=result?;
        self.instances.iter_mut().find(|o|o.id==handle).context("missing remote temporary hit")?.apply_creation_data(&p.data)?;
        Ok(Some(true))
    }
}

impl PassiveObject {
    /// 6C2A10 的四份原附层、6C17F0/6C69F0/6C5820 的显式当前及最大 HP 只初始化一次。
    pub(super) fn start_overgrowth(&mut self) -> Result<()> {
        let definition=self.definition.clone();
        let Some(r)=definition.class.overgrowth() else {return Ok(())};
        let ints=&definition.document.int_data;
        let hp=match r.kind {
            Kind::CNOvergrowthSeed=>Some(*ints.get(2).context("missing seed HP")?),
            Kind::CNOvergrowthEntangle=>Some(*ints.get(1).context("missing entangle HP")?),
            Kind::CNOvergrowthBug=>Some(*ints.first().context("missing bug HP")?),
            _=>None,
        };
        if let Some(hp)=hp {self.hp=Some(hp);}
        if matches!(r.kind,Kind::CNOvergrowthEntangle|Kind::CNOvergrowthBug) {
            self.attack.get_or_insert_with(AttackInfo::default);
        }
        if r.kind==Kind::CNMonsterFlowerSummoner {
            for (clip,layer) in r.motions.iter().zip([1,1,2,2]) {
                let mut a=clip.start(self.motion.spawn.at,0.)?;a.layer=layer;self.attached.push(a);
            }
        }
        self.overgrowth=Some(Instance {phase:if r.kind==Kind::CNOvergrowthSeed {2}else{0},
            sound:false,issued:false,changed:self.motion.spawn.at,target:None,offset:[0;3],pending:None,shots:Vec::new()});
        Ok(())
    }

    /// +380 的值来自派生初始化；公共耐久写回必须使用本实例实际最大值。
    pub(super) fn overgrowth_max_durability(&self) -> Option<i32> {
        match self.definition.class.overgrowth()?.kind {
            Kind::CNOvergrowthSeed=>self.definition.document.int_data.get(2).copied(),
            Kind::CNOvergrowthEntangle=>self.definition.document.int_data.get(1).copied(),
            Kind::CNOvergrowthBug=>self.definition.document.int_data.first().copied(),
            _=>None,
        }
    }

    /// 6C2AC0 在状态三装 ETC 0；该状态没有 ACT，仍通过公共 05 请求和接收顺序安装。
    pub(super) fn overgrowth_action_state(&mut self,state:u8,now:i32)->Result<bool> {
        if !self.overgrowth_state_allowed(state) {return Ok(false)}
        let definition=self.definition.clone();let r=definition.class.overgrowth().unwrap();
        self.overgrowth.as_mut().context("missing seed state")?.phase=3;
        self.received_state=Some(state);
        let motion=r.motions.first().context("missing seed grow motion")?;
        self.install_motion(motion.path.clone(),Some(motion.clip.clone()),now)?;
        Ok(true)
    }

    /// 原 Seed 唯一的原生状态是三，其他编号继续由普通 ACT 的声明校验。
    pub(super) fn overgrowth_state_allowed(&self,state:u8)->bool {
        state==3 && matches!(self.definition.class,factory::Class::CNOvergrowthSeed(_))
    }

    /// 6C16F0/6C1830 的 905 创建保留无 options、实例力量智力与原 factory_argument。
    pub(super) fn overgrowth_summon_declaration(&self)->Result<Option<SummonPacket>> {
        let Some(r)=self.definition.class.overgrowth() else {return Ok(None)};
        if !matches!(r.kind,Kind::CNMonsterFlowerSummoner|Kind::CNOvergrowthSeed) {return Ok(None)}
        let Some(source)=self.peer_id else {return Ok(None)};
        let ints=&self.definition.document.int_data;
        let parameter=if r.kind==Kind::CNOvergrowthSeed {*ints.get(1).context("missing seed factory argument")? as u32}else{0};
        let team=self.candidate().team.unwrap_or(200) as u16;
        Ok(Some(native_summon::packet_direction(source,905,team,ints[0].try_into()?,self.position(),dnf_protocol::peer::ObjectDirection::Neutral,
            self.inherited_attack.map_or(0,|v|v.summon_inheritance()),parameter)?))
    }

    /// 原回调最多排入一份实际 16；声明本身不会提前创建怪物或消耗网络实例号。
    pub(super) fn take_overgrowth_summon(&mut self)->Option<SummonPacket> {
        self.overgrowth.as_mut()?.pending.take()
    }

    /// 派生更新读到本帧 ANI。种子在高度不超过二十时经状态三成长，主体十帧才召唤。
    pub(super) fn advance_overgrowth(&mut self,now:i32)->Result<()> {
        let definition=self.definition.clone();
        let Some(r)=definition.class.overgrowth() else {return Ok(())};
        let Some(s)=&self.overgrowth else {return Ok(())};
        if self.dead {return Ok(())}
        let controls=!self.remote||self.peer_id.is_none();
        let frame=self.animation.as_ref().and_then(|a|GetAnimationFrameIndex(a));
        match r.kind {
            Kind::CNMonsterFlowerSummoner=>{
                if !s.sound {self.class_sound("DEVILFLOWER_GROW");self.overgrowth.as_mut().unwrap().sound=true;}
                if !self.overgrowth.as_ref().unwrap().issued && frame.is_some_and(|f|f>=6) {
                    self.overgrowth.as_mut().unwrap().issued=true;
                    if controls {self.overgrowth.as_mut().unwrap().pending=self.overgrowth_summon_declaration()?;}
                    self.destroy()?;
                }
            }
            Kind::CNOvergrowthSeed => {
                if s.phase == 2 && GetZPos(self) <= 20 && controls {
                    self.request_action(ActionTarget::Custom(1), now)?;
                } else if s.phase == 3 && !s.issued && frame.is_some_and(|f| f >= 10) && controls {
                    self.overgrowth.as_mut().unwrap().issued = true;
                    self.overgrowth.as_mut().unwrap().pending =
                        self.overgrowth_summon_declaration()?;
                    self.destroy()?;
                }
            }
            Kind::CNOvergrowthSun=>{
                if now.wrapping_sub(self.motion.spawn.at)>=definition.document.int_data[0] {self.destroy()?;}
                // 6C3E80 先筛 30514 再转 CNOvergrowthSeed；本版本 30521 不符合，不能擅自修正为加速种子。
            }
            Kind::CNOvergrowthEntangle=>{
                if s.phase==0 && frame.is_some_and(|f|f>=5) {
                    let motion=r.motions.first().context("missing entangle end")?;
                    self.overgrowth.as_mut().unwrap().phase=1;
                    self.install_motion(motion.path.clone(),Some(motion.clip.clone()),now)?;
                }
                if now.wrapping_sub(self.motion.spawn.at)>=definition.document.int_data[0] {self.destroy()?;return Ok(())}
                if let Some(key)=self.overgrowth.as_ref().unwrap().target {
                    if let Some(target)=self.native_targets.iter().find(|v|v.candidate.key==key).copied() {
                        if controls && target.candidate.hp.is_some_and(|hp|hp<=0) {
                            self.overgrowth.as_mut().unwrap().target=None;
                            self.release_entangle_target(key);
                        } else {
                            let [x,y,_]=self.position();
                            self.native_target_commands.push(NativeTargetCommand {target:key,
                                action:NativeTargetAction::Position {position:[x,y-1,0],forced:false}});
                        }
                    }
                }
            }
            Kind::CNOvergrowthBug=>{
                if let Some(key)=s.target {
                    if let Some(target)=self.native_targets.iter().find(|t|t.candidate.key==key).copied() {
                        let offset=self.overgrowth.as_ref().unwrap().offset;
                        self.motion.position=std::array::from_fn(|i|(target.candidate.position[i]+offset[i]) as f32);
                        if controls && now.wrapping_sub(self.overgrowth.as_ref().unwrap().changed)>=definition.document.int_data[1]
                            && let Some(identity)=target.candidate.network {
                            let [x,y,z]=self.position();
                            let s=self.overgrowth.as_mut().unwrap();s.changed=now;
                            s.shots.push(CNTemporaryHitData {target:identity,reaction:true,
                                contact:crate::collision::CollisionBox {origin:[x as f32,y as f32,(z+60) as f32],size:[0.;3]}});
                        }
                    } else {self.deactivate();self.remove_overgrowth();}
                }
            }
        }
        Ok(())
    }

    /// 6C1A90 的 Entangle 不检查 STUCK；6C2E10 的 Bug 只在首次非 STUCK 接触角色域活动对象时附身。
    pub(super) fn overgrowth_contact(&mut self,target:NativeTarget,stuck:bool,now:i32)->Result<()> {
        let definition=self.definition.clone();let Some(r)=definition.class.overgrowth() else {return Ok(())};
        let Some(s)=&self.overgrowth else {return Ok(())};
        if self.dead || s.target.is_some() || !matches!(target.candidate.kind,crate::action::Kind::Character(_)|crate::action::Kind::Apc) {return Ok(())}
        let key=target.candidate.key;
        match r.kind {
            Kind::CNOvergrowthEntangle=>{
                self.overgrowth.as_mut().unwrap().target=Some(key);
                let [x,y,_]=self.position();
                self.native_target_commands.push(NativeTargetCommand {target:key,
                    action:NativeTargetAction::Position {position:[x,y-1,0],forced:true}});
            }
            Kind::CNOvergrowthBug if !stuck=>{
                let motion=r.motions.first().context("missing bug end motion")?;
                self.install_motion(motion.path.clone(),Some(motion.clip.clone()),now)?;
                let x=(self.random.next_value()%30) as i32;
                let z=60+(self.random.next_value()%30) as i32;
                let x=if self.random.next_value()%2==0 {x}else{-x};
                let s=self.overgrowth.as_mut().unwrap();s.phase=1;s.target=Some(key);s.changed=now;s.offset=[x,1,z];
                self.particle=None;self.motion.velocity=[0.;3];
                self.native_target_commands.push(NativeTargetCommand {
                    target: key,
                    action: NativeTargetAction::NativeChange {
                        source: self.candidate().key,
                        category: 0,
                        changes: [stat::MAGICAL_ATTACK, stat::PHYSICAL_ATTACK]
                            .into_iter()
                            .map(|kind| crate::global::status::CreateChangeStatus(kind, true, -100.))
                            .collect(),
                    },
                });
            }
            _=>{}
        }
        Ok(())
    }

    /// 自身或受体注销时解除本实例的关系；相同效果的其他 Bug 继续保留其独立来源。
    pub(super) fn remove_overgrowth(&mut self) {
        if !self.dead {return;}
        let Some(s)=&mut self.overgrowth else {return};let Some(target)=s.target.take() else {return};
        match self.definition.class.overgrowth().map(|r|r.kind) {
            Some(Kind::CNOvergrowthEntangle) if !self.remote||self.peer_id.is_none()=>self.release_entangle_target(target),
            Some(Kind::CNOvergrowthBug)=>self.native_target_commands.push(NativeTargetCommand {target,
                action:NativeTargetAction::NativeChange {source:self.candidate().key,category:0,changes:Vec::new()}}),
            _=>{}
        }
    }

    /// 6C19E0/6C2B10 的释放是原优先级零、非强制的站立请求，不能继承泡泡的优先级三。
    fn release_entangle_target(&mut self,target:Key) {
        self.native_target_commands.push(NativeTargetCommand {target,action:NativeTargetAction::State {
            state:0,arguments:Vec::new(),priority:0,force:false,diagnostic:0,submit:false,
        }});
    }

    /// 6C4DC0/6C1BB0 在致死接触发出销毁；Entangle 的爆炸仍交原 PTL 场景消费者。
    pub(super) fn overgrowth_hp_changed(&mut self)->Result<()> {
        if self.dead || self.hp.is_none_or(|hp|hp>0) {return Ok(())}
        let Some(r)=self.definition.class.overgrowth() else {return Ok(())};
        match r.kind {
            Kind::CNOvergrowthEntangle=>{
                if r.explosion.is_some() {
                    self.outputs.push((self.id,self.position(),self.motion.right,Command::Particle(
                        "passiveobject/monster/cosmofiend/particle/entangleexp.ptl".into(),[0;3])));
                }
                self.destroy()?;
            }
            Kind::CNOvergrowthBug=>self.destroy()?,
            _=>{}
        }
        Ok(())
    }
}
