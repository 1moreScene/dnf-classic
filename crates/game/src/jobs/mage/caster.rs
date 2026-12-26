//! 7407DD、74E29E、73ABBA。法师保留公共施法向量，额外蓄力复用原发动键及状态时钟。
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryEnvironment, ActionEntryRequest},
        actions::CommonActionControl,
        casting::Casting,
        charge::{ChargeInput, ChargeTime, SkillHold},
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{CastingSkillValues, PlayerSkillControl, PlayerSkillInput, PlayerSkillValues},
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState, PauseKind},
    },
    jobs::player::{EffectAnimation, PlayerEffects},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::{collections::{BTreeMap, BTreeSet}, ops::Range};

pub(super) const SPELLS:[i32;7]=[11,15,17,27,43,57,100];

/// 73ABBA 所用的额外蓄力列。空中发动的 15 号技能不进入蓄力段。
fn charge_column(skill: i32, air: bool) -> Option<i32> {
    match skill {
        11 => Some(3),
        15 if !air => Some(1),
        17 | 27 => Some(2),
        _ => None,
    }
}

/// FE8428 的顺序中本次 APC 使用的施法种类，其余编号不借用这七项的参数。
pub(super) fn spell_arguments(skill:i32,prepare:i32,release:i32,charge:i32,air:bool)->Result<Vec<i32>> {
    let motion=match skill {11|43|100=>0,15|27|57=>1,17=>2,_=>anyhow::bail!("unsupported mage casting skill")};
    ensure!(prepare>=0 && release>=0 && charge>=0,"invalid mage casting time");
    let mut args=Casting::arguments(skill,prepare,release,motion).to_vec();
    if charge>0 || air {
        args.extend([1000,1000,-1,charge]);
        if air {args.push(1);}
    }
    Ok(args)
}

/// 73ABBA 的阶段门与请求值分开，两个席位运行相同的附层状态，只有控制端请求出手。
pub(super) fn charge_frame(phase:u8,prepare:i32,limit:i32,elapsed:i32,controls:bool,held:bool,paused:bool)->(u8,Option<i32>,Option<u8>,Option<[u8;4]>) {
    let release=(controls && elapsed>=prepare && !held).then_some(elapsed.wrapping_sub(prepare));
    let (next,visual)=if phase==0 && elapsed>=prepare && !paused {(1,Some(0))}
        else if phase==1 && elapsed>=prepare.wrapping_add(limit) && !paused {(2,Some(1))}
        else {(phase,None)};
    let color=if phase==2 {ChargeTime::full_color(elapsed.wrapping_sub(prepare).wrapping_sub(limit)).ok().flatten()
        .map(|mut color|{color[0]=0;color})}else{None};
    (next,release,visual,color)
}

pub(super) struct Charge {
    pub skill:i32,
    prepare:i32,
    pub limit:i32,
    phase:u8,
    group:i32,
}

#[derive(Default)]
pub(in crate::jobs) struct Caster {
    keys:ChargeInput,
    groups:BTreeMap<i32,Range<usize>>,
    pub(super) charge:Option<Charge>,
    pub air:bool,
    ready_voice:Option<i32>,
    delayed_voice:Option<(i32,&'static str)>,
}

impl Caster {
    /// 施法开始后只读取本次扣除准备时间和增益修正后的上限，不重算临时增益。
    pub(crate) fn skill_hold(&self, r: &CharacterRuntime, id: i32, modifier: &mut SkillModifierChain) -> Option<SkillHold> {
        if let Some(c) = self.charge.as_ref().filter(|c| c.skill == id) {
            let age = ChargeTime::elapsed(&r.resources) - c.prepare;
            return Some(SkillHold::active(age, c.limit));
        }
        let column = charge_column(id, r.action.state == CharacterState::Jump)?;
        let limit = r.skills.skills.get(&id)?.static_data(column, Some(modifier));
        (limit > 0).then_some(SkillHold::default())
    }

    /// 4DFB40 使用同版 EXE 的组号表，两个普通层和两个满蓄层各有独立实例。
    pub fn load(&mut self,a:&Archive,r:&CharacterRuntime,effects:&mut PlayerEffects)->Result<()> {
        for &skill in &SPELLS {
            let Some(s)=r.skills.skills.get(&skill).filter(|s|s.level>0) else {continue};
            let Some(column)=charge_column(skill,false) else {continue};
            if s.static_data(column,None)<=0 {continue;}
            let group=Self::group(skill);
            if self.groups.contains_key(&group) {continue;}
            let start=effects.animations.len();
            for phase in ["magiconcharge","magicfullcharge"] {
                for layer in 1..=2 {
                    let path=format!("character/mage/effect/animation/{phase}{group}{layer}.ani");
                    let clip=crate::animation::AnimationClip::from_animation(&dnf_pvf::ani::Animation::parse(&a.read(&path)?)?)?;
                    effects.animations.push(EffectAnimation {variation:None,ground:false,alpha:None,layer:1,
                        path,animation:crate::animation::CNRDAnimation::new(std::sync::Arc::new(clip),r.resources.now_ms)?,attached:false,offset:[0;2],scale:1.});
                }
            }
            self.groups.insert(group,start..effects.animations.len());
        }
        Ok(())
    }
    /// DDBDB8 原表：七个已声明施法中，星弹、光电鳗和强化星弹为组三，其余为组零。
    fn group(skill:i32)->i32 {if matches!(skill,11|17|100){3}else{0}}

    /// 原 56B360 将快捷栏或指令的最后发动键写入 +2EA0，成功使用后才组装状态。
    pub fn process(&mut self,control:&CommonActionControl,input:&mut PlayerSkillControl<'_,PlayerSkillEnvironment>,
        queue:&mut StateRequestQueue,held:&BTreeSet<i32>,r:&crate::character::runtime_resources::CharacterResources)->Result<bool> {
        if control.state==CharacterState::Casting {
            if let Some(charge)=&self.charge {
                let elapsed=r.now_ms.wrapping_sub(r.state_started_ms);
                let (_,release,_,_)=charge_frame(charge.phase,charge.prepare,charge.limit,elapsed,
                    control.controlling,self.keys.held(input,held,r),control.pause_kind==PauseKind::Full);
                if let Some(elapsed)=release {queue.request(CharacterState::Casting,vec![1,elapsed],1,true,false);}
            }
            return Ok(false);
        }
        if !control.controlling || control.pause_kind==PauseKind::Full || !matches!(control.state,
            CharacterState::Standing|CharacterState::Running|CharacterState::NormalAttack|CharacterState::Jump) {return Ok(false);}
        for skill in SPELLS {
            if !self.keys.matched(input,skill)? {continue;}
            if !input.use_skill(skill,SkillUseOptions {show_alerts:true,consume_mp:true,consume_items:true})? {continue;}
            let mut prepare=input.casting_time(skill)?;
            let release=input.static_skill_data(skill,if skill==100 {6}else{0})?;
            let air=control.state==CharacterState::Jump;
            let charge=charge_column(skill,air).map(|column| input.static_skill_data(skill,column))
                .transpose()?.unwrap_or(0);
            if skill==15 && air {prepare=prepare.wrapping_mul(input.static_skill_data(42,2)?)/100;}
            queue.request(CharacterState::Casting,spell_arguments(skill,prepare,release,charge,air)?,1,true,false);
            return Ok(true);
        }
        Ok(false)
    }

    /// 74E29E 先运行公共 Cast，再把额外蓄力时长装入法师私有字段，不提前缩放准备时间。
    pub fn enter(&mut self,r:&mut CharacterRuntime,request:ActionEntryRequest,modifier:&mut SkillModifierChain,
        effects:&mut PlayerEffects)->Result<(Casting,i32)> {
        let preparing=request.arguments.first()==Some(&0);
        if preparing {self.air=request.arguments.get(12)==Some(&1);}
        let extra=preparing.then(||request.arguments.get(11).copied().unwrap_or(0));
        let elapsed=if !preparing {request.arguments.get(1).copied().unwrap_or(0)}else{0};
        let cast=Casting::enter_mage(r,request)?;
        if let Some((ready,release,delay))=voice(cast.skill) {
            if preparing {
                r.resources.stop_sound_group(18);
                r.resources.outputs.push(crate::character::runtime_resources::ActionOutput::StatusLoop(ready.into(),18));
                self.ready_voice=Some(r.resources.now_ms);self.delayed_voice=None;
            } else if let Some(start)=self.ready_voice.take() {
                let at=start.wrapping_add(delay);
                if r.resources.now_ms.wrapping_sub(at)>=0 {r.resources.stop_sound_group(18);r.resources.play(release);}
                else {self.delayed_voice=Some((at,release));}
            }
        }
        if preparing && self.air {
            r.physics.set_velocity(2,0.)?;
            r.action.set_gravity(crate::character::state::GravityMode::Explicit,0,&mut r.physics,&mut r.resources)?;
        }
        ensure!(SPELLS.contains(&cast.skill),"invalid mage cast identity");
        let fraction=if preparing {0}else {self.charge.as_ref().filter(|c|c.skill==cast.skill && c.limit>0)
            .map_or(0,|c|elapsed.wrapping_mul(1000).checked_div(c.limit).unwrap_or(0).min(1000))};
        if let Some(mut limit)=extra {
            self.clear(r,effects);
            if limit>0 {
                let prepare=cast.preparation_ms();
                for skill in [2,19] {
                    if !r.common_skills.active(skill) {continue;}
                    if let Some(s)=r.skills.skills.get(&skill).filter(|s|s.level>0) {
                        let value=s.level_data(if skill==2 {3}else{1},s.level,Some(modifier));
                        limit=limit.wrapping_mul(1000-value)/1000;
                        if limit<2 {limit=1;}
                    }
                }
                r.casting.as_mut().context("missing mage casting")?.hold_preparation();
                self.charge=Some(Charge {skill:cast.skill,prepare,limit,phase:0,group:Self::group(cast.skill)});
            }
        } else {
            self.detach(effects);
            r.resources.stop_sound_group(17);
            effects.motion_color=None;
            self.charge=None;
        }
        Ok((cast,fraction))
    }
    /// 73ACA0 每帧按原相对计时换充能层，满蓄后继续等待发动键松开。
    pub fn advance(&mut self,r:&mut CharacterRuntime,effects:&mut PlayerEffects)->Result<()> {
        if self.delayed_voice.is_some_and(|(at,_)|r.resources.now_ms.wrapping_sub(at)>=0) {
            let (_,sound)=self.delayed_voice.take().unwrap();r.resources.stop_sound_group(18);r.resources.play(sound);
        }
        if self.air && r.controlling && r.action.state==CharacterState::Casting
            && r.casting.is_some_and(|c|c.phase==CastingPhase::Casting)
            && r.queue.pending.as_ref().is_some_and(|p|p.state==CharacterState::Standing && p.priority==0) {
            r.queue.request(CharacterState::Jump,vec![2,0,0],0,true,false);
        }
        let Some(c)=&mut self.charge else {return Ok(())};
        if r.action.state!=CharacterState::Casting || r.casting.is_none_or(|v|v.phase!=CastingPhase::Preparing) {return Ok(());}
        let (phase,_,visual,color)=charge_frame(c.phase,c.prepare,c.limit,
            r.resources.now_ms.wrapping_sub(r.resources.state_started_ms),false,true,r.movement.pause_kind==PauseKind::Full);
        c.phase=phase;
        let group=c.group;
        if let Some(phase)=visual {
            self.detach(effects);
            r.resources.stop_sound_group(17);
            let range=self.groups.get(&group).context("missing mage charge effects")?;
            let start=range.start+usize::from(phase)*2;
            for effect in &mut effects.animations[start..start+2] {
                effect.animation.restart(r.resources.now_ms)?;
                effect.animation.advance(r.resources.now_ms)?;
                effect.attached=true;effect.offset=[0,-r.height];effect.scale=1.;
            }
            if phase==0 {r.resources.outputs.push(crate::character::runtime_resources::ActionOutput::StatusLoop("ENERGY_CHARGE".into(),17));}
            else {r.resources.play("ENERGY_CHARGE_END");}
        }
        if let Some(color)=color {effects.motion_color=Some(color);}
        Ok(())
    }
    /// +108 撤掉该组四个实例，普通技能附层和独立对象保持自己的生命周期。
    fn detach(&self,effects:&mut PlayerEffects) {for range in self.groups.values(){for effect in &mut effects.animations[range.clone()]{effect.attached=false;}}}
    /// 74D290 离开 Casting 就清除 +3920、两种充能层和公共声音组。
    pub fn clear(&mut self,r:&mut CharacterRuntime,effects:&mut PlayerEffects) {
        if self.charge.take().is_some() {self.detach(effects);r.resources.stop_sound_group(17);effects.motion_color=None;}
    }
}

/// 72BF40、733460 的原十八组准备语音与最小间隔；72D920 在所有状态中继续交付延迟的出手语音。
fn voice(skill:i32)->Option<(&'static str,&'static str,i32)> {
    match skill {
        11=>Some(("R_WZ_MAGIC_MISSILE_READY","R_WZ_MAGIC_MISSILE",500)),
        15=>Some(("R_WZ_LANTERN_FIRE_READY","R_WZ_LANTERN_FIRE",500)),
        17=>Some(("R_WZ_FLUORE_READY","R_WZ_FLUORE",400)),
        27=>Some(("R_WZ_SHOOTING_STAR_READY","R_WZ_SHOOTING_STAR",700)),
        _=>None,
    }
}
