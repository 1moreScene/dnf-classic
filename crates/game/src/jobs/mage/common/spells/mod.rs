//! 74EFA2、752A02 的原生施法生产者。控制端抽样，两个席位使用同一份原始附加字节。
use crate::jobs::constants::mage::{
    self as skill_id, LAUNCH_FROST_HEAD_SKILL, LAUNCH_BLACK_CAT_SKILL, LAUNCH_JOL_ON_JUMP, ENHANCED_MAGIC_MISSILE,
};

use crate::global::motion::{GetOppositeDirection, GetUniformVelocity, SetZVelocity};
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use crate::{character::{casting::Casting,movement::MovementDirection,runtime::CharacterRuntime,state::CastingPhase},
    passive_object::{ObjectDefinition,ObjectSpawn,ObjectWorld,StationaryCreation,MonsterWarning,moving},
    skill::{CNRDSkill,SkillModifierChain}};
use anyhow::{Context,Result,ensure};
use dnf_protocol::peer::{ObjectDirection,ParticleMovement,PassiveObjectPacket,StationaryObjectPacket,passive_network};
use dnf_pvf::{Archive,particle::ParticleDocument};
use std::{collections::BTreeMap,sync::Arc};

pub(super) struct Template {pub(super) definition:Arc<ObjectDefinition>,pub(super) particle:Option<Arc<ParticleDocument>>}

/// 733030 的两次严格比较，输入随机数已经经过原千分位取模。
pub(super) fn grade_from_draw(success:i32,great:i32,draw:i32)->i32 {
    if draw<great {2}else if draw<great.wrapping_add(success) {1}else {0}
}

/// 753860 用亲和技能的静态依赖表登记映射；不把依赖关系硬写成技能编号组合。
fn friendly<'a>(r:&'a CharacterRuntime,selected:i32,modifier:&mut SkillModifierChain)->Option<&'a CNRDSkill> {
    r.skills.skills.range(skill_id::FRIENDLY_BLACK_CAT..=skill_id::FRIENDLY_JOL).map(|(_,s)|s).filter(|s|s.level>0)
        .find(|s|(0..crate::global::skill::GetCustomIntDataSize(s)).any(|i|GetIntData(s, i as i32,Some(modifier))==selected))
}

/// 733030 先读取主技能与亲和映射，随后才查询本次有效的糖果和成功预感。
pub(super) fn thresholds(
    r: &CharacterRuntime,
    selected: i32,
    modifier: &mut SkillModifierChain,
) -> Result<(i32, i32)> {
    let skill = GetSkill(&r.skills, selected).context("missing experiment skill")?;
    let mut success = GetIntData(skill, 1, Some(modifier));
    let mut great = GetIntData(skill, 2, Some(modifier));
    if let Some(friend) = friendly(r, selected, modifier) {
        success = success.wrapping_add(GetLevelData(
            friend,
            GetIntData(skill, 4, Some(modifier)),
            friend.level,
            Some(modifier),
        ));
        great = great.wrapping_add(GetLevelData(
            friend,
            GetIntData(skill, 5, Some(modifier)),
            friend.level,
            Some(modifier),
        ));
    }
    Ok((success,great))
}

/// 752A02 的 WORD、DWORD、BYTE 宽度和静态十六至二十五列必须保持原样。
pub(super) fn enhanced_data(
    r: &CharacterRuntime,
    grade: i32,
    modifier: &mut SkillModifierChain,
) -> Result<Vec<u8>> {
    ensure!((0..=2).contains(&grade), "invalid experiment grade");
    let skill = GetSkill(&r.skills, ENHANCED_MAGIC_MISSILE)
        .filter(|s| s.level > 0)
        .context("enhanced missile not learned")?;
    let mut data = Vec::with_capacity(if grade == 2 { 52 } else { 39 });
    data.extend(
        (GetAttackBonusRate(skill, if grade == 2 { 2 } else { 0 }, Some(modifier)) as u16)
            .to_le_bytes(),
    );
    data.extend(GetPower(skill, if grade == 2 { 3 } else { 1 }, Some(modifier)).to_le_bytes());
    data.push(GetIntData(skill, 7 + grade, Some(modifier)) as u8);
    for value in [
        GetIntData(skill, 10, Some(modifier)) / 2,
        GetIntData(skill, 11, Some(modifier)) - 44,
        GetIntData(skill, 12, Some(modifier)) - 44,
    ] {
        data.extend((value as i16).to_le_bytes());
    }
    let mut distance = GetIntData(skill, 13, Some(modifier));
    if let Some(friend) = friendly(r, skill_id::ENHANCED_MAGIC_MISSILE, modifier) {
        distance = distance.wrapping_add(GetLevelData(friend, 3, friend.level, Some(modifier)));
    }
    for value in [
        distance,
        GetIntData(skill, 14, Some(modifier)),
        GetIntData(skill, 15, Some(modifier)),
    ] {
        data.extend((value as u16).to_le_bytes());
    }
    for column in 16..26 {
        data.extend((GetIntData(skill, column, Some(modifier)) as u16).to_le_bytes());
    }
    if grade == 2 {
        let probability =
            (f64::from(GetLevelData(skill, 4, skill.level, Some(modifier))) * 0.1) as f32;
        data.extend(probability.to_le_bytes());
        data.push(GetLevelData(skill, 5, skill.level, Some(modifier)) as u8);
        data.extend(GetLevelData(skill, 6, skill.level, Some(modifier)).to_le_bytes());
        data.extend(GetLevelData(skill, 7, skill.level, Some(modifier)).to_le_bytes());
    }
    Ok(data)
}

/// 74EBA9 的两个静态 WORD 后仅空中分支追加 42 号被动的原 DWORD。
pub(super) fn jol_data(
    r: &CharacterRuntime,
    fraction: i32,
    air: bool,
    modifier: &mut SkillModifierChain,
) -> Result<Vec<u8>> {
    let skill = GetSkill(&r.skills, skill_id::LAUNCH_JOL)
        .filter(|s| s.level > 0)
        .context("LaunchJOL not learned")?;
    let mut data = (fraction as u16).to_le_bytes().to_vec();
    for column in [3, 4] {
        data.extend((GetIntData(skill, column, Some(modifier)) as u16).to_le_bytes());
    }
    if air {
        let mastery = GetSkill(&r.skills, LAUNCH_JOL_ON_JUMP).context("air LaunchJOL passive missing")?;
        data.extend(GetIntData(mastery, 3, Some(modifier)).to_le_bytes());
    }
    Ok(data)
}

#[derive(Default)]
pub(in crate::jobs) struct Spells {
    pub(super) templates:BTreeMap<i32,Template>,
    pub(in crate::jobs) potions:super::witch::potions::Potions,
    halloween_warning:Option<MonsterWarning>
}
pub(in crate::jobs::mage) const LAUNCH_JOL: u16 = 23008;
pub(in crate::jobs::mage) const LAUNCH_FROST_HEAD: u16 = 23009;
pub(in crate::jobs::mage) const LAUNCH_FLUORESCENT: u16 = 23010;
pub(in crate::jobs::mage) const LAUNCH_BLACK_CAT: u16 = 23011;
pub(in crate::jobs::mage) const HALLOWEEN_BUSTER: u16 = 23013;
pub(in crate::jobs::mage) const PROVOCATION_DOLL_CREATER: u16 = 23017;
pub(in crate::jobs::mage) const ACID_CLOUD: u16 = 23041;
pub(in crate::jobs::mage) const LAVA_POTION_THROW: u16 = 23046;
pub(crate) const ICE_WALL: u16 = 23021;
pub(in crate::jobs::mage) const ICE_FIELD: u16 = 23027;
pub(in crate::jobs::mage) const WARNING: u16 = 48012;

impl Spells {
    /// 对象、PTL 均来自当前已学技能的原创建入口，远端不能自行指定资源路径。
    pub fn load(&mut self, pvf: &Archive, r: &CharacterRuntime) -> Result<()> {
        for (skill, index, path) in [
            (skill_id::LAUNCH_JOL, LAUNCH_JOL, None),
            (
                skill_id::LAUNCH_FROST_HEAD_SKILL,
                LAUNCH_FROST_HEAD,
                Some("character/mage/particle/launchfrosthead.ptl"),
            ),
            (skill_id::ACID_CLOUD_SKILL, ACID_CLOUD, None),
            (skill_id::LAVA_POTION, LAVA_POTION_THROW, None),
            (
                skill_id::LAUNCH_FLUORESCENT,
                LAUNCH_FLUORESCENT,
                Some("character/mage/particle/launchfluorescent.ptl"),
            ),
            (skill_id::LAUNCH_BLACK_CAT_SKILL, LAUNCH_BLACK_CAT, None),
            (
                skill_id::HALLOWEEN_BUSTER,
                HALLOWEEN_BUSTER,
                Some("character/mage/particle/halloweenbuster.ptl"),
            ),
            (
                skill_id::PROVOCATION_DOLL,
                PROVOCATION_DOLL_CREATER,
                Some("character/mage/particle/provocationdoll.ptl"),
            ),
            (skill_id::THUNDER_STRIKE, 23020, None),
            (skill_id::WALL_OF_ICE, ICE_WALL, None),
            (skill_id::FLAME_STRIKE, 23023, None),
            (skill_id::ICE_FIELD, ICE_FIELD, None),
            (skill_id::ENHANCED_MAGIC_MISSILE, 23043, None),
        ] {
            if GetSkillLevel(&r.skills, skill) <= 0 {
                continue;
            }
            self.templates.insert(
                skill,
                Template {
                    definition: ObjectDefinition::load(pvf, u32::from(index))?.into(),
                    particle: path.map(|p| moving::load_motion(pvf, p)).transpose()?,
                },
            );
        }
        if self.templates.contains_key(&skill_id::HALLOWEEN_BUSTER) {self.halloween_warning=Some(MonsterWarning::load(pvf,
            &[crate::action::Number::Fixed(0),crate::action::Number::Fixed(0),crate::action::Number::Fixed(200),crate::action::Number::Fixed(4)])?);}
        Ok(())
    }
    /// 743170 将准备语音与释放创建分开，附加数据只在控制端采样一次。
    pub fn entered(&self,r:&mut CharacterRuntime,cast:Casting,fraction:i32,air:bool,modifier:&mut SkillModifierChain,world:&mut ObjectWorld)->Result<()> {
        if super::summoner::SKILLS.contains(&cast.skill) {return super::summoner::entered(r,cast,modifier,world);}
        if matches!(cast.skill, skill_id::ACID_CLOUD_SKILL | skill_id::LAVA_POTION) {
            return self.potions.cast(r,cast,modifier,world,&self.templates[&cast.skill]);
        }
        if cast.phase==CastingPhase::Preparing {
            if matches!(cast.skill, skill_id::LAUNCH_JOL..=skill_id::LAUNCH_BLACK_CAT_SKILL
                | skill_id::HALLOWEEN_BUSTER
                | skill_id::PROVOCATION_DOLL){return Ok(());}
            // 74F524 光标只在控制席生成，APC 仍按本次 AI 目标选点。
            if cast.skill == skill_id::FLAME_STRIKE
                && IsMyControlObject(r)
                && !world
                    .action_scene()
                    .iter()
                    .any(|c| c.network == r.network_identity && c.kind == crate::action::Kind::Apc)
            {
                let s = &r.skills.skills[&skill_id::FLAME_STRIKE];
                let [x, y, _] = r.position();
                let distance = GetIntData(s, 1, Some(modifier));
                let sx =
                    GetIntData(s, 2, Some(modifier)).wrapping_mul(r.movement.animation_rate) / 1000;
                let sy =
                    GetIntData(s, 3, Some(modifier)).wrapping_mul(r.movement.animation_rate) / 1000;
                r.AddAimPointMark(
                    x.wrapping_add(if GetDirection(&r.resources) == MovementDirection::Right {
                        distance
                    } else {
                        -distance
                    }),
                    y,
                    sx,
                    sy,
                    0,
                )?;
            }
            r.resources.play(match cast.skill {skill_id::FLAME_STRIKE=>"WZ_FLAMES", skill_id::ENHANCED_MAGIC_MISSILE=>"WZ_ENHANCED_MISSILE",_=>anyhow::bail!("mage spell producer not loaded")});
            return Ok(());
        }
        let t = self
            .templates
            .get(&cast.skill)
            .context("mage spell producer not loaded")?;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let mut position = r.position();
        if cast.skill == skill_id::LAUNCH_JOL {
            position[0] = position[0].wrapping_add(if right {
                if air { 73 } else { 68 }
            } else {
                if air { -73 } else { -68 }
            });
            if !air {
                position[2] = position[2].wrapping_add(53);
            }
            let data = jol_data(r, fraction, air, modifier)?;
            if IsMyControlObject(r) {
                Self::stationary(
                    t,
                    r,
                    world,
                    r.skills.skills[&skill_id::LAUNCH_JOL].level,
                    position,
                    right.into(),
                    &data,
                    modifier,
                    None,
                )?;
            }
            if air {
                let mastery = GetSkill(&r.skills, LAUNCH_JOL_ON_JUMP).context("air LaunchJOL passive missing")?;
                let speed = GetIntData(mastery, 0, Some(modifier));
                let lift = GetIntData(mastery, 1, Some(modifier));
                crate::jobs::basic::decelerate(r, 0, speed.abs(), 0)?;
                crate::jobs::basic::decelerate(r, 1, 0, 0)?;
                crate::jobs::basic::directions(
                    r,
                    [
                        if speed > 0 {
                            GetOppositeDirection(GetDirection(&r.resources))
                        } else {
                            GetDirection(&r.resources)
                        },
                        MovementDirection::Stopped,
                    ],
                )?;
                r.action.SetZAccel(
                    crate::character::state::GravityMode::WeightAdjusted,
                    0,
                    &mut r.physics,
                    &mut r.resources,
                )?;
                SetZVelocity(&mut r.physics, lift as f32)?;
            }
        } else if cast.skill == skill_id::LAUNCH_FROST_HEAD_SKILL && IsMyControlObject(r) {
            let skill = &r.skills.skills[&LAUNCH_FROST_HEAD_SKILL];
            let column = match r.resources.input_directions[1] {
                MovementDirection::Up => 1,
                MovementDirection::Down => 3,
                _ => 2,
            };
            position[0]=position[0].wrapping_add(if right {42}else{-42});
            position[2]=position[2].wrapping_add(100);
            let doc=Self::frost_motion(t,skill,modifier,fraction,column)?;
            let packet=PassiveObjectPacket{
                owner:r.network_identity.unwrap_or([u16::MAX,0]),identity:[u16::MAX,0],secondary:[u16::MAX,0],
                index:t.definition.index as u16,parameter:skill.level,motion:moving::movement(&doc,position,right)?,
                data:(fraction as u16).to_le_bytes().to_vec(),
            };
            Self::moving(t, r, world, doc, packet, modifier, false)?;
        } else if cast.skill == skill_id::LAUNCH_BLACK_CAT_SKILL && IsMyControlObject(r) {
            position[0] = position[0].wrapping_add(if right { 44 } else { -44 });
            position[2] = position[2].wrapping_add(60);
            Self::stationary(
                t,
                r,
                world,
                r.skills.skills[&LAUNCH_BLACK_CAT_SKILL].level,
                position,
                right.into(),
                &(fraction as u16).to_le_bytes(),
                modifier,
                None,
            )?;
        } else if cast.skill == skill_id::HALLOWEEN_BUSTER {
            if IsMyControlObject(r) {
                let skill = &r.skills.skills[&skill_id::HALLOWEEN_BUSTER];
                let distance = GetIntData(skill, 1, Some(modifier));
                let doc = t.particle.as_ref().context("missing Halloween particle")?;
                let target = [
                    position[0].wrapping_add(if right { distance } else { -distance }),
                    position[1],
                ];
                let delta = distance.wrapping_sub(doc.axes[0].first[0]);
                position[0] = position[0].wrapping_add(if right { delta } else { -delta });
                position[2] = position[2].wrapping_sub(doc.axes[2].first[0]);
                self.halloween_warning
                    .as_ref()
                    .context("Halloween warning not loaded")?
                    .install_parameters(
                        world,
                        r.network_identity,
                        r.network_identity.map(crate::action::Key::Character),
                        target,
                        position,
                        right,
                        t.definition.clone(),
                        Some(doc.clone()),
                        skill.level,
                        (fraction as u16).to_le_bytes().to_vec(),
                        r.resources.now_ms,
                        None,
                    )?;
            }
        } else if cast.skill==skill_id::PROVOCATION_DOLL {
            let grade=self.potions.doll_grade(r)?;
            if IsMyControlObject(r) {
                position[0] = position[0].wrapping_add(if right { 50 } else { -50 });
                position[2] = position[2].wrapping_add(33);
                let doc = t
                    .particle
                    .as_ref()
                    .context("missing ProvocationDoll particle")?
                    .clone();
                let packet = PassiveObjectPacket {
                    owner: r.network_identity.unwrap_or([u16::MAX, 0]),
                    identity: [u16::MAX, 0],
                    secondary: [u16::MAX, 0],
                    index: t.definition.index as u16,
                    parameter: GetLevelData(
                        &r.skills.skills[&skill_id::PROVOCATION_DOLL],
                        3,
                        r.skills.skills[&skill_id::PROVOCATION_DOLL].level,
                        Some(modifier),
                    ),
                    motion: moving::movement(&doc, position, right)?,
                    data: vec![grade],
                };
                Self::moving(t, r, world, doc, packet, modifier, false)?;
            }
            r.resources.play(if grade==3 {"WZ_SHURR"}else{"WZ_IMPROVED_SHURURU"});
        } else if cast.skill==skill_id::FLAME_STRIKE {
            if IsMyControlObject(r) {
                let skill=&r.skills.skills[&skill_id::FLAME_STRIKE];let distance=GetIntData(skill, 1,Some(modifier));
                let fallback=[position[0].wrapping_add(if right {distance}else{-distance}),position[1]];
                let target=world.action_scene().iter().find(|c|c.network==r.network_identity && c.kind==crate::action::Kind::Apc)
                    .and_then(|c|c.ai_target).and_then(|key|world.action_scene().iter().find(|c|c.key==key && c.alive))
                    .map_or(fallback,|c|[c.position[0],c.position[1]]);
                let target=r.cursor_position().unwrap_or(target);
                let level=skill.level;
                r.RemoveAimPointMark();
                // 74F6B7 直接调用 4FA3A0，原方向四不经 4FA8F0 转为本体左右方向。
                Self::stationary(t,r,world,level,[target[0],target[1],0],ObjectDirection::Neutral,&[],modifier,None)?;
            }
        } else if cast.skill == skill_id::ENHANCED_MAGIC_MISSILE {
            if !IsMyControlObject(r) {
                return Ok(());
            }
            position[0] = position[0].wrapping_add(if right { 44 } else { -44 });
            position[2] = position[2].wrapping_add(60);
            let grade = super::witch::experiment(r, skill_id::ENHANCED_MAGIC_MISSILE, modifier)?;
            let data = enhanced_data(r, grade, modifier)?;
            Self::stationary(
                t,
                r,
                world,
                grade,
                position,
                right.into(),
                &data,
                modifier,
                None,
            )?;
        } else if cast.skill == skill_id::LAUNCH_FLUORESCENT {
            if !IsMyControlObject(r) {
                return Ok(());
            }
            position[2] = position[2].wrapping_add(60);
            let skill = &r.skills.skills[&skill_id::LAUNCH_FLUORESCENT];
            let life = GetUniformVelocity(
                GetLevelData(skill, 2, skill.level, Some(modifier)) as f32,
                GetLevelData(skill, 3, skill.level, Some(modifier)) as f32,
                fraction,
                1000,
            );
            let count = GetIntData(skill, 1, Some(modifier));
            for i in 0..count {
                let mut doc=t.particle.as_ref().context("missing fluorescent particle")?.as_ref().clone();
                doc.life=Some(life);doc.rotation[0]=i*360/count;
                let motion=moving::movement(&doc,position,right)?;
                let packet=PassiveObjectPacket{owner:r.network_identity.unwrap_or([u16::MAX,0]),identity:[u16::MAX,0],secondary:[u16::MAX,0],
                    index:t.definition.index as u16,parameter:skill.level,motion,data:(fraction as u16).to_le_bytes().to_vec()};
                Self::moving(t,r,world,doc.into(),packet,modifier,false)?;
            }
        }
        Ok(())
    }
    /// 4FA3A0 的实例先分配身份，再向同一派生消费者安装来源和字节，创建包随实例发布。
    pub(super) fn stationary(t:&Template,r:&CharacterRuntime,world:&mut ObjectWorld,parameter:i32,position:[i32;3],direction:ObjectDirection,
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
    pub(super) fn moving(t:&Template,r:&CharacterRuntime,world:&mut ObjectWorld,doc:Arc<ParticleDocument>,packet:PassiveObjectPacket<ParticleMovement>,
        modifier:&mut SkillModifierChain,peer:bool)->Result<()> {
        if !world.permits_creation(r.network_identity.map(crate::action::Key::Character),t.definition.index) {return Ok(());}
        let id=crate::global::projectile::AddObject(world, ObjectSpawn{definition:t.definition.clone(),level:packet.parameter,master:r.network_identity.map(crate::action::Key::Character)},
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
        if IsMyControlObject(r) || Some(p.owner)!=r.network_identity || p.secondary!=[u16::MAX,0]
            || GetSkillLevel(&r.skills, selected) <= 0
            || !world.permits_creation(Some(crate::action::Key::Character(p.owner)),t.definition.index)
            || p.identity[0]!=passive_network(seat) || p.identity[1]==u16::MAX || p.identity==p.owner
            || world.instances.iter().any(|o|o.peer_id==Some(p.identity)) {return Ok(false);}
        if selected == skill_id::PROVOCATION_DOLL {
            let skill=&r.skills.skills[&skill_id::PROVOCATION_DOLL];
            let Ok(grade)=self.potions.doll_grade(r) else{return Ok(false)};
            if grade!=3 && !self.potions.can_receive(skill_id::PROVOCATION_DOLL) || p.data!=[grade] || p.parameter!=GetLevelData(skill, 3,skill.level,Some(modifier)) {return Ok(false);}
            let doc=t.particle.as_ref().context("missing Doll particle")?.clone();
            if moving::movement(&doc,p.motion.position,p.motion.right)?!=p.motion {return Ok(false);}
            Self::moving(t,r,world,doc,p,modifier,true)?;
            if grade!=3 {self.potions.received();}
            return Ok(true);
        }
        if !matches!(selected, skill_id::LAUNCH_FROST_HEAD_SKILL
            | skill_id::LAUNCH_FLUORESCENT) || p.data.len()!=2 {return Ok(false);}
        let fraction=u16::from_le_bytes(p.data.as_slice().try_into()?);if fraction>1000{return Ok(false);}
        if selected == skill_id::LAUNCH_FROST_HEAD_SKILL {
            let Some(skill)=GetSkill(&r.skills, LAUNCH_FROST_HEAD_SKILL).filter(|s|s.level>0 && s.level==p.parameter) else {return Ok(false)};
            for column in 1..=3 {
                let doc=Self::frost_motion(t,skill,modifier,i32::from(fraction),column)?;
                if moving::movement(&doc,p.motion.position,p.motion.right)?==p.motion {
                    Self::moving(t,r,world,doc,p,modifier,true)?;
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let Some(doc)=Self::fluorescent_motion(t,r,modifier,&p,Some(fraction))? else{return Ok(false)};
        Self::moving(t,r,world,doc,p,modifier,true)?;Ok(true)
    }

    /// 74EDCB..74EEB4 出手取上下键，只覆写 PTL 的寿命和 Z 轴第一速度。接收端复用同一模板。
    fn frost_motion(
        t: &Template,
        skill: &CNRDSkill,
        modifier: &mut SkillModifierChain,
        fraction: i32,
        column: i32,
    ) -> Result<Arc<ParticleDocument>> {
        let mut doc = t
            .particle
            .as_ref()
            .context("missing frost head particle")?
            .as_ref()
            .clone();
        doc.life = Some(GetUniformVelocity(
            GetLevelData(skill, 2, skill.level, Some(modifier)) as f32,
            GetLevelData(skill, 3, skill.level, Some(modifier)) as f32,
            fraction,
            1000,
        ));
        doc.axes[2].first[0] = GetIntData(skill, column, Some(modifier));
        Ok(Arc::new(doc))
    }

    /// 743170 的施法包可精确复算蓄力。82823C 的复制包没有蓄力 WORD，寿命须能由该技能插值得到。
    fn fluorescent_motion(
        t: &Template, r: &CharacterRuntime, modifier: &mut SkillModifierChain,
        p: &PassiveObjectPacket<ParticleMovement>, fraction: Option<u16>,
    ) -> Result<Option<Arc<ParticleDocument>>> {
        let Some(skill) = GetSkill(&r.skills, skill_id::LAUNCH_FLUORESCENT) else {return Ok(None)};
        if skill.level <= 0 || p.parameter != skill.level || u32::from(p.index) != t.definition.index {return Ok(None);}
        let count = GetIntData(skill, 1, Some(modifier));
        if count <= 0 || !(0..count).any(|i| i*360/count == i32::from(p.motion.rotation[0])) {
            return Ok(None);
        }
        let min = GetLevelData(skill, 2, skill.level, Some(modifier)) as f32;
        let max = GetLevelData(skill, 3, skill.level, Some(modifier)) as f32;
        let matches_life = |n| GetUniformVelocity(min, max, n, 1000) == p.motion.life;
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
        let Some(t) = self.templates.get(&skill_id::LAUNCH_FLUORESCENT) else {return Ok(None)};
        let Some(doc) = Self::fluorescent_motion(t, r, &mut modifier.clone(), p, None)? else {return Ok(None)};
        Ok(Some(crate::passive_object::reflection::ProjectileSnapshot::from_motion(t.definition.clone(),doc,p)))
    }
    /// 强化星弹的档位已经在报文参数中给出，接收端仅复算对应的完整附加数据。
    pub fn receive_stationary<const N:usize>(&self,r:&CharacterRuntime,world:&mut ObjectWorld,modifier:&mut SkillModifierChain,
        p:StationaryObjectPacket<N>,seat:u8)->Result<bool> {
        let Some((&skill,t))=self.templates.iter().find(|(_,t)|t.definition.index==u32::from(p.index) && t.particle.is_none()) else{return Ok(false)};
        if p.owner.is_none() || GetSkillLevel(&r.skills, skill) <= 0
            || !world.permits_creation(p.owner.map(crate::action::Key::Character), t.definition.index) {return Ok(false);}
        if matches!(skill, skill_id::THUNDER_STRIKE
            | skill_id::WALL_OF_ICE
            | skill_id::ICE_FIELD) {return self.receive_storm(skill,r,world,modifier,p,seat);}
        if IsMyControlObject(r) || p.owner!=r.network_identity || p.identity[0]!=passive_network(seat) || p.identity[1]==u16::MAX
            || p.owner==Some(p.identity) || !(p.direction.horizontal() || skill==skill_id::FLAME_STRIKE && p.direction==ObjectDirection::Neutral)
            || world.instances.iter().any(|o|o.peer_id==Some(p.identity)) {return Ok(false);}
        let expected=if matches!(skill, skill_id::ACID_CLOUD_SKILL | skill_id::LAVA_POTION) {
            if p.parameter!=0 || !self.potions.can_receive(skill) {return Ok(false);}
            self.potions.payload(r,skill,modifier)?
        } else if skill==skill_id::ENHANCED_MAGIC_MISSILE {
            if !(0..=2).contains(&p.parameter){return Ok(false);}
            enhanced_data(r,p.parameter,modifier)?
        } else if skill==skill_id::FLAME_STRIKE {
            if N!=0 || p.parameter!=r.skills.skills[&skill_id::FLAME_STRIKE].level || p.direction!=ObjectDirection::Neutral || p.position[2]!=0 {return Ok(false);}
            vec![]
        } else if skill==skill_id::LAUNCH_BLACK_CAT_SKILL {
            if N!=2 || p.parameter<=0 || p.parameter!=r.skills.skills[&LAUNCH_BLACK_CAT_SKILL].level
                || u16::from_le_bytes(p.data[..].try_into()?)>1000 {return Ok(false);}
            p.data.to_vec()
        } else {
            if p.parameter != r.skills.skills[&skill].level || !matches!(N, 6 | 10) {
                return Ok(false);
            }
            let fraction = u16::from_le_bytes(p.data[..2].try_into()?);
            if fraction > 1000 {
                return Ok(false);
            }
            if N == 10 && (fraction != 0 || GetSkillLevel(&r.skills, LAUNCH_JOL_ON_JUMP) <= 0) {
                return Ok(false);
            }
            jol_data(r, i32::from(fraction), N == 10, modifier)?
        };
        if p.data.as_slice()!=expected {return Ok(false);}
        Self::stationary(t,r,world,p.parameter,p.position.map(i32::from),p.direction,&p.data,modifier,Some(p.identity))?;
        if matches!(skill, skill_id::ACID_CLOUD_SKILL | skill_id::LAVA_POTION) {self.potions.received();}
        Ok(true)
    }

    /// 原 4FAA40 的一百二十九字节声明必须包含本技能 PTL 和原蓄力 WORD，后继由预警实例验收。
    pub fn receive_warning(&self,r:&CharacterRuntime,world:&mut ObjectWorld,p:StationaryObjectPacket<129>,seat:u8)->Result<bool> {
        let Some(t)=self.templates.get(&skill_id::HALLOWEEN_BUSTER) else{return Ok(false)};
        let Some(warning)=&self.halloween_warning else{return Ok(false)};
        if IsMyControlObject(r) || p.owner.is_none() || p.owner!=r.network_identity || p.index!=WARNING || p.parameter!=4 || !p.direction.horizontal()
            || GetSkillLevel(&r.skills, skill_id::HALLOWEEN_BUSTER) <= 0
            || p.identity[0]!=passive_network(seat) || p.identity[1]==u16::MAX || p.owner==Some(p.identity)
            || world.instances.iter().any(|o|o.peer_id==Some(p.identity)) || p.position[2]!=0 {return Ok(false);}
        let doc=t.particle.as_ref().context("missing Halloween particle")?;
        let fraction=u16::from_le_bytes(p.data[127..].try_into()?);if fraction>1000 {return Ok(false);}
        let position=[i16::from_le_bytes(p.data[6..8].try_into()?) as i32,i16::from_le_bytes(p.data[8..10].try_into()?) as i32,
            i16::from_le_bytes(p.data[10..12].try_into()?) as i32];
        let right=p.direction.initial_right();
        let header=dnf_protocol::peer::WarningData{index:t.definition.index as u16,level:r.skills.skills[&skill_id::HALLOWEEN_BUSTER].level,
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
