//! 鬼剑士的状态校验、旧段退出和过房。请求确认留在角色层。
use crate::character::casting::args::{CASTING};
use crate::character::state::CastingStyle;
use crate::jobs::constants::swordman as skill_id;
use super::{Swordman, state::{GrandWavePhase, SwordmanState}};
use crate::{
    character::{
        StateRequest, player_skill_environment::PlayerSkillEnvironment, runtime::CharacterRuntime,
        state::CharacterState,
    },
    global::object::GetState,
    jobs::player::PlayerEffects,
};
use crate::{global::skill::{GetSkill,GetSkillLevel}, skill::CoolTimeRequest};
use crate::character::equipment_effects::{AuraActor,AuraChanges};

use crate::jobs::constants::swordman::DARK_AURA;

impl Swordman {
    /// 77DA7F 调完公共技能接收后，77DAE3..77DAEF 对里鬼的每次使用清除取消残影。
    pub(in crate::jobs) fn after_skill_use(&self, index: i32, fx: &mut PlayerEffects) {
        if index == skill_id::WEAPON_COMBO {
            fx.body.clear_cancel();
        }
    }

    /// 空中连斩是已有跳攻的追加段，独立技能可用时让出快捷入口。
    pub(in crate::jobs) fn airborne_follow_up(&self,id:i32)->bool {
        id==super::techniques::AIR_CHAIN_SLASH
    }

    /// 预筛只要求有效等级。死亡、范围和阵营仍在扫描时复核。
    pub(in crate::jobs) fn has_dark_aura(&self,r:&CharacterRuntime)->bool {
        GetSkillLevel(&r.skills,DARK_AURA)>0
    }

    /// 按原顺序登记波动眼、沼泽、杀意波动及恐惧光环，扫描时沿用本角色的修正链。
    pub(in crate::jobs) fn advance_auras(&mut self,r:&mut CharacterRuntime,
        env:&mut PlayerSkillEnvironment,now:i32,owner:AuraActor,actors:&[AuraActor],changes:&mut AuraChanges) {
        self.techniques.eye.scan(now,owner,actors,changes);
        self.techniques.scan_swamp(now,owner,actors,changes);
        super::techniques::asura::scan_dot_area(r,now,owner,actors,changes);
        self.techniques.dark_aura.advance(GetSkill(&r.skills,DARK_AURA),env,now,owner,actors,changes);
    }
}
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
            c.skill == super::techniques::asura::WAVE_MARK && c.phase == crate::character::state::CastingPhase::Preparing
        }) {
            r.skills.start_cool_time(
                super::techniques::asura::WAVE_MARK,
                CoolTimeRequest::standard(-1, r.resources.now_ms),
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
        // 首次因受击进入格挡不沿用被覆盖的手动格挡请求，手动格挡内部受击换段则保留。
        let automatic = state.job::<SwordmanState>() == Some(SwordmanState::Guard)
            && state != previous && request.arguments.first() == Some(&super::techniques::guard::BLOCKED);
        self.techniques.retain_charge((!automatic).then_some(state));
        // 7930A0、792EE0 在离开整套动作时结算。799C19、793B1B 区分松手与出手前中断。
        let ending = match previous.job::<SwordmanState>() {
            Some(SwordmanState::GrandWave)
                if self.techniques.grand.phase != GrandWavePhase::Release
                    && (state != previous || request.arguments.first() == Some(&GrandWavePhase::Release.native_code())) =>
            {
                Some(skill_id::GRAND_WAVE)
            }
            Some(SwordmanState::TripleSlash) if state != previous => Some(skill_id::TRIPLE_SLASH),
            Some(SwordmanState::RapidMoveSlash) if state != previous => Some(skill_id::RAPID_MOVE_SLASH),
            _ if previous == CharacterState::NormalAttack
                && state != previous
                && self.techniques.finish_combo(r) =>
            {
                Some(skill_id::WEAPON_COMBO)
            }
            _ => None,
        };
        if let Some(index) = ending {
            let level = GetSkillLevel(&r.skills, index);
            if level > 0 {
                r.skills.start_cool_time(
                    index,
                    CoolTimeRequest::standard(level, r.resources.now_ms),
                    Some(&mut env.owner()),
                )?;
            }
        }
        // 793BAD 连段不摘除上一段的月光斩，离开状态 42 才同时摘除三层。
        // 793196 波动爆发转入出手段时保留两层动画和霸体，离开状态 10 才清除。
        let release_wave = state == CharacterState::Casting
            && request.arguments.as_slice() == [CASTING]
            && r.casting
                .is_some_and(|c| c.item_style == CastingStyle::Normal && c.skill == skill_id::RELEASE_WAVE);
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
            .is_some_and(|c| c.skill == skill_id::WAVE_SPIN_AREA && c.item_style == CastingStyle::Normal)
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

impl Swordman {
    /// 5A6410 只有三段斩的第三段满足装备给定的连段条件。
    pub(in crate::jobs) fn equipment_combo(
        &self,
        r: &CharacterRuntime,
    ) -> Option<crate::character::equipment_effects::attack::Combo> {
        (GetState(&r.action).job::<SwordmanState>() == Some(SwordmanState::TripleSlash)
            && self.techniques.phase == super::techniques::TRIPLE_THIRD)
            .then_some(crate::character::equipment_effects::attack::Combo::TripleSlash)
    }

    /// 重放 05h 的鬼影闪第二段只在旧动作相同且本房碰撞图已经就绪时落点。
    pub(in crate::jobs) fn prepare_movement(
        &mut self,
        r: &CharacterRuntime,
        request: &StateRequest,
        objects: &crate::passive_object::ObjectWorld,
        map: &crate::world::CNRDMap,
        modifier: &mut crate::skill::SkillModifierChain,
    ) {
        if request.state.job::<SwordmanState>() == Some(SwordmanState::GhostStepSlash)
            && request.arguments == [super::techniques::ghost::GHOST_RELEASE]
            && GetState(&r.action) == request.state
        {
            self.techniques
                .prepare_slash_move(r, objects, Some(map), modifier);
        }
    }
}
