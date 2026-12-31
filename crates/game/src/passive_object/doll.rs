//! 5F5ED0、5F61C0 的 CNProvocationDollCreater。召唤声明随后由原来源角色的公共入口发布。
use crate::global::object::GetZPos;
use super::*;
use crate::{character::runtime::CharacterRuntime,skill::SkillModifierChain};
use dnf_protocol::peer::{SummonPacket,SummonParameters};

pub(super) struct State {pub grade:u8,source:Option<Identity>,delivered:std::cell::Cell<bool>}
#[derive(Clone)]
pub(super) struct Declaration {id:u32,packet:SummonPacket}
impl Declaration {
    /// 945597 由创建者控制席位担保位置；每个投掷实例只能核销一次，不能按施法者永久去重。
    fn accepts(&self,p:&SummonPacket)->bool {
        let [row]=p.monsters.as_slice() else{return false};
        let mut expected=self.packet.clone();expected.monsters[0].identity=row.identity;
        expected.monsters[0].position=row.position;expected==*p
    }
}
impl PassiveObject {
    /// 5F6060 保留完整运动块，只清 X 首组端点；Z 原点、重力和经过时间都沿用旧运动。
    pub(super) fn stop_doll(&mut self,map:&crate::world::CNRDMap,bodies:&[MovementBody],now:i32)->Result<bool> {
        let Some(doc)=&self.particle else{return Ok(false)};
        if doc.axes[0].first==[0;2] {return Ok(false)}
        let position=self.position();
        let point=if self.can_move_to([position[0],position[1],0],Some(map),bodies,&mut None) {Some([position[0],position[1]])}
            else {crate::global::motion::SimpleMoveToNearMovablePos([position[0],position[1]],100,|x,y|self.can_move_to([x,y,0],Some(map),bodies,&mut None))};
        let Some([x,y])=point else{return Ok(false)};
        let mut doc=(**doc).clone();crate::global::particle::SetSpeedToMoveParticle(&mut doc, 0, 0);let doc=Arc::new(doc);
        let mut origin=self.motion.spawn.position.map(round_coordinate);
        origin[0]=x;origin[1]=y;
        let motion=super::moving::movement(&doc,origin,self.motion.right)?;
        let elapsed=self.motion.elapsed_ms(now);
        if let Some(identity)=self.peer_id {self.messages.push(dnf_protocol::peer::SetParticlePacket{identity,motion:Some((motion.raw_block(),elapsed))}.message());}
        self.install_particle_motion(doc,&motion,elapsed,now)?;Ok(true)
    }

    /// 原 09 接收不重新求碰撞时刻，完整非坐标字段仍只能来自这份已登记 PTL。
    pub(super) fn receive_doll_motion_without_map(&mut self,p:&dnf_protocol::peer::SetParticlePacket,now:i32)->Result<bool> {
        let Some((bytes,elapsed))=&p.motion else{return Ok(false)};
        let Some(doc)=&self.particle else{return Ok(false)};
        if *elapsed<0 || doc.axes[0].first==[0;2] || doc.life.is_some_and(|life|life>0 && *elapsed>life) {return Ok(false)}
        let position=std::array::from_fn(|i|i32::from_le_bytes(bytes[i*4..i*4+4].try_into().unwrap()));
        if position[2]!=round_coordinate(self.motion.spawn.position[2]) {return Ok(false)}
        let mut doc=(**doc).clone();crate::global::particle::SetSpeedToMoveParticle(&mut doc, 0, 0);let doc=Arc::new(doc);
        let motion=super::moving::movement(&doc,position,self.motion.right)?;
        if motion.raw_block()!=*bytes {return Ok(false)}
        self.install_particle_motion(doc,&motion,*elapsed,now)?;Ok(true)
    }

    /// APC 和怪物世界持有地图时，09 的新平面落点还须通过原脚印检查。
    pub(super) fn receive_doll_motion(&mut self,p:&dnf_protocol::peer::SetParticlePacket,map:&crate::world::CNRDMap,bodies:&[MovementBody],now:i32)->Result<bool> {
        let Some((bytes,_))=&p.motion else{return Ok(false)};
        let x=i32::from_le_bytes(bytes[..4].try_into().unwrap());let y=i32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if !self.can_move_to([x,y,0],Some(map),bodies,&mut None) {return Ok(false)}
        self.receive_doll_motion_without_map(p,now)
    }

    /// 原追加区是一个 BYTE；三表示普通舒露露，零至二由改良技能自己的动画分支处理。
    pub(super) fn install_doll_parameters(&mut self,source:&CharacterRuntime,_modifier:&mut SkillModifierChain,data:&[u8])->Result<()> {
        ensure!(data.len()==1 && data[0]<=3,"invalid ProvocationDollCreater data");
        if data[0]!=3 {
            ensure!(source.skills.skills.get(&crate::jobs::constants::mage::IMPROVED_SHURURU).is_some_and(|s|s.level>0),"missing improved doll");
            let super::factory::Class::ProvocationDollCreater(layers)=&self.definition.class else{unreachable!()};
            let index=usize::from(data[0])*2;
            let [body,light]=layers.get(index..index+2).context("missing pumpkin pair")? else{unreachable!()};
            let now=self.motion.spawn.at;
            let glow=light.start(now,0.)?;
            self.install_motion(body.path.clone(),Some(body.clip.clone()),now)?;
            self.attached.push(glow);
        }
        self.doll=Some(State{grade:data[0],source:source.network_identity,delivered:false.into()});Ok(())
    }
    /// 5F5F60 从物件读取队伍、构造等级和方向，+2DC 的实际调用对象仍为角色来源。
    fn doll_declaration(&self)->Result<Option<Declaration>> {
        let Some(state)=self.doll.as_ref().filter(|s|!s.delivered.get()) else{return Ok(None)};
        let Some(source)=state.source else{return Ok(None)};
        let Some(team)=self.candidate().team else{return Ok(None)};
        let mut position=self.position();position[2]=0;
        let mut packet=super::native_summon::packet(source,60010,team.try_into()?,self.level.try_into()?,position,self.motion.right,0,u32::from(state.grade))?;
        packet.monsters[0].parameters=Some(SummonParameters{link:0,on_source_lost:2,skill_level:self.level.try_into()?,lifetime:0});
        Ok(Some(Declaration{id:self.id,packet}))
    }
    /// 完整原更新只在控制端且高度等于零时召唤，原角色已离场时两个席位都移除投掷物。
    pub(super) fn advance_doll(&mut self)->Result<Option<Declaration>> {
        if self.dead || self.doll.as_ref().is_none_or(|s|s.delivered.get()){return Ok(None);}
        let Some(source)=self.doll.as_ref().unwrap().source else{return Ok(None)};
        if !self.scene.iter().any(|c|c.network==Some(source) && c.alive) {self.destroy()?;return Ok(None);}
        if self.remote || GetZPos(self)!=0{return Ok(None);}
        let declaration=self.doll_declaration()?;
        if declaration.is_some() {self.destroy()?;}
        Ok(declaration)
    }
}
impl ObjectWorld {
    /// 物件来源在 17 后仍保留，角色的一次召唤声明不能因移除投掷物而丢失。
    pub(super) fn collect_doll(&mut self,declaration:Declaration) {
        if !self.doll_declarations.iter().any(|d|d.id==declaration.id) {
            self.doll_ready.push(declaration.packet.clone());self.doll_declarations.push(declaration);
        }
    }
    /// 角色和 APC 共用取号后的怪物工厂；此处仅取出原落地回调已产生的请求。
    pub(crate) fn take_doll_summons(&mut self)->Vec<SummonPacket> {std::mem::take(&mut self.doll_ready)}
    /// 每次声明绑定原生投掷实例和已学技能的构造参数，可靠消息的观察帧不要求同时落地。
    pub(crate) fn accepts_doll_summon(&self,p:&SummonPacket)->bool {
        self.doll_declarations.iter().any(|d|d.accepts(p)) || self.instances.iter().any(|o|
            o.doll_declaration().ok().flatten().is_some_and(|d|d.accepts(p)))
    }
    /// 完整批次成功装入后再核销，畸形网络号不能提前耗掉一个合法召唤。
    pub(crate) fn delivered_doll_summon(&mut self,p:&SummonPacket) {
        let id=self.doll_declarations.iter().find(|d|d.accepts(p)).map(|d|d.id)
            .or_else(||self.instances.iter().find(|o|o.doll_declaration().ok().flatten().is_some_and(|d|d.accepts(p))).map(|o|o.id));
        if let Some(id)=id {
            self.doll_declarations.retain(|d|d.id!=id);
            if let Some(state)=self.instances.iter().find(|o|o.id==id).and_then(|o|o.doll.as_ref()){state.delivered.set(true);}
        }
    }

    /// 远端只能消费当前 15h 投掷实例的声明。核销发生在独立怪物号及参数通过工厂校验之后。
    pub(crate) fn remote_doll_delivery(&self,p:&SummonPacket)->Option<&std::cell::Cell<bool>> {
        self.instances.iter().find(|o|o.remote && !o.dead &&
            o.doll_declaration().ok().flatten().is_some_and(|d|d.accepts(p)))?.doll.as_ref().map(|s|&s.delivered)
    }
}
