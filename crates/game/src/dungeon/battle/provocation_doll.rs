//! 7B3CB0、7D4A30、7D5170 的 CNProvocationDoll 与 5D8A30 的原生范围附加。
use super::*;
use crate::{action::{Key,Kind},character::equipment_effects::{AuraActor,CNRDAuraModule,SourceAuraGroup},
    skill::SkillModifierChain};
use dnf_pvf::equipment::{ChangeStatus,ItemAura};

struct Graphic {path:String,clip:Arc<AnimationClip>}
impl Graphic {
    /// 原 ADE260 直接加载给定 ANI，各实例仍拥有独立播放时钟。
    fn load(pvf:&Archive,path:&str)->Result<Self> {
        let clip=crate::passive_object::ResourceCheck::default().animation(pvf,path)?.context("missing doll aura animation")?;
        Ok(Self{path:path.into(),clip})
    }
    /// 4A1690 的图形节点交给公共附层绘制器，不按贴图名复制图形。
    fn start(&self,now:i32,scale:f32,offset:[i32;2],ground:bool)->Result<(crate::passive_object::AttachedAnimation,[i32;2])> {
        Ok((crate::passive_object::AttachedAnimation{path:self.path.clone(),clock:CNRDAnimation::new(self.clip.clone(),now)?,
            scale,offset:[0;2],ground,layer:2},offset))
    }
}
pub(super) struct Parameters {shadow:Motion,graphics:Vec<Graphic>,provoked:Graphic}
impl Parameters {
    /// 原工厂仅 60010 绑定 CNProvocationDoll；资源是类的原构造参数，不从图片名称推断行为。
    pub(super) fn load(pvf:&Archive,index:u16,motion:impl Fn(&str,usize)->Result<Option<Motion>>)->Result<Option<Arc<Self>>> {
        if index!=60010 {return Ok(None)}
        let base="character/mage/effect/animation/";
        let graphics=["provocationdollsymbol1","provocationdollsymbol2","provocationdollareastart","provocationdollarealoop",
            "provocationdollsymbol1loop","provocationdollsymbol2loop"].into_iter()
            .map(|name|Graphic::load(pvf,&format!("{base}{name}.ani"))).collect::<Result<Vec<_>>>()?;
        Ok(Some(Arc::new(Self{shadow:motion("[etc motion]",0)?.context("missing doll overlay")?,graphics,
            provoked:Graphic::load(pvf,"character/fighter/effect/animation/provocationed.ani")?})))
    }
}
struct Configuration {lifetime:i32,radius:i32,defense:i32}
struct Provoked {source:Key,layers:AttachedLayers}

/// 5D8A61 先存单精度再除以44ABC0目标倍率，整数截断后传入CNChangeStatus的浮点参数。
pub(super) fn defense_change(defense:i32,scale:f32)->ChangeStatus {
    ChangeStatus{kind:32,percent:false,value:crate::numeric::truncate_i32(f64::from(-(defense as f32))/f64::from(scale)) as f32}
}
#[derive(Default)]
pub(super) struct Instance {pub(super) grade:u32,configuration:Option<Configuration>,aura:Option<CNRDAuraModule>,
    layers:AttachedLayers,overlay:AttachedLayers,symbol_loop:bool,area_loop:bool,provoked:Option<Provoked>,removed:bool}

impl Monster {
    /// 回归读取实际初始化后的三个原字段，不由测试再次执行技能列换算。
    #[cfg(test)]
    pub(super) fn doll_parameters(&self)->Option<[i32;3]> {
        self.doll.configuration.as_ref().map(|c|[c.lifetime,c.radius,c.defense])
    }

    /// 7D4A30 从实际角色来源的 43 号技能读取持续、直径和固定魔防削减，参数不来自构造等级。
    pub(super) fn initialize_doll(&mut self,r:&crate::character::runtime::CharacterRuntime,modifier:&mut SkillModifierChain,now:i32)->Result<()> {
        let Some(p)=self.data.doll.clone() else{return Ok(())};
        if self.doll.configuration.is_some() {return Ok(())}
        ensure!(self.doll.grade==3,"improved ProvocationDoll not loaded");
        let s=r.skills.skills.get(&43).filter(|s|s.level>0).context("doll source has no skill")?;
        let configuration=Configuration{lifetime:s.level_data(0,s.level,Some(modifier)),radius:s.level_data(1,s.level,Some(modifier))/2,
            defense:s.level_data(2,s.level,Some(modifier))};
        let scale=configuration.radius as f32*0.0062500000931322575_f32;
        self.doll.layers=[0,1,2].into_iter().map(|i|p.graphics[i].start(now,scale,[0;2],true)).collect::<Result<_>>()?;
        Self::attach_layer(&mut self.doll.overlay,&p.shadow,1,[0;2],now)?;
        self.doll.aura=Some(CNRDAuraModule::new(ItemAura{radius:configuration.radius,
            change:ChangeStatus{kind:32,percent:false,value:-(configuration.defense as f32)}},None,None));
        self.doll.configuration=Some(configuration);
        self.native.sounds.push("SHU_APPEAR");
        Ok(())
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

    /// 5D8650 的两个符号与区域分别换成循环动画，各层只推进自己的时钟。
    pub(super) fn advance_doll_layers(&mut self,now:i32)->Result<()> {
        if let Some(p)=&self.data.doll && self.doll.configuration.is_some() && !self.acknowledged {
            let scale=self.doll.configuration.as_ref().unwrap().radius as f32*0.0062500000931322575_f32;
            if !self.doll.symbol_loop && self.doll.layers[0].0.clock.finished {
                self.doll.layers[0]=p.graphics[4].start(now,scale,[0;2],true)?;
                self.doll.layers[1]=p.graphics[5].start(now,scale,[0;2],true)?;
                self.doll.symbol_loop=true;
                // 5D87D9 同时重置本体 +100 的动画缓存。
                self.animation=CNRDAnimation::new(self.animation.clip.clone(),now)?;
            }
            if !self.doll.area_loop && self.doll.layers[2].0.clock.finished {
                self.doll.layers[2]=p.graphics[3].start(self.created,scale,[0;2],true)?;
                self.doll.area_loop=true;
            }
            Motion::advance_layers(&mut self.doll.layers,now)?;
            Motion::advance_layers(&mut self.doll.overlay,now)?;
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
            self.doll.provoked=Some(Provoked{source,layers});
        } else if self.doll.provoked.as_ref().is_some_and(|p|p.source==source) {
            self.sight=Some(1);self.doll.provoked=None;
        }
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

    /// 范围附加、待机覆盖层和被挑衅标记共用现有 AttachedAnimation 绘制路径。
    pub(super) fn doll_layers(&self)->impl Iterator<Item=&(crate::passive_object::AttachedAnimation,[i32;2])> {
        self.doll.layers.iter().chain(&self.doll.overlay).chain(self.doll.provoked.iter().flat_map(|p|&p.layers))
    }
}

impl Battle {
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
            let m=&self.monsters[i];
            let Some(c)=&m.doll.configuration else{continue};
            if m.hp<=0 || m.acknowledged {continue}
            let owner=m.instance_candidate();
            let point=AuraActor{identity:m.identity(),position:m.position(),team:m.team(),excluded:false};
            let actors=m.vapor.scene.iter().filter(|c|matches!(c.kind,Kind::Character(_)|Kind::Apc|Kind::Monster(_)))
                .filter_map(|c|Some(AuraActor{identity:c.network?,position:c.position,team:c.team?.try_into().ok()?,
                    excluded:!c.alive || !crate::combat::relation::EnemyRelationContext::dungeon(owner.team?,c.team?,owner.confused,owner.key==c.key,
                        if matches!(c.kind,Kind::Character(_)|Kind::Apc){0x111}else{0x211})})).collect::<Vec<_>>();
            let defense=c.defense;
            let normal=self.monsters.iter().filter(|m|m.info.monster_type==0).map(|m|Key::Monster(m.identity())).collect::<Vec<_>>();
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
        for delta in self.doll_aura_groups.reconcile(groups) {
            let g=delta.group;let changes=if delta.enter {g.changes}else{Vec::new()};
            if let Some(m)=self.monsters.iter_mut().find(|m|Key::Monster(m.identity())==g.target) {
                m.act_attributes.get_or_insert_with(Default::default).set_native_change(g.source,changes);
            } else {
                if player.runtime.network_identity.map(Key::Character)==Some(g.target) {player.runtime.appendages.set_native_change(g.source,changes.clone());}
                else if let Some(a)=self.apcs.iter_mut().find(|a|Key::Character(a.identity())==g.target) {a.player.runtime.appendages.set_native_change(g.source,changes.clone());}
                else if let Some(source)=self.monsters.iter().find(|m|Key::Monster(m.identity())==g.source) {
                    self.summons.native_targets.push((source.instance_candidate(),crate::passive_object::NativeTargetCommand{target:g.target,
                        action:crate::passive_object::NativeTargetAction::NativeChange{source:g.source,changes}}));
                }
            }
            if g.provocation {
                let graphic=self.monsters.iter().find(|m|Key::Monster(m.identity())==g.source).and_then(|m|m.data.doll.as_ref())
                    .map(|p|(p.provoked.path.clone(),p.provoked.clip.clone()));
                if let Some(m)=self.monsters.iter_mut().find(|m|Key::Monster(m.identity())==g.target) {m.apply_provocation(g.source,graphic,delta.enter,now)?;}
            }
        }
        self.apply_native_actor_commands(player,map)?;
        Ok(())
    }
}
