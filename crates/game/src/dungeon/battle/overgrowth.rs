//! 8725E0/870F30 的 CNOvergrowth，帧门、生命阈值和植物声明复用原生对象及 15/16 消费者。
use super::*;
use crate::action::{Candidate,Kind};
use crate::passive_object::{ObjectDefinition,EffectClip};
use dnf_protocol::peer::{StationaryObjectPacket,PassiveObjectPacket,ParticleMovement,passive_network};

pub(super) struct Parameters {
    ints:[i32;8],
    flower:Arc<ObjectDefinition>,
    seed:Projectile,
    sun:Arc<ObjectDefinition>,
    entangle:Arc<ObjectDefinition>,
    bug:Projectile,
    effects:[EffectClip;2],
    layers:[Motion;2],
}

pub(super) struct Instance {
    pub(super) armed:bool,
    pub(super) scene:Arc<[Candidate]>,
    flower_ready:bool,
    checked:Option<i32>,
    pub(super) thresholds:[bool;4],
    pub(super) seed_ready:bool,
    pub(super) half:bool,
    pub(super) sun_ready:bool,
}

impl Default for Instance {
    /// 86F7C0 保留 MOB 的初始开关，四条种子阈值和一次半生命门各有独立消费位。
    fn default()->Self {
        Self {armed:false,scene:Arc::from([]),flower_ready:true,checked:None,
            thresholds:[false;4],seed_ready:false,half:false,sun_ready:false}
    }
}

impl Parameters {
    /// 两个登记共用原 CNOvergrowth 构造；隐式 ANI/PTL 路径来自原常量，而非资源名称猜测。
    pub(super) fn load(pvf:&Archive,id:u16,mob:&Doc,motion:impl Fn(&str,usize)->Result<Option<Motion>>)->Result<Option<Arc<Self>>> {
        if !matches!(id,1052|61427) {return Ok(None)}
        let row=mob.field("[int data]")?;
        Ok(Some(Arc::new(Self {
            ints:(0..8).map(|i|row.integer(i)).collect::<Result<Vec<_>>>()?.try_into().unwrap(),
            flower:Arc::new(ObjectDefinition::load(pvf,30520)?),
            seed:Projectile::load(pvf,30521,"monster/cosmofiend/particle/seed.ptl")?,
            sun:Arc::new(ObjectDefinition::load(pvf,30522)?),
            entangle:Arc::new(ObjectDefinition::load(pvf,30525)?),
            bug:Projectile::load(pvf,30527,"monster/cosmofiend/particle/throwbug.ptl")?,
            effects:[EffectClip::load(pvf,"monster/cosmofiend/animation_overgrowth/ef_castingsummonmonsterflower.ani")?,
                EffectClip::load(pvf,"monster/cosmofiend/animation_overgrowth/ef_overgrowthsuncasting.ani")?],
            layers:[motion("[etc motion]",1)?.context("missing sun casting bottom")?,
                motion("[etc motion]",2)?.context("missing sun casting over")?],
        })))
    }

    /// 8727E0 每次取四次原随机值，重力在同一副本上累积，三个旋转值则逐次覆盖。
    pub(super) fn seed_projectile(&self,doc:&mut dnf_pvf::particle::ParticleDocument,mut draw:impl FnMut()->u32)->Projectile {
        scatter_seed(&self.seed,doc,&mut draw)
    }
}

/// 818FE7 与 8727E0 每发只重抽三轴角度，重力在本次齐射的同一份 PTL 上累积。
pub(super) fn scatter_seed(seed:&Projectile,doc:&mut dnf_pvf::particle::ParticleDocument,mut draw:impl FnMut()->u32)->Projectile {
    for angle in &mut doc.rotation {*angle=(draw()%90) as i32-46;}
    doc.gravity+=(draw()%50) as i32-26;
    seed.with_parameters(doc.clone())
}

impl Monster {
    /// 原场景按模板号统计 905 和 1060，包含尚未注销的两种登记域；不统计待孵化种子。
    fn overgrowth_count(&self)->i32 {
        self.overgrowth.scene.iter().filter(|c|matches!(c.kind,Kind::Monster(905|1060)|Kind::Passive(905|1060))).count() as i32
    }

    /// 870F30 先以旧槽关闭一次性开关，再为新槽恢复帧标志；法阵附层沿原层号运行。
    pub(super) fn enter_overgrowth(&mut self,previous:State,now:i32)->Result<()> {
        let Some(p)=self.data.overgrowth.clone() else {return Ok(())};
        let checked=*self.overgrowth.checked.get_or_insert(self.created);
        if now.wrapping_sub(checked)>=p.ints[0] {
            self.overgrowth.flower_ready=self.overgrowth_count()<p.ints[1];
            self.overgrowth.checked=Some(now);
        }
        if let State::Attack(i)=previous {
            match self.data.skills[i].index {
                1=>self.overgrowth.flower_ready=false,
                2=>self.overgrowth.seed_ready=false,
                3=>self.overgrowth.sun_ready=false,
                _=>{}
            }
        }
        if let State::Attack(i)=self.state {
            let slot=self.data.skills[i].index;
            if (1..=5).contains(&slot) {self.overgrowth.armed=true;}
            if slot==3 {
                for (motion,layer) in p.layers.iter().zip([1,2]) {Self::attach_layer(&mut self.attached,motion,layer,[0;2],now)?;}
            }
        }
        Ok(())
    }

    /// 870A00 仅在种子槽关闭时消费第一条越过的 HP 阈值；太阳严格低于半生命且只开放一次。
    pub(super) fn advance_overgrowth_gates(&mut self) {
        let Some(p)=&self.data.overgrowth else {return};
        if !self.overgrowth.seed_ready {
            if let Some(i)=(0..4).find(|&i|!self.overgrowth.thresholds[i]
                && self.hp<(f64::from(self.max_hp())*f64::from(p.ints[2+i])*f64::from(0.01_f32)) as i32) {
                self.overgrowth.thresholds[i]=true;self.overgrowth.seed_ready=true;
            }
        }
        if !self.overgrowth.half && f64::from(self.hp)<f64::from((f64::from(self.max_hp())*0.5) as f32) {
            self.overgrowth.half=true;self.overgrowth.sun_ready=true;
        }
    }

    /// 三个原开关动态覆盖初始禁用槽，其余攻击仍遵守 MOB 和公共冷却。
    pub(super) fn overgrowth_attack_enabled(&self,slot:usize)->Option<bool> {
        self.data.overgrowth.as_ref()?;
        match slot {1=>Some(self.overgrowth.flower_ready),2=>Some(self.overgrowth.seed_ready),
            3=>Some(self.overgrowth.sun_ready),_=>None}
    }

    /// 8707D0 优先使用已有目标；没有目标时按 0x111 角色域查最近者，不额外增加敌我门。
    fn overgrowth_target(&self)->Option<[i32;3]> {
        if let Some(key)=self.control.target {return self.overgrowth.scene.iter().find(|c|c.key==key).map(|c|c.position);}
        let mut best=999999;let mut point=None;
        for c in self.overgrowth.scene.iter().filter(|c|matches!(c.kind,Kind::Character(_)|Kind::Apc)) {
            let distance=control::distance(self.position(),c.position);
            if distance<best {best=distance;point=Some(c.position);}
        }
        point
    }

    /// 原 +194 的当前帧门消费后不重复补发，种子逐份修改同一 PTL 副本的重力和三轴角度。
    pub(super) fn advance_overgrowth(&mut self,player:&mut PlayerCharacter,party:&mut PartyFrame<'_>,map:&CNRDMap,now:i32)->Result<()> {
        let Some(p)=self.data.overgrowth.clone() else {return Ok(())};
        let State::Attack(i)=self.state else {return Ok(())};
        let slot=self.data.skills[i].index;
        let threshold=match slot {1|4|5=>2,2|3=>6,_=>return Ok(())};
        if !self.overgrowth.armed || self.animation.frame.map_or(0,|f|f as i32)<threshold {return Ok(())}
        self.overgrowth.armed=false;
        let [x,y,z]=self.position();
        if slot==1 {
            self.objects.effects.push(p.effects[0].independent(now,[x+if self.right{45}else{-45},y,z],self.right)?);
            self.native.sounds.push("DEVILFLOWER_GROW");
        } else if slot==2 {self.native.sounds.push("OVERGROWTH_SEED");}
        else if slot==3 {
            self.native.sounds.push("OVERGROWTH_SUN");
            self.objects.effects.push(p.effects[1].independent(now,[x,y,z],self.right)?);
        }
        if !party.controller {return Ok(())}
        self.objects.install_native_scene(self.identity(),self.objects.snapshot());
        match slot {
            1=>{
                let target=self.control.target.and_then(|key|self.overgrowth.scene.iter().find(|c|c.key==key)).map(|c|c.position);
                let position=target.map(|[a,b,_]|[a,b,0]).or_else(|| {
                    let foot=self.footprint();
                    CNRDMap::find_position_step([x,y],300,3,|a,b|map.can_place_character(
                        &CollisionFootprint {position:[a,b,0],..foot},self.data.floating_height,&[])).map(|[a,b]|[a,b,0])
                });
                if let Some(position)=position {self.native_stationary(player,party,now,self.identity(),p.flower.clone(),position,self.right.into(),0,false)?;}
            }
            2=>{
                let count=p.ints[6].min(p.ints[1]-self.overgrowth_count()).max(0);
                let mut doc=p.seed.parameters().clone();
                for _ in 0..count {
                    let seed=p.seed_projectile(&mut doc,||player.runtime.damage.random_value());
                    self.native_moving(player,party,now,&seed,[x+if self.right{50}else{-50},y+1,z+112],self.right,0)?;
                }
            }
            3=>{self.native_stationary(player,party,now,self.identity(),p.sun.clone(),[x,y,y+120],self.right.into(),0,false)?;}
            4=>if let Some([a,b,_])=self.overgrowth_target() {
                self.native_stationary(player,party,now,self.identity(),p.entangle.clone(),[a,b,0],self.right.into(),0,false)?;
            },
            5=>{self.native_moving(player,party,now,&p.bug,[x+if self.right{60}else{-60},y,z+90],self.right,0)?;}
            _=>{}
        }
        Ok(())
    }
}

impl Battle {
    /// 十八字节原生临时命中保留源 OBJ 的席位控制，不按其根怪物当前的控制者重新归属。
    pub fn receive_native_temporary(&mut self,sender:u16,p:&StationaryObjectPacket<18>,now:i32)->Result<Option<bool>> {
        if p.index!=48037 {return Ok(None)}
        let Some(seat)=self.roster.members.iter().position(|v|*v==Some(sender)) else {return Ok(Some(false))};
        if sender==self.local_actor() || p.identity[0]!=passive_network(seat as u8)
            || self.has_object(p.identity) || self.summons.retired.contains(&p.identity) {return Ok(Some(false))}
        for m in &mut self.monsters {
            if let Some(result)=m.objects.receive_overgrowth_temporary(p,now)? {return Ok(Some(result))}
        }
        Ok(Some(false))
    }

    /// 原生静止植物只按原类、声明、参数与完整席位身份验收，15 可先于源怪物的 05。
    pub fn receive_overgrowth_object(&mut self,sender:u16,p:&StationaryObjectPacket<0>,now:i32)->Result<Option<bool>> {
        if !matches!(p.index,30520|30522|30525) {return Ok(None)}
        let Some(seat)=self.roster.members.iter().position(|v|*v==Some(sender)) else {return Ok(Some(false))};
        if sender==self.local_actor() || p.identity[0]!=passive_network(seat as u8) || p.identity[1]==u16::MAX
            || self.has_object(p.identity) || self.summons.retired.contains(&p.identity) || !p.direction.horizontal() || p.parameter!=0 {
            return Ok(Some(false))
        }
        let Some(m)=self.monsters.iter_mut().find(|m|Some(m.identity())==p.owner && m.master()==Some(sender)
            && !m.acknowledged && m.data.overgrowth.is_some()) else {return Ok(Some(false))};
        let r=m.data.overgrowth.as_ref().unwrap();
        let def=match p.index {30520=>r.flower.clone(),30522=>r.sun.clone(),_=>r.entangle.clone()};
        if p.index==30522 {if i32::from(p.position[2])!=i32::from(p.position[1])+120 {return Ok(Some(false))}}
        else if p.position[2]!=0 {return Ok(Some(false))}
        let owner=m.identity();let attack=m.attack_values();
        m.objects.install_native_scene(owner,m.objects.snapshot());
        m.objects.install_monster_source(m.instance_candidate(),&m.overgrowth.scene);
        let remote=std::mem::replace(&mut m.objects.remote,true);
        let result=m.objects.create_at_level(def,p.position.map(f32::from),p.direction.initial_right(),now,p.parameter);
        m.objects.remote=remote;result?;
        let o=m.objects.instances.last_mut().context("missing overgrowth object")?;
        o.receive_projectile(p.identity);o.inherit_monster(&attack);o.set_monster_creator(owner);
        Ok(Some(true))
    }

    /// 种子的三轴随机与累计重力有原上界，其余完整 PTL 仍逐字段等于本类声明；接收端不重抽随机。
    pub fn receive_overgrowth_moving(&mut self,sender:u16,p:&PassiveObjectPacket<ParticleMovement>,now:i32)->Result<Option<bool>> {
        if !matches!(p.index,30521|30527) {return Ok(None)}
        let Some(seat)=self.roster.members.iter().position(|v|*v==Some(sender)) else {return Ok(Some(false))};
        if sender==self.local_actor() || p.identity[0]!=passive_network(seat as u8) || p.identity[1]==u16::MAX
            || self.has_object(p.identity) || self.summons.retired.contains(&p.identity) || p.parameter!=0
            || p.secondary!=[u16::MAX,0] || !p.data.is_empty() {return Ok(Some(false))}
        let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==p.owner && m.master()==Some(sender)
            && !m.acknowledged && m.data.overgrowth.is_some()) else {return Ok(Some(false))};
        let r=m.data.overgrowth.as_ref().unwrap();
        let projectile=if p.index==30521 {
            let mut doc=r.seed.parameters().clone();let count=r.ints[6];
            let gravity=i32::from(p.motion.gravity);
            if p.motion.rotation.iter().any(|v|!(-46..=43).contains(v))
                || !(doc.gravity-26*count..=doc.gravity+23*count).contains(&gravity) {return Ok(Some(false))}
            doc.gravity=gravity;doc.rotation=p.motion.rotation.map(i32::from);r.seed.with_parameters(doc)
        } else {r.bug.clone()};
        if projectile.movement(p.motion.position,p.motion.right,projectile.initial_yaw()?)?!=p.motion {return Ok(Some(false))}
        let owner=m.identity();let attack=m.attack_values();
        m.objects.install_native_scene(owner,m.objects.snapshot());
        m.objects.install_monster_source(m.instance_candidate(),&m.overgrowth.scene);
        let remote=std::mem::replace(&mut m.objects.remote,true);
        let handle=projectile.fire_at_level(&mut m.objects,now,p.motion.position,p.motion.right,
            projectile.lifetime().unwrap_or(-1),[i32::from(p.motion.rotation[0]),i32::from(p.motion.rotation[1])],0).map(|o|o.id);
        m.objects.remote=remote;let handle=handle?;
        let o=m.objects.instances.iter_mut().find(|o|o.id==handle).context("missing overgrowth projectile")?;
        o.receive_projectile(p.identity);o.inherit_monster(&attack);o.set_monster_creator(owner);
        Ok(Some(true))
    }
}
