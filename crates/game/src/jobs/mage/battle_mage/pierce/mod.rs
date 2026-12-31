//! 748D0B、73F9D2 和 739C20：RandomPierceStrike 的阶段、连按采样及原两字节速度通知。

const PREPARE: i32 = 0;
const REPEATED: i32 = 1;
const FINISH: i32 = 2;

use crate::jobs::constants::mage::{self as skill_id, RANDOM_PIERCE_STRIKE};

use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetCurrentFrameIndex, GetCustomAni, ProcAnimation, Rewind,
};
use crate::global::attack::{GetCurrentAttackBonusRate, SetCustomDamageType};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{character::{StateRequestQueue,action_entry::{ActionEntryEnvironment,ActionEntryRequest,CommonActionState},
    actions::{CommonActionControl,CommonCommandMatches},movement::MovementDirection,
    player_skill_environment::PlayerSkillEnvironment,repeat_input::RepeatInput,runtime::CharacterRuntime,
    skill_control::{PlayerSkillControl,PlayerSkillInput},state::{CharacterState,PauseKind}},
    jobs::{basic,player::{EffectAnimation,PlayerEffects}},passive_object::{EffectClip,ObjectWorld},
    skill::{CNRDSkill,SkillModifierChain}};
use anyhow::{Context,Result,ensure};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;

/// 73FAB6 先把每秒次数乘一千，再在静态列规定的次数和速度之间作整数有限插值。
pub(super) fn loop_values(
    s: &CNRDSkill,
    rate: i32,
    modifier: &mut SkillModifierChain,
) -> (i32, i32) {
    let maximum = GetIntData(s, 1, Some(modifier)).wrapping_mul(1000);
    let lerp = |first, last| GetUniformVelocity(first as f32, last as f32, rate, maximum);
    (
        lerp(
            GetIntData(s, 3, Some(modifier)),
            GetIntData(s, 4, Some(modifier)),
        ),
        lerp(100, GetIntData(s, 2, Some(modifier))),
    )
}

struct Resources {attacks:[u32;2],swing:usize,hit:EffectClip,dust:EffectClip}
struct Current {stage:i32,count:i32,extent:i32,emit:bool}
#[derive(Default)]
pub(in crate::jobs) struct Pierce {
    resources:Option<Resources>,current:Option<Current>,repeat:RepeatInput,pending:Option<u16>,
    pub notifications:Vec<SkillEffectPacket<2>>,
}
impl Pierce {
    /// 7370B7 按连刺和终结的实际接触播放命中声，与起手挥动音分离。
    pub(super) fn contact(&self,r:&mut CharacterRuntime) {
        match self.current.as_ref().map(|v|v.stage) {
            Some(REPEATED)=>r.resources.play("R_THUNDERC_HIT"),
            Some(FINISH)=>r.resources.play("CHASERP_HIT"),
            _=>{}
        }
    }
    /// 73FA08 只在连续刺击阶段统计按下次数，准备和终结阶段不能追加输入。
    pub(in crate::jobs) fn accepting_presses(&self) -> bool {
        self.current.as_ref().is_some_and(|current| current.stage == REPEATED)
    }

    /// 三个主体、两份 ATK 和三种图形来自同一个法师 CHR 与原字符串引用。
    pub fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if GetSkillLevel(&r.skills, RANDOM_PIERCE_STRIKE) <= 0 || self.resources.is_some() {
            return Ok(());
        }
        for motion in 12..=14 {
            r.resources
                .motions
                .load_extra(a, motion, r.resources.now_ms)?;
        }
        let mut attacks = [0; 2];
        for (handle, index) in attacks.iter_mut().zip([12, 13]) {
            *handle = r
                .resources
                .load_attack(
                    a,
                    crate::character::motion_player::AttackSelection::Extra(index),
                )?
                .context("missing RandomPierceStrike ATK")?;
        }
        let path = "character/mage/effect/animation/randompiercestrike/swing.ani";
        let effect = EffectAnimation::load(a, path.into(), 1, r.resources.now_ms)?;
        let swing = effects.animations.len();
        effects.animations.push(effect);
        // 749219 的第七参为零，刀光由 743DB2 的状态退出卸除。
        effects.animations[swing].animation.detach_on_finish=false;
        self.resources=Some(Resources{attacks,swing,hit:EffectClip::load(a,"character/mage/effect/animation/randompiercestrike/hit.ani")?,
            dust:EffectClip::load(a,"character/mage/effect/animation/randompiercestrike/dust.ani")?});
        Ok(())
    }
    /// 连按只记录真实攻击按下或再次匹配的技能；跳跃取消仍走原低优先级请求。
    pub fn process(&mut self,c:&CommonActionControl,input:&mut PlayerSkillControl<'_,PlayerSkillEnvironment>,queue:&mut StateRequestQueue,
        commands:CommonCommandMatches,elapsed:i32,res:&crate::character::runtime_resources::CharacterResources)->Result<bool> {
        if !c.controlling || c.pause_kind==PauseKind::Full {return Ok(false);}
        if c.state.job::<super::MageState>()!=Some(super::MageState::RandomPierceStrike) {
            if matches!(c.state,CharacterState::Standing|CharacterState::Running) {
                return basic::request_skill(input,queue, skill_id::RANDOM_PIERCE_STRIKE,CharacterState::for_job(super::MageState::RandomPierceStrike),&[PREPARE]);
            }
            return Ok(false);
        }
        let current = self
            .current
            .as_ref()
            .context("missing RandomPierceStrike stage")?;
        let finished = res.motions.motion_snapshot().is_some_and(|m| m.finished);
        if current.stage == PREPARE && finished {
            AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, true);
        }
        if !self.accepting_presses() {
            return Ok(false);
        }
        if commands.attack || input.match_skill(skill_id::RANDOM_PIERCE_STRIKE)?.is_some() {
            self.repeat.press(elapsed);
        }
        if commands.jump {
            AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, true);
        }
        if finished {
            let rate = self.repeat.integer(elapsed, 1000.);
            let s = GetSkill(input.skills, RANDOM_PIERCE_STRIKE).context("missing RandomPierceStrike skill")?;
            let (count, speed) = loop_values(s, rate, &mut input.environment.modifier);
            if current.count < count {
                self.pending = Some(speed.try_into()?);
            } else {
                AddSetStatePacketActiveObject(
                    queue,
                    CharacterState::for_job(super::MageState::RandomPierceStrike),
                    vec![FINISH],
                    1,
                    true,
                );
            }
        }
        Ok(false)
    }
    /// 原阶段一重置连按起点与次数；阶段二只读保留的累计次数，不重开一轮连刺。
    pub fn enter(&mut self,r:&mut CharacterRuntime,entry:ActionEntryRequest,modifier:&mut SkillModifierChain,effects:&mut PlayerEffects)->Result<bool> {
        if entry.state.job::<super::MageState>()!=Some(super::MageState::RandomPierceStrike){return Ok(false);}
        let [stage]=entry.arguments.as_slice() else{anyhow::bail!("invalid RandomPierceStrike arguments")};
        ensure!((PREPARE..=FINISH).contains(stage),"invalid RandomPierceStrike stage");let stage=*stage;
        let resources=self.resources.as_ref().context("RandomPierceStrike not loaded")?;
        let count=if stage==REPEATED {1}else {self.current.as_ref().map_or(1,|c|c.count)};
        effects.animations[resources.swing].attached=false;
        if self.current.as_ref().is_some_and(|c|c.stage!=PREPARE){r.resources.stop_sound_group(23);}
        basic::begin_extra(r,12+stage as usize,(stage>PREPARE).then(||resources.attacks[stage as usize-1]))?;
        SetCustomDamageType(&mut r.resources.motions, Some(1),r.resources.now_ms)?;
        if stage<FINISH {
            CommonActionState::zero_axes(&mut r.movement,&mut r.physics)?;
            r.movement.SetStaticSpeedInfo([RateSource::Attack as i32; 2],[1000;2],[1.;2],&mut r.physics,&mut r.resources)?;
            basic::directions(r,[MovementDirection::Stopped;2])?;
        }
        let skill=GetSkill(&r.skills, RANDOM_PIERCE_STRIKE).filter(|s|s.level>0).context("RandomPierceStrike not learned")?;
        if stage==REPEATED {
            self.repeat.reset(GetObjectTime(r));
            r.resources.motions.attack.damage_bonus =
                GetCurrentAttackBonusRate(&r.resources.motions.attack)
                    .wrapping_add(GetAttackBonusRate(skill, 0, Some(modifier)) - 100);
        } else if stage == FINISH {
            let low = GetIntData(skill, 3, Some(modifier));
            let high = GetIntData(skill, 4, Some(modifier));
            let percent = GetUniformVelocity(
                GetAttackBonusRate(skill, 1, Some(modifier)) as f32,
                GetAttackBonusRate(skill, 2, Some(modifier)) as f32,
                count - low,
                high - low,
            );
            r.resources.motions.attack.damage_bonus =
                GetCurrentAttackBonusRate(&r.resources.motions.attack).wrapping_add(percent - 100);
        }
        basic::finish_motion(r, entry)?;
        let motion = GetCustomAni(&r.resources.motions, 12 + stage as usize)
            .context("missing pierce body")?;
        let extent = if stage > PREPARE {
            r.resources
                .motions
                .weapon_attack_extent(motion, if stage == REPEATED { 5 } else { 6 }, false)
        } else {
            0
        };
        if stage == PREPARE {
            r.resources.outputs.push(
                crate::character::runtime_resources::ActionOutput::StatusLoop(
                    "WZ_THUNDER_01".into(),
                    23,
                ),
            );
        }
        if stage == FINISH {
            r.resources.play("WZ_THUNDER_02");
            let layer = &mut effects.animations[resources.swing];
            Rewind(&mut layer.animation, r.resources.now_ms)?;
            ProcAnimation(&mut layer.animation, r.resources.now_ms)?;
            layer.attached = true;
            // DE1FD4 的原单精度比例，作用于同一刀光 ANI 的横纵缩放。
            layer.scale=extent as f32*0.004651162773370743_f32;
        }
        self.current=Some(Current{stage,count,extent,emit:true});self.pending=None;Ok(true)
    }
    /// 739C20 的同一消费器用于本机回放和远端 1Ah；AD9BC0 的一表示清帧播放标记，并非帧编号。
    fn effect(&mut self,r:&mut CharacterRuntime,speed:u16)->Result<()> {
        let current=self.current.as_mut().context("missing pierce effect stage")?;
        ensure!(current.stage==REPEATED,"pierce speed outside repeated attack");
        r.resources.motions.hit_history.reset_for_attack();
        r.resources.motions.restart(r.resources.now_ms)?;
        r.resources.motions.change_speed(f32::from(speed),r.resources.now_ms)?;
        current.count=current.count.wrapping_add(1);current.emit=true;Ok(())
    }
    /// 5C37C0 先执行本机回调，再把同一 WORD 排到对等消息，帧结束只发送一次。
    pub fn flush(&mut self,r:&mut CharacterRuntime)->Result<()> {
        let Some(speed)=self.pending.take() else{return Ok(())};
        self.effect(r,speed)?;
        if let Some(identity)=r.network_identity {self.notifications.push(SkillEffectPacket{identity,skill:skill_id::RANDOM_PIERCE_STRIKE as u8,data:speed.to_le_bytes()});}
        Ok(())
    }
    /// 接收方不能借速度通知进入新动作，也不能突破该技能静态列允许的范围。
    pub fn receive(
        &mut self,
        r: &mut CharacterRuntime,
        p: SkillEffectPacket<2>,
        modifier: &mut SkillModifierChain,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || Some(p.identity) != r.network_identity
            || p.skill != skill_id::RANDOM_PIERCE_STRIKE as u8
            || GetState(&r.action).job::<super::MageState>()
                != Some(super::MageState::RandomPierceStrike)
            || !self.accepting_presses()
        {
            return Ok(false);
        }
        let speed = u16::from_le_bytes(p.data);
        let s = GetSkill(&r.skills, RANDOM_PIERCE_STRIKE).context("missing pierce skill")?;
        if i32::from(speed) < 100
            || i32::from(speed) > GetIntData(s, 2, Some(modifier))
            || self
                .current
                .as_ref()
                .is_some_and(|c| c.count >= GetIntData(s, 4, Some(modifier)))
        {
            return Ok(false);
        }
        self.effect(r, speed)?;
        Ok(true)
    }
    /// 原帧一和帧三图形均独立登记；受击或换动作只撤掉仍依附本体的刀光和覆盖。
    pub fn advance(&mut self,r:&mut CharacterRuntime,effects:&mut PlayerEffects,world:&mut ObjectWorld)->Result<()> {
        self.clear_if_left(r,effects)?;
        let active=GetState(&r.action).job::<super::MageState>()==Some(super::MageState::RandomPierceStrike);
        if !active {return Ok(());}
        let Some(current)=&mut self.current else{return Ok(())};
        let Some(frame)=r.resources.motions.motion_snapshot() else{return Ok(())};
        if current.emit && ((current.stage==REPEATED && GetCurrentFrameIndex(&frame)>0)||(current.stage==FINISH && GetCurrentFrameIndex(&frame)>2)) {
            let resources=self.resources.as_ref().unwrap();let mut position=r.position();let right=GetDirection(&r.resources)==MovementDirection::Right;
            let clip=if current.stage==REPEATED {position[0]+=if right{current.extent-35}else{35-current.extent};position[2]+=40;
                r.resources.play("R_THUNDERC_ATK");&resources.hit}else {r.resources.play("CHASERP_SWING");&resources.dust};
            world.effects.push(clip.CreateDrawOnlyObject(r.resources.now_ms,position,right)?);current.emit=false;
        }
        if frame.finished && current.stage==PREPARE {AddSetStatePacketActiveObject(&mut r.queue, CharacterState::for_job(super::MageState::RandomPierceStrike),vec![REPEATED],1,r.controlling);}
        if frame.finished && current.stage==FINISH {AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing,vec![],0,r.controlling);}
        Ok(())
    }
    /// 743DB2 在离开二十七号状态时立即撤销 +2FC 覆盖、声音组和依附刀光。
    pub fn clear_if_left(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if GetState(&r.action).job::<super::MageState>()
            != Some(super::MageState::RandomPierceStrike)
            && self.current.take().is_some()
        {
            self.pending = None;
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
            r.resources.stop_sound_group(23);
            if let Some(v) = &self.resources {
                effects.animations[v.swing].attached = false;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
include!("pierce_test.rs");
