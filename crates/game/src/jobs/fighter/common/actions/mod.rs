//! CNFighter 的原职业状态入口，主体、附层、移动和命中均共用活动角色实例。
use crate::jobs::constants::fighter as skill_id;
use crate::global::object::{GetState, GetZPos};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{
    FighterState, common::{lift_upper, single_kick::{self, SingleKick}}, dash_punch::{self, DashPunch},
};
use crate::{
    character::{
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillControl,
        player_skill_environment::PlayerSkillEnvironment,
        state::{CharacterState, PauseKind},
    },
    jobs::{
        basic,
        melee::MeleeEnd,
        player::{EffectAnimation, PlayerEffects},
    },
    skill::SkillModifierChain,
};
use anyhow::Result;
use dnf_pvf::Archive;

pub(in crate::jobs) struct Fighter {
    pub(in crate::jobs) strikes: super::strikes::Strikes,
    pub(in crate::jobs) brawler_strikes: super::brawler_strikes::BrawlerStrikes,
    pub(super) provocation: super::brawler::Provocation,
    pub(super) awaiting_tiger: bool,
    pub(super) pending_taunt: Option<super::brawler::Taunt>,
    pub(in crate::jobs) double_throw: super::brawler::DoubleThrow,
    pub(in crate::jobs) blood: super::brawler::Blood,
    pub(in crate::jobs) venom: super::brawler_venom::Venom,
    pub(in crate::jobs) striker: super::striker::Striker,
    pub(in crate::jobs) combo: super::striker_combo::StrikerCombo,
    pub(in crate::jobs) strongest: super::strongest::StrongestLowKick,
    pub(in crate::jobs) status: super::striker_status::StrikerStatus,
    pub(in crate::jobs) grappler: super::grappler::strikes::Strikes,
    pub(in crate::jobs) suplex: super::throw::Suplex,
    pub(in crate::jobs) projectiles: super::projectiles::Projectiles,
    pub(in crate::jobs) illusions: super::illusion::Pending,
    pub(in crate::jobs) flower: super::nen_flower::NenFlower,
    pub(in crate::jobs) aura: super::nen_aura::NenAura,
    single_kick: SingleKick,
    crouch: super::crouch::Crouch,
    dash_punch: DashPunch,
    definite_equipment: String,
    definite_active: bool,
    strong_equipment: String,
    gang_layer: usize,
    strong_active: bool,
    whirl: super::whirl::WhirlwindKick,
}

impl Fighter {
    pub(in crate::jobs) const MELEE_EFFECTS: &[&str] = single_kick::EFFECTS;

    /// 6DCCBE、6E93D9 与 6EAC7D 先查上勾拳，再查前踢。疾风追击和柔化仍走原允许表。
    pub(in crate::jobs) fn process_ground(
        control: &CommonActionControl,
        input: &mut impl crate::character::skill_control::PlayerSkillInput,
        queue: &mut crate::character::StateRequestQueue,
    ) -> Result<bool> {
        let cancel = control.controlling && control.pause_kind != PauseKind::Full
            && (control.state == CharacterState::DashAttack
                || super::striker_status::shift_state(control.state)
                || control.state.job::<FighterState>() == Some(FighterState::DashAfterDash));
        if !basic::ground_skill_allowed(control) && !cancel {
            return Ok(false);
        }
        Ok(lift_upper::checkExecutableSkill_LiftUpper(input, queue)?
            || single_kick::checkExecutableSkill_SingleKick(input, queue)?)
    }

    /// 6ECAAC 前踢在主体完成时回站立，打断和同状态重入都要解除旧附层。
    pub(in crate::jobs) fn melee_end(&self, state: CharacterState) -> Option<MeleeEnd> {
        (state.job::<FighterState>() == Some(FighterState::SingleKick)).then_some(MeleeEnd::Standing)
    }

    /// 依原顺序登记动作、攻击与附层，保留近战槽相对起点。
    pub(in crate::jobs) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        melee_start: usize,
    ) -> Result<Self> {
        let single_kick = SingleKick::load(pvf, r)?;
        crate::character::casting::Casting::load_pair(pvf, r, 2)?;
        let now = r.resources.now_ms;
        let dash_punch = DashPunch::load(pvf, r, effects, melee_start)?;
        let whirl = super::whirl::WhirlwindKick::load(pvf,r,effects,melee_start)?;
        let strong_equipment =
            r.resources
                .motions
                .temporary_equipment
                .cache(pvf, super::buff::STRONG_EQUIPMENT, 1)?;
        let gang_layer = effects.len() - melee_start;
        let path = "character/fighter/effect/animation/gangcast.ani";
        effects.push(EffectAnimation::cached(pvf, path, 1, now)?);
        Ok(Self {
            flower: super::nen_flower::NenFlower::load(pvf, r, effects, melee_start)?,
            aura: super::nen_aura::NenAura::load(pvf, r, effects, melee_start)?,
            crouch: super::crouch::Crouch::load(pvf, r)?,
            strikes: super::strikes::Strikes::load(pvf, r, effects, melee_start)?,
            brawler_strikes: super::brawler_strikes::BrawlerStrikes::load(pvf, r, effects, melee_start)?,
            illusions: Default::default(),
            provocation: super::brawler::Provocation::load(pvf)?,
            awaiting_tiger: false,
            pending_taunt: None,
            double_throw: Default::default(),
            blood: super::brawler::Blood::load(pvf)?,
            venom: super::brawler_venom::Venom::load(pvf, r, effects, melee_start)?,
            striker: super::striker::Striker::load(pvf, r, effects, melee_start)?,
            combo: super::striker_combo::StrikerCombo::load(pvf, r, effects, melee_start)?,
            strongest: super::strongest::StrongestLowKick::load(pvf, r, effects, melee_start)?,
            status: super::striker_status::StrikerStatus::load(pvf, effects, melee_start, now)?,
            grappler: super::grappler::strikes::Strikes::load(pvf, r, effects, melee_start)?,
            suplex: super::throw::Suplex::load(pvf, r, effects, melee_start)?,
            projectiles: super::projectiles::Projectiles::load(pvf, r, effects, melee_start)?,
            single_kick,
            dash_punch,
            definite_equipment: r.resources.motions.temporary_equipment.cache(
                pvf, "equipment/character/fighter/custom/definitegrab.equ", 1,
            )?,
            definite_active: false,
            strong_equipment,
            gang_layer,
            strong_active: false,
            whirl,
        })
    }

    /// 6E9489 按 FE800C 的顺序匹配第三组投掷动作，6E9679 再检查念气环绕。
    fn request_casting(
        &self,
        input: &mut (impl crate::character::skill_control::PlayerSkillInput
            + crate::character::skill_control::CastingSkillValues),
        queue: &mut crate::character::StateRequestQueue,
    ) -> Result<bool> {
        use crate::character::{casting::Casting, skill_use::SkillUseOptions};
        for id in [
            super::illusion::SKILL,
            skill_id::EXPLOSION,
            skill_id::SAJAHU,
            skill_id::GUARD,
            skill_id::LIGHT_TOLERANCE_UP,
            skill_id::LIGHT_ENCHANT_WEAPON,
            skill_id::ATTACK_SPEED_UP,
            skill_id::SPIRAL,
        ] {
            if input.match_skill(id)?.is_none()
                || id == skill_id::SPIRAL && self.aura.full(input.static_skill_data(id, 2)?)
                || !input.use_skill(id, SkillUseOptions::STANDARD)?
            {
                continue;
            }
            let column = i32::from(matches!(id, skill_id::EXPLOSION | skill_id::SPIRAL));
            let mut args = Casting::arguments(
                id, input.casting_time(id)?, input.static_skill_data(id, column)?, 2,
            ).to_vec();
            if matches!(id, skill_id::LIGHT_TOLERANCE_UP | skill_id::LIGHT_ENCHANT_WEAPON | skill_id::ATTACK_SPEED_UP) {
                args.extend([1000, 1000, input.static_skill_data(id, 1)? / 2]);
            }
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::Casting,
                args,
                1,
                true,
            ));
        }
        Ok(false)
    }

    /// 前序技能未提交时才检查抓取和冲撞。二者都沿用原发动键组，释放不再扣费。
    pub(in crate::jobs) fn process(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut crate::character::StateRequestQueue,
        held: &std::collections::BTreeSet<i32>,
        resources: &crate::character::runtime_resources::CharacterResources,
        commands: crate::character::actions::CommonCommandMatches,
    ) -> Result<bool> {
        Ok(self.process_actions(control, resources.input_directions[1], input, queue)?
            || self.suplex.holds.process(control, input, queue, held, resources, commands)?
            || self.grappler.process(control, input, queue, held, resources)?)
    }

    /// 6EAF33 经共同输入、扣费和状态队列；强制崩拳仍由 DCEC58 中的九十三控制允许位。
    fn process_actions(
        &mut self,
        control: &CommonActionControl,
        vertical: MovementDirection,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut crate::character::StateRequestQueue,
    ) -> Result<bool> {
        if !control.controlling || control.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        if super::striker::Striker::shoulder_input(control, input, queue)? {
            return Ok(true);
        }
        if matches!(control.state,CharacterState::Standing|CharacterState::Running) {
            if basic::request_skill(input, queue, super::crouch::SKILL,
                CharacterState::for_job(FighterState::Crouch), &[])? || self.request_casting(input, queue)?
                || self.flower.request(input, queue)? {
                return Ok(true);
            }
            // 6EAB96 的 FE7FD4 表，弱点感知位于涂毒和双重投掷之间。
            for skill in [super::buff::SUPER_ARMOR, super::buff::STRONG_FIST, super::brawler::POISON, super::striker_status::AIM]
                .into_iter().chain(super::brawler::BUFFS.into_iter().filter(|&s| s != super::brawler::POISON))
                .chain([super::grappler::DEFINITE, super::nen_aura::WHITE_TIGER, super::striker_status::SHIFT]) {
                if basic::request_skill(input,queue,skill,CharacterState::Buff,&[skill])? {
                    return Ok(true);
                }
            }
        }
        if self.strongest.process(control, input, queue)?
            || self.strikes.process(control, input, queue, vertical)?
            || super::brawler_strikes::BrawlerStrikes::process(control, input, queue)?
            || self.venom.process(control, input, queue)?
            || super::striker::Striker::close_input(control, input, queue)?
            || super::throw::Suplex::process(control, input, queue)?
            || self.projectiles.process(control, input, queue)? {
            return Ok(true);
        }
        if super::whirl::WhirlwindKick::process(control,input,queue)? {return Ok(true);}
        if self.combo.process(control, input, queue)? {return Ok(true);}
        dash_punch::checkExecutableSkill_DashPunch(control, input, queue)
    }
    /// 6DC670 从旋风腿起跳点、升龙拳阶段或实际高度得到地空条件。
    pub(in crate::jobs) fn prepare_shift(&self, r: &mut CharacterRuntime) -> Result<()> {
        let ground = match GetState(&r.action).job::<FighterState>() {
            Some(FighterState::WhirlwindKick) => self.whirl.from_ground,
            Some(FighterState::RisingUpper) => self.combo.rising_start(),
            _ => GetZPos(r) <= 0,
        };
        self.status.prepare_shift(r, ground)
    }

    /// 6F8F10 正常成功后启用缓存；原 +104 的 GangCast 不在回到站立时立即撤下。
    pub(in crate::jobs) fn finish_buff(
        &mut self,
        id: i32,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        world: &crate::passive_object::ObjectWorld,
    ) -> Result<()> {
        if id == super::nen_aura::WHITE_TIGER {
            return self.begin_tiger(r, modifier, world);
        }
        if id == super::grappler::DEFINITE {
            r.resources.motions.temporary_equipment.activate(&self.definite_equipment, true)?;
            self.definite_active = true;
            return effects.attach_persistent_melee(r, self.gang_layer);
        }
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
    pub(in crate::jobs) fn advance_lifecycle(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        effects: &mut PlayerEffects,
        particles: &mut crate::particle_scene::ParticleScene,
        world: &mut crate::passive_object::ObjectWorld,
    ) -> Result<()> {
        // 6E2BE6 由附加对象有效位卸下手部装备。解除时不改强拳自己的倍率。
        if self.definite_active && !r.common_skills.active(super::grappler::DEFINITE) {
            r.resources.motions.temporary_equipment.activate(&self.definite_equipment, false)?;
            self.definite_active = false;
        }
        self.refresh_attack_scale(r);
        if self.strong_active && !r.common_skills.active(super::buff::STRONG_FIST) {
            r.resources
                .motions
                .temporary_equipment
                .activate(&self.strong_equipment, false)?;
            r.resources.class_hit_scale = 1.;
            self.strong_active = false;
        }
        self.status.advance(r, env, effects, particles, world)
    }

    /// 6D9160 安装ATK即查询有效位；只撤销本次倍率，EQU仍由6E2BB0更新阶段统一撤下。
    pub(in crate::jobs) fn refresh_attack_scale(&self, r: &mut CharacterRuntime) {
        if self.strong_active && !r.common_skills.active(super::buff::STRONG_FIST) {
            r.resources.class_hit_scale = 1.;
        }
    }

    /// 按职业枚举识别，其他职业同号状态不得进入 CNFighter。
    pub(in crate::jobs) fn handles(&self, state: CharacterState) -> bool {
        self.melee_end(state).is_some() || Self::handles_action(state)
    }

    /// 这些状态在职业退出阶段执行清理。前踢与其余初始近战保留后续统一清理时点。
    fn handles_action(state: CharacterState) -> bool {
        matches!(state.job::<FighterState>(), Some(FighterState::DashPunch | FighterState::NenFlower))
            || super::whirl::WhirlwindKick::handles(state)
            || super::crouch::Crouch::handles(state)
            || super::strikes::Strikes::handles(state)
            || super::brawler_strikes::BrawlerStrikes::handles(state)
            || super::brawler_venom::Venom::handles(state)
            || super::striker::Striker::handles(state)
            || super::striker_combo::StrikerCombo::handles(state)
            || super::strongest::StrongestLowKick::handles(state)
            || super::grappler::strikes::Strikes::handles(state)
            || super::throw::Suplex::handles(state)
    }

    /// 旋风腿原更新位于职业输入之前，不能放到崩拳首帧移动的输入后位置。
    pub(in crate::jobs) fn advance_periodic(&mut self,r:&mut CharacterRuntime,effects:&mut PlayerEffects,commands:crate::character::actions::CommonCommandMatches,modifier:&mut SkillModifierChain)->Result<()> {
        self.brawler_strikes.refresh_bonus(r,modifier);
        self.combo.advance(r, effects, commands, modifier)?;
        self.venom.press_attack(commands.attack);
        self.crouch.advance(r, commands);
        self.whirl.advance(r,effects,commands.jump)
    }

    /// 已由 handles 认领的职业动作按原优先级解释参数。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut crate::passive_object::ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        if self.melee_end(request.state).is_some() {
            return self.single_kick.onSetState_SingleKick(r, request, modifier, effects);
        }
        if request.state.job::<FighterState>() == Some(FighterState::NenFlower) {
            return self.flower.enter(r, request, modifier, effects, quality);
        }
        if super::crouch::Crouch::handles(request.state) {
            return self.crouch.enter(r, request, modifier);
        }
        if super::strikes::Strikes::handles(request.state) {
            return self.strikes.enter(r, request, modifier, effects);
        }
        if super::brawler_strikes::BrawlerStrikes::handles(request.state) {
            return self.brawler_strikes.enter(r, request, modifier, effects);
        }
        if super::brawler_venom::Venom::handles(request.state) {
            return self.venom.enter(r, request, modifier, effects, quality);
        }
        if super::striker::Striker::handles(request.state) {
            return self.striker.enter(r, request, modifier, effects);
        }
        if super::striker_combo::StrikerCombo::handles(request.state) {
            return self.combo.enter(r, request, modifier, effects, quality);
        }
        if super::strongest::StrongestLowKick::handles(request.state) {
            return self.strongest.enter(r, request, modifier, effects, quality);
        }
        if super::grappler::strikes::Strikes::handles(request.state) {
            return self.grappler.enter(r, request, modifier, effects);
        }
        if super::throw::Suplex::handles(request.state) {
            return self.suplex.enter(r, request, modifier, effects, world, quality);
        }
        if super::whirl::WhirlwindKick::handles(request.state) {
            return self.whirl.enter(r,request,modifier,effects);
        }
        self.dash_punch.onSetState_DashPunch(r, request, modifier, effects)
    }

    /// 先处理抓取维持，街霸的动作抢占本次位移推进。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        self.grappler.advance(r)?;
        if super::brawler_strikes::BrawlerStrikes::handles(GetState(&r.action)) {
            return self.brawler_strikes.advance(r, modifier);
        }
        self.dash_punch.onProc_DashPunch(r, modifier)
    }

    /// 6DF460 在现有 +268 通知位置交付一次命中反馈。
    pub(in crate::jobs) fn hit(
        &mut self,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
        stuck: bool,
        world: &mut crate::passive_object::ObjectWorld,
    ) -> Result<()> {
        self.grappler.hit(r, stuck)?;
        if super::whirl::WhirlwindKick::handles(GetState(&r.action)) {
            super::whirl::WhirlwindKick::hit(r);
            return Ok(());
        }
        if super::strikes::Strikes::handles(GetState(&r.action)) {
            return self.strikes.hit(r, stuck, world);
        }
        if super::striker_combo::StrikerCombo::handles(GetState(&r.action)) {
            return self.combo.hit(r, effects, stuck);
        }
        if super::strongest::StrongestLowKick::handles(GetState(&r.action)) {
            return self.strongest.hit(r, effects, stuck, world);
        }
        self.dash_punch.onAttack_DashPunch(r, effects, stuck)
    }

    /// 6ED82B 的三个原缓存层在离开状态时全部撤下，缓存本身保留供下次发动。
    pub(in crate::jobs) fn leave(&mut self, r: &mut CharacterRuntime, effects: &mut PlayerEffects,
        state: CharacterState, env: &mut crate::character::player_skill_environment::PlayerSkillEnvironment) -> Result<()> {
        if super::throw::Suplex::handles(GetState(&r.action)) {
            if GetState(&r.action).job::<FighterState>() == Some(FighterState::TryGrab)
                && let Some(images) = &mut effects.frame_afterimages { images.endCreateSpectrum(); }
            self.suplex.holds.throw_cooldown(r,env,state)?;
            self.suplex.leave(r,state,effects)?;
        }
        if super::grappler::strikes::Strikes::handles(GetState(&r.action)) {
            self.grappler.leave(r, state, effects)?;
        }
        self.strikes.leave(r, state, env)?;
        self.brawler_strikes.leave(r, &mut env.modifier);
        self.venom.leave(r, state, &mut env.modifier)?;
        if super::striker_combo::StrikerCombo::handles(GetState(&r.action)) {
            self.combo.leave(r, effects, state, &mut env.modifier)?;
        }
        if super::strongest::StrongestLowKick::handles(GetState(&r.action)) {
            self.strongest.leave(r, effects, state)?;
        }
        self.striker.leave();
        self.crouch.leave(r, &mut env.modifier)?;
        self.status.leave(r, effects, state, env)?;
        if super::whirl::WhirlwindKick::handles(GetState(&r.action)) {
            self.whirl.leave(r, state);
        }
        // 6EDA89 只有整套追击结束才统一撤下四段缓存。
        // 6ED6B9→6ED7BB 仅在实际离开 42 时卸下闪电之舞的首踢层。
        // 6ED87B 纷影连环踢从转身到末拳保留 +3714..371C。
        let continuing = state == GetState(&r.action)
            && (matches!(
                state.job::<FighterState>(),
                Some(FighterState::DashAfterDash | FighterState::LightningDance)
            ) || self.combo.keeping_turn(GetState(&r.action)));
        if !continuing
            && (Self::handles_action(GetState(&r.action))
                || GetState(&r.action) == CharacterState::Casting)
        {
            effects.clear_phase();
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "actions_test.rs"]
mod tests;
