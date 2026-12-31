//! CNGunner 状态十九：70D2B3 的两性回旋、71C9EA 的独立次数和 +1AC 命中历史。
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentFrameIndex, ProcAnimation, SetAnimationCurrentTimeByFrame};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    animation::AnimationClip,
    character::{action_entry::{ActionEntryRequest, CommonActionState}, movement::MovementAxisParameters,
        movement_control::MovementAxisControl, runtime::CharacterRuntime, state::{CharacterState, PauseKind}},
    jobs::{basic, player::{FollowingEffect, PlayerEffects}},
    passive_object::EffectClip,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::sync::Arc;
mod windows;

pub(super) use crate::jobs::constants::gunner::WINDMILL as ID;

pub(in crate::jobs) struct Windmill {
    attack:u32,
    female:bool,
    dodge:Arc<AnimationClip>,
    dust:EffectClip,
    current:i32,
    count:i32,
    cleared:bool,
    windows:windows::Windows,
}

impl Windmill {
    /// 两性共用原回旋窗口，滑铲命中、恢复入口及公共帧命令分别提交各自事件。
    pub(in crate::jobs) fn hit_window(&mut self,r:&mut CharacterRuntime,modifier:&mut SkillModifierChain)->Result<()> {
        self.windows.hit(r,modifier)
    }
    /// 状态接收成功后采样恢复段的原 ANI，不在输入阶段估算倒地动作时长。
    pub(in crate::jobs) fn enter_window(&mut self,r:&CharacterRuntime,modifier:&mut SkillModifierChain) {
        self.windows.enter(r,modifier)
    }
    /// 允许位在公共检查器记录本帧按键前更新，两种键源使用同一真实命令历史。
    pub(in crate::jobs) fn update_windows(&mut self,r:&mut CharacterRuntime)->Result<()> {
        self.windows.advance(r)
    }
    /// 7215CA 先查询技能三；只有滑铲或倒地恢复窗口额外允许基本攻击键发动。
    pub(in crate::jobs) fn process_window(control:&crate::character::actions::CommonActionControl,
        input:&mut impl crate::character::skill_control::PlayerSkillInput,
        queue:&mut crate::character::StateRequestQueue,attack:bool)->Result<bool> {
        if !control.controlling || control.pause_kind==PauseKind::Full
            || !matches!(control.state,CharacterState::DashAttack|CharacterState::Damage) {return Ok(false);}
        if input.match_skill(ID)?.is_none() && !attack {return Ok(false);}
        basic::request_matched_skill(input,queue,ID,CharacterState::for_job(super::GunnerState::Windmill),&[ID])
    }

    /// 原动作九、十及攻击零；灰尘三是独立的跟随图形对象，不加一份碰撞体。
    pub(in crate::jobs) fn load(pvf:&Archive,r:&mut CharacterRuntime,female:bool)->Result<Self> {
        let res=&mut r.resources;
        for motion in [9,10] {res.motions.load_extra(pvf,motion,res.now_ms)?;}
        let attack=res.load_attack(pvf,crate::character::motion_player::AttackSelection::Extra(0))?.context("missing Windmill ATK")?;
        Ok(Self {attack,female,dodge:EffectClip::load(pvf,if female {
            "character/gunner/effect/animation/windmilldodgeat.ani"
        } else {"character/gunner/effect/animation/windmilldodge.ani"})?.start(res.now_ms)?.clip,
            dust:EffectClip::load(pvf,"character/gunner/effect/animation/windmilldust3.ani")?,
            current:0,count:0,cleared:false,windows:Default::default()})
    }

    /// 70D2B3…70D7AB 参数三使用本次 SKL；两性重复数、速度和移动射击三级均按实际等级读取。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        ensure!(request.arguments == [ID], "unsupported Windmill arguments");
        basic::begin_motion(r, 9, self.attack)?;
        let skill = GetSkill(&r.skills, ID)
            .filter(|s| s.level > 0)
            .context("unlearned Windmill")?;
        let percent = GetAttackBonusRate(skill, 3, Some(modifier));
        let fixed = GetPower(skill, 0, Some(modifier));
        basic::set_skill_damage(&mut r.resources.motions.attack, percent, fixed)?;
        self.current = 0;
        self.count = GetLevelData(skill, 1, skill.level, Some(modifier));
        self.cleared = false;
        let speed = (f64::from(GetLevelData(skill, 2, skill.level, Some(modifier)) as f32)
            * f64::from(0.01_f32)
            + 1.) as f32;
        let static_rate = (f64::from(GetIntData(skill, 0, Some(modifier)) as f32)
            * f64::from(0.01_f32)
            * f64::from(speed)) as f32;
        r.movement.SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::JumpAttack as i32],
            [1000; 2],
            [1., static_rate],
            &mut r.physics,
            &mut r.resources,
        )?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        if let Some(move_skill) = GetSkill(&r.skills, super::at_ranger_sonic::ID).filter(|s| s.level > 0) {
            for axis in 0..2 {
                let speed = GetLevelData(move_skill, axis as i32, move_skill.level, Some(modifier));
                let diagonal = crate::numeric::truncate_i32(f64::from(speed) * f64::from(0.83_f32));
                r.movement.SetStaticMoveInfo(
                    axis,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: speed,
                            diagonal_speed: diagonal,
                            acceleration: 0,
                        },
                        accept_direction_input: true,
                        stop_at_zero_velocity: false,
                    },
                    &mut r.physics,
                )?;
            }
        }
        basic::directions(r,[crate::character::movement::MovementDirection::Stopped;2])?;
        basic::finish_motion(r,request)?;
        effects.attach_melee_range(r,1.,[0;2],1..4)?;
        let dodge=effects.melee_layer_mut(3).context("missing Windmill dodge")?;
        dodge.animation.clip=self.dodge.clone();
        // 70D65x 只改本次女性附层的第三帧，第一次回旋后恢复原延迟并定位到第一帧。
        if self.female {
            crate::global::animation::SetFrameDelayTime(Arc::make_mut(&mut dodge.animation.clip).frames.get_mut(3).context("missing Windmill dodge frame")?, 1000);
        }
        if self.count==1 {self.emit_dust(r,effects)?;}
        r.resources.play(if self.female {"R_FG_TOPSPIN"}else{"R_GN_WINDMILL"});
        r.resources.play("WINDMILL_SWING");
        Ok(())
    }

    /// 原 51F090/521B70 的图形跟随使用独立 ANI 时钟，换到收尾动作不会立即消失。
    fn emit_dust(&self,r:&CharacterRuntime,effects:&mut PlayerEffects)->Result<()> {
        let mut animation=self.dust.start(r.resources.now_ms)?;
        animation.setSpeedRate(r.resources.animation_percent,r.resources.now_ms)?;
        ProcAnimation(&mut animation, r.resources.now_ms)?;
        effects.following.push(FollowingEffect {
            variation: [0; 2],
            path: self.dust.path.into(),
            animation,
            mirrored: GetDirection(&r.resources)
                == crate::character::movement::MovementDirection::Left,
            offset: [0; 3],
        });
        Ok(())
    }

    /// 男性第二帧重开一次历史，女性在第二圈前重开；结束位跨多帧也只执行本次原派生回调。
    pub(in crate::jobs) fn advance(&mut self,r:&mut CharacterRuntime,effects:&mut PlayerEffects)->Result<()> {
        if GetState(&r.action).job::<super::GunnerState>()!=Some(super::GunnerState::Windmill)
            || crate::global::state::GetPauseType(&r.movement)==PauseKind::Full {return Ok(());}
        let Some(snapshot)=r.resources.motions.motion_snapshot() else{return Ok(())};
        if !self.female && !self.cleared && GetCurrentFrameIndex(&snapshot)>=2 {
            r.resources.motions.hit_history.reset_for_attack();self.cleared=true;
        }
        if !snapshot.finished {return Ok(());}
        if self.current==self.count {
            let controlling = IsMyControlObject(r);
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, controlling);
            return Ok(());
        }
        self.current+=1;
        if self.current<self.count {
            r.resources.motions.restart(r.resources.now_ms)?;
            effects.attach_melee_range(r, 1., [0; 2], 1..4)?;
            let dodge = effects
                .melee_layer_mut(3)
                .context("missing Windmill dodge")?;
            dodge.animation.clip = self.dodge.clone();
            if self.female {
                SetAnimationCurrentTimeByFrame(&mut dodge.animation, 1, r.resources.now_ms)?;
            }
            self.cleared = false;
            r.resources.motions.hit_history.reset_for_attack();
            if self.current==self.count-1 {self.emit_dust(r,effects)?;}
        } else {
            basic::select_extra_motion(r,10)?;
            effects.clear_phase();
        }
        Ok(())
    }
}
