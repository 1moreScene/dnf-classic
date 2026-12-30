//! 角色所属 ACT 物件沿同一15、33、17和16生命周期执行，来源始终是物件自身。
use super::*;
use crate::action::{Command,Identity,Key};
use dnf_protocol::peer::{BehaviorPacket,StationaryObjectPacket,SummonPacket,MAP_OBJECT_NETWORK,passive_network};

impl Battle {
    /// 强制17可以由受击角色或发送席位当前控制的 APC 和反射怪物发起，身份仍须匹配已记录的13。
    pub fn interception_targets(&self,sender:u16,actor:Identity)->Vec<Identity> {
        std::iter::once(actor).chain(self.apcs.iter().filter(|a|a.master==Some(sender)).map(Apc::identity))
            .chain(self.monsters.iter().filter(|m|m.master()==Some(sender) && !m.sync.reflections.is_empty()).map(Monster::identity)).collect()
    }
    /// 普通物件与APC/怪物各自世界共用已命中受体的注销资格，不按来源域放宽整间房的17。
    pub fn receive_native_interception(&mut self,id:Identity,target:Identity)->Result<bool> {
        for a in &mut self.apcs {if a.player.objects.receive_interception(id,target)? {self.confirm_interception(id,target);return Ok(true)}}
        for m in &mut self.monsters {if m.objects.receive_interception(id,target)? {self.confirm_interception(id,target);return Ok(true)}}
        Ok(false)
    }
    /// 17 在本席帧更新之前到达时，先按接收时钟采样原 PTL，再登记末动作和销毁产生的子对象。
    pub fn receive_apc_projectile_end(&mut self, sender:u16, id:Identity, now:i32) -> Result<Option<bool>> {
        let Some(seat) = self.roster.members.iter().position(|m| *m == Some(sender)) else {return Ok(None)};
        if sender == self.roster.local || id[0] != passive_network(seat as u8) { return Ok(None); }
        for a in &mut self.apcs {
            if a.master == Some(sender) && !a.acknowledged && a.player.objects.finish_peer_particle(id,now)? {
                return Ok(Some(true));
            }
        }
        Ok(None)
    }

    /// 4ADA00登记的21h末动作仍由原APC控制者注销，不送入角色F000域或地图机关的接收表。
    pub fn receive_apc_pooled_destroy(&mut self,sender:u16,id:Identity)->Result<Option<bool>> {
        if id[0]!=MAP_OBJECT_NETWORK {return Ok(None);}
        let Some(index)=self.apcs.iter().position(|a|a.player.objects.instances.iter().any(|o|o.network_identity()==Some(id)&&o.definition.is_pooled())) else {return Ok(None)};
        let a=&mut self.apcs[index];
        if sender==self.roster.local || a.master!=Some(sender) || a.acknowledged
            || !a.player.objects.instances.iter().any(|o|!o.dead && o.network_identity()==Some(id)) {return Ok(Some(false));}
        a.player.objects.receive_destroy(id)?;
        a.player.objects.received_removals+=1;Ok(Some(true))
    }
    /// 4ADA00 的独立末动作保留创建时控制者，登记本身不触发召唤或改变已投射物归属。
    fn register_apc_object_actions(&mut self)->Result<()> {
        for a in &mut self.apcs {
            let Some(controller)=a.master else {continue};
            for (me,definition,action) in a.player.objects.last_sources.drain(..) {
                if let Some(source)=super::super::last_action::Source::from_program(controller,me,definition.program_at(action))?
                    && !self.summons.delivered_actions.contains(&me.network.context("missing last-action identity")?) {
                    self.summons.last_sources.insert(me.network.unwrap(),source);
                }
            }
        }
        Ok(())
    }

    /// 可靠17之后的16可在同轮收包，原行仍在时直接以移除位置核对已声明的末动作。
    pub(in crate::dungeon::battle) fn register_apc_object_summoner(&mut self,sender:u16,id:Identity)->Result<()> {
        if self.summons.delivered_actions.contains(&id) || self.summons.last_sources.contains_key(&id) {return Ok(());}
        self.register_apc_object_actions()?;
        let Some(seat)=self.roster.members.iter().position(|m|*m==Some(sender)) else {return Ok(())};
        if id[0]!=MAP_OBJECT_NETWORK && id[0]!=passive_network(seat as u8) {return Ok(());}
        for a in &self.apcs {
            if a.master!=Some(sender) {continue;}
            if let Some((me,definition))=a.player.objects.removed_action(id)
                && let Some(source)=super::super::last_action::Source::load(sender,me,definition)? {
                self.summons.last_sources.insert(id,source);break;
            }
            if let Some(object)=a.player.objects.instances.iter().find(|o|!o.dead && o.network_identity()==Some(id))
                && let Some(source)=super::super::last_action::Source::load(sender,object.candidate(),&object.definition)? {
                self.summons.last_sources.insert(id,source);break;
            }
        }
        Ok(())
    }

    /// 21h也可能是APC物件的末动作，先以直接来源分流，再复用原16接收，不能送入城镇机关队列。
    pub fn receive_apc_summon(&mut self,pvf:&Archive,map:&CNRDMap,sender:&PlayerCharacter,p:&SummonPacket,now:i32)->Result<Option<bool>> {
        let Some([_,actor])=sender.runtime.network_identity else {return Ok(Some(false));};
        self.register_apc_object_summoner(actor,p.source)?;
        let parent=self.summons.last_sources.get(&p.source).and_then(super::super::last_action::Source::parent);
        let owned=self.apcs.iter().any(|a|parent==Some(Key::Character(a.identity())) || a.owns(p.source) || a.player.objects.removed_action(p.source).is_some());
        if !owned {return Ok(None);}
        Ok(Some(self.receive_summon(pvf,map,sender,p.clone(),now)?))
    }

    /// 实际ACT已排入的召唤才交房间工厂；物件的源身份和控制座位不替换成APC或玩家。
    pub(super) fn resolve_apc_object_summons(&mut self,pvf:&Archive,map:&CNRDMap,player:&mut PlayerCharacter,now:i32)->Result<()> {
        self.register_apc_object_actions()?;
        let mut packets=Vec::new();let local=self.local_actor();
        for a in &mut self.apcs {
            a.player.objects.directed.retain(|(origin,target,c)|!matches!(c,Command::SpawnSummon(_)) || origin.network!=target.network
                || !origin.network.is_some_and(|id|self.summons.delivered_actions.contains(&id)));
            self.summons.take_last_requests(&mut a.player.objects,local,&mut packets)?;
        }
        for packet in packets {self.summon(pvf,map,player,packet,now)?;}
        Ok(())
    }

    /// 原33按实际来源物件分派，远端只核对召唤声明，16仍独立创建一次怪物。
    pub fn receive_apc_behavior(&mut self,sender:u16,p:&BehaviorPacket,now:i32)->Result<Option<bool>> {
        let Some(index)=self.apcs.iter().position(|a|a.owns(p.source)||a.player.objects.removed_action(p.source).is_some()) else {return Ok(None)};
        let Some(seat)=self.roster.members.iter().position(|m|*m==Some(sender)) else {return Ok(Some(false))};
        if sender==self.local_actor() || (p.source[0]!=MAP_OBJECT_NETWORK && p.source[0]!=passive_network(seat as u8)) || self.apcs[index].master!=Some(sender) {return Ok(Some(false));}
        self.apcs[index].player.objects.realize_last_action(p.source,now)?;
        if !self.apcs[index].player.objects.instances.iter().any(|o|!o.dead && o.network_identity()==Some(p.source)) {return Ok(Some(false));}
        self.register_apc_object_summoner(sender,p.source)?;
        let world=&mut self.apcs[index].player.objects;
        world.receive_behavior(p,now)?;
        if let Some(source)=self.summons.last_sources.get_mut(&p.source) {
            for (_,_,command) in world.directed.extract_if(..,|(_,target,c)|target.network==Some(p.source)&&matches!(c,Command::SpawnSummon(_))) {
                if let Command::SpawnSummon(spec)=command {source.triggered(&spec)?;}
            }
        }
        Ok(Some(true))
    }

    /// 原生派生对象的子15沿实际APC库存及现控制者分派，不能冒用角色归属绕过生产者。
    pub fn receive_apc_source_child<const N:usize>(&mut self,sender:u16,p:&StationaryObjectPacket<N>,now:i32)->Result<Option<bool>> {
        let Some(index)=self.apcs.iter().position(|a|a.player.objects.owns_source_child(p)) else{return Ok(None)};
        let Some(seat)=self.roster.members.iter().position(|m|*m==Some(sender)) else{return Ok(Some(false))};
        if sender==self.local_actor() || self.apcs[index].master!=Some(sender) || self.apcs[index].acknowledged {return Ok(Some(false));}
        self.apcs[index].player.receive_source_child(p,seat as u8,now)
    }

    /// ACT子15通过已经回放的声明验收，网络号来自原控制座位，不另造创建者身份。
    pub fn receive_apc_child(&mut self,pvf:&Archive,sender:u16,p:&StationaryObjectPacket<0>,now:i32)->Result<Option<bool>> {
        let Some(owner)=p.owner else {return Ok(None)};
        let Some(index)=self.apcs.iter().position(|a|a.owns(owner)||a.player.objects.removed_action(owner).is_some()||a.player.objects.awaits_child(p)) else {return Ok(None)};
        let Some(seat)=self.roster.members.iter().position(|m|*m==Some(sender)) else {return Ok(Some(false))};
        if sender==self.local_actor() || p.identity[0]!=passive_network(seat as u8) || self.apcs[index].master!=Some(sender) {return Ok(Some(false));}
        self.apcs[index].player.objects.realize_last_action(owner,now)?;
        self.apcs[index].player.objects.bind_child_controller(seat as u8);
        Ok(Some(self.apcs[index].player.objects.receive_child(pvf,p,now)?))
    }
}
