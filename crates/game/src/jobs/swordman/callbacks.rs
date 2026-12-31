//! 鬼剑士的状态校验、旧段退出和过房。请求确认留在角色层。
use super::{Swordman, state::SwordmanState};
use crate::{
    character::{
        StateRequest, player_skill_environment::PlayerSkillEnvironment, runtime::CharacterRuntime,
        state::CharacterState,
    },
    global::object::GetState,
    jobs::player::PlayerEffects,
};
use crate::{global::skill::GetSkillLevel, skill::CoolTimeRequest};
use anyhow::{Result, ensure};

#[allow(non_snake_case)]
impl Swordman {
    /// B79 的职业预检在保存停顿和拆除旧动作之前完成。
    pub(in crate::jobs) fn validate_state(
        &self,
        r: &CharacterRuntime,
        request: &StateRequest,
    ) -> Result<()> {
        if matches!(
            request.state.job::<SwordmanState>(),
            Some(SwordmanState::VaneSlash | SwordmanState::BloodLust)
        ) {
            ensure!(
                self.techniques.grab.accepts(r, request),
                "invalid swordman grab target"
            );
        }
        Ok(())
    }

    /// B122、7931DC 刻印准备中断时启动冷却。释放后由关闭动作结算。
    pub(in crate::jobs) fn onEndState_Casting(
        &self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        if r.casting.is_some_and(|c| {
            c.skill == 47 && c.phase == crate::character::state::CastingPhase::Preparing
        }) {
            r.skills.start_cool_time(
                47,
                CoolTimeRequest {
                    level: -1,
                    multiplier: 1.,
                    duration_override_ms: None,
                    now_ms: r.resources.now_ms,
                },
                Some(&mut env.owner()),
            )?;
        }

        Ok(())
    }

    /// B122 用旧动作和新段参数共同判断连段结束。同号请求也必须执行。
    pub(in crate::jobs) fn onEndState_Swordman(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        request: &StateRequest,
    ) -> Result<()> {
        let state = request.state;
        let previous = GetState(&r.action);
        // 7930A0、792EE0 在离开整套动作时结算。799C19、793B1B 区分松手与出手前中断。
        let ending = match previous.job::<SwordmanState>() {
            Some(SwordmanState::GrandWave)
                if self.techniques.grand.phase != 2
                    && (state != previous || request.arguments.first() == Some(&2)) =>
            {
                Some(50)
            }
            Some(SwordmanState::TripleSlash) if state != previous => Some(8),
            Some(SwordmanState::RapidMoveSlash) if state != previous => Some(72),
            _ if previous == CharacterState::NormalAttack
                && state != previous
                && self.techniques.finish_combo(r) =>
            {
                Some(67)
            }
            _ => None,
        };
        if let Some(index) = ending {
            let level = GetSkillLevel(&r.skills, index);
            if level > 0 {
                r.skills.start_cool_time(
                    index,
                    CoolTimeRequest {
                        level,
                        multiplier: 1.,
                        duration_override_ms: None,
                        now_ms: r.resources.now_ms,
                    },
                    Some(&mut env.owner()),
                )?;
            }
        }
        // 793BAD 连段不摘除上一段的月光斩，离开状态 42 才同时摘除三层。
        // 793196 波动爆发转入出手段时保留两层动画和霸体，离开状态 10 才清除。
        let release_wave = state == CharacterState::Casting
            && request.arguments.as_slice() == [1]
            && r.casting
                .is_some_and(|c| c.item_style == 0 && c.skill == 32);
        if state != GetState(&r.action)
            || (state.job::<SwordmanState>() != Some(SwordmanState::MoonlightSlash)
                && !release_wave)
        {
            self.techniques.leave_hop(r, state, &mut env.modifier)?;
            self.techniques.leave(r, fx)?;
            self.techniques.exit_ghost(r, fx, state)?;
        }

        Ok(())
    }

    /// B51 先决定是否退出旧动作，完成站立接收后才可解除残留的波动和鬼阵。
    pub(in crate::jobs) fn needs_room_exit(&self, r: &CharacterRuntime) -> bool {
        matches!(
            GetState(&r.action).job::<SwordmanState>(),
            Some(
                SwordmanState::VaneSlash
                    | SwordmanState::BloodLust
                    | SwordmanState::GrandWave
                    | SwordmanState::ReflectGuard
                    | SwordmanState::HundredSwordReady
                    | SwordmanState::StandAloneWave
                    | SwordmanState::HundredSwordMove
                    | SwordmanState::HundredSwordFinish
                    | SwordmanState::GhostStepSlash
                    | SwordmanState::ShockWaveArea
                    | SwordmanState::WaveSpinAreaBomb
            )
        ) || r
            .casting
            .is_some_and(|c| c.skill == 74 && c.item_style == 0)
    }

    /// B51 此处只解除旧房间的关联，不重置角色常驻技能。
    pub(in crate::jobs) fn onEndMap_Swordman(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) {
        r.common_skills.waves.leave_room();
        self.techniques.forget_room(fx);
    }

    /// B130 职业输入完成后按原顺序更新独立效果和当前动作，全部读取本帧同一份碰撞快照。
    pub(in crate::jobs) fn onProc_Swordman(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        world: &mut crate::passive_object::ObjectWorld,
        modifier: &mut crate::skill::SkillModifierChain,
        quality: usize,
        map: Option<&crate::world::CNRDMap>,
        objects: &[crate::world::PassiveObjectCollision],
    ) -> Result<()> {
        self.techniques.advance_eye(r, fx, quality)?;
        self.techniques.advance_frenzy_visual(r, fx)?;
        self.techniques.advance_balls(r, fx, modifier, quality)?;
        self.techniques.draw_hell(r, fx)?;
        self.techniques.advance_rave(r, fx, world, modifier)?;
        self.techniques
            .advance_stand_alone(r, fx, world, modifier)?;
        self.techniques
            .advance_outrage(r, fx, world, map, objects)?;
        self.techniques
            .advance_hop(r, world, modifier, map, objects)?;
        self.techniques.advance_cast_armor(r)?;
        self.techniques.advance_wave_area(r, fx, modifier, world)?;
        self.techniques.advance_bead(r, fx, modifier, world)?;
        self.techniques.advance_charge(r, fx, modifier, world)?;
        self.techniques.advance_blood(r, modifier, world)?;
        self.techniques.advance_vane(r, fx, modifier, world)?;
        self.techniques.advance_gore(r, fx, modifier, world)?;
        self.techniques
            .advance_hundred(quality, r, fx, modifier, world)?;
        self.techniques.advance_ashen(r, fx, modifier, world)?;
        self.techniques
            .advance_guard(r, fx, modifier, self.job.input_state.weapon_kind, world)?;
        self.techniques
            .emit(r, world, modifier, self.job.input_state.weapon_kind)?;

        Ok(())
    }
}
