//! CNDarkSteel 8710E0/871C40的连续波、空中阶段、钢片与云；普通物理和15沿公共来源接口。
use super::*;
use crate::{action::{Candidate,Kind},passive_object::ObjectDefinition,physics::{MotionAxis,BASE_GRAVITY,control::PhysicsControlState}};
use dnf_protocol::peer::{StationaryObjectPacket,PassiveObjectPacket,ParticleMovement,passive_network};

pub(super) struct Parameters {
    pub(super) ints:Vec<i32>,
    wave:Arc<ObjectDefinition>,explosion:Arc<ObjectDefinition>,cloud:Arc<ObjectDefinition>,steel:Projectile,
    motions:[Arc<Motion>;5],
    weight:[crate::passive_object::EffectClip;3],
}
#[derive(Default)]
pub(super) struct Instance {pub(super) scene_added:bool,pub(super) waves:u8,pub(super) jump:u8,pub(super) lifted:bool,pub(super) land_frame:bool,pub(super) weight:u8,pub(super) hold_until:Option<i32>,pub(super) gravity:i32,pub(super) weight_target:Option<(crate::action::Key,i32)>}

/// 8712B6每份钢片固定五次抽样，符号抽样不折叠成一份随机数。
pub(super) fn steel_offsets(mut random:impl FnMut()->i32)->[[i32;3];8] {
    std::array::from_fn(|_|{let mut x=random()%240;let mut y=random()%60;let z=random()%240;
        if random()%2!=0 {x=-x;}if random()%2!=0 {y=-y;}[x,y,z]})
}
impl Parameters {
    /// 两个原登记共用五个ETC槽和30495..30499；空int data保留空查询，不补造追踪速度。
    pub(super) fn load(pvf:&Archive,id:u16,mob:&Doc,motion:impl Fn(&str,usize)->Result<Option<Motion>>)->Result<Option<Arc<Self>>> {
        if !matches!(id,1053|61428){return Ok(None)}
        let ints=mob.last("[int data]").map(|row|(0..row.values.len()).map(|i|row.integer(i)).collect::<Result<Vec<_>>>()).transpose()?.unwrap_or_default();
        let motions=(0..5).map(|i|motion("[etc motion]",i)?.map(Arc::new).context("missing CNDarkSteel etc motion")).collect::<Result<Vec<_>>>()?.try_into().ok().unwrap();
        Ok(Some(Arc::new(Self{ints,wave:ObjectDefinition::load(pvf,30499)?.into(),explosion:ObjectDefinition::load(pvf,30495)?.into(),cloud:ObjectDefinition::load(pvf,30497)?.into(),
            steel:Projectile::load(pvf,30496,"monster/cosmofiend/particle/fallingsteel.ptl")?,motions,
            weight:["monster/cosmofiend/animation_darksteel/darksteelspeedweightgroundstart.ani",
                "monster/cosmofiend/animation_darksteel/darksteelspeedweightgroundloop.ani",
                "monster/cosmofiend/animation_darksteel/darksteelspeedweightspark.ani"].map(|path|crate::passive_object::EffectClip::load(pvf,path)).into_iter().collect::<Result<Vec<_>>>()?.try_into().ok().unwrap()})))
    }
}
impl Monster {
    /// 86E970的派生策略不抽随机，公共50B180完成后只在已证模式上追击或回游。
    pub(super) fn advance_darksteel_ai(&mut self,target:bool,now:i32)->Result<()> {
        if self.data.darksteel.is_none(){return Ok(())}self.advance_native_ai_mode_base(target,now)?;
        let mode=self.native_ai_mode.mode;
        if mode==0 {return self.initialize_native_ai_mode(now)}
        if matches!(mode,4|5) && !target {self.change_native_ai_mode(13,now)?;}
        else if matches!(mode,4|13..=15) && target {self.change_native_ai_mode(5,now)?;}
        Ok(())
    }
    /// 871C40每次状态八重入只清对应计数；离开空中动作移除两份附层，霸体由独立附加维持。
    pub(super) fn enter_darksteel(&mut self,now:i32)->Result<()> {
        if self.data.darksteel.is_none(){return Ok(())}
        let State::Attack(i)=self.state else{return Ok(())};
        self.darksteel.lifted=false;self.darksteel.land_frame=false;
        match self.data.skills[i].index {1=>self.darksteel.waves=0,2=>{self.darksteel.jump=0;self.darksteel.hold_until=None;self.darksteel.gravity=BASE_GRAVITY;},4=>self.darksteel.weight=0,_=>{}}
        let _=now;Ok(())
    }
    /// 原+3B0→+FC换本次主体，不改状态八和原槽；附层由+104调用分别管理。
    fn darksteel_body(&mut self,slot:usize,now:i32)->Result<()> {
        let m=self.data.darksteel.as_ref().unwrap().motions[slot].clone();self.changed_motion=Some(m.clone());
        self.animation=CNRDAnimation::new(m.clip.clone(),now)?;self.animation.advance(now)?;self.refresh_instance_clip();Ok(())
    }
    /// 4C9620定位同一主体，两个席位按物理上升与落地条件消费一次。
    fn darksteel_seek(&mut self,frame:i32,now:i32)->Result<()> {self.animation.seek_to_frame(frame,now)?;Ok(())}
    /// 普通522D60在派生+194之前推进三轴；04接收恢复相同记录，不在接收端重选落点。
    pub(super) fn darksteel_physics(&mut self,map:&CNRDMap,dt:i32)->Result<()> {
        if self.data.darksteel.is_some() && matches!(self.state,State::Attack(i) if self.data.skills[i].index==2) && self.attack_motion.axes.is_some(){self.fly(map,dt)?;}
        Ok(())
    }
    /// 86ECA0使用真正的int列0/1，空列得到零；没有目标时不改现有轴。
    fn darksteel_aim(&mut self)->Result<()> {
        let Some(target)=self.control.target.and_then(|key|self.vapor.scene.iter().find(|c|c.key==key).copied()) else{return Ok(())};
        let p=self.data.darksteel.as_ref().unwrap();let limit=p.ints.first().copied().unwrap_or(0) as f32;
        let rate=p.ints.get(1).copied().unwrap_or(0) as f32*0.001_f32;
        let here=self.position();let dx=(here[0]-target.position[0]) as f32*rate;let dy=(here[1]-target.position[1]) as f32*rate;
        let speed=[dx.clamp(-limit,limit),dy.clamp(-100.,100.)];
        let axes=self.attack_motion.axes.get_or_insert_with(||here.map(|p|MotionAxis{position:p as f32,velocity:0.,acceleration:0,acceleration_remaining_ms:-1}));
        for i in 0..2 {axes[i].velocity=-speed[i];}
        Ok(())
    }
    /// 571010/4931E0只遍历玩家槽，APC和召唤物不进入此次最近玩家落点查询。
    fn darksteel_nearest_player(&self)->Option<Candidate> {
        self.vapor.scene.iter().filter(|c|matches!(c.kind,Kind::Character(_)) && object_distance(self.position(),c.position)<99999).min_by_key(|c|object_distance(self.position(),c.position)).copied()
    }
    /// 8710E0先读已推进帧再生产物件，三连波每次更新只发一份，空中阶段完整保留三千毫秒停留。
    pub(super) fn advance_darksteel(&mut self,player:&mut PlayerCharacter,party:&mut PartyFrame<'_>,map:&CNRDMap,now:i32)->Result<()> {
        let Some(p)=self.data.darksteel.clone() else{return Ok(())};let State::Attack(i)=self.state else{return Ok(())};let slot=self.data.skills[i].index;
        let frame=self.animation.frame.map_or(-1,|f|f as i32);let [x,y,z]=self.position();
        self.objects.install_native_scene(self.identity(),self.vapor.scene.clone());self.objects.install_monster_source(self.instance_candidate(),&self.vapor.scene);
        match slot {
            1 if self.darksteel.waves<3 && frame>=3+i32::from(self.darksteel.waves)=>{
                let count=self.darksteel.waves;self.darksteel.waves+=1;
                // 871181没有4A8E70门，底层2CC仍由公共工厂控制；观察端只推进计数。
                if party.controller {let dx=(i32::from(count)+6+(i32::from(count)+1)*4)*16;
                    self.native_stationary(player,party,now,self.identity(),p.wave.clone(),[x+if self.right{dx}else{-dx},y,z],self.right.into(),0,false)?;}
            },
            2=>{
                if party.controller && frame>=2 && !self.darksteel.lifted {
                    let mut physics=PhysicsControlState{axes:self.position.map(|position|MotionAxis{position,velocity:0.,acceleration:0,acceleration_remaining_ms:-1}),owner_attached:true,locally_controlled:true,synchronization_needed:0};
                    physics.set_acceleration(2,BASE_GRAVITY)?;physics.set_vertical_distance_velocity(800)?;self.attack_motion.axes=Some(physics.axes);self.darksteel_aim()?;
                }
                let velocity=self.attack_motion.axes.map_or(0.,|a|a[2].velocity);
                if velocity>0. && !self.darksteel.lifted {if frame<1 {self.darksteel_seek(1,now)?;}self.darksteel.lifted=true;}
                let landed=z==0 && velocity<=0.;
                if self.darksteel.lifted && landed && !self.darksteel.land_frame {if party.controller && let Some(a)=&mut self.attack_motion.axes {a[0].velocity=0.;a[1].velocity=0.;}self.darksteel_seek(8,now)?;self.darksteel.land_frame=true;}
                match self.darksteel.jump {
                    0 if z>600=>{self.darksteel.jump=1;if let Some(a)=&mut self.attack_motion.axes {self.darksteel.gravity=a[2].acceleration;a[2].acceleration=0;a[2].velocity=0.;}},
                    1=>{
                        self.darksteel.jump=2;self.darksteel.hold_until=Some(now.wrapping_add(3000));
                        if party.controller {for [dx,dy,dz] in steel_offsets(||player.runtime.damage.random_value() as i32) {
                            self.native_moving(player,party,now,&p.steel,[x+if self.right{dx}else{-dx},y+dy,z+dz],self.right,0)?;
                        }}
                    },
                    2 if self.darksteel.hold_until.is_some_and(|end|now.wrapping_sub(end)>=0)=>{self.darksteel.jump=3;},
                    3=>{
                        self.darksteel.jump=4;if let Some(c)=self.darksteel_nearest_player(){for i in 0..2 {self.position[i]=c.position[i] as f32;}}
                        if let Some(a)=&mut self.attack_motion.axes {for i in 0..2 {a[i].position=self.position[i];}a[2].acceleration=self.darksteel.gravity;}
                        self.darksteel_body(0,now)?;
                        for (slot,layer) in [(1,-1),(2,1)] {Self::attach_layer(&mut self.attached,&p.motions[slot],layer,[0;2],now)?;}
                    },
                    4 if z<51 && landed=>{
                        self.darksteel.jump=5;self.native.sounds.push("MATEO_DESTROY");self.objects.outputs.push((0,self.position(),self.right,crate::action::Command::Shake([5,1000])));
                        if party.controller {self.native_stationary(player,party,now,self.identity(),p.explosion.clone(),[x,y,z],self.right.into(),0,false)?;self.switch(State::Waiting,now)?;}
                    },_=>{}
                }
            },
            3 if frame>0 && !self.darksteel.land_frame && party.controller=>{self.darksteel.land_frame=true;self.native_stationary(player,party,now,self.identity(),p.cloud.clone(),[x,y,z],self.right.into(),0,false)?;},
            4 if frame>=0 && self.darksteel.weight==0=>{self.darksteel.weight=1;Self::attach_layer(&mut self.attached,&p.motions[3],1,[0,-70],now)?;},
            4 if frame>0 && self.darksteel.weight==1=>{self.darksteel.weight=2;Self::attach_layer(&mut self.attached,&p.motions[4],2,[0,-120],now)?;self.darksteel.weight_target=self.darksteel_nearest_player().map(|c|(c.key,now));},
            _=>{}
        }
        let _=map;Ok(())
    }
    /// 50D200在原空中阶段不因Jump ANI结束退招，阶段5/状态05另行决定退出。
    pub(super) fn darksteel_holds_attack(&self)->bool {self.data.darksteel.is_some() && matches!(self.state,State::Attack(i) if self.data.skills[i].index==2) && self.darksteel.jump<5}
}

impl Battle {
    /// 动态MOB在真正放入世界表时登记，不能等下一帧重排新增与移除的先后。
    pub(super) fn register_darksteel_monster(&mut self,m:&mut Monster) {
        if m.data.darksteel.is_some() && !m.darksteel.scene_added {m.darksteel.scene_added=true;self.darksteel_bgm=true;}
    }
    /// 51F090在登记到世界时派+164；七号重复登记仍为一份，不按同时存活怪物数量累加。
    pub(super) fn register_darksteel_scene(&mut self) {
        for m in &mut self.monsters {if m.data.darksteel.is_some() && !m.darksteel.scene_added {m.darksteel.scene_added=true;self.darksteel_bgm=true;}}
    }
    /// 首帧绘制可早于Battle更新，已装入世界但尚未领取的新增通知同样选择七号音乐。
    pub fn darksteel_music_active(&self)->bool {
        self.darksteel_bgm || self.monsters.iter().any(|m|m.data.darksteel.is_some() && !m.darksteel.scene_added)
    }
    /// 51DAA0派自身+168：86EA70取消CNRDCountDown并撤销音乐七号，原基类清引用仍由公共生命周期执行。
    pub(super) fn remove_darksteel_scene(&mut self) {self.darksteel_bgm=false;self.countdown.cancel();}

    /// 870AE0在两端调用同一个附加构造，不发送额外属性包；绘制门随实例共享到受体投影。
    pub(super) fn advance_darksteel_weight(&mut self,player:&mut PlayerCharacter,others:&[&PlayerCharacter],now:i32)->Result<()> {
        const CLASS:u32=0xE7DAE4;
        for m in &mut self.monsters {
            if let Some((target,started))=m.darksteel.weight_target.take() {
                let params=m.data.darksteel.as_ref().unwrap();
                self.draw_changes.install(CLASS,crate::action::Key::Monster(m.identity()),target,10000,
                    [11,8].map(|kind|dnf_pvf::equipment::ChangeStatus{kind,percent:true,value:-70.}).into(),&params.weight,started)?;
            }
        }
        let scene=std::iter::once(&*player).chain(others.iter().copied()).filter_map(|p|
            native_scene::character(p,Kind::Character(0),p.runtime.pvp_group.unwrap_or(0)).map(|p|p.candidate)).collect::<Vec<_>>();
        self.draw_changes.advance(&scene,now)?;
        if let Some(id)=player.runtime.network_identity {
            player.runtime.appendages.set_draw_changes(CLASS,self.draw_changes.projection(CLASS,crate::action::Key::Character(id)));
        }
        Ok(())
    }
    /// 6C1DA0收到任何CNDarkSteel移除时解除同类附加及它持有的两份CNChangeStatus。
    pub(super) fn clear_darksteel_weight(&mut self,player:&mut PlayerCharacter) {
        self.draw_changes.remove_class(0xE7DAE4);player.runtime.appendages.set_draw_changes(0xE7DAE4,Vec::new());
    }
    /// 前层附加以受体地面坐标进入公共地图绘制，观察者与控制者使用同一份动画。
    pub fn draw_change_graphics(&self)->impl Iterator<Item=&crate::passive_object::WorldAnimation> {self.draw_changes.graphics()}

    /// 控制席位、原来源类、参数与唯一UID共用静止15验收，报文不携带原攻击帧。
    pub fn receive_darksteel_object(&mut self,sender:u16,p:&StationaryObjectPacket<0>,now:i32)->Result<Option<bool>> {
        if !matches!(p.index,30495|30497|30499){return Ok(None)}
        let Some(seat)=self.roster.members.iter().position(|v|*v==Some(sender)) else{return Ok(Some(false))};
        if sender==self.local_actor() || p.identity[0]!=passive_network(seat as u8) || p.identity[1]==u16::MAX || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity) || !p.direction.horizontal() || p.parameter!=0 || p.position[2]<0 {return Ok(Some(false))}
        let Some(m)=self.monsters.iter_mut().find(|m|Some(m.identity())==p.owner && m.master()==Some(sender) && !m.acknowledged && m.data.darksteel.is_some()) else{return Ok(Some(false))};
        let r=m.data.darksteel.as_ref().unwrap();let definition=match p.index {30495=>r.explosion.clone(),30497=>r.cloud.clone(),_=>r.wave.clone()};
        let owner=m.identity();let attack=m.attack_values();m.objects.install_native_scene(owner,m.vapor.scene.clone());m.objects.install_monster_source(m.instance_candidate(),&m.vapor.scene);
        let remote=std::mem::replace(&mut m.objects.remote,true);let result=m.objects.create_at_level(definition,p.position.map(f32::from),p.direction.initial_right(),now,0);m.objects.remote=remote;result?;
        let o=m.objects.instances.last_mut().context("missing darksteel native object")?;o.receive_projectile(p.identity);o.inherit_monster(&attack);o.set_monster_creator(owner);Ok(Some(true))
    }
    /// FallingSteel的随机仅改变出生点，完整PTL与原构造参数逐项验收，接收端不重新抽样。
    pub fn receive_darksteel_moving(&mut self,sender:u16,p:&PassiveObjectPacket<ParticleMovement>,now:i32)->Result<Option<bool>> {
        if p.index!=30496{return Ok(None)}let Some(seat)=self.roster.members.iter().position(|v|*v==Some(sender)) else{return Ok(Some(false))};
        if sender==self.local_actor() || p.identity[0]!=passive_network(seat as u8) || p.identity[1]==u16::MAX || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity) || p.parameter!=0 || p.secondary!=[u16::MAX,0] || !p.data.is_empty(){return Ok(Some(false))}
        let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==p.owner && m.master()==Some(sender) && !m.acknowledged && m.data.darksteel.is_some()) else{return Ok(Some(false))};
        let projectile=m.data.darksteel.as_ref().unwrap().steel.clone();
        if projectile.movement(p.motion.position,p.motion.right,projectile.initial_yaw()?)?!=p.motion{return Ok(Some(false))}
        let owner=m.identity();let attack=m.attack_values();m.objects.install_native_scene(owner,m.vapor.scene.clone());m.objects.install_monster_source(m.instance_candidate(),&m.vapor.scene);
        let remote=std::mem::replace(&mut m.objects.remote,true);let result=projectile.fire_at_level(&mut m.objects,now,p.motion.position,p.motion.right,
            projectile.lifetime().unwrap_or(-1),[i32::from(p.motion.rotation[0]),i32::from(p.motion.rotation[1])],0).map(|o|o.id);m.objects.remote=remote;let handle=result?;
        let o=m.objects.instances.iter_mut().find(|o|o.id==handle).context("missing steel projectile")?;o.receive_projectile(p.identity);o.inherit_monster(&attack);o.set_monster_creator(owner);Ok(Some(true))
    }
}
