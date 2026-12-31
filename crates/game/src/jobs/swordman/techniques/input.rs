//! 按原始职业优先顺序匹配按键、强制取消与续段。
use crate::character::casting::args::{CAST, FIXED, NORMAL, PREPARING};
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::BACKSTEP_CUTTER;

use super::*;

impl Techniques {
    /// 56B360 只匹配一次。原键组随成功入队的动作保留，消费或入队失败不替换仍在等待的键组。
    pub(super) fn request_held_skill(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        skill: i32,
        state: State,
        args: &[i32],
    ) -> Result<bool> {
        let mut keys = ChargeInput::default();
        let action = Action::for_job(state);
        if !keys.matched(input, skill)?
            || !basic::request_matched_skill(input, queue, skill, action, args)?
        {
            return Ok(false);
        }
        self.charge_input = keys;
        self.charge_owner = Some(action);
        Ok(true)
    }

    /// 格挡受击后会回到准备段，破军等也会原状态换段。只在动作被替换、打断或离图时撤销键组。
    pub(in crate::jobs::swordman) fn retain_charge(&mut self, next: Option<Action>) {
        if self.charge_owner != next {
            self.charge_input.clear();
            self.charge_owner = None;
        }
    }

    /// 78C5FE 至 7900EB 的控制端分派。追加拔刀和上挑只提交状态，不能再次扣 MP。
    pub(crate) fn process(
        &mut self,
        c: &CommonActionControl,
        attack: SwordmanAttackState,
        kind: SwordmanWeapon,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &mut CharacterResources,
        fx: &mut PlayerEffects,
        attack_pressed: bool,
        hp:i32, hp_scale:f64, max_hp:i32, common:&crate::jobs::common::CommonSkills,
    ) -> Result<bool> {
        if self.charge_owner.is_some() && self.charge_owner != Some(c.state) {
            self.retain_charge(queue.getSendState());
        }
        self.advance(c, kind, res, fx)?;
        if c.state.job::<State>() == Some(State::Wave) {
            return self.wave_step(c,res,fx,queue);
        }
        if c.state.job::<State>() == Some(State::IllusionSlash) {
            return self.illusion_step(c, kind, res, input, queue, fx, attack_pressed);
        }
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let state = c.state;
        let finished = res.motions.motion_snapshot().is_some_and(|m| m.finished);
        if state.job::<State>() == Some(State::ShockWaveArea) {
            self.wave_area.shock_step(queue,res.now_ms,finished);
            return Ok(true);
        }
        if state == Action::Casting && self.wave_area.spinning() {
            self.wave_area.presses(input, attack_pressed)?;
            return Ok(true);
        }
        if state.job::<State>().is_some_and(wave_eye::handles) {
            self.eye.step(state, finished, queue);
            return Ok(true);
        }
        if self.kalla_attack(c,queue,common,attack_pressed) {return Ok(true);}
        if self.ghost_step(c,input,queue,held,res,finished,common)? {return Ok(true);}
        if Self::handles(state) {
            match state.job::<State>().unwrap() {
                state if hundred::handles(state) => {
                    if finished {
                        let next = self.hundred.next(state);
                        AddSetStatePacketActiveObject(queue, next, vec![], 0, true);
                    }
                    return Ok(true);
                }
                State::StandAloneWave if self.phase == STAND_ALONE_INPUT => {
                    if finished || ((input.match_skill(skill_id::STAND_ALONE_WAVE)?.is_some() || attack_pressed)
                        && ChargeTime::elapsed(res) >= self.stand_alone.minimum)
                    {
                        AddSetStatePacketActiveObject(
                            queue,
                            state,
                            vec![STAND_ALONE_SLASH, self.stand_alone.weight],
                            0,
                            true,
                        );
                    }
                    return Ok(true);
                }
                State::BloodyRave if self.phase == rave::INHALE => {
                    let down = self.charge_input.held(input, held, res);
                    let age = rave::inhale_time(res);
                    if hp <= 1 || age >= self.rave.maximum || (!down && age >= self.rave.minimum) {
                        AddSetStatePacketActiveObject(queue, state, vec![rave::SLASH], 0, true);
                    }
                    return Ok(true);
                }
                State::OutRageBreak if self.phase == outrage::LEAP => {
                    if finished {
                        AddSetStatePacketActiveObject(queue, state, vec![outrage::SMASH], 0, true);
                    }
                    return Ok(true);
                }
                State::GrandWave => {
                    let down = self.charge_input.held(input, held, res);
                    let learned = GetSkillLevel(input.skills, skill_id::GRAND_WAVE_CHARGE) > 0;
                    return self.grand_step(c, res, down, learned, queue);
                }
                State::BloodLust if self.grab.upper() => {
                    if self.grab.blood_done(res) {
                        AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                    }
                    return Ok(true);
                }
                State::VaneSlash if self.grab.upper() => return Ok(true),
                State::MoonlightSlash => {
                    if self.can_continue_moonlight(input.skills)
                        && (input.match_skill(skill_id::MOONLIGHT_SLASH)?.is_some() || attack_pressed)
                        && c.animation_frame >= 3
                    {
                        AddSetStatePacketActiveObject(queue, state, vec![self.phase + 1], 1, true);
                        return Ok(true);
                    }
                }
                State::HopSmash => {
                    return self.hop.step(c, res, self.charge_input.held(input, held, res), queue);
                }
                State::AshenFork => return Ok(true),
                State::RapidMoveSlash => {
                    self.rapid(c, finished, res, input, queue)?;
                    return Ok(true);
                }
                State::Guard => {
                    if self.phase == guard::READY
                        && res.GetStateTimer() >= self.guard.duration
                        && !self.charge_input.held(input, held, res)
                    {
                        AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
                    }
                    return Ok(true);
                }
                State::TripleSlash => {
                    if Self::triple(input, queue, self.phase + 1)? {
                        return Ok(true);
                    }
                }
                State::MomentarySlash if self.phase == MOMENTARY_INPUT && c.animation_frame >= 8 => {
                    let mut v = Values {
                        skills: input.skills,
                        modifier: &mut input.environment.modifier,
                    };
                    if v.unlocked(kind, &[(Katana, 2), (LightSword, 3)])
                        && (input.match_skill(skill_id::MOMENTARY_SLASH)?.is_some() || attack_pressed)
                    {
                        AddSetStatePacketActiveObject(queue, state, vec![MOMENTARY_FOLLOW_UP], 1, true);
                        return Ok(true);
                    }
                }
                State::ChargeCrash => {
                    let down = self.charge_input.held(input, held, res);
                    match self.phase {
                        charge_crash::DASH if finished => {
                            AddSetStatePacketActiveObject(queue, state, vec![charge_crash::UPPER, 0], 0, true);
                            return Ok(true);
                        }
                        charge_crash::UPPER if finished && down => {
                            let mut v = Values {
                                skills: input.skills,
                                modifier: &mut input.environment.modifier,
                            };
                            if v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]) {
                                AddSetStatePacketActiveObject(queue, state, vec![charge_crash::CHARGE], 1, true);
                                return Ok(true);
                            }
                        }
                        charge_crash::CHARGE => {
                            if let Some(elapsed) = self.charge_time.release_at_limit(res, down) {
                                AddSetStatePacketActiveObject(
                                    queue,
                                    state,
                                    vec![charge_crash::DOWN, elapsed],
                                    1,
                                    true,
                                );
                            }
                            return Ok(true);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            if finished {
                AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
            }
            return Ok(true);
        }
        if state == Action::Jump
            && c.jump_phase == crate::character::state::JumpPhase::Airborne
            && self.loaded.contains(&skill_id::ASHEN_FORK)
            && basic::request_skill(input, queue, skill_id::ASHEN_FORK, Action::for_job(State::AshenFork), &[])?
        {
            return Ok(true);
        }
        if state == Action::Jump
            && c.jump_phase == crate::character::state::JumpPhase::Airborne
            && self.loaded.contains(&AIR_CHAIN_SLASH)
        {
            let next = i32::from(self.airborne == Some(0));
            if basic::request_skill(input, queue, AIR_CHAIN_SLASH, Action::JumpAttack, &[AIR_CHAIN_SLASH, next])? {
                return Ok(true);
            }
        }
        // 79022C 在后跳未用尽空中攻击次数时匹配 49，启用位由 782170 的职业入口设置。
        if state == Action::Jump
            && c.jump_attack_count < c.jump_attack_limit
            && GetSkill(input.skills, BACKSTEP_CUTTER).is_some_and(|s| s.level > 0 && s.IsCommandEnable())
            && basic::request_skill(input, queue, skill_id::BACKSTEP_CUTTER, Action::JumpAttack, &[skill_id::BACKSTEP_CUTTER])?
        {
            return Ok(true);
        }
        // 78E1E6..78E21F 指令和快捷键共用 56B360、消耗和状态 29 的提交。
        if state == Action::DashAttack {
            return basic::request_skill(
                input, queue, skill_id::DASH_ATTACK_MULTI_HIT, Action::for_job(State::DashAttackMultiHit), &[],
            );
        }
        if matches!(state, Action::Standing | Action::Running | Action::Knockback)
            && self.loaded.contains(&skill_id::STAND_ALONE_WAVE)
            && stand_alone_wave::ready(common, input.skills, &mut input.environment.modifier)
            && basic::request_skill(input, queue, skill_id::STAND_ALONE_WAVE, Action::for_job(State::StandAloneWave), &[STAND_ALONE_INPUT])?
        {
            return Ok(true);
        }
        if !basic::ground_skill_allowed(c) {
            return Ok(false);
        }
        if self.loaded.contains(&skill_id::REFLECT_GUARD) && common.wave_mark_count()>0
            && basic::request_skill(input,queue,skill_id::REFLECT_GUARD,Action::for_job(State::ReflectGuard),&[])? {
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::GUARD_SKILL)
            && self.request_held_skill(
                input,
                queue,
                skill_id::GUARD_SKILL,
                State::Guard,
                &[guard::READY, 0, guard::NORMAL_BLOCK, GetDirection(res) as i32],
            )?
        {
            return Ok(true);
        }
        // 78C554 仅站立和跑动查询自动格挡，早于三段斩。
        let can_buff = matches!(state, Action::Standing | Action::Running);
        if can_buff && self.request_wave_area(input,queue,common,res)? {return Ok(true);}
        if self.request_ghost(can_buff,input,queue,common)? {return Ok(true);}
        if can_buff && self.request_wave_toggle(input, queue, common, res.now_ms)? {
            return Ok(true);
        }
        let auto = crate::jobs::swordman::buff::AUTO_GUARD;
        if can_buff && basic::request_skill(input, queue, auto, Action::Buff, &[auto])? {
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::TRIPLE_SLASH) && Self::triple(input, queue, 0)? {
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::MOMENTARY_SLASH)
            && state != Action::NormalAttack
            && basic::request_skill(input, queue, skill_id::MOMENTARY_SLASH, Action::for_job(State::MomentarySlash), &[])?
        {
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::BLOOD_BLAST) && self.request_blood_cast(skill_id::BLOOD_BLAST,input,queue,common,res.now_ms,hp)? {
            return Ok(true);
        }
        if can_buff && self.loaded.contains(&skill_id::WAVE_EYE) && self.eye.request(input, queue, common)? {
            return Ok(true);
        }
        for skill in [skill_id::NORMAL_WAVE, skill_id::ICE_WAVE, skill_id::FIRE_WAVE] {
            if common.active(skill_id::WAVE_EYE) {
                if self.loaded.contains(&skill) && self.eye.request_wave(skill,input,queue)? {
                    return Ok(true);
                }
                continue;
            }
            if self.loaded.contains(&skill)
                && basic::request_skill(
                    input,
                    queue,
                    skill,
                    Action::for_job(State::Wave),
                    &[skill],
                )?
            {
                return Ok(true);
            }
        }
        // 7900EB 还允许普通攻击取消，77D0D0 由被动 54 控制开放窗口。
        if self.loaded.contains(&skill_id::GRAB_BLAST_BLOOD)
            && basic::request_skill(input, queue, skill_id::GRAB_BLAST_BLOOD, Action::for_job(State::BloodLust), &[vane::TRY_GRAB, skill_id::GRAB_BLAST_BLOOD])? {
            return Ok(true);
        }
        if can_buff && self.loaded.contains(&skill_id::GRAND_WAVE)
            && self.request_held_skill(input, queue, skill_id::GRAND_WAVE, State::GrandWave, &[GrandWavePhase::Preparing.native_code(), 0])? {
            return Ok(true);
        }
        if can_buff {
            if self.loaded.contains(&skill_id::SACRIFICE) && input.match_skill(skill_id::SACRIFICE)?.is_some(){
                let mut v=Values{skills:input.skills,modifier:&mut input.environment.modifier};
                let args=sacrifice::args(&mut v);
                if hp > sacrifice::cost(&mut v, max_hp) && basic::request_matched_skill(input,queue,skill_id::SACRIFICE,Action::Casting,&args)? {return Ok(true);}
            }
            for id in [skill_id::DIE_HARD,skill_id::FRENZY] {
                if self.loaded.contains(&id) && self.request_blood_cast(id,input,queue,common,res.now_ms,hp)? {
                    return Ok(true);
                }
            }
            for id in [skill_id::RELEASE_WAVE, skill_id::KHAZAN, skill_id::SAYA, skill_id::BREMEN] {
                if self.loaded.contains(&id) && input.match_skill(id)?.is_some() {
                    let skill = &input.skills.skills[&id];
                    let (motion, rate, ms) = if id == skill_id::RELEASE_WAVE {
                        (1, CAST, 0)
                    } else {
                        (0, FIXED, GetCastTime(skill, input.environment))
                    };
                    let release = GetIntData(skill, 0, Some(&mut input.environment.modifier));
                    if basic::request_matched_skill(input, queue, id, Action::Casting,
                        &[PREPARING, NORMAL, id, ms, release, motion, CAST, rate])? {
                        return Ok(true);
                    }
                }
            }
        }
        // 78DE5E 的 FE8958 表首项为破极兵刃。
        for id in [crate::jobs::swordman::buff::OVERDRIVE, crate::jobs::swordman::buff::RECKLESS] {
            if can_buff && basic::request_skill(input, queue, id, Action::Buff, &[id])? {
                return Ok(true);
            }
        }
        if self.loaded.contains(&skill_id::VANE_SLASH) && basic::request_skill(input,queue,skill_id::VANE_SLASH,Action::for_job(State::VaneSlash),&[vane::TRY_GRAB])?{
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::GORE_CROSS) && self.gore.request(input,queue,hp,hp_scale)? {
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::HOP_SMASH)
            && self.request_held_skill(input, queue, skill_id::HOP_SMASH, State::HopSmash, &[hop::PREPARE])?
        {
            return Ok(true);
        }
        if state != Action::NormalAttack
            && self.loaded.contains(&skill_id::RAPID_MOVE_SLASH)
            && basic::request_skill(
                input,
                queue,
                skill_id::RAPID_MOVE_SLASH,
                Action::for_job(State::RapidMoveSlash),
                &[rapid::PREPARE, GetDirection(res) as i32],
            )?
        {
            return Ok(true);
        }
        if can_buff && self.loaded.contains(&skill_id::ILLUSION_SLASH)
            && basic::request_skill(input, queue, skill_id::ILLUSION_SLASH, Action::for_job(State::IllusionSlash), &[ILLUSION_INPUT])?
        {
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::CHARGE_CRASH)
            && self.request_held_skill(input, queue, skill_id::CHARGE_CRASH, State::ChargeCrash, &[charge_crash::DASH, 0])?
        {
            return Ok(true);
        }
        // 78FF1C..78FF5D 两个入口共用同一帧和精通门槛，追加攻击不再次使用技能。
        if state == Action::NormalAttack
            && attack == SwordmanAttackState::UpperSlash
            && GetSkill(input.skills, UPPER_SLASH).is_some_and(|skill| skill.IsCommandEnable())
            && (input.match_skill(UPPER_SLASH)?.is_some() || attack_pressed)
        {
            AddSetStatePacketActiveObject(
                queue,
                Action::for_job(State::UpperSlashAfter),
                vec![],
                0,
                true,
            );
            return Ok(true);
        }
        // 78FDBF..78FE06 始终从 +3358 取里鬼段号。当前动作只决定接续窗口。
        let skill = SwordmanAttackState::WeaponCombo.native_code();
        if self.loaded.contains(&skill) {
            let next = self.combo.weapon.map_or(0, |n| n.wrapping_add(1));
            if COMBO[kind.index()].get(next as usize).is_some()
                && input.match_skill(skill)?.is_some()
                && basic::request_matched_skill(
                    input, queue, skill, Action::NormalAttack,
                    &SwordmanAttackState::WeaponCombo.arguments(next),
                )?
            {
                return Ok(true);
            }
        }
        if can_buff && berserker::rave_allowed(common, hp) && self.loaded.contains(&skill_id::BLOODY_RAVE)
            && self.request_held_skill(input, queue, skill_id::BLOODY_RAVE, State::BloodyRave, &[rave::INHALE])?
        {
            return Ok(true);
        }
        if can_buff && common.active(skill_id::FRENZY) && self.loaded.contains(&skill_id::OUTRAGE_BREAK) && input.match_skill(skill_id::OUTRAGE_BREAK)?.is_some() {
            let mut v=Values{skills:input.skills,modifier:&mut input.environment.modifier};
            if hp > outrage::cost(&mut v) && basic::request_matched_skill(input,queue,skill_id::OUTRAGE_BREAK,Action::for_job(State::OutRageBreak),&[outrage::LEAP])? {return Ok(true);}
        }
        if can_buff && self.loaded.contains(&skill_id::HELLBENTER) {
            if let Some(m) = common.meter.as_ref().filter(|m| m.skill == skill_id::HELLBENTER) {
                if res.now_ms.wrapping_sub(m.start) >= m.duration
                    || input.match_skill(skill_id::HELLBENTER)?.is_some()
                {
                    AddSetStatePacketActiveObject(
                        queue,
                        Action::for_job(State::HellbenterFinish),
                        vec![],
                        0,
                        true,
                    );
                    return Ok(true);
                }
            } else if self.request_blood_cast(skill_id::HELLBENTER,input,queue,common,res.now_ms,hp)? {return Ok(true);}
        }
        if can_buff
            && self.loaded.contains(&skill_id::HUNDRED_SWORD)
            && basic::request_skill(
                input,
                queue,
                skill_id::HUNDRED_SWORD,
                Action::for_job(State::HundredSwordReady),
                &[GetDirection(res) as i32],
            )?
        {
            return Ok(true);
        }
        if self.loaded.contains(&skill_id::MOONLIGHT_SLASH)
            && basic::request_skill(input, queue, skill_id::MOONLIGHT_SLASH, Action::for_job(State::MoonlightSlash), &[MOONLIGHT_FIRST])?
        {
            return Ok(true);
        }
        Ok(false)
    }
}
