//! 702420、7214DC 和 7271D8 的输入仲裁。绑定键和快捷键共用 56B360。
use crate::global::animation::{GetCurrentAnimation, GetDelaySum};
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;

/// 跳转表只登记女枪的双枪刃动作，同编号不能用于其他职业。
pub(in crate::jobs) fn handles(state: C) -> bool {
    matches!(
        state.job::<G>(),
        Some(
            TwinStart
                | TwinKnife
                | TwinDashKnife
                | TwinJumpKnife
                | TwinGun
                | TwinDashGun
                | TwinJumpGun
                | TwinSomersault
                | TwinThrow
                | TwinHawk
                | TwinFinish
        )
    )
}

/// 7271D8、7214DC、721916 用同一套状态允许表检查原技能。
fn allowed(state: C, phase: i32, id: i32) -> bool {
    match state.job::<G>() {
        Some(TwinKnife | TwinGun) => matches!(id, 3 | 6 | 7 | 100),
        Some(TwinDashKnife | TwinHawk) => id == 3,
        Some(TwinThrow) => id == 3 || id == 6 && phase == 0,
        Some(TwinFinish) => id == 100 && phase <= 1,
        _ => matches!(state, C::Standing | C::Running) && matches!(id, 3 | 6 | 7 | 100),
    }
}

impl TwinGunblade {
    /// 70246D、702C37…702DFB 变身限制叠加在正式技能表刷新之后。
    pub(in crate::jobs) fn refresh(&self, r: &mut Runtime) -> Result<()> {
        if !IsMyControlObject(r) || !r.common_skills.active(ID) {
            return Ok(());
        }
        let state = GetState(&r.action);
        for (&id, s) in r.skills.skills.range_mut(1..=100) {
            s.setCommandEnable(allowed(state, self.phase, id), &mut r.checker)?;
        }
        let air = state == C::Jump && r.action.jump_phase == JumpPhase::Airborne;
        let ground = matches!(state, C::Standing | C::Running);
        let (x, z) = match state.job::<G>() {
            Some(TwinKnife) => (false, self.phase < 3),
            Some(TwinGun | TwinThrow) => (self.phase == 0, false),
            Some(TwinFinish) => (self.phase <= 1, false),
            Some(TwinJumpGun) => (true, true),
            _ => (ground || air, ground || air),
        };
        r.checker.commands[r.bindings.attack].enabled = x;
        r.checker.commands[r.bindings.skill].enabled = z;
        Ok(())
    }

    /// 6FE1A0 的派生招仍受原冷却约束。第二次锁链和血腥狂欢只读发动键。
    pub(in crate::jobs) fn shortcut(&self, r: &Runtime, id: i32) -> Option<SkillShortcut> {
        if !r.common_skills.active(ID) {
            return None;
        }
        match id {
            100 => Some(SkillShortcut::InputOnly),
            6 if GetState(&r.action).job::<G>() == Some(TwinThrow) => Some(SkillShortcut::InputOnly),
            3 | 6 | 7 => Some(SkillShortcut::Use(SkillUseOptions::NO_COST)),
            _ => None,
        }
    }

    /// 727EAE 检查整组按键，充满取决于准备动作结束，不另设计时常数。
    pub(in crate::jobs) fn hold(&self, r: &Runtime) -> SkillHold {
        if GetState(&r.action).job::<G>() != Some(TwinSomersault) || self.phase != 0 {
            return SkillHold::default();
        }
        let length = GetCurrentAnimation(&r.resources.motions).map_or(0, |(_, a)| GetDelaySum(a));
        SkillHold::active(ChargeTime::elapsed(&r.resources), length)
    }

    /// 对本地和收包共用同一段号检查。远端允许动画相对控制端晚一帧，但不能从任意状态跳入末段。
    pub(in crate::jobs) fn accepts(&self, r: &Runtime, q: &StateRequest) -> bool {
        let current = GetState(&r.action);
        let old = current.job::<G>();
        let Some(g) = q.state.job::<G>() else {
            return false;
        };
        let ground = matches!(current, C::Standing | C::Running);
        let air = current == C::Jump && r.action.jump_phase == JumpPhase::Airborne;
        let active = r.common_skills.active(ID);
        if GetSkillLevel(&r.skills, ID) <= 0 || r.hp.dead {
            return false;
        }
        match (g, q.arguments.as_slice()) {
            (TwinStart, []) => !active && ground,
            (TwinKnife, [0]) | (TwinGun, [0]) => active && current == C::Standing,
            (TwinKnife, [n @ 1..=3]) => old == Some(g) && *n == self.phase + 1,
            (TwinGun, [1]) => old == Some(g) && self.phase == 0,
            (TwinDashKnife | TwinDashGun, []) => active && current == C::Running,
            (TwinJumpKnife, []) => active && (air || old == Some(TwinJumpGun)),
            (TwinJumpGun, []) => active && (air || old == Some(TwinJumpGun)),
            (TwinSomersault, [1, 0 | 1]) | (TwinThrow, [1]) => old == Some(g) && self.phase == 0,
            (TwinSomersault, [0]) | (TwinThrow, [0]) | (TwinHawk, []) => {
                let id = if g == TwinSomersault {
                    3
                } else if g == TwinThrow {
                    6
                } else {
                    7
                };
                active && allowed(current, self.phase, id) && GetSkillLevel(&r.skills, id) > 0
            }
            (TwinFinish, [0]) => active && (ground || matches!(old, Some(TwinKnife | TwinGun))),
            (TwinFinish, [n]) => {
                old == Some(g) && matches!((self.phase, *n), (0, 1) | (1, 1 | 2) | (2, 3))
            }
            _ => false,
        }
    }

    /// 7214DC、721916、7271D8。只有初次使用 100 扣除材料与 MP，二次使用不重开冷却。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
        keys: CommonCommandMatches,
        active: bool,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let state = c.state.job::<G>();
        let frame = c.animation_frame;
        let elapsed = ChargeTime::elapsed(res);
        let ask = |q: &mut StateRequestQueue, g: G, args: Vec<i32>| {
            AddSetStatePacketActiveObject(q, C::for_job(g), args, 1, true)
        };
        if !active && !handles(c.state) {
            return Ok(matches!(c.state, C::Standing | C::Running)
                && basic::request_skill(input, queue, ID, C::for_job(TwinStart), &[])?);
        }
        if active {
            for (id, g) in [(3, TwinSomersault), (7, TwinHawk), (6, TwinThrow)] {
                if !allowed(c.state, self.phase, id) || id == 6 && state == Some(TwinThrow) {
                    continue;
                }
                let matched = if id == 3 {
                    self.keys.matched(input, id)?
                } else {
                    input.match_skill(id)?.is_some()
                };
                if matched {
                    if input.use_skill(id, SkillUseOptions::NO_COST)? {
                        ask(queue, g, if id == 7 { vec![] } else { vec![0] });
                    }
                    return Ok(true);
                }
            }
            if state != Some(TwinFinish)
                && allowed(c.state, self.phase, ID)
                && input.match_skill(ID)?.is_some()
            {
                return Ok(ask(queue, TwinFinish, vec![0]));
            }
        }
        match state {
            Some(TwinFinish) if self.phase <= 1 => {
                if keys.attack || input.match_skill(ID)?.is_some() {
                    self.presses.press(res.now_ms);
                }
            }
            Some(TwinSomersault) if self.phase == 0 => {
                let done = res.motions.motion_snapshot().is_some_and(|s| s.finished);
                if done || frame >= 1 && !self.keys.held(input, held, res) {
                    ask(queue, TwinSomersault, vec![1, done as i32]);
                }
            }
            Some(TwinThrow) if self.phase == 0 && frame >= 4 => {
                if keys.attack || input.match_skill(6)?.is_some() {
                    ask(queue, TwinThrow, vec![1]);
                }
            }
            Some(TwinKnife)
                if self.phase < 3 && keys.skill && frame >= [3, 3, 6][self.phase as usize] =>
            {
                ask(queue, TwinKnife, vec![self.phase + 1]);
            }
            Some(TwinGun) if self.phase == 0 && active && keys.attack && elapsed >= self.next => {
                if self.shots >= GetIntData(&input.skills.skills[&ID], 11, Some(input.environment))
                {
                    ask(queue, TwinGun, vec![1]);
                } else {
                    self.arm(res, elapsed)?;
                    self.notify = true;
                }
            }
            Some(TwinJumpGun)
                if active
                    && frame >= 1
                    && keys.attack
                    && self.shots
                        < GetIntData(&input.skills.skills[&ID], 1, Some(input.environment)) =>
            {
                ask(queue, TwinJumpGun, vec![]);
            }
            _ if active
                && (matches!(c.state, C::Standing | C::Running)
                    || c.state == C::Jump && c.jump_phase == JumpPhase::Airborne
                    || state == Some(TwinJumpGun)) =>
            {
                if keys.skill || keys.attack && !c.pick_up_instead_of_attack {
                    let (g, args) = match c.state {
                        C::Standing => (if keys.skill { TwinKnife } else { TwinGun }, vec![0]),
                        C::Running => (
                            if keys.skill {
                                TwinDashKnife
                            } else {
                                TwinDashGun
                            },
                            vec![],
                        ),
                        _ if keys.skill => (TwinJumpKnife, vec![]),
                        _ if state != Some(TwinJumpGun) => (TwinJumpGun, vec![]),
                        _ => return Ok(true),
                    };
                    ask(queue, g, args);
                }
            }
            _ => {}
        }
        Ok(active || handles(c.state))
    }
}
