//! CNEnhancedMagicMissile的原始载荷及状态三数值；构造、选敌、运动和图形消费共用同一实例。

const ENHANCED_START: u8 = crate::passive_object::state::FIRST_CUSTOM;
const ENHANCED_FLIGHT: u8 = 3;

use crate::character::active_status::ActiveStatus;
use crate::global::animation::{IsEnd, ProcAnimation, SetfRotateAngle};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetYPos;
use super::*;
use crate::attack::AttackActiveStatus;

pub(in crate::passive_object) struct EnhancedParameters {
    pub percent:i32,pub fixed:i32,pub maximum:i32,pub limits:[i32;6],pub percentages:[i32;10],pub stone:Option<AttackActiveStatus>,
}
impl EnhancedParameters {
    /// 68DC20按WORD、DWORD、BYTE及有符号位置读取39字节前缀，余13字节为原第一空槽石化数据。
    pub(in crate::passive_object) fn read(data:&[u8])->Result<Self> {
        let mut r=dnf_protocol::Reader::new(data);let percent=i32::from(r.u16()?);let fixed=r.u32()? as i32;
        let maximum=i32::from(r.u8()?);let mut limits=[0;6];
        for n in &mut limits[..3] {*n=i32::from(r.u16()? as i16);}
        for n in &mut limits[3..] {*n=i32::from(r.u16()?);}
        let mut percentages=[0;10];for n in &mut percentages {*n=i32::from(r.u16()?);}
        let stone=if data.len()>39 {
            let probability=f32::from_bits(r.u32()?);ensure!(probability.is_finite(),"invalid enhanced missile probability");
            Some(AttackActiveStatus{status: ActiveStatus::Lightning as i32,probability,level:i32::from(r.u8()?),duration:r.u32()? as i32,parameters:vec![r.u32()? as i32]})
        }else {None};r.finish()?;
        Ok(Self{percent,fixed,maximum,limits,percentages,stone})
    }
    /// 68D100先按本次跳数取十项衰减，再用已经截断的百分比归一化固定值，不能复用首击比例。
    pub(in crate::passive_object) fn attack(
        &self,
        count: i32,
        base: &AttackInfo,
    ) -> Result<AttackInfo> {
        let index = if count.wrapping_sub(1) < 9 {
            count.wrapping_sub(1)
        } else {
            9
        };
        let rate = *self
            .percentages
            .get(usize::try_from(index)?)
            .context("invalid enhanced hop count")?;
        let percent = self.percent.wrapping_mul(rate) / 100;
        ensure!(percent != 0, "invalid enhanced attack percentage");
        let mut attack = base.clone();
        SetCurrentAttackBonusRate(&mut attack, percent.wrapping_sub(100));
        SetCurrentAttackPower(
            &mut attack,
            (self.fixed.wrapping_mul(rate) / percent) as f32,
        );
        Ok(attack)
    }
}

/// 68D100以三轴欧氏距离先截断，再按SD的emm velocity计算毫秒；零距离保留零时长。
pub(in crate::passive_object) fn duration(from:[i32;3],to:[i32;3],velocity:i32)->Result<i32> {
    ensure!(velocity>0,"invalid enhanced missile velocity");
    let squared=(0..3).map(|i|{let delta=f64::from(to[i].wrapping_sub(from[i]));delta*delta}).sum::<f64>();
    let distance=crate::numeric::truncate_i32(squared.sqrt());
    Ok(crate::numeric::truncate_i32(f64::from(distance as f32)*f64::from(1000_f32)/f64::from(velocity as f32)))
}

pub(in crate::passive_object) struct EnhancedDefinition {
    heads:Vec<AttachedClip>,familiar:[[Option<AttachedClip>;6];3],great:EffectClip,tails:Vec<EffectClip>,velocity:i32,hit_delay:i32,
}
pub(in crate::passive_object) struct Enhanced {
    parameters:Option<EnhancedParameters>,base:Option<AttackInfo>,grade:usize,phase:u8,started:i32,first:bool,
    count:i32,target:Option<Key>,origin:[i32;3],destination:[i32;3],goal:[i32;3],duration:i32,hit:bool,after_contact:Option<i32>,
    visited:std::collections::VecDeque<Key>,heading:Option<usize>,tail:std::cell::RefCell<Option<EnhancedTail>>,
}
struct EnhancedTail {shape:crate::character::action_effects::CNDrawTail,frames:Vec<WorldAnimation>}
impl EnhancedDefinition {
    /// 68E0C0三档Familiar及15个方向槽来自原赋值实参；尾图在原三档数量内按1至5选取。
    pub(in crate::passive_object) fn load(pvf:&Archive,owner:&str,names:&[String])->Result<Arc<Self>> {
        ensure!(names.len()==15,"invalid EnhancedMagicMissile motions");
        let heads=names.iter().enumerate().map(|(i,n)|AttachedClip::load(pvf,owner,n,0,if i<5 {0}else if i<10 {1}else{2})).collect::<Result<_>>()?;
        let rows:[[_;6];3]=[
            [Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/fail_n.ani"),Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/fail_d.ani"),Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/Fail1.ani"),Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/Fail2.ani"),Some("character/mage/effect/animation/familiar/flashfail.ani"),None],
            [Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/success_n.ani"),Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/success_d.ani"),None,None,Some("character/mage/effect/animation/familiar/flashsuccess1.ani"),Some("character/mage/effect/animation/familiar/flashsuccess2.ani")],
            [Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/great_n.ani"),Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/great_d.ani"),Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/Great1.ani"),Some("passiveobject/character/mage/animation/enhancedmagicmissile/familiar/Great2.ani"),Some("character/mage/effect/animation/familiar/flashgreat1.ani"),Some("character/mage/effect/animation/familiar/flashgreat2.ani")],
        ];
        let mut familiar=Vec::new();
        for row in rows {let mut clips=Vec::new();for (i,name) in row.into_iter().enumerate() {
            clips.push(name.map(|name|{
                let fx=EffectClip::load(pvf,name)?;Ok::<_,anyhow::Error>(AttachedClip{path:fx.path.to_owned(),clip:fx.clip.clone(),frame:0,layer:i as i32})
            }).transpose()?);
        }familiar.push(clips.try_into().map_err(|_|anyhow::anyhow!("invalid familiar slots"))?);}
        let sd=dnf_pvf::sd::Document::parse(&pvf.read("data/skill/mage.sd")?)?;
        Ok(Arc::new(Self{heads,familiar:familiar.try_into().map_err(|_|anyhow::anyhow!("invalid familiar grades"))?,
            great:EffectClip::load(pvf,"passiveobject/character/mage/animation/enhancedmagicmissile/familiar/great_d2.ani")?,
            tails:["passiveobject/character/mage/animation/enhancedmagicmissile/tail1.ani","passiveobject/character/mage/animation/enhancedmagicmissile/tail2.ani","passiveobject/character/mage/animation/enhancedmagicmissile/tail3.ani","passiveobject/character/mage/animation/enhancedmagicmissile/tail4.ani","passiveobject/character/mage/animation/enhancedmagicmissile/tail5.ani"].into_iter().map(|p|EffectClip::load(pvf,p)).collect::<Result<_>>()?,
            velocity:*sd.integers.get("emm velocity").context("missing emm velocity")?,hit_delay:*sd.integers.get("emm hit delay").context("missing emm hit delay")?}))
    }
}
impl PassiveObject {
    /// 68C9D0通过原+238进入2；首帧Familiar单独于随后飞行方向动画运行。
    pub(in crate::passive_object) fn start_enhanced(&mut self)->Result<()> {
        let factory::Class::EnhancedMagicMissile(definition)=&self.definition.class else{return Ok(())};
        let definition=definition.clone();let grade=usize::try_from(self.level)?;ensure!(grade<3,"invalid enhanced grade");
        let position=self.position();let now=self.motion.spawn.at;
        self.mage_enhanced=Some(Enhanced{parameters:None,base:None,grade,phase:ENHANCED_START,started:now,first:true,count:0,target:None,
            origin:position,destination:position,goal:position,duration:0,hit:false,after_contact:None,visited:Default::default(),heading:None,tail:Default::default()});
        let clips=&definition.familiar[grade];let body=clips[0].as_ref().context("missing Familiar body")?;
        self.install_motion(body.path.clone(),Some(body.clip.clone()),now)?;
        for clip in clips[1..].iter().flatten() {let mut layer=clip.start(now,0.)?;if layer.layer==4{layer.clock.set_flip_type(3);}self.attached.push(layer);}
        self.received_state=Some(ENHANCED_START);Ok(())
    }
    /// 68DC20不再向来源重新取固定伤害；原生产者已经完成技能及亲和修正，双方只消费相同载荷。
    pub(in crate::passive_object) fn install_enhanced(&mut self,data:&[u8])->Result<()> {
        let parameters=EnhancedParameters::read(data)?;let attack=self.attack.as_mut().context("missing EnhancedMagicMissile ATK")?;
        if let Some(stone)=&parameters.stone && let Some(slot)=attack.first_empty_status() {*slot=stone.clone();}
        let s=self.mage_enhanced.as_mut().context("missing EnhancedMagicMissile instance")?;
        s.base=Some(attack.clone());s.parameters=Some(parameters);Ok(())
    }
}

impl PassiveObject {
    /// 68CC80→63C860在实际绘制调用时记录当前位置；同位置重画不新增尾迹，图形不参与任何碰撞。
    pub fn draw_native_tail(&self,quality:usize,now:i32,mut draw:impl FnMut(usize,&WorldAnimation)->Result<()>)->Result<()> {
        let (Some(s),factory::Class::EnhancedMagicMissile(definition))=(&self.mage_enhanced,&self.definition.class) else{return Ok(())};
        let mut storage=s.tail.borrow_mut();
        if storage.is_none() {
            let count = *[10, 20, 30].get(quality).context("invalid tail quality")?;
            let mut frames = Vec::new();
            for i in 0..count {
                let index = GetUniformVelocity(1., 6., i, count).min(5) - 1;
                frames.push(definition.tails[index as usize].CreatePooledObject(
                    self.motion.spawn.at,
                    s.origin,
                    true,
                )?);
            }
            let mut shape=crate::character::action_effects::CNDrawTail::distance_records((0..count as usize).map(|i|(i,9)).collect(),false);
            shape.advance(s.origin);*storage=Some(EnhancedTail{shape,frames});
        }
        if s.phase != ENHANCED_FLIGHT {
            return Ok(());
        }
        let tail = storage.as_mut().unwrap();
        tail.shape.advance(self.position());
        let samples = tail.shape.rotated_samples().collect::<Vec<_>>();
        for (slot, _, position, rotation) in samples {
            let frame = &mut tail.frames[slot];
            frame.position = position;
            ProcAnimation(&mut frame.animation, now)?;
            SetfRotateAngle(&mut frame.animation, rotation);
            draw(slot, frame)?;
        }
        Ok(())
    }
}

/// 68C9F0按原五个单精度方向常量比较剩余角，X为零时仍朝右且保留atan2零向量结果。
pub(in crate::passive_object) fn head_direction(origin:[i32;3],goal:[i32;3])->(bool,usize,f32) {
    let dx=goal[0].wrapping_sub(origin[0]);let dy=goal[1].wrapping_sub(origin[1]);let dz=goal[2].wrapping_sub(origin[2]);
    let theta=crate::global::math::Atan2(f64::from(dz.wrapping_sub(dy)), f64::from((dx as f32) as i32).abs());
    let directions=[f32::from_bits(0xBFC8F5C3),f32::from_bits(0xBEE147AE),0.,f32::from_bits(0x3EE147AE),f32::from_bits(0x3FC8F5C3)];
    let mut slot=0;let mut residual=(theta-f64::from(directions[0])) as f32;
    for (i,angle) in directions.into_iter().enumerate().skip(1) {
        let difference=theta-f64::from(angle);
        if difference.abs()<f64::from(residual).abs() {slot=i;residual=difference as f32;}
    }
    (dx>=0,slot,residual)
}
impl PassiveObject {
    /// 68CEC0与68D8E0共用原4FB700敌我、当前受击框和死亡门；资格按完整Key关联活动库存。
    fn enhanced_candidates(&self)->Vec<NativeTarget> {
        let me=self.candidate();let subject=crate::action::Subject{me,objects:&self.scene,master:me.master,frame:0,hit:None,removed:None,attacker:None};
        subject.enemies().filter_map(|c|self.native_targets.iter().find(|t|t.candidate.key==c.key).copied())
            .filter(|t|self.hold_targets.iter().any(|h|h.key==t.candidate.key && h.hittable)).collect()
    }
    /// 原首次矩形检查使用中心点，距离同分保留活动表中首个目标，Z上限单独判断。
    pub(in crate::passive_object) fn enhanced_first_target(&self)->Option<NativeTarget> {
        let params = self.mage_enhanced.as_ref()?.parameters.as_ref()?;
        let [half_width, near, far, _, max_z, _] = params.limits;
        crate::global::object::FindTarget(
            self.position(),
            self.motion.right,
            [near, far, half_width, max_z],
            self.enhanced_candidates().into_iter().map(|target| (target, target.candidate.position)),
        )
    }
    /// 68D8E0将首次出现的候选尾插，按已记录次序找仍合格的对象；当前目标独立排除。
    fn enhanced_next_target(&mut self)->Option<NativeTarget> {
        let s=self.mage_enhanced.as_ref()?;let p=s.parameters.as_ref()?;let here=self.position();let current=s.target;
        let eligible=self.enhanced_candidates().into_iter().filter(|t|Some(t.candidate.key)!=current && t.candidate.position[2]<=p.limits[4]
            && crate::global::motion::GetDistanceObject(here,t.candidate.position, false)<=p.limits[3]).collect::<Vec<_>>();
        let s=self.mage_enhanced.as_mut().unwrap();
        for t in &eligible {if !s.visited.contains(&t.candidate.key){s.visited.push_back(t.candidate.key);}}
        s.visited.iter().find_map(|key|eligible.iter().find(|t|t.candidate.key==*key).copied())
    }
    /// 三个原有符号坐标之后可附408890的完整网络域/UID，保持原04以外的状态三参数布局。
    fn enhanced_arguments(target:Option<NativeTarget>,fallback:[i32;3])->Vec<i32> {
        if let Some(t)=target {
            let [x,y,z]=t.candidate.position;let mut args=vec![x,y.wrapping_add(1),z.wrapping_add(t.height/2)];
            if let Some([network,uid])=t.candidate.network {args.push(((u32::from(network)<<16)|u32::from(uid)) as i32);}
            args
        }else{fallback.to_vec()}
    }
    /// 68C9F0仅在方向槽变化时重启主体及两附层，其余Familiar闪光继续自身时钟。
    fn enhanced_heading(&mut self,now:i32)->Result<()> {
        let factory::Class::EnhancedMagicMissile(definition)=&self.definition.class else{return Ok(())};let definition=definition.clone();
        let s=self.mage_enhanced.as_ref().context("missing enhanced state")?;
        let (right,heading,rotation)=head_direction(s.origin,s.goal);self.motion.right=right;
        if s.heading!=Some(heading) {
            let other=self.attached.drain(..).filter(|a|a.layer!=1 && a.layer!=2 && a.layer!=3).collect::<Vec<_>>();
            let clip=&definition.heads[heading];self.install_motion(clip.path.clone(),Some(clip.clip.clone()),now)?;self.attached.extend(other);
            for index in [heading+5,heading+10] {self.attached.push(definition.heads[index].start(now,rotation)?);}
            self.mage_enhanced.as_mut().unwrap().heading=Some(heading);
        }
        if let Some(clock) = &mut self.animation {
            SetfRotateAngle(clock, rotation);
        }
        for layer in &mut self.attached {
            if matches!(layer.layer, 1 | 2) {
                SetfRotateAngle(&mut layer.clock, rotation);
            }
        }
        Ok(())
    }
    /// 68D100状态三完成跳数自增、首末坐标、目标引用和每跳ATK；远端只消费同一向量。
    pub(in crate::passive_object) fn enhanced_state(&mut self,state:u8,args:&[i32],now:i32)->Result<()> {
        ensure!(state==ENHANCED_FLIGHT && matches!(args.len(),3|4),"invalid enhanced state arguments");
        let factory::Class::EnhancedMagicMissile(definition)=&self.definition.class else{anyhow::bail!("not EnhancedMagicMissile")};
        let definition=definition.clone();let current=self.position();
        let target=args.get(3).and_then(|id|{let bits=*id as u32;let id=[(bits>>16) as u16,bits as u16];
            self.native_targets.iter().find(|t|t.candidate.network==Some(id)).map(|t|t.candidate.key)});
        let s=self.mage_enhanced.as_mut().context("missing enhanced instance")?;
        s.origin=if s.phase==ENHANCED_FLIGHT {s.goal}else{current};s.destination=args[..3].try_into()?;s.goal=s.destination;
        s.duration=duration(s.origin,s.destination,definition.velocity)?;s.started=now;s.phase=ENHANCED_FLIGHT;s.hit=false;s.count=s.count.wrapping_add(1);s.target=target;
        let parameters=s.parameters.as_mut().context("missing enhanced parameters")?;
        if args.len()==3 && s.count==1 {parameters.maximum=1;}
        if let Some(key)=target {s.visited.retain(|old|*old!=key);s.visited.push_back(key);}
        self.attack=Some(parameters.attack(s.count,s.base.as_ref().context("missing enhanced base ATK")?)?);
        if let Some(tail)=s.tail.borrow_mut().as_mut() {tail.shape.advance(s.origin);}
        self.history.reset_for_attack();self.enhanced_heading(now)?;self.received_state=Some(ENHANCED_FLIGHT);self.class_sound("ARCTICF_MCIRCLE");Ok(())
    }
    /// 原+2A0控制端先提交状态三，再由同一实例进入状态，05及随后的13保留先后次序。
    fn request_enhanced_state(&mut self,args:Vec<i32>,now:i32)->Result<()> {
        if let Some([network_id,object_id])=self.peer_id {
            self.messages.push(dnf_protocol::peer::ObjectMessage::State(SetStatePacket{network_id,object_id,state:ENHANCED_FLIGHT,arguments:args.clone()}).message()?);
        }
        self.enhanced_state(ENHANCED_FLIGHT,&args,now)
    }
    /// 68E780按不变时长插值三轴，目标移动超出原追踪半径才断开；命中和下一跳分别受控制端门约束。
    pub(in crate::passive_object) fn advance_enhanced(&mut self,now:i32,effects:&mut Vec<WorldAnimation>)->Result<()> {
        if !self.class_updates || self.dead || self.mage_enhanced.is_none() {return Ok(());}
        // +168 → 68D840 清出已经退场的目标。命中入队后目标可能先被另一来源移除。
        if !self.native_hits.is_empty() && self.native_hits.iter().all(|h|!self.native_targets.iter()
            .any(|t|t.candidate.key==h.target && t.candidate.alive)) {
            self.native_hits.clear();
            if let Some(s)=&mut self.mage_enhanced && let Some(key)=s.target.take() {
                s.visited.retain(|old|*old!=key);
                s.after_contact=None;
            }
            if self.pending_contact {return self.finish_native_contact_attempt();}
        }
        if self.pending_contact {return Ok(());}
        let factory::Class::EnhancedMagicMissile(definition)=&self.definition.class else{return Ok(())};let definition=definition.clone();
        let controls=!self.remote || self.peer_id.is_none();let s=self.mage_enhanced.as_mut().unwrap();
        if s.phase==ENHANCED_START {
            if std::mem::take(&mut s.first) && s.grade==2 {
                let reference=self.peer_id.map(|id|GraphicReference{object:GraphicObject::Network(id),before:false});
                effects.push(definition.great.referenced(now,self.position(),self.motion.right,reference)?);
            }
            if controls && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                let target = self.enhanced_first_target();
                let p = self
                    .mage_enhanced
                    .as_ref()
                    .unwrap()
                    .parameters
                    .as_ref()
                    .context("missing enhanced parameters")?;
                let [x, y, z] = self.position();
                let fallback = [
                    x.wrapping_add(if self.motion.right {
                        p.limits[2]
                    } else {
                        -p.limits[2]
                    }),
                    y,
                    z,
                ];
                self.request_enhanced_state(Self::enhanced_arguments(target, fallback), now)?;
            }
            return Ok(());
        }
        let target=s.target.and_then(|key|self.native_targets.iter().find(|t|t.candidate.key==key).copied());
        if let Some(target)=target {
            let p=s.parameters.as_ref().context("missing enhanced parameters")?;let [x,y,z]=target.candidate.position;
            let moved=crate::global::motion::GetDistanceObject(s.destination,[x,y+1,z], false);
            if moved>p.limits[5] || z>p.limits[4] {s.target=None;}else{s.goal=[x,y+1,z+target.height/2];}
        }else if let Some(key)=s.target.take(){s.visited.retain(|old|*old!=key);}
        let elapsed=now.wrapping_sub(s.started);let position=std::array::from_fn(|i|GetUniformVelocity(s.origin[i] as f32,s.goal[i] as f32,elapsed,s.duration));
        self.motion.position=position.map(|v|v as f32);self.motion.velocity=[0.;3];
        if !s.hit && elapsed>=s.duration {
            s.hit=true;
            if controls {
                if let Some(target)=target.filter(|t|Some(t.candidate.key)==s.target && t.candidate.position[2]<=s.parameters.as_ref().unwrap().limits[4]) {
                    self.native_hits.push(NativeHit{target:target.candidate.key,contact:crate::collision::CollisionBox{origin:s.goal.map(|v|v as f32),size:[0.;3]},flags:[1,1]});
                }
                if s.count>=s.parameters.as_ref().unwrap().maximum {
                    if self.native_hits.is_empty(){self.destroy()?;}else{self.pending_contact=true;self.enhanced_heading(now)?;}
                    return Ok(());
                }
            }
        }
        self.enhanced_heading(now)?;
        let s=self.mage_enhanced.as_mut().unwrap();
        if controls && elapsed>=s.duration.wrapping_add(definition.hit_delay) {
            // 68E780 先完整执行 4FAF50，再用 68D8E0 换目标。慢帧可同时越过命中与换跳两个时刻。
            // 在 13 使用本跳 ATK 和目标之前不能发下一份 05，也不能因没有下个目标提前销毁。
            if !self.native_hits.is_empty() {s.after_contact=Some(now);}
            else {self.advance_enhanced_target(now)?;}
        }
        Ok(())
    }

    /// 68ED21 的换跳和 68EDE9 没有候选时的销毁共用同一出口，保留原检查时刻。
    fn advance_enhanced_target(&mut self,now:i32)->Result<()> {
        if let Some(target)=self.enhanced_next_target() {
            self.request_enhanced_state(Self::enhanced_arguments(Some(target),[0;3]),now)
        }else{self.destroy()}
    }

    /// 同帧 4FAF50 的返回包括 STUCK 和防御拒绝。公共接触回调可能多次进入，只核销一次。
    pub(in crate::passive_object) fn finish_enhanced_contact(&mut self)->Result<()> {
        if !self.dead && self.native_hits.is_empty() && let Some(now)=self.mage_enhanced.as_mut().and_then(|s|s.after_contact.take()) {
            self.advance_enhanced_target(now)?;
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 68E780 只接受状态三中已确认的目标。
    pub(in crate::passive_object) fn enhanced_accepts_contact(&self, target: Key) -> bool {
        self.mage_enhanced.as_ref().is_none_or(|s| s.phase == ENHANCED_FLIGHT && s.target == Some(target))
    }
    /// 原68D100只接受状态三及三坐标/附完整身份两种向量，05公共入口按实例能力放行。
    pub(crate) fn accepts_enhanced_state(&self,state:u8,arguments:&[i32])->bool {
        self.mage_enhanced.is_some() && state==ENHANCED_FLIGHT && matches!(arguments.len(),3|4)
    }
    /// 原虚接口+A4的68CC40在飞行期返回起点与当前终点的较大Y，尾迹随同一节点排序。
    pub fn drawing_y(&self) -> i32 {
        self.mage_enhanced
            .as_ref()
            .filter(|s| s.phase == ENHANCED_FLIGHT)
            .map_or_else(|| GetYPos(self), |s| s.origin[1].max(s.goal[1]))
    }
}
