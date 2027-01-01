//! 7B3CB0、7D4A30、7D5170 的 CNProvocationDoll 与 5D8A30 的原生范围附加。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::mage as skill_id;
use crate::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
use crate::global::object::{IsInCategory, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::*;
use crate::{action::{Key,Kind},character::equipment_effects::{AuraActor,CNRDAuraModule,SourceAuraGroup},
    skill::SkillModifierChain};
use dnf_pvf::equipment::{ChangeStatus,ItemAura};
use dnf_protocol::peer::SkillEffectPacket;

pub(super) struct Graphic {path:String,clip:Arc<AnimationClip>}
impl Graphic {
    /// 原 ADE260 直接加载给定 ANI，各实例仍拥有独立播放时钟。
    pub(super) fn load(pvf:&Archive,path:&str)->Result<Self> {
        let clip=crate::passive_object::ResourceCheck::default().animation(pvf,path)?.context("missing doll aura animation")?;
        Ok(Self{path:path.into(),clip})
    }
    /// 4A1690 的图形节点交给公共附层绘制器，不按贴图名复制图形。
    pub(super) fn start(
        &self,
        now: i32,
        scale: f32,
        offset: [i32; 2],
        ground: bool,
    ) -> Result<(crate::passive_object::AttachedAnimation, [i32; 2])> {
        Ok((
            crate::passive_object::AttachedAnimation {
                path: self.path.clone(),
                clock: CreateAnimation(self.clip.clone(), now)?,
                scale,
                offset: [0; 2],
                ground,
                layer: 2,
            },
            offset,
        ))
    }
}
pub(super) struct Parameters {shadow:Motion,graphics:Vec<Graphic>,provoked:Graphic,improved:Vec<(Arc<Motion>,Motion)>}
impl Parameters {
    /// 原工厂仅 60010 绑定 CNProvocationDoll；资源是类的原构造参数，不从图片名称推断行为。
    pub(super) fn load(pvf:&Archive,index:u16,motion:impl Fn(&str,usize,Option<&str>)->Result<Option<Motion>>)->Result<Option<Arc<Self>>> {
        if index!=60010 {return Ok(None)}
        let base="character/mage/effect/animation/";
        let graphics=["provocationdollsymbol1","provocationdollsymbol2","provocationdollareastart","provocationdollarealoop",
            "provocationdollsymbol1loop","provocationdollsymbol2loop"].into_iter()
            .map(|name|Graphic::load(pvf,&format!("{base}{name}.ani"))).collect::<Result<Vec<_>>>()?;
        let mut improved=Vec::new();
        for variant in ["failed","normal","great"] {
            let path=format!("monster/mage/animation/provocationdoll{variant}");
            let body=motion("[waiting motion]",0,Some(&format!("{path}1.ani")))?.context("missing doll body")?;
            let shadow=motion("[etc motion]",0,Some(&format!("{path}2.ani")))?.context("missing doll shadow")?;
            improved.push((Arc::new(body),shadow));
        }
        Ok(Some(Arc::new(Self{shadow:motion("[etc motion]",0,None)?.context("missing doll overlay")?,graphics,improved,
            provoked:Graphic::load(pvf,"character/fighter/effect/animation/provocationed.ani")?})))
    }
}
struct Configuration {lifetime:i32,radius:i32,defense:i32,targets:[bool;5],travel:Option<[i32;2]>}
impl Configuration {
    /// 5D8B32…5D8CBF 在减魔防之后逐项检查挑衅资格。+26BC 对应 MOB 的 hell monster。
    fn provokes(&self,target:&Monster)->bool {
        let t=target.info.monster_type;
        t==0 || self.targets[0] && matches!(t,1|2|6|7)
            || self.targets[1] && matches!(target.info.monster_index,50000..=51000|56000..=60000)
            || self.targets[2] && matches!(t,3|8)
            || self.targets[3] && crate::global::object::IsHellMonster(target)
            || self.targets[4] && IsInCategory(&target.display().categories, 18)
    }
}
struct Provoked {pet:Option<([i32;3],i32)>,source:Key,layers:AttachedLayers,order:Option<u64>}

/// 5D8A61 先存单精度再除以44ABC0目标倍率，整数截断后传入CNChangeStatus的浮点参数。
pub(super) fn defense_change(defense:i32,scale:f32)->ChangeStatus {
    crate::global::status::CreateChangeStatus(
        stat::MAGICAL_DEFENSE,
        false,
        crate::numeric::truncate_i32(f64::from(-(defense as f32))/f64::from(scale)) as f32,
    )
}
#[derive(Default)]
pub(super) struct Instance {pub(super) grade:u32,contract:Option<(i32,i32)>,configuration:Option<Configuration>,aura:Option<CNRDAuraModule>,
    layers:AttachedLayers,overlay:AttachedLayers,symbol_loop:bool,area_loop:bool,provoked:Option<Provoked>,removed:bool,exploded:bool}

impl Monster {
    /// 7D4A30 从实际角色来源的 43 号技能读取持续、直径和固定魔防削减，参数不来自构造等级。
    pub(super) fn initialize_doll(&mut self,r:&crate::character::runtime::CharacterRuntime,modifier:&mut SkillModifierChain,now:i32)->Result<()> {
        let Some(p)=self.data.doll.clone() else{return Ok(())};
        if self.doll.configuration.is_some() {return Ok(())}
        let s=GetSkill(&r.skills, skill_id::PROVOCATION_DOLL).filter(|s|s.level>0).context("doll source has no skill")?;
        let mut configuration=Configuration{lifetime:GetLevelData(s, 0,s.level,Some(modifier)),radius:GetLevelData(s, 1,s.level,Some(modifier))/2,
            defense:GetLevelData(s, 2,s.level,Some(modifier)),targets:[false;5],travel:None};
        let shadow=if let Some((body,shadow))=p.improved.get(self.doll.grade as usize) {
            let improved=GetSkill(&r.skills, skill_id::IMPROVED_SHURURU).filter(|s|s.level>0).context("missing improved doll skill")?;
            if let Some(friend)=GetSkill(&r.skills, skill_id::FRIENDLY_JOL).filter(|s|s.level>0){
                configuration.lifetime=configuration.lifetime.wrapping_add(GetLevelData(friend, 4,friend.level,Some(modifier)));
            }
            configuration.targets=std::array::from_fn(|i|improved.level>=GetIntData(improved, 10+i as i32,None));
            if matches!(self.doll.grade,1|2) {
                // 7D4E37、7D4F5E → 7A6A30 移除 [fixture]，解除出生点约束。
                let pos = self.position();
                self.data.display.change_category(
                    &mut self.dynamic_display,
                    &mut self.fixed_origin,
                    pos,
                    24,
                    false,
                );
                let column = if self.doll.grade == 1 { 6 } else { 8 };
                configuration.travel = Some([
                    GetIntData(improved, column, Some(modifier)),
                    GetIntData(improved, column + 1, Some(modifier)),
                ]);
            }
            self.action_files
                .insert(crate::action::TriggerAction::Stay, body.clone());
            self.changed_motion = Some(body.clone());
            self.animation = CreateAnimation(body.clip.clone(), now)?;
            self.refresh_instance_clip();
            self.pending_body_frames = ProcAnimation(&mut self.animation, now)?;
            shadow
        }else{&p.shadow};
        let scale=configuration.radius as f32*0.0062500000931322575_f32;
        self.doll.layers=[0,1,2].into_iter().map(|i|p.graphics[i].start(now,scale,[0;2],true)).collect::<Result<_>>()?;
        Self::attach_layer(&mut self.doll.overlay,shadow,1,[0;2],now)?;
        self.doll.aura=Some(CNRDAuraModule::new(ItemAura{radius:configuration.radius,
            change:crate::global::status::CreateChangeStatus(
                stat::MAGICAL_DEFENSE,
                false,
                -(configuration.defense as f32),
            )},None,None));
        self.doll.configuration=Some(configuration);
        self.native.sounds.push("SHU_APPEAR");
        Ok(())
    }

    /// DF6D24 +6B8 的 7D4580 只对两档成功设置水平速度，使用待机姿势和投掷面向。
    pub(super) fn moving_doll(&self)->bool {
        self.doll.configuration.as_ref().is_some_and(|c|c.travel.is_some())
    }

    /// 4C9040 → 5004F0 → 4C8C80 使用当前移动倍率，观察端仅按 04 收到的运动轴推进。
    pub(super) fn advance_doll_motion(&mut self,map:&CNRDMap,dt:i32,controller:bool)->Result<()> {
        if self.state!=State::Waiting || self.hp<=0 {return Ok(());}
        let Some([speed,accel])=self.doll.configuration.as_ref().and_then(|c|c.travel) else{return Ok(())};
        if self.statuses.as_ref().is_some_and(|s|s.has(crate::character::active_status::ActiveStatus::Hold)){
            self.attack_motion.axes=None;
            return Ok(());
        }
        if controller {
            self.start_horizontal_slide_at_rate(self.right,speed,accel.wrapping_neg(),self.movement_rate())?;
        }
        self.fly(map,dt)
    }

    /// 7D4FE0 仅本机来源开放 43 的再按输入。56B360 在这里不接 +78C，因此不二次扣蓝。
    pub(super) fn recall_doll(
        &mut self,
        player: &mut PlayerCharacter,
    ) -> Result<Option<SkillEffectPacket<4>>> {
        let r = &mut player.runtime;
        if self.hp <= 0
            || self.acknowledged
            || !IsMyControlObject(r)
            || self.source().is_none()
            || self.source() != r.network_identity
        {
            return Ok(None);
        }
        let Some(c)=self.doll.configuration.as_mut().filter(|c|c.lifetime>0) else{return Ok(None)};
        let Some(skill)=r.skills.skills.get_mut(&skill_id::PROVOCATION_DOLL) else{return Ok(None)};
        skill.setCommandEnable(true,&mut r.checker)?;
        if r.skill_input.match_skill(skill_id::PROVOCATION_DOLL,&mut r.skills,&r.checker,None,&mut player.skill_environment)?.is_none(){return Ok(None);}
        c.lifetime=0;
        Ok(Some(SkillEffectPacket{identity:self.identity(),skill:Battle::DOLL_RECALL,data:0i32.to_le_bytes()}))
    }

    /// 7D4FE0 仅控制端在状态零或九检查到期与来源，普通舒露露通过状态五进入公共死亡链。
    pub(super) fn advance_doll(&mut self,controller:bool,source_present:bool,now:i32)->Result<()> {
        let Some(c)=&self.doll.configuration else{return Ok(())};
        if controller && self.hp>0 && !self.acknowledged && matches!(self.state_packet().state,0|9)
            && (now.wrapping_sub(self.created)>=c.lifetime || !source_present) {
            self.assign_act_hp(0,now)?;
        }
        Ok(())
    }

    /// 7D4710 的来源是投掷者。到期与受击致死共用一次，档位零和普通人偶不产生爆炸。
    fn explode_doll(&mut self, source: &mut PlayerCharacter) -> Result<()> {
        if self.hp > 0
            || self.doll.exploded
            || !matches!(self.doll.grade, 1 | 2)
            || !IsMyControlObject(&source.runtime)
        {
            return Ok(());
        }
        let mut position = self.position();
        position[2] = position[2].wrapping_add(self.hit_height() / 2);
        source.explode_doll(self.doll.grade, position)?;
        self.doll.exploded = true;
        Ok(())
    }

    /// 5D8650 的两个符号与区域分别换成循环动画，各层只推进自己的时钟。
    pub(super) fn advance_doll_layers(&mut self,now:i32)->Result<()> {
        if let Some(p)=self.data.doll.clone() && self.doll.configuration.is_some() && !self.acknowledged {
            let scale=self.doll.configuration.as_ref().unwrap().radius as f32*0.0062500000931322575_f32;
            if !self.doll.symbol_loop && IsEnd(&self.doll.layers[0].0.clock) {
                self.doll.layers[0]=p.graphics[4].start(now,scale,[0;2],true)?;
                self.doll.layers[1]=p.graphics[5].start(now,scale,[0;2],true)?;
                self.doll.symbol_loop=true;
                // 5D87D9 同时重置本体 +100 的动画缓存。
                self.animation = CreateAnimation(self.animation.clip.clone(), now)?;
                self.refresh_instance_clip();
                self.pending_body_frames = ProcAnimation(&mut self.animation, now)?;
            }
            if !self.doll.area_loop && IsEnd(&self.doll.layers[2].0.clock) {
                self.doll.layers[2]=p.graphics[3].start(self.created,scale,[0;2],true)?;
                self.doll.area_loop=true;
            }
            // 5D8650 保留两个符号和范围三个固定槽，下一次更新才检查结束标记并换为循环。
            // 普通附层在结束帧即被移除，会丢失这里仍需读取的槽和切换信号。
            for (layer, _) in &mut self.doll.layers {
                ProcAnimation(&mut layer.clock, now)?;
            }
            Motion::advance_layers(&mut self.doll.overlay, now)?;
        }
        if let Some(p)=&self.doll.provoked && (p.order.is_some_and(|order|!self.has_timed_change(order,now)) || p.pet.is_some_and(|(_,end)| now.wrapping_sub(end)>=0)) {
            self.apply_provocation(p.source,None,false,now)?;
        }
        if let Some(p)=&mut self.doll.provoked {Motion::advance_layers(&mut p.layers,now)?;}
        Ok(())
    }

    /// 5CD2E0 保留 +654、视野写零和模式九的实际顺序；5CD240 退出只把视野写一。
    fn apply_provocation(&mut self,source:Key,graphic:Option<(String,Arc<AnimationClip>)>,enter:bool,now:i32)->Result<()> {
        if enter {
            // CNProvocationDoll 自己的 +654 是 7B3AE0 空实现。
            if self.data.doll.is_none() {self.assign_ai_target(Some(source),now,false);}
            self.sight=None;
            self.change_native_ai_mode(9,now)?;
            let mut layers=Vec::new();
            if let Some((path,clip))=graphic {
                let g=Graphic{path,clip};layers.push(g.start(now,1.,[0,-self.hit_height()-30],false)?);
            }
            self.doll.provoked=Some(Provoked{pet:None,source,layers,order:None});
        } else if self.doll.provoked.as_ref().is_some_and(|p|p.source==source) {
            self.sight=Some(1);self.doll.provoked=None;
        }
        Ok(())
    }

    /// 891989 → 5C34C7。宠物演奏时静止，目标使用宠物的 81h 身份和现场坐标。
    pub(super) fn creature_provoke(&mut self,id:[u16;2],at:[i32;3],now:i32,duration:i32)->Result<()> {
        self.apply_provocation(Key::Character(id),None,true,now)?;
        if let Some(p)=&mut self.doll.provoked {p.pet=Some((at,now.wrapping_add(duration)));}
        Ok(())
    }

    /// 只有当前强制目标仍为同一个宠物时才能取其坐标。更换挑衅来源后不会沿用。
    pub(super) fn creature_focus(&self)->Option<([u16;2],[i32;3])> {
        let p=self.doll.provoked.as_ref()?;
        let Key::Character(id)=p.source else{return None};
        (self.control.target==Some(p.source)).then_some((id,p.pet?.0))
    }

    /// 5CD2E0 的怪物分支与人偶共用强制目标，角色施放的期限由附加对象决定。
    pub(super) fn provoke_until(&mut self, effect:&crate::jobs::fighter::brawler::Taunt,order:u64)->Result<()> {
        let clip=effect.marker.start(effect.start)?.clip;
        self.apply_provocation(Key::Character(effect.source),Some((effect.marker.path.into(),clip)),true,effect.start)?;
        if let Some(p)=&mut self.doll.provoked {p.order=Some(order);}
        Ok(())
    }

    /// 原 +168 自身移除才播放 SHU_DIE，保留多只舒露露各自的一次注销反馈。
    pub(super) fn doll_removed(&mut self) {
        if self.data.doll.is_some() && !std::mem::replace(&mut self.doll.removed,true) {self.native.sound_groups.push((-1,Some("SHU_DIE")));}
    }

    /// 7D49A0 使用 ATK 的 +1C、+00、+08 三个伤害来源，STUCK 不播放这两份反馈。
    pub(super) fn doll_hit(&mut self,attack:&AttackInfo,stuck:bool) {
        if self.data.doll.is_some() && !stuck && attack.can_combo() {self.native.sounds.extend(["FROZEN","SHU_DMG"]);}
    }

    /// 550997 过门后旧目标及持有的挑衅来源属于上一张地图。
    pub(super) fn transfer_provocation(&mut self,now:i32)->Result<()> {
        if let Some(a)=&mut self.doll.aura {a.reset_members();}
        if let Some(p)=&self.doll.provoked {self.apply_provocation(p.source,None,false,now)?;}
        Ok(())
    }

    /// 813350 原槽五重新挂同一 CNProvocationDollAura。非魔法师来源没有 93 的额外类别。
    pub(super) fn start_contract_provocation(&mut self,now:i32,radius:i32,duration:i32) {
        self.doll.contract=Some((now,duration));
        self.doll.aura=Some(CNRDAuraModule::new(ItemAura{radius,change:defense_change(0,1.)},None,None));
    }
    /// 范围附加、待机覆盖层和被挑衅标记共用现有 AttachedAnimation 绘制路径。
    pub(super) fn doll_layers(&self)->impl Iterator<Item=&(crate::passive_object::AttachedAnimation,[i32;2])> {
        self.doll.layers.iter().chain(&self.doll.overlay).chain(self.doll.provoked.iter().flat_map(|p|&p.layers))
    }
}

impl Battle {
    /// 7D4FE0 由稻草人的施法者发送原技能编号，1Ah 参数是归零计时。
    pub(super) const DOLL_RECALL: u8 = skill_id::PROVOCATION_DOLL as u8;

    /// 7D46A0 处理 1A 的四字节计时值，只允许原施法者传 7D4FE0 实际写出的零。
    pub fn receive_doll_recall(&mut self,sender:u16,p:SkillEffectPacket<4>)->bool {
        if sender==self.local_actor() || p.skill!=Self::DOLL_RECALL || p.data!=[0;4]{return false;}
        let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==p.identity && m.source()==Some([0x111,sender])
            && m.hp>0 && !m.acknowledged) else{return false};
        let Some(c)=m.doll.configuration.as_mut().filter(|c|c.lifetime>0) else{return false};
        c.lifetime=0;
        true
    }

    /// 5D8310 按完整活动对象库存与关系过滤；250 毫秒扫描后按来源等级争夺同类别整组。
    pub(super) fn advance_doll_auras(&mut self,player:&mut PlayerCharacter,others:&[&PlayerCharacter],map:&CNRDMap,now:i32)->Result<()> {
        let mut groups=Vec::new();
        for i in 0..self.monsters.len() {
            let source=self.monsters[i].source();
            if self.monsters[i].data.doll.is_some() && self.monsters[i].doll.configuration.is_none() {
                if let Some(a)=self.apcs.iter_mut().find(|a|Some(a.identity())==source) {
                    self.monsters[i].initialize_doll(&a.player.runtime,&mut a.player.skill_environment.modifier,now)?;
                } else if player.runtime.network_identity==source {
                    self.monsters[i].initialize_doll(&player.runtime,&mut player.skill_environment.modifier,now)?;
                } else if let Some(p)=others.iter().find(|p|p.runtime.network_identity==source) {
                    let mut modifier=p.skill_environment.modifier.clone();
                    self.monsters[i].initialize_doll(&p.runtime,&mut modifier,now)?;
                }
            }
            if self.monsters[i].doll.configuration.is_some() && self.monsters[i].hp<=0 {
                if let Some(a)=self.apcs.iter_mut().find(|a|Some(a.identity())==source) {
                    self.monsters[i].explode_doll(&mut a.player)?;
                }else if source.is_some() && player.runtime.network_identity==source {
                    self.monsters[i].explode_doll(player)?;
                }
            }
            let m=&mut self.monsters[i];
            if m.doll.contract.is_some_and(|(t,d)|now.wrapping_sub(t)>=d) {
                m.doll.contract=None;
                m.doll.aura=None;
            }
            let m=&self.monsters[i];
            let c=m.doll.configuration.as_ref();
            if c.is_none() && m.doll.contract.is_none(){continue;}
            if m.hp<=0 || m.acknowledged {continue}
            let owner=m.instance_candidate();
            let point=AuraActor{identity:m.identity(),position:m.position(),team:m.team(),excluded:false};
            let actors=m.vapor.scene.iter().filter(|c|matches!(c.kind,Kind::Character(_)|Kind::Apc|Kind::Monster(_)))
                .filter_map(|c|Some(AuraActor{identity:c.network?,position:c.position,team:c.team?.try_into().ok()?,
                    excluded:!c.alive || !crate::combat::relation::EnemyRelationContext::dungeon(owner.team?,c.team?,owner.confused,owner.key==c.key,
                        if matches!(c.kind,Kind::Character(_)|Kind::Apc){0x111}else{0x211})})).collect::<Vec<_>>();
            let defense=c.map_or(0,|c|c.defense);
            let normal=self.monsters.iter().filter(|m|c.map_or_else(||m.info.monster_type==0,|c|c.provokes(m))).map(|m|Key::Monster(m.identity())).collect::<Vec<_>>();
            let m=&mut self.monsters[i];
            let aura=m.doll.aura.as_mut().unwrap();let scanned=aura.scan_relation(now,point,&actors,250,true);
            for target in m.vapor.scene.iter() {
                if !target.network.is_some_and(|id|aura.members.contains(&id)) {continue}
                let scaling=if player.runtime.network_identity==target.network {player.runtime.attributes.pvp.as_ref()}
                    else if let Some(a)=self.apcs.iter().find(|a|Some(a.identity())==target.network) {a.player.runtime.attributes.pvp.as_ref()}
                    else {others.iter().find(|p|p.runtime.network_identity==target.network).and_then(|p|p.runtime.attributes.pvp.as_ref())};
                groups.push(SourceAuraGroup{source:owner.key,target:target.key,category:15,level:owner.level,
                    changes:vec![defense_change(defense,scaling.map_or(1.,|s|s[1]))],provocation:normal.contains(&target.key),scanned});
            }
        }
        // 5D8ABA..5D8AC7 在检查怪物域之前挂接 0Fh 类别，角色和 APC 同样保留该分类。
        for delta in self.doll_aura_groups.reconcile(groups) {
            let g=delta.group;let changes=if delta.enter {g.changes}else{Vec::new()};
            if let Some(m)=self.monsters.iter_mut().find(|m|Key::Monster(m.identity())==g.target) {
                m.act_attributes.get_or_insert_with(Default::default).set_classified_change(g.source,g.category,changes);
            } else {
                if player.runtime.network_identity.map(Key::Character)==Some(g.target) {player.runtime.appendages.set_classified_change(g.source,g.category,changes.clone());}
                else if let Some(a)=self.apcs.iter_mut().find(|a|Key::Character(a.identity())==g.target) {a.player.runtime.appendages.set_classified_change(g.source,g.category,changes.clone());}
                else if let Some(source)=self.monsters.iter().find(|m|Key::Monster(m.identity())==g.source) {
                    self.summons.native_targets.push((source.instance_candidate(),crate::passive_object::NativeTargetCommand{target:g.target,
                        action:crate::passive_object::NativeTargetAction::NativeChange{source:g.source,category:g.category,changes}}));
                }
            }
            if g.provocation {
                let graphic=self.monsters.iter().find(|m|Key::Monster(m.identity())==g.source).and_then(|m|m.data.doll.as_ref().map(|p|&p.provoked).or_else(||m.contract_graphic()))
                    .map(|g|(g.path.clone(),g.clip.clone()));
                if let Some(m)=self.monsters.iter_mut().find(|m|Key::Monster(m.identity())==g.target) {m.apply_provocation(g.source,graphic,delta.enter,now)?;}
            }
        }
        self.apply_native_actor_commands(player,map)?;
        Ok(())
    }
}

#[cfg(test)]
include!("provocation_doll_test.rs");
