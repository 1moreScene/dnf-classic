//! CNMage 的独立动作与原施放辅助对象；职业编号只在各自状态边界解释。
use super::{MageState,caster::Caster,powder::Powder};
use crate::{
    character::{StateRequestQueue,action_entry::{ActionEntryRequest,ActionMotion,CommonActionState},
        actions::CommonActionControl,motion_player::AttackSelection,movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,runtime::CharacterRuntime,
        skill_availability::{BasicCommand,SkillAvailabilityAccess,SkillAvailabilityState},skill_control::PlayerSkillControl,
        state::CharacterState,weapon::WeaponSubType},
    jobs::{basic,player::{EffectAnimation,PlayerEffects}},skill::SkillModifierChain,
};
use anyhow::{Context,Result,ensure};
use dnf_pvf::Archive;
use std::{collections::BTreeSet,ops::Range,sync::Arc};

/// 72CFC0 的站立、奔跑与跳跃入口；取消及逐帧窗口由其所属动作另外登记。
pub(super) fn availability(s:&SkillAvailabilityState,access:&mut impl SkillAvailabilityAccess)->Result<()> {
    // 72D4CB → 72D744：状态 27 开放跳跃、攻击和技能 66，实际消费时机由连刺阶段决定。
    if s.state.job::<MageState>() == Some(MageState::RandomPierceStrike) {
        access.set_basic_enabled(BasicCommand::Jump, true)?;
        access.set_basic_enabled(BasicCommand::Attack, true)?;
        access.set_optional_skill_enabled(66, true)?;
    }
    if matches!(s.state,CharacterState::Damage|CharacterState::Knockback) {access.set_optional_skill_enabled(3,true)?;}
    // 72CFC0 状态 6：普通法师学会 42 后开放 15，空中准备时间和蓄力分支仍由 Caster 读取。
    if s.state == CharacterState::Jump
        && access.skill_level(42)? > 0
    {
        access.set_optional_skill_enabled(15, true)?;
    }
    if matches!(s.state,CharacterState::Standing|CharacterState::Running) {
        for skill in [4,15,17,27,43,57,66,89,90,100] {access.set_optional_skill_enabled(skill,true)?;}
    }
    Ok(())
}

/// 744BCE 在已安装攻击的百分比上追加，再以最终百分比归一固定攻击力；速度到存储时才回写单精度。
pub(super) fn thrust_parameters(info:&mut crate::attack::AttackInfo,skill:&crate::skill::CNRDSkill,
    modifier:&mut SkillModifierChain)->Result<f32> {
    info.damage_bonus=info.damage_bonus.wrapping_add(skill.attack_percent(0,Some(modifier)).wrapping_sub(100));
    let fixed=skill.fixed_damage(2,Some(modifier));
    info.damage=fixed.wrapping_mul(100).checked_div(info.damage_bonus.wrapping_add(100)).context("invalid Thrust damage ratio")? as f32;
    Ok((1.+f64::from(skill.level_data(1,skill.level,Some(modifier)))*f64::from(0.001_f32)) as f32)
}

#[derive(Default)]
pub(in crate::jobs) struct Mage {
    pub caster:Caster,
    pub spells:super::spells::Spells,
    pub pierce:super::pierce::Pierce,
    pub warp:super::warp::Warp,
    powder:Powder,
    thrust:Option<(u32,Range<usize>)>,
    thrust_sound:bool,
}
impl Mage {
    /// 各技能只装入同一法师 CHR 的原槽位；装备层随后由共享 EQU/LAY 装载器补齐。
    pub fn load(&mut self,a:&Archive,r:&mut CharacterRuntime,effects:&mut PlayerEffects)->Result<()> {
        self.caster.load(a,r,effects)?;
        self.powder.load(a,r,effects)?;
        self.spells.load(a,r)?;
        self.pierce.load(a,r,effects)?;
        self.warp.load(a,r)?;
        for skill in super::caster::SPELLS {
            if r.skills.skills.get(&skill).is_some_and(|s|s.level>0) {
                let motion=match skill {15|27|57=>1,17=>2,_=>0};
                crate::character::casting::Casting::load_pair(a,r,motion)?;
            }
        }
        if r.skills.skills.get(&4).is_some_and(|s|s.level>0) && self.thrust.is_none() {
            for motion in [1,29] {r.resources.motions.load_extra(a,motion,r.resources.now_ms)?;}
            let attack=r.resources.load_attack(a,AttackSelection::Extra(0))?.context("missing Thrust attack")?;
            let start=effects.animations.len();
            for (path,layer) in [("character/mage/effect/animation/thrustunder.ani",-1),("character/mage/effect/animation/thrustover.ani",1)] {
                let clip=crate::animation::AnimationClip::from_animation(&dnf_pvf::ani::Animation::parse(&a.read(path)?)?)?;
                effects.animations.push(EffectAnimation {variation:None,ground:false,alpha:None,layer,path:path.into(),
                    animation:crate::animation::CNRDAnimation::new(Arc::new(clip),r.resources.now_ms)?,attached:false,offset:[0;2],scale:1.});
            }
            self.thrust=Some((attack,start..effects.animations.len()));
        }
        Ok(())
    }
    /// 73AAE0 原增益表先于独立近战和施法表；所有请求仍经过同一个技能使用和状态队列。
    pub fn process(&mut self,control:&CommonActionControl,input:&mut PlayerSkillControl<'_,PlayerSkillEnvironment>,
        queue:&mut StateRequestQueue,held:&BTreeSet<i32>,res:&crate::character::runtime_resources::CharacterResources,
        commands:crate::character::actions::CommonCommandMatches,elapsed:i32)->Result<bool> {
        if self.warp.process(control,input,queue)? {return Ok(true);}
        if self.pierce.process(control,input,queue,commands,elapsed,res)? {return Ok(true);}
        if basic::ground_skill_allowed(control) {
            if matches!(control.state,CharacterState::Standing|CharacterState::Running) {
                for skill in [89,90] {if basic::request_skill(input,queue,skill,CharacterState::Buff,&[skill])? {return Ok(true);}}
            }
            if basic::request_skill(input,queue,4,CharacterState::for_job(MageState::Thrust),&[4])? {return Ok(true);}
        }
        self.caster.process(control,input,queue,held,res)
    }
    /// 743170 状态二十二安装普通/粉末主体，刀光横偏移取每个武器层与主体固定第五帧的真实攻击框。
    pub fn enter(&mut self,r:&mut CharacterRuntime,entry:ActionEntryRequest,weapon:WeaponSubType,
        modifier:&mut SkillModifierChain,effects:&mut PlayerEffects,world:&mut crate::passive_object::ObjectWorld)->Result<bool> {
        if self.warp.enter(r,entry.clone(),modifier,world)? {return Ok(true);}
        if self.pierce.enter(r,entry.clone(),modifier,effects)? {return Ok(true);}
        if entry.state.job::<MageState>()!=Some(MageState::Thrust) {return Ok(false);}
        ensure!(entry.arguments==[4],"invalid Thrust arguments");
        let (attack,layers)=self.thrust.as_ref().context("Thrust not loaded")?;
        let motion=if super::powder::kind(r,weapon).is_some(){29}else{1};
        basic::begin_motion(r,motion,*attack)?;
        let skill=r.skills.skills.get(&4).context("Thrust skill missing")?;
        let speed=thrust_parameters(&mut r.resources.motions.attack,skill,modifier)?;
        CommonActionState::zero_axes(&mut r.movement,&mut r.physics)?;
        r.movement.set_rates([2;2],[1000;2],[speed;2],&mut r.physics,&mut r.resources)?;
        basic::directions(r,[MovementDirection::Stopped;2])?;
        basic::finish_motion(r,entry)?;
        let body=r.resources.motions.body_motion(ActionMotion::Extra,motion).context("Thrust body missing")?;
        let extent=r.resources.motions.weapon_attack_extent(body,5,true);
        for layer in &mut effects.animations[layers.clone()] {
            layer.animation.restart(r.resources.now_ms)?;
            layer.animation.advance(r.resources.now_ms)?;
            layer.attached=true;layer.offset=[extent-5,-41];
        }
        r.resources.play("R_WZ_PRICK");self.thrust_sound=false;
        Ok(true)
    }
    /// 原所有攻击动作都在基础入口结束后调用同一个粉末修改器。
    pub fn after_entry(&mut self,r:&mut CharacterRuntime,weapon:WeaponSubType,modifier:&mut SkillModifierChain,effects:&mut PlayerEffects)->Result<()> {
        self.pierce.clear_if_left(r,effects)?;
        if r.action.state.job::<MageState>()!=Some(MageState::Thrust) && let Some((_,range))=&self.thrust {
            for effect in &mut effects.animations[range.clone()] {effect.attached=false;}
        }
        if r.action.state==CharacterState::Buff {
            if let Some(skill)=r.common_skills.preparing_skill().filter(|s|matches!(s,89|90)) {self.powder.begin(r,skill);}
        }
        self.powder.enter_attack(r,weapon,modifier,effects)
    }
    /// 独立动作的完成、原第四帧声音和充能层全部读取正式主体时钟。
    pub fn advance(&mut self,r:&mut CharacterRuntime,weapon:WeaponSubType,effects:&mut PlayerEffects,world:&mut crate::passive_object::ObjectWorld)->Result<()> {
        self.caster.advance(r,effects)?;
        self.powder.advance(r,r.common_skills.preparing_skill(),world)?;
        self.pierce.advance(r,effects,world)?;
        self.warp.advance(r);
        if r.action.state.job::<MageState>()==Some(MageState::Thrust) {
            if let Some(m)=r.resources.motions.motion_snapshot() {
                if m.frame>3 && !self.thrust_sound {
                    let sound=if super::powder::kind(r,weapon).is_some(){r.resources.weapon_sound(0)}else{"PRICK".into()};
                    r.resources.play(&sound);self.thrust_sound=true;
                }
                if m.finished && r.controlling {r.queue.request(CharacterState::Standing,vec![],0,true,false);}
            }
        }
        Ok(())
    }
}
