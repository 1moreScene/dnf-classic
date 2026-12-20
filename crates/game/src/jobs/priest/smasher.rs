//! 768020、76D9DB、75DB50。动作推进、抓取关系和投掷产生的碰撞对象分开维护。
use super::{PriestState, SMASHER};
use crate::{
    character::{
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState,
        },
        actions::CommonCommandMatches,
        grab::Grab,
        motion_player::AttackSelection,
        movement::{MovementAxisParameters, MovementDirection},
        movement_control::MovementAxisControl,
        runtime::CharacterRuntime,
        state::{CharacterState, PauseKind},
    },
    jobs::{basic, player::PlayerEffects},
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;
use std::sync::Arc;
pub(crate) const EFFECTS: &[&str] = &[
    "character/priest/effect/animation/smasher/smasher1.ani",
    "character/priest/effect/animation/smasher/smasher2.ani",
    "character/priest/effect/animation/smasher/smasherloop.ani",
];
/// 仅由圣职者解释职业状态二十五。
pub(crate) fn state() -> CharacterState {
    CharacterState::for_job(PriestState::Smasher)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Try,
    Catch,
    Dash,
    Throw,
}

pub(crate) struct Smasher {
    attacks: [u32; 3],
    effects: [EffectClip; 3],
    body: Arc<ObjectDefinition>,
    phase: Phase,
    target: Option<u32>,
    held: Option<Grab>,
    data: [i32; 9],
    body_damage: [i32; 2],
    next_hit: i32,
    release: Option<bool>,
}
impl Smasher {
    /// CHR 额外动作七至九和 ATK 五至七按原表独立索引。
    pub fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        let mut attacks = [0; 3];
        for (i, slot) in attacks.iter_mut().enumerate() {
            r.resources
                .motions
                .load_extra(a, i + 7, r.resources.now_ms)?;
            *slot = r
                .resources
                .load_attack(a, AttackSelection::Extra(i + 5))?
                .context("missing smasher attack")?;
        }
        Ok(Self {
            attacks,
            effects: [
                EffectClip::load(a, "character/priest/effect/animation/smasher/smasher3.ani")?,
                EffectClip::load(a, "character/priest/effect/animation/smasher/smasher4.ani")?,
                EffectClip::load(a, "character/priest/effect/animation/smasher/smasher5.ani")?,
            ],
            body: Arc::new(ObjectDefinition::load(a, 24031)?),
            phase: Phase::Try,
            target: None,
            held: None,
            data: [0; 9],
            body_damage: [0; 2],
            next_hit: 0,
            release: None,
        })
    }
    /// 75E7C0 试探阶段首次成功命中可抓取的角色时，以优先级四申请确认。
    pub fn contact(
        &mut self,
        r: &mut CharacterRuntime,
        target: &mut dyn crate::combat::character_hit::HitCharacter,
        id: u32,
    ) -> Result<()> {
        if r.action.state == state()
            && self.phase == Phase::Try
            && self.target.is_none()
            && Grab::can_confirm(r, target, 1)?
            && r.queue.request(state(), vec![1, id as i32], 4, true, false)
        {
            self.target = Some(id);
        }
        Ok(())
    }
    /// 76B754 在离开整个动作时解除关联，即使没有正常抛出也要释放目标。
    pub fn exit(
        &mut self,
        r: &CharacterRuntime,
        next: CharacterState,
        effects: &mut PlayerEffects,
    ) {
        if r.action.state == state() && next != state() {
            effects.clear_phase();
            if self.held.is_some() {
                self.release = Some(false);
            }
            self.target = None;
        }
    }
    /// 受击者在冲刺的每轮命中历史中都要排除。
    fn reset_hits(&self, r: &mut CharacterRuntime) {
        let history = &mut r.resources.motions.hit_history;
        history.reset_for_attack();
        if let Some(id) = self.target {
            // +48 的组合身份用作状态参数。命中历史必须和角色碰撞入口使用同一归属键。
            let key = if r.regeneration_scene.pvp_elapsed_ms.is_some() {
                crate::combat::hit_history::HitHistory::party_target([(id >> 16) as u16, id as u16])
            } else {
                id
            };
            history.objects.insert(key);
        }
    }
    /// 76D9DB 按收到的参数选择阶段和攻击，不在切换阶段时重新扣蓝。
    pub fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let active = r.action.state == state();
        let phase = match entry.arguments.as_slice() {
            [0] if !active => Phase::Try,
            [1, id] if active && self.phase == Phase::Try => {
                self.target = Some(*id as u32);
                Phase::Catch
            }
            [2] if active && self.phase == Phase::Catch => Phase::Dash,
            [3, 0 | 1] if active && self.phase == Phase::Dash => Phase::Throw,
            _ => anyhow::bail!("invalid smasher transition"),
        };
        let bonus = entry.arguments.get(1) == Some(&1);
        let skill = r.skills.skills.get(&SMASHER).context("missing smasher")?;
        self.data = std::array::from_fn(|i| skill.static_data(i as i32, Some(modifier)));
        let level: [i32; 6] = std::array::from_fn(|i| if i % 2 == 0 {
            skill.fixed_damage(i as i32, Some(modifier))
        } else {
            skill.attack_percent(i as i32, Some(modifier))
        });
        self.phase = phase;
        let now = r.resources.now_ms;
        let facing = r.resources.facing;
        let stopped = MovementDirection::Stopped;
        match phase {
            Phase::Try => {
                self.target = None;
                basic::begin_motion(r, 7, self.attacks[0])?;
                r.resources.play("PR_SCATCH");
            }
            Phase::Catch => {
                let res = &mut r.resources;
                r.character.begin_common_entry(r.action.state, res);
                r.action.begin_common_entry(res);
                let body = res
                    .motions
                    .body_motion(ActionMotion::Extra, 8)
                    .context("missing grab motion")?;
                res.motions.select_body(Some(body))?;
                res.install_attack_info(None)?;
                res.play("SMASHER_CATCH");
            }
            Phase::Dash => {
                basic::begin_motion(r, 9, self.attacks[1])?;
                basic::set_skill_damage(&mut r.resources.motions.attack, level[3], level[2])?;
                self.reset_hits(r);
                self.next_hit = self.data[2]
                    .checked_div(self.data[3])
                    .context("invalid hit count")?;
                r.resources.play("SMASHER");
            }
            Phase::Throw => {
                basic::begin_motion(r, 9, self.attacks[2])?;
                let attack = &mut r.resources.motions.attack;
                basic::set_skill_damage(attack, level[1], level[0])?;
                if bonus {
                    attack.damage_bonus = level[1] * (100 + self.data[8]) / 100 - 100;
                }
                self.reset_hits(r);
                self.body_damage = [level[5], level[4]];
                self.release = Some(true);
                let right = facing == MovementDirection::Right;
                world.effects.push(self.effects[usize::from(bonus)].place(
                    now,
                    r.position(),
                    right,
                )?);
                if bonus {
                    world
                        .effects
                        .push(self.effects[2].place(now, r.position(), right)?);
                }
                r.resources.play("PR_STHROW");
            }
        }
        if phase == Phase::Dash {
            for axis in 0..2 {
                let speed = self.data[axis];
                r.movement.set_axis_parameters(
                    axis,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: speed,
                            diagonal_speed: speed,
                            acceleration: 0,
                        },
                        accept_direction_input: axis == 1,
                        stop_at_zero_velocity: false,
                    },
                    &mut r.physics,
                )?;
            }
        } else {
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        }
        r.movement
            .set_rates([3; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(
            r,
            [
                if phase == Phase::Dash {
                    facing
                } else {
                    stopped
                },
                stopped,
            ],
        )?;
        basic::finish_motion(r, entry)?;
        if phase == Phase::Throw {
            effects.clear_phase();
            r.resources.motions.seek_frame(1, now)?;
            r.resources.motions.set_paused(false, now)?;
        } else {
            effects.phase(r, phase as usize)?;
        }
        Ok(())
    }
    /// 75C821 只在阶段二开启 +22DC 的攻击指令，仍使用已经注册的逻辑键。
    pub fn refresh(&self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::skill_availability::{
            BasicCommand, SkillAvailabilityAccess, SkillAvailabilityContext,
        };
        if self.phase == Phase::Dash && r.action.state == state() && r.controlling {
            SkillAvailabilityContext {
                skills: &mut r.skills,
                entries: &r.skill_input.entries,
                checker: &mut r.checker,
                bindings: &mut r.bindings,
                modifier: None,
            }
            .set_basic_enabled(BasicCommand::Attack, true)?;
        }
        Ok(())
    }
    /// 7680BE 使用普攻指令的按下沿；到时自动抛出，末段手动按下才增强。
    pub fn update(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        if r.action.state != state() || r.movement.pause_kind == PauseKind::Full {
            return Ok(());
        }
        let elapsed = r
            .resources
            .now_ms
            .wrapping_sub(r.resources.state_started_ms);
        let finished = r
            .resources
            .motions
            .motion_snapshot()
            .is_some_and(|m| m.finished);
        let (next, args) = match self.phase {
            Phase::Dash => {
                if elapsed >= self.next_hit && self.next_hit < self.data[2] {
                    self.reset_hits(r);
                    self.next_hit += self.data[2] / self.data[3];
                }
                let pressed = CommonCommandMatches::from_checker(&r.checker, &r.bindings).attack;
                if elapsed < self.data[2] && !pressed {
                    return Ok(());
                }
                (
                    state(),
                    vec![
                        3,
                        i32::from(pressed && elapsed >= self.data[2] - self.data[7]),
                    ],
                )
            }
            Phase::Catch if finished => (state(), vec![2]),
            Phase::Try | Phase::Throw if finished => (CharacterState::Standing, vec![]),
            _ => return Ok(()),
        };
        r.queue.request(next, args, 0, r.controlling, false);
        Ok(())
    }
    /// 5E1C90 用受击者高度和施放者实际帧计算手中偏移。
    pub fn offset(&self, r: &CharacterRuntime, height: i32) -> [i32; 3] {
        let (x, y, z, min) = if self.phase == Phase::Catch {
            match r.resources.motions.motion_snapshot().map_or(0, |m| m.frame) {
                0 => (60, -1, 65, 20),
                1..=3 => (-34, -1, 60, 15),
                _ => (-37, -1, 100, 55),
            }
        } else {
            (43, 1, 55, 10)
        };
        [x, y, (z - height / 2).max(min)]
    }
    /// 75DB50 向场景返回一次直接命中，身体对象另由被抛角色的受击帧驱动。
    pub fn sync(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        target: &mut crate::jobs::player::PlayerCharacter,
        id: u32,
        map: &crate::world::CNRDMap,
        mut out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        if matches!(self.phase, Phase::Catch | Phase::Dash)
            && self.target == Some(id)
            && self.release.is_none()
            && r.action.state == state()
        {
            Grab::maintain(&mut self.held, target, id, out.as_deref_mut())?;
        }
        if !self.held.is_some_and(|g| g.target == id) {
            return Ok(None);
        }
        let t = &mut target.runtime;
        if t.hp.dead || (t.controlling && t.action.state != CharacterState::Down) {
            // 被抓期间由其它伤害致死时也解除状态九，不再产生投掷物和第二次直击。
            let grab = self.held.take().context("missing grab")?;
            grab.release(map, r, t, self.data[5], self.data[6])?;
            if t.controlling && t.action.state == CharacterState::Down {
                target.apply_state_notification(out)?;
            }
            self.target = None;
            self.release = None;
            if r.action.state == state() {
                r.queue
                    .request(CharacterState::Standing, vec![], 0, r.controlling, false);
            }
            return Ok(None);
        }
        if self.release != Some(false) && t.action.state == CharacterState::Down {
            Grab::follow(r, t, self.offset(r, t.height))?;
        }
        if let Some(thrown) = self.release.take() {
            let grab = self.held.take().context("missing grab")?;
            self.target = None;
            grab.release(map, r, t, self.data[5], self.data[6])?;
            if t.controlling {
                target.apply_state_notification(out)?;
            }
            // 75DB6E 对 +347C 的被抛者检查控制权，状态四在 75DD1C 的直击前发送。
            if thrown && target.runtime.controlling {
                let t = &target.runtime;
                let right = r.resources.facing == MovementDirection::Right;
                world.create(
                    self.body.clone(),
                    t.position().map(|v| v as f32),
                    !right,
                    r.resources.now_ms,
                )?;
                let body = world.instances.last_mut().context("missing body object")?;
                body.body_target = Some(id);
                body.history.objects.insert(id);
                basic::set_skill_damage(
                    body.attack.as_mut().context("missing body attack")?,
                    self.body_damage[0],
                    self.body_damage[1],
                )?;
                let [x, y, z] = r.position();
                return Ok(Some(crate::collision::CollisionBox::from_bounds([
                    if right { x + 80 } else { x - 80 },
                    y,
                    z + 64,
                    0,
                    0,
                    0,
                ])));
            }
        }
        Ok(None)
    }
}
