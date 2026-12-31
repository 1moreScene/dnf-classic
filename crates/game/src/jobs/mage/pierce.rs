//! 748D0B、73F9D2 和 739C20：RandomPierceStrike 的阶段、连按采样及原两字节速度通知。
use crate::global::animation::{
    CreateAnimation, GetCurrentFrameIndex, GetCustomAni, ProcAnimation, Rewind,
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
struct Current {stage:u8,count:i32,extent:i32,emit:bool}
#[derive(Default)]
pub(in crate::jobs) struct Pierce {
    resources:Option<Resources>,current:Option<Current>,repeat:RepeatInput,pending:Option<u16>,
    pub notifications:Vec<SkillEffectPacket<2>>,
}
impl Pierce {
    /// 7370B7 按连刺和终结的实际接触播放命中声，与起手挥动音分离。
    pub(super) fn contact(&self,r:&mut CharacterRuntime) {
        match self.current.as_ref().map(|v|v.stage) {
            Some(1)=>r.resources.play("R_THUNDERC_HIT"),
            Some(2)=>r.resources.play("CHASERP_HIT"),
            _=>{}
        }
    }
    /// 73FA08 只在连续刺击阶段统计按下次数，准备和终结阶段不能追加输入。
    pub(in crate::jobs) fn accepting_presses(&self) -> bool {
        self.current.as_ref().is_some_and(|current| current.stage == 1)
    }

    /// 三个主体、两份 ATK 和三种图形来自同一个法师 CHR 与原字符串引用。
    pub fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if GetSkillLevel(&r.skills, 66) <= 0 || self.resources.is_some() {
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
        let clip = crate::animation::AnimationClip::from_animation(
            &dnf_pvf::ani::Animation::parse(&a.read(path)?)?,
        )?;
        let swing = effects.animations.len();
        effects.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 1,
            path: path.into(),
            animation: CreateAnimation(std::sync::Arc::new(clip), r.resources.now_ms)?,
            attached: false,
            offset: [0; 2],
            scale: 1.,
        });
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
                return basic::request_skill(input,queue,66,CharacterState::for_job(super::MageState::RandomPierceStrike),&[0]);
            }
            return Ok(false);
        }
        let current = self
            .current
            .as_ref()
            .context("missing RandomPierceStrike stage")?;
        let finished = res.motions.motion_snapshot().is_some_and(|m| m.finished);
        if current.stage == 0 && finished {
            AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, true);
        }
        if !self.accepting_presses() {
            return Ok(false);
        }
        if commands.attack || input.match_skill(66)?.is_some() {
            self.repeat.press(elapsed);
        }
        if commands.jump {
            AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, true);
        }
        if finished {
            let rate = self.repeat.integer(elapsed, 1000.);
            let s = GetSkill(input.skills, 66).context("missing RandomPierceStrike skill")?;
            let (count, speed) = loop_values(s, rate, &mut input.environment.modifier);
            if current.count < count {
                self.pending = Some(speed.try_into()?);
            } else {
                AddSetStatePacketActiveObject(
                    queue,
                    CharacterState::for_job(super::MageState::RandomPierceStrike),
                    vec![2],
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
        ensure!((0..=2).contains(stage),"invalid RandomPierceStrike stage");let stage=*stage as u8;
        let resources=self.resources.as_ref().context("RandomPierceStrike not loaded")?;
        let count=if stage==1 {1}else {self.current.as_ref().map_or(1,|c|c.count)};
        effects.animations[resources.swing].attached=false;
        if self.current.as_ref().is_some_and(|c|c.stage!=0){r.resources.stop_sound_group(23);}
        basic::begin_extra(r,12+usize::from(stage),(stage>0).then(||resources.attacks[usize::from(stage)-1]))?;
        SetCustomDamageType(&mut r.resources.motions, Some(1),r.resources.now_ms)?;
        if stage<2 {
            CommonActionState::zero_axes(&mut r.movement,&mut r.physics)?;
            r.movement.SetStaticSpeedInfo([2;2],[1000;2],[1.;2],&mut r.physics,&mut r.resources)?;
            basic::directions(r,[MovementDirection::Stopped;2])?;
        }
        let skill=GetSkill(&r.skills, 66).filter(|s|s.level>0).context("RandomPierceStrike not learned")?;
        if stage==1 {
            self.repeat.reset(GetObjectTime(r));
            r.resources.motions.attack.damage_bonus =
                GetCurrentAttackBonusRate(&r.resources.motions.attack)
                    .wrapping_add(GetAttackBonusRate(skill, 0, Some(modifier)) - 100);
        } else if stage == 2 {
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
        let motion = GetCustomAni(&r.resources.motions, 12 + usize::from(stage))
            .context("missing pierce body")?;
        let extent = if stage > 0 {
            r.resources
                .motions
                .weapon_attack_extent(motion, if stage == 1 { 5 } else { 6 }, false)
        } else {
            0
        };
        if stage == 0 {
            r.resources.outputs.push(
                crate::character::runtime_resources::ActionOutput::StatusLoop(
                    "WZ_THUNDER_01".into(),
                    23,
                ),
            );
        }
        if stage == 2 {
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
        ensure!(current.stage==1,"pierce speed outside repeated attack");
        r.resources.motions.hit_history.reset_for_attack();
        r.resources.motions.restart(r.resources.now_ms)?;
        r.resources.motions.change_speed(f32::from(speed),r.resources.now_ms)?;
        current.count=current.count.wrapping_add(1);current.emit=true;Ok(())
    }
    /// 5C37C0 先执行本机回调，再把同一 WORD 排到对等消息，帧结束只发送一次。
    pub fn flush(&mut self,r:&mut CharacterRuntime)->Result<()> {
        let Some(speed)=self.pending.take() else{return Ok(())};
        self.effect(r,speed)?;
        if let Some(identity)=r.network_identity {self.notifications.push(SkillEffectPacket{identity,skill:66,data:speed.to_le_bytes()});}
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
            || p.skill != 66
            || GetState(&r.action).job::<super::MageState>()
                != Some(super::MageState::RandomPierceStrike)
            || !self.accepting_presses()
        {
            return Ok(false);
        }
        let speed = u16::from_le_bytes(p.data);
        let s = GetSkill(&r.skills, 66).context("missing pierce skill")?;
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
        if current.emit && ((current.stage==1 && GetCurrentFrameIndex(&frame)>0)||(current.stage==2 && GetCurrentFrameIndex(&frame)>2)) {
            let resources=self.resources.as_ref().unwrap();let mut position=r.position();let right=GetDirection(&r.resources)==MovementDirection::Right;
            let clip=if current.stage==1 {position[0]+=if right{current.extent-35}else{35-current.extent};position[2]+=40;
                r.resources.play("R_THUNDERC_ATK");&resources.hit}else {r.resources.play("CHASERP_SWING");&resources.dust};
            world.effects.push(clip.CreateDrawOnlyObject(r.resources.now_ms,position,right)?);current.emit=false;
        }
        if frame.finished && current.stage==0 {AddSetStatePacketActiveObject(&mut r.queue, CharacterState::for_job(super::MageState::RandomPierceStrike),vec![1],1,r.controlling);}
        if frame.finished && current.stage==2 {AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing,vec![],0,r.controlling);}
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

/// 第二设备走真实角色按键采样，比较无输入、快捷键、攻击键的首个速度通知及跳跃取消窗口。
#[test]
fn noirpera_mage_pierce_input() -> Result<()> {
    use crate::{
        character::{StateRequest, input::LogicalKey},
        input::BindingInputContext,
        jobs::player::PlayerCharacter,
    };

    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let state = CharacterState::for_job(super::MageState::RandomPierceStrike);
    let stage = |phase| StateRequest { state, arguments: vec![phase], priority: 1, sent: true };
    for mode in 0..3 {
        let mut p = PlayerCharacter::load_job(&archive, 3, [300., 230., 0.], 4, 0, 60, 3)?;
        p.install_skills(&archive, &[[66, 14]])?;
        p.runtime.network_identity = Some([0x111, 7]);
        let slots = &mut p.runtime.skill_input.entries;
        let slot = slots.iter().position(|id| *id == Some(66)).unwrap();
        slots.swap(0, slot);
        let bindings = &p.skill_environment.bindings;
        let shortcut = bindings.shortcuts[0];
        let attack = bindings.keys[&(LogicalKey::Attack as i32)].key;
        let jump = bindings.keys[&(LogicalKey::Jump as i32)].key;
        let mut device = BindingInputContext { secondary: Some(Default::default()), ..Default::default() };
        let mut step = |p: &mut PlayerCharacter, now: i32, pressed: Option<i32>| {
            for key in [shortcut, attack, jump] {
                device.secondary.as_mut().unwrap().set_key(key, pressed == Some(key));
            }
            let held = p.skill_environment.bindings.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)
        };
        p.receive_state(&stage(0))?;
        step(&mut p, 1, Some(jump))?;
        assert!(p.runtime.pending_request().is_none());
        step(&mut p, 2, None)?;
        p.receive_state(&stage(1))?;
        let key = [None, Some(shortcut), Some(attack)][mode];
        step(&mut p, 3, key)?;
        step(&mut p, 4, key)?;
        step(&mut p, 1002, None)?;
        // 原 pierce_loop 快照中每秒零次、一次分别为 100 和 125，按住两帧也只计一次。
        let effects = p.take_mage_effects();
        assert_eq!(effects.len(), 1);
        assert_eq!(u16::from_le_bytes(effects[0].data), if mode == 0 { 100 } else { 125 });
        step(&mut p, 1003, Some(jump))?;
        assert_eq!(p.runtime.pending_request().unwrap().state, CharacterState::Standing);
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        step(&mut p, 1004, None)?;
        p.receive_state(&stage(2))?;
        step(&mut p, 1005, Some(jump))?;
        assert!(p.runtime.pending_request().is_none());
        assert!(p.take_mage_effects().is_empty());
    }
    Ok(())
}
