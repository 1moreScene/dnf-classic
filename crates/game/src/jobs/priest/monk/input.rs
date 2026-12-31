//! 767D50、768770、769D90、76A004。按下、连按及状态派生都由控制端提交。
use crate::jobs::constants::priest as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::GetSkill;
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::jobs::player::PlayerCharacter;
use dnf_protocol::peer::SkillEffectPacket;

use crate::interval_timer::IntervalTimer;
pub(super) struct Jab {
    sample: IntervalTimer,
    pub(super) attacks: IntervalTimer,
    packet: Option<SkillEffectPacket<4>>,
}
impl Default for Jab {
    /// 772741、772760 只有连按采样以检查时刻重新定时。命中按上一次计划时刻走。
    fn default() -> Self {
        Self {
            sample: IntervalTimer::new(200, -1, true, false),
            attacks: IntervalTimer::new(0, 0, false, false),
            packet: None,
        }
    }
}
/// 43F720 的整数端点先写单精度，再调用公共插值和 BC7400 截断。
pub(super) fn interpolate(start: i32, end: i32, part: i32, total: i32) -> i32 {
    GetUniformVelocity(start as f32, end as f32, part, total)
}
impl Jab {
    /// 7614C8 读回同一单精度频率，动态调整次数、间隔和当前动作速度，不清空已触发次数。
    pub(super) fn speed(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        frequency: f32,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        let n = crate::numeric::truncate_i32(f64::from(frequency) * 1000.);
        let full = v.data(MACHINE_GUN_JAB, 0) * 1000;
        let max = interpolate(v.data(MACHINE_GUN_JAB, 1), v.data(MACHINE_GUN_JAB, 2), n, full);
        let interval = interpolate(v.data(MACHINE_GUN_JAB, 3), v.data(MACHINE_GUN_JAB, 4), n, full) * 1000
            / r.resources.attributes.attack_speed.max(1);
        self.attacks.setParameter(interval, max, false, false);
        let rate = interpolate(100, v.data(MACHINE_GUN_JAB, 5), n, full) as f32 * 0.01;
        r.movement.SetStaticSpeedInfo([RateSource::Attack as i32; 2],
            [1000; 2],
            [rate; 2],
            &mut r.physics,
            &mut r.resources,
        )
    }
}

impl PlayerCharacter {
    /// 76A04B 仅本机发布连按频率。远端不转发，重复到达只重设相同参数。
    pub(crate) fn take_machine_jab(&mut self) -> Option<SkillEffectPacket<4>> {
        self.priest_actions.monk.as_mut()?.jab.packet.take()
    }
    /// 76A04B 在当前角色的蓝拳实例上接收连按频率。
    pub fn receive_machine_jab(&mut self, p: SkillEffectPacket<4>) -> Result<bool> {
        let Some(monk) = &mut self.priest_actions.monk else {
            return Ok(false);
        };
        monk.onChangeSkillEffect_MachineGunJab(&mut self.runtime, &mut self.skill_environment.modifier, p)
    }
}

impl Monk {
    /// 7614C8 复核身份、阶段、位宽及非负频率，不允许旧包恢复已结束的连击。
    #[allow(non_snake_case)]
    fn onChangeSkillEffect_MachineGunJab(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        p: SkillEffectPacket<4>,
    ) -> Result<bool> {
        let rate = f32::from_le_bytes(p.data);
        if i32::from(p.skill) != MACHINE_GUN_JAB
            || IsMyControlObject(r)
            || r.hp.dead
            || r.network_identity != Some(p.identity)
            || GetState(&r.action).job::<State>() != Some(State::MachineGunJab)
            || self.phase != START
            || !rate.is_finite()
            || rate < 0.
        {
            return Ok(false);
        }
        self.jab.speed(r, modifier, rate)?;
        Ok(true)
    }
}

impl Monk {
    /// 快捷栏仅转发实际处在原 56B360 续按阶段的按下沿，不提前触发消费。
    pub(in crate::jobs) fn continuation(&self, r: &CharacterRuntime, id: i32) -> bool {
        self.skill == id
            && action(id, self.phase)
                .is_some_and(|a| GetState(&r.action).job::<State>() == Some(a.0))
            && matches!((id, self.phase), (skill_id::HURRICANE_ROLL
                | skill_id::HOLY_COUNTER
                | skill_id::SIDEWIND, START) | (MACHINE_GUN_JAB, START | SECOND))
    }
    /// 768831 按真实技能顺序检查派生；本帧有优先级 1 的命中时覆盖取消站立。
    pub(in crate::jobs) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
        commands: CommonCommandMatches,
        placed: bool,
        elapsed: i32,
        mut active_clock: crate::character::regeneration::RegenerationClock,
        attack_speed: i32,
    ) -> Result<bool> {
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let state = c.state.job::<State>();
        let now = input.environment.now_ms;
        if matches!(state, Some(State::Ducking | State::Sway)) {
            let ids = if state == Some(State::Ducking) {
                [
                    skill_id::DUCKING_STRAIGHT,
                    skill_id::DUCKING_BODY_BLOW,
                    skill_id::DUCKING_UPPER,
                    skill_id::SWAY,
                    skill_id::CHOPPING_HAMMER,
                ]
            } else {
                [
                    skill_id::DUCKING,
                    skill_id::DUCKING_STRAIGHT,
                    skill_id::DUCKING_BODY_BLOW,
                    skill_id::DUCKING_UPPER,
                    skill_id::CHOPPING_HAMMER,
                ]
            };
            for id in ids {
                let args = if (skill_id::DUCKING_STRAIGHT..=skill_id::DUCKING_UPPER).contains(&id) {
                    vec![id]
                } else {
                    vec![]
                };
                if basic::request_skill(
                    input,
                    q,
                    id,
                    CharacterState::for_job(action(id, START).unwrap().0),
                    &args,
                )? {
                    return Ok(true);
                }
            }
            if elapsed >= self.end_ms || commands.jump {
                AddSetStatePacketActiveObject(q, CharacterState::Standing, vec![], 0, true);
            }
            return Ok(false);
        }
        if self.skill != crate::skill::NO_SKILL && action(self.skill, self.phase).is_some_and(|a| state == Some(a.0)) {
            let enabled = GetSkill(input.skills, self.skill).is_some_and(|s| s.IsCommandEnable());
            let pressed = enabled
                && self.phase == START
                && matches!(self.skill, skill_id::HURRICANE_ROLL | skill_id::HOLY_COUNTER | skill_id::SIDEWIND | MACHINE_GUN_JAB)
                && (commands.attack || input.match_skill(self.skill)?.is_some());
            match (self.skill, self.phase) {
                (skill_id::HOLY_COUNTER, START) if pressed => {
                    let mut v = Values {
                        skills: input.skills,
                        modifier: &mut input.environment.modifier,
                    };
                    if v.learned(skill_id::TECHNICAL_MASTERY, 1) && elapsed >= v.value(skill_id::HOLY_COUNTER, 1) * 1000 / attack_speed.max(1) {
                        return Ok(AddSetStatePacketActiveObject(
                            q,
                            c.state,
                            vec![SECOND, COUNTER_MANUAL],
                            1,
                            true,
                        ));
                    }
                }
                (skill_id::SIDEWIND, START) => {
                    if pressed && (c.animation_frame <= 2 || commands.attack) {
                        self.buffered = true;
                    }
                    if self.buffered && c.animation_frame >= 2 {
                        return Ok(AddSetStatePacketActiveObject(q, c.state, vec![SECOND], 1, true));
                    }
                }
                (MACHINE_GUN_JAB, START) => {
                    if pressed {
                        self.repeat.press(now);
                    }
                    // 76A004 的采样另用 +80 活动时钟，只有完全暂停时停表。读副本不推进恢复计时器。
                    if self.jab.sample.isOnEvent(active_clock.advance(now)?) {
                        let rate = self.repeat.rate(now) as f32;
                        if rate.is_finite() {
                            self.jab_rate = Some(rate);
                        }
                    }
                    if self.jab.attacks.getEventMaxCount() != -1
                        && self.jab.attacks.count() >= self.jab.attacks.getEventMaxCount()
                        || commands.skill
                    {
                        return Ok(AddSetStatePacketActiveObject(q, c.state, vec![SECOND], 1, true));
                    }
                }
                (MACHINE_GUN_JAB, SECOND)
                    if enabled
                        && c.animation_frame >= 2
                        && (commands.attack || input.match_skill(MACHINE_GUN_JAB)?.is_some()) =>
                {
                    return Ok(AddSetStatePacketActiveObject(q, c.state, vec![JAB_UPPER], 1, true));
                }
                (skill_id::HURRICANE_ROLL, START) if pressed => self.repeat.press(now),
                _ => {}
            }
        }
        for id in [
            skill_id::HOLY_COUNTER,
            skill_id::GORGEOUS_COMBINATION,
            skill_id::DUCKING,
            skill_id::SWAY,
            skill_id::HURRICANE_ROLL,
            skill_id::HEAVENLY_COMBINATION,
            skill_id::DIVINE_CRUSH,
            skill_id::SIDEWIND,
            MACHINE_GUN_JAB,
        ] {
            if !placed && id != skill_id::HOLY_COUNTER {
                continue;
            }
            let combo =
                state == Some(State::GorgeousCombination) && self.hit == 2 && matches!(id, skill_id::DUCKING | skill_id::SWAY);
            if !(basic::ground_skill_allowed(c) || combo || awakening::can_cancel(c, input, id)) {
                continue;
            }
            if c.state == CharacterState::NormalAttack && !matches!(id, skill_id::GORGEOUS_COMBINATION
                | skill_id::DUCKING
                | skill_id::SWAY
                | skill_id::HURRICANE_ROLL
                | skill_id::SIDEWIND | MACHINE_GUN_JAB) {
                continue;
            }
            let args: &[i32] = if matches!(id, skill_id::HOLY_COUNTER
                | skill_id::HURRICANE_ROLL
                | skill_id::SIDEWIND | MACHINE_GUN_JAB) {
                &[START]
            } else {
                &[]
            };
            if basic::request_skill(
                input,
                q,
                id,
                CharacterState::for_job(action(id, START).unwrap().0),
                args,
            )? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// 76A004 的本机消费也必须经过接收端同样的频率换算，离线时不发布空身份。
    pub(in crate::jobs) fn sample(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if let Some(rate) = self.jab_rate.take() {
            self.jab.speed(r, m, rate)?;
            self.jab.packet = r.network_identity.map(|identity| SkillEffectPacket {
                identity,
                skill: MACHINE_GUN_JAB as u8,
                data: rate.to_le_bytes(),
            });
        }
        Ok(())
    }
}
