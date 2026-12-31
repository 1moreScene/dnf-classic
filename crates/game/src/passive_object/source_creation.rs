//! 4FA8F0/+2CC和4FA3A0的原生后继创建：来源、控制者、附加数据和实际出生坐标分别保留。
use super::*;
use dnf_protocol::peer::StationaryObjectPacket;

#[derive(Clone)]
pub(super) struct Creation {
    pub definition:Arc<ObjectDefinition>,pub level:i32,pub position:[i32;3],pub direction:dnf_protocol::peer::ObjectDirection,
    pub owner:Option<Identity>,pub master:Option<Key>,pub controller:Option<Identity>,
    pub data:Vec<u8>,pub fixed_axes:[bool;3],pub character_parameters:bool,
}
#[derive(Default)]
pub(super) struct Sources {
    declared:BTreeMap<Identity,Creation>,pub(super) received:std::collections::BTreeSet<Identity>,
    consumed:BTreeMap<Identity,u16>,
}
impl Sources {
    /// 15h 复用编号时，清除旧实例的后继资格和已消费记录。
    pub(super) fn reset(&mut self, id: Identity) {
        self.declared.remove(&id);
        self.consumed.remove(&id);
        self.received.remove(&id);
    }
}
impl Creation {
    /// 15的属性及附加区必须来自已登记生产者；相对轴使用控制端实际坐标，固定轴继续逐项校验。
    pub(super) fn accepts<const N:usize>(&self,p:&StationaryObjectPacket<N>)->bool {
        self.owner==p.owner && self.definition.index==u32::from(p.index) && self.level==p.parameter
            && p.direction==self.direction && self.data.as_slice()==p.data.as_slice()
            && self.fixed_axes.iter().enumerate().all(|(i,fixed)|!*fixed || self.position[i]==i32::from(p.position[i]))
    }
}
impl PassiveObject {
    /// 原类声明实际可创建的后继，不从OBJ名称或编号组合推测创建者。
    fn native_source_creation(&self)->Option<Creation> {self.halloween_creation().or_else(||self.napalm_creation())}
}
impl ObjectWorld {
    /// 4FA410/4FA680只检查当前直接创建者的APC表，不沿父对象递归读取原施法者的限制。
    pub(crate) fn install_creation_limits(&mut self,creator:Key,indices:&[i32]) {
        self.creation_limits=Some((creator,indices.to_vec().into()));
    }
    /// 定点与PTL工厂共用同一APC直接来源门，返回拒绝时不分配编号、不安装对象或扣额外资源。
    pub(crate) fn permits_creation(&self,creator:Option<Key>,index:u32)->bool {
        self.creation_limits.as_ref().is_none_or(|(source,indices)|creator!=Some(*source) || !indices.contains(&(index as i32)))
    }

    /// 父对象离场前保留实际原类的后继声明，下一条可靠15不会依赖本端是否已经推进到落地帧。
    fn register_source_creations(&mut self) {
        for object in &self.instances {
            if object.remote && let Some(source)=object.peer_id
                && !self.source_creations.consumed.contains_key(&source)
                && let Some(creation)=object.native_source_creation() {
                self.source_creations.declared.insert(source,creation);
            }
        }
    }
    /// 与普通ACT共用正式对象工厂；构造首帧完成后、参与下一轮碰撞前再安装角色来源参数。
    pub(super) fn spawn_source_creation(&mut self,c:Creation,now:i32,peer:Option<Identity>)->Result<()> {
        if !self.permits_creation(c.master,c.definition.index) {return Ok(());}
        let binding=peer.map(|[network,id]|(network,Some(id)))
            .or_else(||c.controller.map(|id|(id[0],None)));
        let id=self.stationary_with_binding(ObjectSpawn{definition:c.definition.clone(),level:c.level,master:c.master},
            c.position,c.direction.initial_right(),now,binding)?;
        let object=self.instances.iter_mut().find(|o|o.id==id).context("missing native source child")?;
        if c.character_parameters {object.pending_source_parameters=Some(c.data.clone());}
        else {object.apply_creation_data(&c.data)?;}
        if peer.is_none() && let Some(identity)=object.peer_id {
            self.messages.push(StationaryObjectPacket{owner:c.owner,identity,index:c.definition.index.try_into()?,parameter:c.level,
                position:c.position.map(|v|v as i16),direction:c.direction,data:[]}.message_with_additional_data(&c.data));
        }
        Ok(())
    }
    /// 原调用先发布子15，再发布父17；清出父实例之前完成属性继承和首帧装配。
    pub(super) fn create_source_children(&mut self,now:i32)->Result<()> {
        self.register_source_creations();
        let children=self.instances.iter_mut().flat_map(|o|std::mem::take(&mut o.source_children)).collect::<Vec<_>>();
        for creation in children {self.spawn_source_creation(creation,now,None)?;}
        Ok(())
    }
    /// 创建者既可以是直接父OBJ，也可以是原入口明确传入的角色；不以网络域猜测原生类。
    pub(crate) fn owns_source_child<const N:usize>(&self,p:&StationaryObjectPacket<N>)->bool {
        // 已消费的声明仍归原控制席拒绝重发，不能交给另一条同号物件的接收路径。
        p.owner.is_some_and(|id| self.source_creations.consumed.get(&id)==Some(&p.index))
            || self.source_creations.declared.values().any(|c|c.owner==p.owner && c.definition.index==u32::from(p.index))
            || self.instances.iter().filter_map(PassiveObject::native_source_creation).any(|c|c.owner==p.owner && c.definition.index==u32::from(p.index))
    }
    /// 真实原生声明、控制席位、原附加数据和未使用身份共同验收，重复消息不重新生成或抽样。
    pub(crate) fn receive_source_child<const N:usize>(&mut self,p:&StationaryObjectPacket<N>,network:u16,now:i32)->Result<bool> {
        let Some(owner)=p.owner else { return Ok(false) };
        if !self.remote || p.identity[0]!=network || p.identity[1]==u16::MAX || p.owner==Some(p.identity)
            || self.source_creations.received.contains(&p.identity) || self.instances.iter().any(|o|o.peer_id==Some(p.identity)) {return Ok(false);}
        self.register_source_creations();
        let Some(c)=self.source_creations.declared.values().find(|c|c.accepts(p)).cloned() else{return Ok(false)};
        let c=Creation{position:p.position.map(i32::from),..c};
        self.spawn_source_creation(c,now,Some(p.identity))?;
        self.source_creations.declared.remove(&owner);
        self.source_creations.consumed.insert(owner,p.index);
        self.source_creations.received.insert(p.identity);Ok(true)
    }
}

impl ObjectWorld {
    /// 预警子件在接收和本地创建后、首次碰撞前读取发射源。每个附加区只交付一次。
    pub(crate) fn install_source_parameters(&mut self, r:&crate::character::runtime::CharacterRuntime,
        modifier:&mut crate::skill::SkillModifierChain)->Result<()> {
        for object in &mut self.instances {
            let Some(data)=object.pending_source_parameters.take() else {continue};
            if matches!(object.definition.class,factory::Class::CNUraniumBomb(_)) {
                object.start_uranium(crate::jobs::gunner::launcher::power_rate(r),&data)?;
            } else {
                object.install_mage_parameters(r,modifier,&data)?;
            }
        }
        Ok(())
    }
}
