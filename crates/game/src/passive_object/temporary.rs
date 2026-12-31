//! CNTemporaryHit 的 6BE920/6BE9D0：十八字节指定目标接触与原可选尾部，普通命中仍由 4FAF50 公共链结算。
use crate::character::active_status::ActiveStatus;
use crate::global::attack::{SetAddWeaponDamage, SetCurrentAttackBonusRate};
use super::*;

#[derive(Clone)]
pub(crate) struct CNTemporaryHitData {
    pub target: Identity,
    pub contact: crate::collision::CollisionBox,
    pub reaction: bool,
}

impl CNTemporaryHitData {
    /// 完整十八字节由单个原临时命中调用者提供，不允许按另一种长度静默补零。
    pub(crate) fn decode(data:&[u8])->Result<Self> {
        let mut r=dnf_protocol::Reader::new(data);let result=Self::read(&mut r)?;r.finish()?;Ok(result)
    }

    /// 6BE920 逐项向零截断后窄化为短整数，最后一字节为原静态缓冲区的保留零。
    pub(crate) fn encode(&self)->[u8;18] {
        let mut data=[0;18];
        for (at,v) in self.target.into_iter().enumerate() {data[at*2..at*2+2].copy_from_slice(&v.to_le_bytes());}
        for (at,value) in self.contact.temporary_contact().into_iter().enumerate() {
            data[4+at*2..6+at*2].copy_from_slice(&value.to_le_bytes());
        }
        data[16]=u8::from(self.reaction);data
    }

    /// 原数据没有数组计数和对齐字节，保留第十八字节但不把未读取的内容解释为额外开关。
    fn read(r:&mut dnf_protocol::Reader<'_>)->Result<Self> {
        let target=[r.u16()?,r.u16()?];
        let mut values=[0.;6];for value in &mut values {*value=f32::from(r.u16()? as i16);}
        let reaction=r.u8()?!=0;r.u8()?;
        Ok(Self {target,contact:crate::collision::CollisionBox {origin:values[..3].try_into()?,size:values[3..].try_into()?},reaction})
    }
}

#[derive(Default)]
struct Tail {
    weapon:Option<bool>,
    bonus:Option<i32>,
    rate:Option<f32>,
    status:Option<crate::attack::AttackActiveStatus>,
    parameters:Option<Vec<i32>>,
}

pub(super) struct Parameters {data:CNTemporaryHitData,tail:Tail}
pub(super) struct Instance {data:CNTemporaryHitData,tail:Option<Tail>,issued:bool}

impl Parameters {
    /// 6BE9D0 按原有无尾部逐级读取武器开关、短加成、总倍率及第一异常槽，不制造未携带的字段。
    pub(super) fn read(r:&mut dnf_protocol::Reader<'_>)->Result<Self> {
        let data=CNTemporaryHitData::read(r)?;let mut tail=Tail::default();
        if r.finish().is_err() {tail.weapon=Some(r.u8()?==1);}
        if r.finish().is_err() {tail.bonus=Some(i32::from(r.u16()? as i16));}
        if r.finish().is_err() {
            let rate=f32::from_bits(r.u32()?);ensure!(rate.is_finite(),"invalid temporary hit damage rate");tail.rate=Some(rate);
        }
        if r.finish().is_err() {
            let status=i32::from(r.u8()?);let probability=f32::from_bits(r.u32()?);let level=f32::from_bits(r.u32()?);
            ensure!(probability.is_finite()&&level.is_finite(),"invalid temporary hit status");
            let duration=r.u32()? as i32;
            tail.status=Some(crate::attack::AttackActiveStatus {status,probability,
                level:crate::numeric::truncate_i32(f64::from(level)),duration,parameters:Vec::new()});
            tail.parameters=match ActiveStatus::from_id(status) {
                Ok(ActiveStatus::Lightning)=>Some(vec![r.u32()? as i32]),
                Ok(ActiveStatus::Burn)=>Some(vec![r.u32()? as i32,r.u32()? as i32,i32::from(r.u8()?),r.u32()? as i32]),
                _=>None,
            };
        }
        Ok(Self {data,tail})
    }
}

impl PassiveObject {
    /// 5D97B0 排除 CNTemporaryHit 及其派生，防止追加伤害再次触发印记。
    pub(crate) fn temporary_hit(&self) -> bool {
        matches!(self.definition.class, factory::Class::TemporaryHit)
    }
    /// 6BE8C0 把创建参数写固定伤害；空图对象仍持有普通攻击资料，不制造可见动画。
    pub(super) fn start_temporary(&mut self) {
        if matches!(self.definition.class,factory::Class::TemporaryHit) {
            self.attack.get_or_insert_with(AttackInfo::default).damage=self.level as f32;
        }
    }

    /// 原控制端先发起十八字节接触，随后才写可选尾部；接收副本不重复发起一次命中。
    pub(super) fn install_temporary(&mut self,p:Parameters)->Result<()> {
        if !p.data.reaction {self.attack.get_or_insert_with(AttackInfo::default).damage_reaction=0;}
        self.temporary=Some(Instance {data:p.data,tail:Some(p.tail),issued:false});
        if self.remote && self.peer_id.is_some() {self.apply_temporary_tail();}
        else {self.advance_temporary()?;}
        Ok(())
    }

    /// 角色物件表在 13 回放时才消费直接接触，6BE9D0 的尾部已随 15 安装。
    pub(crate) fn bind_temporary_contact(&mut self,bytes:&[u8])->Result<()> {
        ensure!(matches!(self.definition.class,factory::Class::TemporaryHit),"expected CNTemporaryHit");
        let mut reader=dnf_protocol::Reader::new(bytes);
        let p=Parameters::read(&mut reader)?;
        reader.finish()?;
        if !p.data.reaction {self.attack.get_or_insert_with(AttackInfo::default).damage_reaction=0;}
        self.bind_single_contact(p.data.target,p.data.contact,[1,1]);
        self.temporary=Some(Instance {data:p.data,tail:Some(p.tail),issued:true});
        self.apply_temporary_tail();
        Ok(())
    }

    /// 51CC50 以原双身份查目标，存在时按原碰撞点提交一次 4FAF50，缺失时控制端销毁。
    pub(super) fn advance_temporary(&mut self)->Result<()> {
        let Some(state)=&self.temporary else {return Ok(())};
        if self.dead || state.issued || self.remote&&self.peer_id.is_some() {return Ok(())}
        let data=state.data.clone();
        if let Some(target)=self.native_targets.iter().find(|t|t.candidate.network==Some(data.target)) {
            self.native_hits.push(NativeHit {target:target.candidate.key,contact:data.contact,flags:[1,1]});
            self.temporary.as_mut().unwrap().issued=true;
        } else if self.class_updates {
            self.destroy()?;self.apply_temporary_tail();
        }
        Ok(())
    }

    /// 6BE880 无论 STUCK 都销毁本机临时对象；6BE9D0 的可选尾部在这次接触结算完后才生效。
    pub(super) fn temporary_contact(&mut self)->Result<()> {
        if matches!(self.definition.class,factory::Class::TemporaryHit) {
            // 6BE880 也经 4A5DD0。处在 13h 回调中时先提交 17h，不能在本轮提前摘掉身份。
            if (!self.remote || self.peer_id.is_none()) && !self.submit_stop() {
                self.destroy()?;
            }
        }
        Ok(())
    }

    /// 整条 4FAF50 返回之后才能改可选尾部，不能在攻击者 +268 回调时更改这次伤害资料。
    pub(crate) fn finish_temporary_contact(&mut self) {
        self.apply_temporary_tail();
        // 6BE880 的接触只执行一次。远端保留物件身份等待 17，但 13 已消费原生定点数据，STUCK 也相同。
        if self.remote && self.peer_id.is_some() && self.single_contact.is_none() {
            self.temporary = None;
        }
    }

    /// 指定目标的 13 只能重放原十八字节里保存的身份和接触点。
    pub(crate) fn accepts_temporary_hit(&self,p:&dnf_protocol::peer::HitPacket)->bool {
        if !matches!(self.definition.class,factory::Class::TemporaryHit) {return true}
        let Some(s)=&self.temporary else {return false};
        let (x,rest)=crate::combat::hit_dispatch::quantize_hit_contact(s.data.contact);
        p.target==s.data.target && p.contact_x_bits==x && p.contact_remaining==rest
    }

    /// 在决定由角色还是护罩接收前核对定点 15，查询本身不消耗 13。
    pub fn matches_temporary_contact(&self,p:&dnf_protocol::peer::HitPacket)->bool {
        self.remote && !self.dead && self.peer_id==Some(p.attacker) && self.single_contact.is_some()
            && self.temporary.as_ref().is_some_and(|s|s.issued) && self.accepts_temporary_hit(p)
    }

    /// 角色表中的远端定点物件只能回放一次已绑定的直接接触，不允许其进入普通攻击框扫描。
    pub fn accept_temporary_contact(&mut self,p:&dnf_protocol::peer::HitPacket)->bool {
        if !self.matches_temporary_contact(p){return false;}
        std::mem::take(&mut self.temporary.as_mut().unwrap().issued)
    }

    /// 未提供某一字段时保留原 ATK；非 stone/burn 的参数向量也保持原表，不擅自清空。
    fn apply_temporary_tail(&mut self) {
        let Some(tail)=self.temporary.as_mut().and_then(|s|s.tail.take()) else {return};
        let attack=self.attack.get_or_insert_with(AttackInfo::default);
        if let Some(v)=tail.weapon {SetAddWeaponDamage(attack, v);}
        if let Some(v)=tail.bonus {SetCurrentAttackBonusRate(attack, v);}
        if let Some(v)=tail.rate {attack.damage_rate_percent=v;}
        if let Some(mut status)=tail.status {
            status.parameters=tail.parameters.unwrap_or_else(||attack.active_status[0].parameters.clone());
            attack.active_status[0]=status;
        }
    }
}

impl ObjectWorld {
    /// 原生 OBJ 的带数据静止后继使用同一构造器、继承及席位编号，直接父对象仍为实际发出它的 OBJ。
    pub(super) fn native_stationary_data<const N:usize>(&mut self,source:Candidate,definition:Arc<ObjectDefinition>,
        level:i32,position:[i32;3],right:bool,data:[u8;N],now:i32)->Result<()> {
        let network=source.network.map(|id|id[0]);
        let identity=network.map(|net|self.allocate_summon(net,now)).transpose()?;
        let previous=std::mem::replace(&mut self.remote,false);
        let result=crate::global::projectile::AddObject(self, ObjectSpawn {definition:definition.clone(),level,master:Some(source.key)},None,
            ParticleMotion::new(crate::particle::Spawn {object:0,at:now,position:position.map(|v|v as f32),
                rotation:[0.;3],variation:Default::default()},right),false,identity.map(|id|(id[0],Some(id[1]))));
        self.remote=previous;let handle=result?;
        let object=self.instances.iter_mut().find(|o|o.id==handle).context("missing native stationary child")?;
        object.apply_creation_data(&data)?;
        if let Some(identity)=identity {
            self.published.insert(identity);
            self.messages.push(dnf_protocol::peer::StationaryObjectPacket {owner:source.network,identity,
                index:definition.index.try_into()?,parameter:level,position:position.map(|v|v as i16),direction:right.into(),data}.message());
        }
        Ok(())
    }
}
