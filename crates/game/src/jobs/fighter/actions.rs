//! CNFighter 的原职业状态入口，主体、附层、移动和命中均共用活动角色实例。
use super::FighterState;
use crate::{
    character::{
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::EffectClip,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

pub(in crate::jobs) struct Fighter {
    dash_attack: u32,
    dash_layers: usize,
    moved: bool,
    contacted: bool,
    strong_equipment: String,
    gang_layer: usize,
    strong_active: bool,
    whirl: super::whirl::WhirlwindKick,
}

impl Fighter {
    /// 6F2841/6F2863 分别从 CHR 取动作五十四和攻击二十四，不由技能号推导索引。
    pub(in crate::jobs) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        melee_start: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        r.resources.motions.load_extra(pvf, 54, now)?;
        let dash_attack = r
            .resources
            .load_attack(pvf, AttackSelection::Extra(24))?
            .context("missing DashPunch ATK")?;
        let dash_layers = effects.len() - melee_start;
        for (layer, path) in [
            (1, "character/fighter/effect/animation/dashpunch.ani"),
            (3, "character/fighter/effect/animation/dashpunchsub.ani"),
            (2, "character/fighter/effect/animation/dashpunchdust.ani"),
        ] {
            let clip = EffectClip::load(pvf, path)?;
            effects.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer,
                path: path.into(),
                animation: clip.start(now)?,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        let whirl = super::whirl::WhirlwindKick::load(pvf,r,effects,melee_start)?;
        let strong_equipment =
            r.resources
                .motions
                .temporary_equipment
                .cache(pvf, super::buff::STRONG_EQUIPMENT, 1)?;
        let gang_layer = effects.len() - melee_start;
        let path = "character/fighter/effect/animation/gangcast.ani";
        effects.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 1,
            path: path.into(),
            animation: EffectClip::load(pvf, path)?.start(now)?,
            attached: false,
            offset: [0; 2],
            scale: 1.,
        });
        Ok(Self {
            dash_attack,
            dash_layers,
            moved: false,
            contacted: false,
            strong_equipment,
            gang_layer,
            strong_active: false,
            whirl,
        })
    }

    /// 6EAF33 经共同输入、扣费和状态队列；强制崩拳仍由 DCEC58 中的九十三控制允许位。
    pub(in crate::jobs) fn process(
        control: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut crate::character::StateRequestQueue,
    ) -> Result<bool> {
        if !control.controlling || control.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if matches!(control.state,CharacterState::Standing|CharacterState::Running) {
            for skill in [super::buff::STRONG_FIST,super::buff::SUPER_ARMOR] {
                if basic::request_skill(input,queue,skill,CharacterState::Buff,&[skill])? {
                    return Ok(true);
                }
            }
        }
        if super::whirl::WhirlwindKick::process(control,input,queue)? {return Ok(true);}
        if !matches!(control.state, CharacterState::Standing|CharacterState::Running|
            CharacterState::NormalAttack|CharacterState::DashAttack) {return Ok(false);}
        basic::request_skill(
            input,
            queue,
            80,
            CharacterState::for_job(FighterState::DashPunch),
            &[],
        )
    }
    /// 6F8F10 正常成功后启用缓存；原 +104 的 GangCast 不在回到站立时立即撤下。
    pub(in crate::jobs) fn finish_buff(
        &mut self,
        id: i32,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if id != super::buff::STRONG_FIST {
            return Ok(());
        }
        r.resources
            .motions
            .temporary_equipment
            .activate(&self.strong_equipment, true)?;
        self.strong_active = true;
        effects.attach_persistent_melee(r, self.gang_layer)
    }
    /// 6E2BB0 在输入前检查原附加对象有效位，期限或驱散失效后同步撤下两套动画列表。
    pub(in crate::jobs) fn advance_lifecycle(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        self.refresh_attack_scale(r);
        if self.strong_active && !r.common_skills.active(super::buff::STRONG_FIST) {
            r.resources
                .motions
                .temporary_equipment
                .activate(&self.strong_equipment, false)?;
            r.resources.class_hit_scale = 1.;
            self.strong_active = false;
        }
        Ok(())
    }

    /// 6D9160 安装ATK即查询有效位；只撤销本次倍率，EQU仍由6E2BB0更新阶段统一撤下。
    pub(in crate::jobs) fn refresh_attack_scale(&self, r: &mut CharacterRuntime) {
        if self.strong_active && !r.common_skills.active(super::buff::STRONG_FIST) {
            r.resources.class_hit_scale = 1.;
        }
    }

    /// 按职业枚举识别，其他职业同号状态不得进入 CNFighter。
    pub(in crate::jobs) fn handles(state: CharacterState) -> bool {
        state.job::<FighterState>() == Some(FighterState::DashPunch)
            || super::whirl::WhirlwindKick::handles(state)
    }

    /// 旋风腿原更新位于职业输入之前，不能放到崩拳首帧移动的输入后位置。
    pub(in crate::jobs) fn advance_periodic(&mut self,r:&mut CharacterRuntime,effects:&mut PlayerEffects,jump:bool)->Result<()> {
        self.whirl.advance(r,effects,jump)
    }

    /// 6F27EC…6F2AFA 保留原 [2,2] 速率来源；其 fixed 参数虽预乘列六，仍会被公共来源覆盖。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if super::whirl::WhirlwindKick::handles(request.state) {
            return self.whirl.enter(r,request,modifier,effects);
        }
        ensure!(
            Self::handles(request.state) && request.arguments.is_empty(),
            "invalid Fighter DashPunch state"
        );
        basic::begin_motion(r, 54, self.dash_attack)?;
        let skill = r
            .skills
            .skills
            .get(&80)
            .filter(|s| s.level > 0)
            .context("unlearned DashPunch")?;
        r.resources.motions.attack.damage_bonus =
            skill.attack_percent(0, Some(modifier)).wrapping_sub(100);
        let scale = (f64::from(skill.level_data(5, skill.level, Some(modifier)))
            * f64::from(0.001_f32)) as f32;
        r.resources.motions.attack.hit_scale =
            (f64::from(r.resources.motions.attack.hit_scale) * f64::from(scale)) as f32;
        let multiplier = (f64::from(skill.level_data(6, skill.level, Some(modifier)))
            * f64::from(0.01_f32)
            + 1.) as f32;
        let fixed = crate::numeric::truncate_i32(
            f64::from(r.resources.attributes.attack_speed) * f64::from(multiplier),
        );
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement.set_rates(
            [2; 2],
            [1000, fixed],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        self.moved = false;
        self.contacted = false;
        basic::finish_motion(r, request)?;
        effects.attach_melee_range(r, 1., [0; 2], self.dash_layers..self.dash_layers + 1)?;
        effects.attach_melee_range(r, 1., [0; 2], self.dash_layers + 2..self.dash_layers + 3)?;
        r.resources.play("FT_BOONG");
        r.resources.play("DDASH");
        Ok(())
    }

    /// 6E3FC3 起只在首个非零帧采样方向，接收端依靠普通四号运动通知取得位移。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if r.action.state.job::<FighterState>() != Some(FighterState::DashPunch) {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if !self.moved && body.frame > 0 {
            self.moved = true;
            let skill = r
                .skills
                .skills
                .get(&80)
                .context("missing DashPunch skill")?;
            let mut speeds = [0; 2];
            let mut accelerations = [0; 2];
            let mut vertical = MovementDirection::Stopped;
            if r.controlling {
                let horizontal = r.resources.input_directions[0];
                vertical = r.resources.input_directions[1];
                if horizontal == r.resources.facing {
                    speeds[0] = skill.level_data(1, skill.level, Some(modifier));
                    accelerations[0] = skill.level_data(2, skill.level, Some(modifier));
                } else if horizontal == MovementDirection::Stopped {
                    speeds[0] = skill.static_data(0, Some(modifier));
                    accelerations[0] = skill.static_data(1, Some(modifier));
                }
                if vertical != MovementDirection::Stopped {
                    speeds[1] = skill.level_data(3, skill.level, Some(modifier));
                    accelerations[1] = skill.level_data(4, skill.level, Some(modifier));
                }
            }
            for axis in 0..2 {
                r.movement.set_axis_parameters(
                    axis,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: speeds[axis],
                            diagonal_speed: speeds[axis],
                            acceleration: accelerations[axis],
                        },
                        accept_direction_input: false,
                        stop_at_zero_velocity: true,
                    },
                    &mut r.physics,
                )?;
            }
            basic::directions(r, [r.resources.facing, vertical])?;
            r.physics.set_velocity(2, 0.)?;
        }
        if r.controlling && body.finished {
            r.queue
                .request(CharacterState::Standing, vec![], 0, true, false);
        }
        Ok(())
    }

    /// 6DF654 的首个非 STUCK 回调只挂命中层，不增加第二份碰撞或伤害。
    pub(in crate::jobs) fn hit(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        stuck: bool,
    ) -> Result<()> {
        if super::whirl::WhirlwindKick::handles(r.action.state) {
            super::whirl::WhirlwindKick::hit(r);
            return Ok(());
        }
        if !Self::handles(r.action.state) || stuck || self.contacted {
            return Ok(());
        }
        self.contacted = true;
        effects.attach_melee_range(r, 1., [0; 2], self.dash_layers + 1..self.dash_layers + 2)?;
        if let Some(skill) = r.skills.skills.get(&80)
            && let Some(rate) = skill.data.durability_decrease_rate
        {
            r.skill_wear(rate, skill.data.weapon_effect_type);
        }
        Ok(())
    }

    /// 6ED82B 的三个原缓存层在离开状态时全部撤下，缓存本身保留供下次发动。
    pub(in crate::jobs) fn leave(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects) {
        if super::whirl::WhirlwindKick::handles(r.action.state) {self.whirl.leave(r);}
        if Self::handles(r.action.state) {
            effects.clear_phase();
        }
    }
}

#[cfg(test)]
mod tests;
