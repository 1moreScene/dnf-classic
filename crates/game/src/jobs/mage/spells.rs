//! 74EFA2、752A02 的原生施法生产者。控制端抽样，两个席位使用同一份原始附加字节。
use crate::{character::{casting::Casting,movement::MovementDirection,runtime::CharacterRuntime,state::CastingPhase},
    passive_object::{ObjectDefinition,ObjectSpawn,ObjectWorld,StationaryCreation,MonsterWarning,moving},
    skill::{CNRDSkill,SkillModifierChain}};
use anyhow::{Context,Result,ensure};
use dnf_protocol::peer::{ObjectDirection,ParticleMovement,PassiveObjectPacket,StationaryObjectPacket,passive_network};
use dnf_pvf::{Archive,particle::ParticleDocument};
use std::{collections::BTreeMap,sync::Arc};

struct Template {definition:Arc<ObjectDefinition>,particle:Option<Arc<ParticleDocument>>}

/// 733030 的两次严格比较，输入随机数已经经过原千分位取模。
pub(super) fn grade_from_draw(success:i32,great:i32,draw:i32)->i32 {
    if draw<great {2}else if draw<great.wrapping_add(success) {1}else {0}
}

/// 753860 用亲和技能的静态依赖表登记映射；不把依赖关系硬写成技能编号组合。
fn friendly<'a>(r:&'a CharacterRuntime,selected:i32,modifier:&mut SkillModifierChain)->Option<&'a CNRDSkill> {
    r.skills.skills.range(85..=88).map(|(_,s)|s).filter(|s|s.level>0)
        .find(|s|(0..s.data.static_data.len()).any(|i|s.static_data(i as i32,Some(modifier))==selected))
}

/// 完整 733030 原执行已覆盖无亲和及本次 APC 的亲和等级；糖果两条 appendage 由其技能所有者安装。
fn experiment(r:&mut CharacterRuntime,selected:i32,modifier:&mut SkillModifierChain)->Result<i32> {
    let skill=r.skills.skills.get(&selected).context("missing experiment skill")?;
    let mut success=skill.static_data(1,Some(modifier));
    let mut great=skill.static_data(2,Some(modifier));
    if let Some(friend)=friendly(r,selected,modifier) {
        success=success.wrapping_add(friend.level_data(skill.static_data(4,Some(modifier)),friend.level,Some(modifier)));
        great=great.wrapping_add(friend.level_data(skill.static_data(5,Some(modifier)),friend.level,Some(modifier)));
    }
    ensure!(!r.common_skills.active(97) && !r.common_skills.active(110),"experiment appendage not loaded");
    Ok(grade_from_draw(success,great,(r.damage.random_value()%1000) as i32))
}

/// 752A02 的 WORD、DWORD、BYTE 宽度和静态十六至二十五列必须保持原样。
pub(super) fn enhanced_data(r:&CharacterRuntime,grade:i32,modifier:&mut SkillModifierChain)->Result<Vec<u8>> {
    ensure!((0..=2).contains(&grade),"invalid experiment grade");
    let skill=r.skills.skills.get(&100).filter(|s|s.level>0).context("enhanced missile not learned")?;
    let mut data=Vec::with_capacity(if grade==2 {52}else {39});
    data.extend((skill.attack_percent(if grade==2 {2}else {0},Some(modifier)) as u16).to_le_bytes());
    data.extend(skill.fixed_damage(if grade==2 {3}else {1},Some(modifier)).to_le_bytes());
    data.push(skill.static_data(7+grade,Some(modifier)) as u8);
    for value in [skill.static_data(10,Some(modifier))/2,skill.static_data(11,Some(modifier))-44,
        skill.static_data(12,Some(modifier))-44] {data.extend((value as i16).to_le_bytes());}
    let mut distance=skill.static_data(13,Some(modifier));
    if let Some(friend)=friendly(r,100,modifier) {distance=distance.wrapping_add(friend.level_data(3,friend.level,Some(modifier)));}
    for value in [distance,skill.static_data(14,Some(modifier)),skill.static_data(15,Some(modifier))] {
        data.extend((value as u16).to_le_bytes());
    }
    for column in 16..26 {data.extend((skill.static_data(column,Some(modifier)) as u16).to_le_bytes());}
    if grade==2 {
        let probability=(f64::from(skill.level_data(4,skill.level,Some(modifier)))*0.1) as f32;
        data.extend(probability.to_le_bytes());data.push(skill.level_data(5,skill.level,Some(modifier)) as u8);
        data.extend(skill.level_data(6,skill.level,Some(modifier)).to_le_bytes());
        data.extend(skill.level_data(7,skill.level,Some(modifier)).to_le_bytes());
    }
    Ok(data)
}

/// 74EBA9 的两个静态 WORD 后仅空中分支追加 42 号被动的原 DWORD。
pub(super) fn jol_data(r:&CharacterRuntime,fraction:i32,air:bool,modifier:&mut SkillModifierChain)->Result<Vec<u8>> {
    let skill=r.skills.skills.get(&15).filter(|s|s.level>0).context("LaunchJOL not learned")?;
    let mut data=(fraction as u16).to_le_bytes().to_vec();
    for column in [3,4] {data.extend((skill.static_data(column,Some(modifier)) as u16).to_le_bytes());}
    if air {let mastery=r.skills.skills.get(&42).context("air LaunchJOL passive missing")?;
        data.extend(mastery.static_data(3,Some(modifier)).to_le_bytes());}
    Ok(data)
}

#[derive(Default)]
pub(in crate::jobs) struct Spells {templates:BTreeMap<i32,Template>,halloween_warning:Option<MonsterWarning>}
impl Spells {
    /// 对象、PTL 均来自当前已学技能的原创建入口，远端不能自行指定资源路径。
    pub fn load(&mut self,pvf:&Archive,r:&CharacterRuntime)->Result<()> {
        for (skill,index,path) in [(15,23008,None),(17,23010,Some("character/mage/particle/launchfluorescent.ptl")),
            (27,23013,Some("character/mage/particle/halloweenbuster.ptl")),(43,23017,Some("character/mage/particle/provocationdoll.ptl")),(57,23023,None),(100,23043,None)] {
            if !r.skills.skills.get(&skill).is_some_and(|s|s.level>0) {continue;}
            self.templates.insert(skill,Template{definition:ObjectDefinition::load(pvf,index)?.into(),
                particle:path.map(|p|moving::load_motion(pvf,p)).transpose()?});
        }
        if self.templates.contains_key(&27) {self.halloween_warning=Some(MonsterWarning::load(pvf,
            &[crate::action::Number::Fixed(0),crate::action::Number::Fixed(0),crate::action::Number::Fixed(200),crate::action::Number::Fixed(4)])?);}
        Ok(())
    }
    /// 743170 将准备语音与释放创建分开，附加数据只在控制端采样一次。
    pub fn entered(&self,r:&mut CharacterRuntime,cast:Casting,fraction:i32,air:bool,modifier:&mut SkillModifierChain,world:&mut ObjectWorld)->Result<()> {
        if cast.phase==CastingPhase::Preparing {
            if matches!(cast.skill,15|17|27|43){return Ok(());}
            r.resources.play(match cast.skill {57=>"WZ_FLAMES",100=>"WZ_ENHANCED_MISSILE",_=>anyhow::bail!("mage spell producer not loaded")});
            return Ok(());
        }
        let t=self.templates.get(&cast.skill).context("mage spell producer not loaded")?;
        let right=r.resources.facing==MovementDirection::Right;
        let mut position=r.position();
        if cast.skill==15 {
            position[0]=position[0].wrapping_add(if right {if air {73}else{68}}else{if air {-73}else{-68}});
            if !air {position[2]=position[2].wrapping_add(53);}
            let data=jol_data(r,fraction,air,modifier)?;
            if r.controlling {self.stationary(t,r,world,r.skills.skills[&15].level,position,right.into(),&data,modifier,None)?;}
            if air {
                let mastery=r.skills.skills.get(&42).context("air LaunchJOL passive missing")?;
                let speed=mastery.static_data(0,Some(modifier));let lift=mastery.static_data(1,Some(modifier));
                crate::jobs::basic::decelerate(r,0,speed.abs(),0)?;
                crate::jobs::basic::decelerate(r,1,0,0)?;
                crate::jobs::basic::directions(r,[if speed>0 {r.resources.facing.opposite()}else{r.resources.facing},MovementDirection::Stopped])?;
                r.action.set_gravity(crate::character::state::GravityMode::WeightAdjusted,0,&mut r.physics,&mut r.resources)?;
                r.physics.set_velocity(2,lift as f32)?;
            }
        } else if cast.skill==27 {
            if r.controlling {
                let skill=&r.skills.skills[&27];
                let distance=skill.static_data(1,Some(modifier));
                let doc=t.particle.as_ref().context("missing Halloween particle")?;
                let target=[position[0].wrapping_add(if right {distance}else{-distance}),position[1]];
                let delta=distance.wrapping_sub(doc.axes[0].first[0]);
                position[0]=position[0].wrapping_add(if right {delta}else{-delta});
                position[2]=position[2].wrapping_sub(doc.axes[2].first[0]);
                self.halloween_warning.as_ref().context("Halloween warning not loaded")?.install_parameters(world,r.network_identity,
                    r.network_identity.map(crate::action::Key::Character),target,position,right,t.definition.clone(),Some(doc.clone()),
                    skill.level,(fraction as u16).to_le_bytes().to_vec(),r.resources.now_ms,None)?;
            }
        } else if cast.skill==43 {
            ensure!(!r.skills.skills.get(&93).is_some_and(|s|s.level>0),"improved ProvocationDoll casting not loaded");
            if r.controlling {
                position[0]=position[0].wrapping_add(if right {50}else{-50});position[2]=position[2].wrapping_add(33);
                let doc=t.particle.as_ref().context("missing ProvocationDoll particle")?.clone();
                let packet=PassiveObjectPacket{owner:r.network_identity.unwrap_or([u16::MAX,0]),identity:[u16::MAX,0],secondary:[u16::MAX,0],
                    index:t.definition.index as u16,parameter:r.skills.skills[&43].level_data(3,r.skills.skills[&43].level,Some(modifier)),
                    motion:moving::movement(&doc,position,right)?,data:vec![3]};
                self.moving(t,r,world,doc,packet,modifier,false)?;
            }
            r.resources.play("WZ_SHURR");
        } else if cast.skill==57 {
            if r.controlling {
                let skill=&r.skills.skills[&57];let distance=skill.static_data(1,Some(modifier));
                let fallback=[position[0].wrapping_add(if right {distance}else{-distance}),position[1]];
                let target=world.action_scene().iter().find(|c|c.network==r.network_identity && c.kind==crate::action::Kind::Apc)
                    .and_then(|c|c.ai_target).and_then(|key|world.action_scene().iter().find(|c|c.key==key && c.alive))
                    .map_or(fallback,|c|[c.position[0],c.position[1]]);
                // 74F6B7 直接调用 4FA3A0，原方向四不经 4FA8F0 转为本体左右方向。
                self.stationary(t,r,world,skill.level,[target[0],target[1],0],ObjectDirection::Neutral,&[],modifier,None)?;
            }
        } else if cast.skill==100 {
            if !r.controlling{return Ok(());}
            position[0]=position[0].wrapping_add(if right {44}else {-44});position[2]=position[2].wrapping_add(60);
            let grade=experiment(r,100,modifier)?;
            let data=enhanced_data(r,grade,modifier)?;
            self.stationary(t,r,world,grade,position,right.into(),&data,modifier,None)?;
        } else {
            if !r.controlling{return Ok(());}
            position[2]=position[2].wrapping_add(60);
            let skill=&r.skills.skills[&17];
            let life=crate::numeric::truncate_i32(crate::random::interpolate_range(skill.level_data(2,skill.level,Some(modifier)) as f32,
                skill.level_data(3,skill.level,Some(modifier)) as f32,fraction,1000));
            let count=skill.static_data(1,Some(modifier));
            for i in 0..count {
                let mut doc=t.particle.as_ref().context("missing fluorescent particle")?.as_ref().clone();
                doc.life=Some(life);doc.rotation[0]=i*360/count;
                let motion=moving::movement(&doc,position,right)?;
                let packet=PassiveObjectPacket{owner:r.network_identity.unwrap_or([u16::MAX,0]),identity:[u16::MAX,0],secondary:[u16::MAX,0],
                    index:t.definition.index as u16,parameter:skill.level,motion,data:(fraction as u16).to_le_bytes().to_vec()};
                self.moving(t,r,world,doc.into(),packet,modifier,false)?;
            }
        }
        Ok(())
    }
    /// 4FA3A0 的实例先分配身份，再向同一派生消费者安装来源和字节，创建包随实例发布。
    fn stationary(&self,t:&Template,r:&CharacterRuntime,world:&mut ObjectWorld,parameter:i32,position:[i32;3],direction:ObjectDirection,
        data:&[u8],modifier:&mut SkillModifierChain,peer:Option<[u16;2]>)->Result<()> {
        if !world.permits_creation(r.network_identity.map(crate::action::Key::Character),t.definition.index) {return Ok(());}
        let id=world.stationary_with_binding(ObjectSpawn{definition:t.definition.clone(),level:parameter,master:r.network_identity.map(crate::action::Key::Character)},
            position,direction.initial_right(),r.resources.now_ms,peer.map(|[n,id]|(n,Some(id))))?;
        let object=world.instances.iter_mut().find(|o|o.id==id).context("missing mage object")?;
        object.install_mage_parameters(r,modifier,data)?;
        if peer.is_none() && let Some(owner)=r.network_identity {
            object.stationary_creation=Some(Box::new(StationaryCreation::Additional(
                stationary_packet(owner,t.definition.index as u16,parameter,position,direction,[]),data.to_vec())));
        }
        Ok(())
    }
    /// 4FA610 与完整 PTL 保持同一初始时钟，接收端不会再次生成角度或随机成功档位。
    fn moving(&self,t:&Template,r:&CharacterRuntime,world:&mut ObjectWorld,doc:Arc<ParticleDocument>,packet:PassiveObjectPacket<ParticleMovement>,
        modifier:&mut SkillModifierChain,peer:bool)->Result<()> {
        if !world.permits_creation(r.network_identity.map(crate::action::Key::Character),t.definition.index) {return Ok(());}
        let id=world.spawn_registered(ObjectSpawn{definition:t.definition.clone(),level:packet.parameter,master:r.network_identity.map(crate::action::Key::Character)},
            Some(doc),moving::initial_motion(&packet.motion,r.resources.now_ms),false,peer.then_some((packet.identity[0],Some(packet.identity[1]))))?;
        let object=world.instances.iter_mut().find(|o|o.id==id).context("missing mage particle")?;
        object.install_mage_parameters(r,modifier,&packet.data)?;
        if !peer && r.network_identity.is_some(){object.particle_creation=Some(Box::new(packet));}
        Ok(())
    }
    /// 收包按来源、真实席位、已学等级、原 PTL 全字段及原蓄力比例验收，一份网络号只能使用一次。
    pub fn receive_moving(&self,r:&CharacterRuntime,world:&mut ObjectWorld,modifier:&mut SkillModifierChain,
        p:PassiveObjectPacket<ParticleMovement>,seat:u8)->Result<bool> {
        let Some((&selected,t))=self.templates.iter().find(|(_,t)|t.definition.index==u32::from(p.index) && t.particle.is_some()) else{return Ok(false)};
        if r.controlling || Some(p.owner)!=r.network_identity || p.secondary!=[u16::MAX,0]
            || p.identity[0]!=passive_network(seat) || p.identity[1]==u16::MAX || p.identity==p.owner
            || world.instances.iter().any(|o|o.peer_id==Some(p.identity)) {return Ok(false);}
        if selected==43 {
            let skill=&r.skills.skills[&43];
            if p.data!=[3] || p.parameter!=skill.level_data(3,skill.level,Some(modifier))
                || r.skills.skills.get(&93).is_some_and(|s|s.level>0) {return Ok(false);}
            let doc=t.particle.as_ref().context("missing Doll particle")?.clone();
            if moving::movement(&doc,p.motion.position,p.motion.right)?!=p.motion {return Ok(false);}
            self.moving(t,r,world,doc,p,modifier,true)?;return Ok(true);
        }
        if selected!=17 || p.data.len()!=2 {return Ok(false);}
        let fraction=u16::from_le_bytes(p.data.as_slice().try_into()?);if fraction>1000{return Ok(false);}
        let Some(doc)=Self::fluorescent_motion(t,r,modifier,&p,Some(fraction))? else{return Ok(false)};
        self.moving(t,r,world,doc,p,modifier,true)?;Ok(true)
    }

    /// 743170 的施法包可精确复算蓄力。82823C 的复制包没有蓄力 WORD，寿命须能由该技能插值得到。
    fn fluorescent_motion(
        t: &Template, r: &CharacterRuntime, modifier: &mut SkillModifierChain,
        p: &PassiveObjectPacket<ParticleMovement>, fraction: Option<u16>,
    ) -> Result<Option<Arc<ParticleDocument>>> {
        let Some(skill) = r.skills.skills.get(&17) else {return Ok(None)};
        if p.parameter != skill.level || u32::from(p.index) != t.definition.index {return Ok(None);}
        let count = skill.static_data(1, Some(modifier));
        if count <= 0 || !(0..count).any(|i| i*360/count == i32::from(p.motion.rotation[0])) {
            return Ok(None);
        }
        let min = skill.level_data(2, skill.level, Some(modifier)) as f32;
        let max = skill.level_data(3, skill.level, Some(modifier)) as f32;
        let matches_life = |n| crate::numeric::truncate_i32(crate::random::interpolate_range(min,max,n,1000)) == p.motion.life;
        let possible = match fraction {
            Some(n) => matches_life(i32::from(n)),
            None => (0..=1000).any(matches_life),
        };
        if !possible {return Ok(None);}
        let mut doc = t.particle.as_ref().context("missing fluorescent particle")?.as_ref().clone();
        doc.life = Some(p.motion.life);
        doc.rotation[0] = i32::from(p.motion.rotation[0]);
        if moving::movement(&doc,p.motion.position,p.motion.right)? != p.motion {return Ok(None);}
        Ok(Some(doc.into()))
    }

    /// 多席互发的 15h 可以先收到复制物。只复用已加载的技能声明，不为复制物执行角色的 +374。
    pub(in crate::jobs) fn copied_light(
        &self, r: &CharacterRuntime, modifier: &SkillModifierChain, p: &PassiveObjectPacket<ParticleMovement>,
    ) -> Result<Option<crate::passive_object::reflection::ProjectileSnapshot>> {
        let Some(t) = self.templates.get(&17) else {return Ok(None)};
        let Some(doc) = Self::fluorescent_motion(t, r, &mut modifier.clone(), p, None)? else {return Ok(None)};
        Ok(Some(crate::passive_object::reflection::ProjectileSnapshot::from_motion(t.definition.clone(),doc,p)))
    }
    /// 强化星弹的档位已经在报文参数中给出，接收端仅复算对应的完整附加数据。
    pub fn receive_stationary<const N:usize>(&self,r:&CharacterRuntime,world:&mut ObjectWorld,modifier:&mut SkillModifierChain,
        p:StationaryObjectPacket<N>,seat:u8)->Result<bool> {
        let Some((&skill,t))=self.templates.iter().find(|(_,t)|t.definition.index==u32::from(p.index) && t.particle.is_none()) else{return Ok(false)};
        if r.controlling || p.owner!=r.network_identity || p.identity[0]!=passive_network(seat) || p.identity[1]==u16::MAX
            || p.owner==Some(p.identity) || !(p.direction.horizontal() || skill==57 && p.direction==ObjectDirection::Neutral)
            || world.instances.iter().any(|o|o.peer_id==Some(p.identity)) {return Ok(false);}
        let expected=if skill==100 {
            if !(0..=2).contains(&p.parameter){return Ok(false);}
            enhanced_data(r,p.parameter,modifier)?
        } else if skill==57 {
            if N!=0 || p.parameter!=r.skills.skills[&57].level || p.direction!=ObjectDirection::Neutral || p.position[2]!=0 {return Ok(false);}
            vec![]
        } else {
            if p.parameter!=r.skills.skills[&skill].level || !matches!(N,6|10) {return Ok(false);}
            let fraction=u16::from_le_bytes(p.data[..2].try_into()?);if fraction>1000{return Ok(false);}
            if N==10 && (fraction!=0 || !r.skills.skills.get(&42).is_some_and(|s| s.level>0)) {return Ok(false);}
            jol_data(r,i32::from(fraction),N==10,modifier)?
        };
        if p.data.as_slice()!=expected {return Ok(false);}
        self.stationary(t,r,world,p.parameter,p.position.map(i32::from),p.direction,&p.data,modifier,Some(p.identity))?;Ok(true)
    }

    /// 原 4FAA40 的一百二十九字节声明必须包含本技能 PTL 和原蓄力 WORD，后继由预警实例验收。
    pub fn receive_warning(&self,r:&CharacterRuntime,world:&mut ObjectWorld,p:StationaryObjectPacket<129>,seat:u8)->Result<bool> {
        let Some(t)=self.templates.get(&27) else{return Ok(false)};
        let Some(warning)=&self.halloween_warning else{return Ok(false)};
        if r.controlling || p.owner!=r.network_identity || p.index!=48012 || p.parameter!=4 || !p.direction.horizontal()
            || p.identity[0]!=passive_network(seat) || p.identity[1]==u16::MAX || p.owner==Some(p.identity)
            || world.instances.iter().any(|o|o.peer_id==Some(p.identity)) || p.position[2]!=0 {return Ok(false);}
        let doc=t.particle.as_ref().context("missing Halloween particle")?;
        let fraction=u16::from_le_bytes(p.data[127..].try_into()?);if fraction>1000 {return Ok(false);}
        let position=[i16::from_le_bytes(p.data[6..8].try_into()?) as i32,i16::from_le_bytes(p.data[8..10].try_into()?) as i32,
            i16::from_le_bytes(p.data[10..12].try_into()?) as i32];
        let right=p.direction.initial_right();
        let header=dnf_protocol::peer::WarningData{index:t.definition.index as u16,level:r.skills.skills[&27].level,
            position:position.map(|v|v as i16),direction:u8::from(right),speed:200};
        let motion=moving::movement(doc,doc.creation_pos,true)?;
        if header.with_additional_data(Some(&motion),&(fraction as u16).to_le_bytes())!=p.data {return Ok(false);}
        let delta=doc.axes[0].first[0];
        if position[0].wrapping_add(if right {delta}else{-delta})!=i32::from(p.position[0]) || position[1]!=i32::from(p.position[1]) {return Ok(false);}
        warning.install_parameters(world,r.network_identity,r.network_identity.map(crate::action::Key::Character),
            [p.position[0].into(),p.position[1].into()],position,right,t.definition.clone(),Some(doc.clone()),header.level,
            (fraction as u16).to_le_bytes().to_vec(),r.resources.now_ms,Some(p.identity))?;Ok(true)
    }
}

/// 原固定附加数据宽度进入同一个 15h 编码器，不另造不定长线格式。
fn stationary_packet<const N:usize>(owner:[u16;2],index:u16,parameter:i32,position:[i32;3],direction:ObjectDirection,data:[u8;N])->StationaryObjectPacket<N> {
    StationaryObjectPacket{owner:Some(owner),identity:[u16::MAX,0],index,parameter,
        position:position.map(|v|v as i16),direction,data}
}
