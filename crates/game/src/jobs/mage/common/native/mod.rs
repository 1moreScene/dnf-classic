//! CNMage 的独立动作与原施放辅助对象；职业编号只在各自状态边界解释。
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    CreateAnimation, GetCurrentFrameIndex, GetCustomAni, ProcAnimation, Rewind,
};
use crate::global::attack::GetCurrentAttackBonusRate;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{MageState,caster::Caster,powder::Powder};
use crate::{
    character::{StateRequestQueue,action_entry::{ActionEntryRequest,CommonActionState},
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
    // 72D025 移动施法保留地面方向和冲刺，禁用其它技能及攻击动作。
    if matches!(s.state,CharacterState::Standing|CharacterState::Running) && s.casting_skill>0 {
        access.disable_collection()?;
        for command in [BasicCommand::Attack,BasicCommand::Jump,BasicCommand::Buff,BasicCommand::Skill] {
            access.set_basic_enabled(command,false)?;
        }
        return Ok(());
    }
    if s.state==CharacterState::Casting && matches!(s.casting_skill,55|59) {
        access.set_basic_enabled(BasicCommand::Jump,true)?;
        access.set_basic_enabled(BasicCommand::Attack,true)?;
        access.set_optional_skill_enabled(s.casting_skill,true)?;
    }
    // 72D4CB → 72D744：状态 27 开放跳跃、攻击和技能 66，实际消费时机由连刺阶段决定。
    if s.state.job::<MageState>() == Some(MageState::RandomPierceStrike) {
        access.set_basic_enabled(BasicCommand::Jump, true)?;
        access.set_basic_enabled(BasicCommand::Attack, true)?;
        access.set_optional_skill_enabled(66, true)?;
    }
    // 72D699…72D744 操纵中的连续攻击仅开放当前技能。
    if let Some(state)=s.state.job::<MageState>() {
        let id=match state {
            MageState::MegaDrill=>104,MageState::FluoreCollider=>105,
            MageState::HeatingFurnace=>106,MageState::FusionCraft=>109,_=>0
        };
        if id!=0 {
            access.set_basic_enabled(BasicCommand::Attack,true)?;
            if id==106 {access.set_basic_enabled(BasicCommand::Jump,true)?;access.set_basic_enabled(BasicCommand::Skill,true)?;}
            access.set_optional_skill_enabled(id,true)?;
        }
    }
    super::witch::broom::availability(s,access)?;
    if matches!(s.state,CharacterState::Damage|CharacterState::Knockback) {access.set_optional_skill_enabled(3,true)?;}
    // 72CFC0 状态 6：普通法师学会 42 后开放 15，空中准备时间和蓄力分支仍由 Caster 读取。
    if s.state == CharacterState::Jump
        && access.skill_level(42)? > 0
    {
        access.set_optional_skill_enabled(15, true)?;
    }
    if matches!(s.state,CharacterState::Standing|CharacterState::Running) {
        for skill in super::summoner::SKILLS {access.set_optional_skill_enabled(skill,true)?;}
        access.set_optional_skill_enabled(97,true)?;
        for skill in [103,104,105,106,109] {access.set_optional_skill_enabled(skill,true)?;}
        access.set_optional_skill_enabled(99,true)?;
        access.set_optional_skill_enabled(101,true)?;
        for skill in [10,40,65,68,69,83] {access.set_optional_skill_enabled(skill,true)?;}
        for skill in [2,4,14,15,16,17,18,20,26,27,28,29,30,31,37,41,43,49,50,55,56,57,58,59,66,74,81,89,90,100] {access.set_optional_skill_enabled(skill,true)?;}
    }
    Ok(())
}

/// 744BCE 在已安装攻击的百分比上追加，再以最终百分比归一固定攻击力；速度到存储时才回写单精度。
pub(super) fn thrust_parameters(
    info: &mut crate::attack::AttackInfo,
    skill: &crate::skill::CNRDSkill,
    modifier: &mut SkillModifierChain,
) -> Result<f32> {
    info.damage_bonus = GetCurrentAttackBonusRate(info)
        .wrapping_add(GetAttackBonusRate(skill, 0, Some(modifier)).wrapping_sub(100));
    let fixed = GetPower(skill, 2, Some(modifier));
    info.damage = fixed
        .wrapping_mul(100)
        .checked_div(GetCurrentAttackBonusRate(info).wrapping_add(100))
        .context("invalid Thrust damage ratio")? as f32;
    Ok(
        (1. + f64::from(GetLevelData(skill, 1, skill.level, Some(modifier))) * f64::from(0.001_f32))
            as f32,
    )
}

pub(in crate::jobs) struct Mage {
    pub(in crate::jobs) missile: super::missile::MagicMissile,
    pub battle:super::battle_mage::BattleMage,
    pub teana:super::battle_mage::teana::Teana,
    pub chaser:super::battle_mage::chaser::Chasers,
    pub caster:Caster,
    pub support:super::summoner_support::Support,
    pub summoning:super::summoner::Summoning,
    pub devices:super::witch::devices::Devices,
    pub dark:super::dark::Dark,
    pub storm:super::storm::Storm,
    pub awakening:super::awakening::Awakening,
    pub buffs:super::buffs::Buffs,
    pub spells:super::spells::Spells,
    pub pierce:super::pierce::Pierce,
    pub broom:super::witch::broom::Broom,
    pub warp:super::warp::Warp,
    pub melee:super::melee::Melee,
    powder:Powder,
    thrust:Option<(u32,Range<usize>)>,
    thrust_sound:bool,
    pub(super) dash_hit: bool,
}
impl Mage {
    /// 各技能只装入同一法师 CHR 的原槽位；装备层随后由共享 EQU/LAY 装载器补齐。
    pub fn load(&mut self,a:&Archive,r:&mut CharacterRuntime,effects:&mut PlayerEffects)->Result<()> {
        self.caster.load(a,r,effects)?;
        self.support.load(a,r,effects)?;
        super::summoner::load(a,r)?;
        self.summoning.load(a,r,effects)?;
        self.buffs.load(a,r,effects)?;
        self.powder.load(a,r,effects)?;
        self.spells.load(a,r)?;
        self.spells.potions.load(a,r,effects)?;
        self.dark.load(a,r,effects)?;
        self.storm.load(a,r,effects)?;
        self.awakening.load(a,r,effects)?;
        self.devices.load(a,r,effects)?;
        self.pierce.load(a,r,effects)?;
        self.broom.load(a,r,effects)?;
        self.battle.load(a,r,effects)?;
        self.teana.load(a,r,effects)?;
        self.chaser.load(a,r,effects)?;
        self.warp.load(a,r)?;
        self.melee.load(a,r,effects,&mut self.caster)?;
        for skill in super::caster::SPELLS {
            if GetSkillLevel(&r.skills, skill) > 0 {
                let motion=super::caster::spell_motion(skill)?;
                crate::character::casting::Casting::load_pair(a,r,motion)?;
            }
        }
        if GetSkillLevel(&r.skills, 4) > 0 && self.thrust.is_none() {
            for motion in [1,29] {r.resources.motions.load_extra(a,motion,r.resources.now_ms)?;}
            let attack=r.resources.load_attack(a,AttackSelection::Extra(0))?.context("missing Thrust attack")?;
            let start=effects.animations.len();
            for (path,layer) in [("character/mage/effect/animation/thrustunder.ani",-1),("character/mage/effect/animation/thrustover.ani",1)] {
                let clip=crate::animation::AnimationClip::from_animation(&dnf_pvf::ani::Animation::parse(&a.read(path)?)?)?;
                effects.animations.push(EffectAnimation {variation:None,ground:false,alpha:None,layer,path:path.into(),
                    animation:CreateAnimation(Arc::new(clip),r.resources.now_ms)?,attached:false,offset:[0;2],scale:1.});
            }
            self.thrust=Some((attack,start..effects.animations.len()));
        }
        Ok(())
    }
    /// 73AAE0 原增益表先于独立近战和施法表；所有请求仍经过同一个技能使用和状态队列。
    pub fn process(&mut self,control:&CommonActionControl,input:&mut PlayerSkillControl<'_,PlayerSkillEnvironment>,
        queue:&mut StateRequestQueue,held:&BTreeSet<i32>,res:&crate::character::runtime_resources::CharacterResources,
        commands:crate::character::actions::CommonCommandMatches,elapsed:i32,shield:bool,follow:bool)->Result<bool> {
        if self.caster.charge.is_some() {
            self.caster.process(control,input,queue,held,res)?;
            return Ok(true);
        }
        if self.awakening.process(control,res,queue,held) {return Ok(true);}
        if self.devices.process(control,input,queue,commands,res)? {return Ok(true);}
        if self.storm.process(control,input,queue,commands,res)? {return Ok(true);}
        if self.warp.process(control,input,queue)? {return Ok(true);}
        if self.teana.process(control,input,queue,commands,res,&self.chaser)? {return Ok(true);}
        if self.battle.process(control,input,queue,held,res)? {return Ok(true);}
        if self.pierce.process(control,input,queue,commands,elapsed,res)? {return Ok(true);}
        if self.broom.process(control,input,queue,commands,elapsed)? {return Ok(true);}
        if basic::ground_skill_allowed(control) {
            if matches!(control.state,CharacterState::Standing|CharacterState::Running) {
                if self.chaser.process(input,queue)? {return Ok(true);}
                if super::buffs::request(input,queue,shield,follow)? {return Ok(true);}
            }
            if basic::request_skill(input,queue,4,CharacterState::for_job(MageState::Thrust),&[4])? {return Ok(true);}
        }
        if self.melee.process(control,input,queue,held,res)? {return Ok(true);}
        self.caster.process(control,input,queue,held,res)
    }
    /// 743170 状态二十二安装普通/粉末主体，刀光横偏移取每个武器层与主体固定第五帧的真实攻击框。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onSetState_Mage(&mut self,r:&mut CharacterRuntime,entry:&ActionEntryRequest,weapon:WeaponSubType,
        modifier:&mut SkillModifierChain,effects:&mut PlayerEffects,world:&mut crate::passive_object::ObjectWorld,
        resolved: Option<crate::character::casting::Casting>)->Result<bool> {
        if entry.state == CharacterState::Casting {
            let cast = resolved.context("missing validated mage cast")?;
            self.onSetState_Casting(r, entry.clone(), cast, &entry.arguments, modifier, effects, world)?;
            return Ok(true);
        }
        if entry.state == CharacterState::DashAttack {
            self.dash_hit = super::finish_attack_enabled(r);
        }
        if self.warp.enter(r,entry.clone(),modifier,world)? {return Ok(true);}
        if self.broom.enter(r,entry.clone(),weapon,modifier,effects,world)? {return Ok(true);}
        if entry.state.job::<MageState>()==Some(MageState::CasillasSword) {
            super::summoner::enter_command(r,entry.clone(),world)?;
            return Ok(true);
        }
        if self.devices.enter(r,entry.clone(),modifier,effects,world)? {return Ok(true);}
        if self.pierce.enter(r,entry.clone(),modifier,effects)? {return Ok(true);}
        if self.chaser.enter(r,entry.clone(),modifier,effects,world)? {return Ok(true);}
        if self.teana.enter(r,entry.clone(),modifier,effects,&mut self.chaser)? {return Ok(true);}
        if self.battle.enter(r,entry.clone(),modifier,effects,world)? {return Ok(true);}
        if self.melee.enter(r,entry.clone(),modifier,effects,&self.caster)? {return Ok(true);}
        if entry.state.job::<MageState>() == Some(MageState::Tumble) {
            super::tumble::tumble(r, entry.clone())?;
            return Ok(true);
        }
        if entry.state.job::<MageState>()!=Some(MageState::Thrust) {return Ok(false);}
        ensure!(entry.arguments==[4],"invalid Thrust arguments");
        let (attack,layers)=self.thrust.as_ref().context("Thrust not loaded")?;
        let motion=if super::powder::kind(r,weapon).is_some(){29}else{1};
        basic::begin_motion(r,motion,*attack)?;
        let skill=GetSkill(&r.skills, 4).context("Thrust skill missing")?;
        let speed=thrust_parameters(&mut r.resources.motions.attack,skill,modifier)?;
        CommonActionState::zero_axes(&mut r.movement,&mut r.physics)?;
        r.movement.SetStaticSpeedInfo([RateSource::Attack as i32; 2],[1000;2],[speed;2],&mut r.physics,&mut r.resources)?;
        basic::directions(r,[MovementDirection::Stopped;2])?;
        basic::finish_motion(r,entry.clone())?;
        let body=GetCustomAni(&r.resources.motions, motion).context("Thrust body missing")?;
        let extent=r.resources.motions.weapon_attack_extent(body,5,true);
        for layer in &mut effects.animations[layers.clone()] {
            Rewind(&mut layer.animation, r.resources.now_ms)?;
            ProcAnimation(&mut layer.animation, r.resources.now_ms)?;
            layer.attached=true;layer.offset=[extent-5,-41];
        }
        r.resources.play("R_WZ_PRICK");self.thrust_sound=false;
        Ok(true)
    }
    /// 原所有攻击动作都在基础入口结束后调用同一个粉末修改器。
    pub fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        weapon: WeaponSubType,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        self.mobile_rates(r, modifier)?;
        self.chaser.after_entry(r, effects);
        self.pierce.clear_if_left(r, effects)?;
        self.devices.clear_if_left(r, effects)?;
        self.battle.after_entry(r, effects)?;
        self.teana
            .after_entry(r, modifier, effects, &mut self.chaser)?;
        self.melee.clear_if_left(r, effects, &self.caster)?;
        if GetState(&r.action).job::<MageState>() != Some(MageState::Thrust)
            && let Some((_, range)) = &self.thrust
        {
            for effect in &mut effects.animations[range.clone()] {
                effect.attached = false;
            }
        }
        if GetState(&r.action) == CharacterState::Buff {
            if let Some(skill) = r
                .common_skills
                .preparing_skill()
                .filter(|s| matches!(s, 89 | 90))
            {
                self.powder.begin(r, skill);
            }
        }
        if !super::battle_mage::teana::active(r) {
            self.powder.enter_attack(r,weapon,modifier,effects)?;
        }
        // 74DA84 的空中连击已在公共刷表前安装；这里使用最终武器和动作刷新扫把允许位。
        self.broom.refresh(r,weapon)
    }
    /// 独立动作的完成、原第四帧声音和充能层全部读取正式主体时钟。
    pub fn advance(&mut self,r:&mut CharacterRuntime,weapon:WeaponSubType,effects:&mut PlayerEffects,world:&mut crate::passive_object::ObjectWorld,modifier:&mut SkillModifierChain)->Result<()> {
        self.mobile_rates(r,modifier)?;
        self.caster.advance(r,effects)?;
        self.support.advance(r,effects,world)?;
        self.summoning.advance(effects,r.resources.now_ms)?;
        self.dark.advance(r,modifier,effects,world)?;
        self.storm.advance(r,modifier,effects,world,&self.spells)?;
        self.awakening.advance(r,modifier,effects,world)?;
        self.devices.advance(r,modifier,effects,world)?;
        if !self.battle.exclusive() {self.melee.advance(r,effects,&self.caster)?;}
        self.powder.advance(r,r.common_skills.preparing_skill(),world)?;
        self.broom.advance(r,weapon,effects,world,modifier)?;
        self.pierce.advance(r,effects,world)?;
        self.battle.advance(r,modifier,effects,world)?;
        self.chaser.advance(r,effects,world,modifier)?;
        self.teana.advance(r,modifier,effects,world,&mut self.chaser)?;
        self.warp.advance(r);
        if GetState(&r.action).job::<MageState>() == Some(MageState::Thrust) {
            if let Some(m) = r.resources.motions.motion_snapshot() {
                if GetCurrentFrameIndex(&m) > 3 && !self.thrust_sound {
                    let sound = if super::powder::kind(r, weapon).is_some() {
                        r.resources.weapon_sound(0)
                    } else {
                        "PRICK".into()
                    };
                    r.resources.play(&sound);
                    self.thrust_sound = true;
                }
                if m.finished && IsMyControlObject(r) {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                }
            }
        }
        Ok(())
    }
}

impl Mage {
    /// 原职业创建时先装载公共施法和初始星弹，随后在 load 中按已学技能增量装载。
    pub(in crate::jobs) fn new(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        Ok(Self {
            missile: super::missile::MagicMissile::load(a, r)?,
            battle: Default::default(),
            teana: Default::default(),
            chaser: Default::default(),
            caster: Default::default(),
            support: Default::default(),
            summoning: Default::default(),
            devices: Default::default(),
            dark: Default::default(),
            storm: Default::default(),
            awakening: Default::default(),
            buffs: Default::default(),
            spells: Default::default(),
            pierce: Default::default(),
            broom: Default::default(),
            warp: Default::default(),
            melee: Default::default(),
            powder: Default::default(),
            thrust: Default::default(),
            thrust_sound: Default::default(),
            dash_hit: Default::default(),
        })
    }
}
