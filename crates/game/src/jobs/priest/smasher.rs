//! 768020、76D9DB、75DB50。动作推进、抓取关系和投掷产生的碰撞对象分开维护。
mod body;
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
        runtime::{CharacterRuntime, DefenseEvent},
        state::{CharacterState, PauseKind},
    },
    jobs::{basic, player::PlayerEffects},
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
pub(crate) use body::Body;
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
    thrown: Option<body::Throw>,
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
            thrown: None,
            next_hit: 0,
            release: None,
        })
    }
    /// 75E7C0 试探需先通过受体的 +30C 和 +32C，不能在非控制端自行确认。
    pub(crate) fn trying(&self, r: &CharacterRuntime) -> bool {
        r.action.state == state() && self.phase == Phase::Try && self.target.is_none()
    }

    /// 75E805 首次有效命中优先级四，角色与怪物沿用同一组合身份。
    pub(crate) fn contact(&mut self, r: &mut CharacterRuntime, id: u32) {
        if self.trying(r)
            && r.queue.pending.is_none()
            && r.queue
                .request(state(), vec![1, id as i32], 4, r.controlling, false)
        {
            self.target = Some(id);
        }
    }

    /// 仅确认与冲刺阶段保持抓取。75DB50 释放后才排直击。
    pub(crate) fn target(&self, r: &CharacterRuntime) -> Option<u32> {
        self.target.filter(|_| {
            r.action.state == state()
                && matches!(self.phase, Phase::Catch | Phase::Dash)
                && !r.hp.dead
        })
    }

    /// 5E1C90 的偏移随施放朝向翻转，纵深和身高来自受体本帧。
    pub(crate) fn follow(&self, r: &CharacterRuntime, key: u32, height: i32) -> Option<[i32; 3]> {
        if self.target(r) != Some(key) {
            return None;
        }
        let [x, y, z] = r.position();
        let [dx, dy, dz] = self.offset(r, height);
        Some([
            x + if r.resources.facing == MovementDirection::Right {
                dx
            } else {
                -dx
            },
            y + dy,
            z + dz,
        ])
    }

    /// 75DC57、75DC70 的释放参数和抓取中断共享。
    pub(crate) fn release_speed(&self) -> [i32; 3] {
        [0, self.data[5], self.data[6]]
    }

    /// 76B754 在离开整个动作时解除关联，即使没有正常抛出也要释放目标。
    pub fn exit(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        effects: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if r.action.state == state() && next != state() {
            // 76B758 只在已进入抛出段后发 0 号保护消息，期限在退出时读取。
            if self.phase == Phase::Throw {
                let duration = r
                    .skills
                    .skills
                    .get(&SMASHER)
                    .context("missing smasher")?
                    .static_data(4, Some(modifier));
                r.start_defense_event(DefenseEvent::DisableDamageBox, duration)?;
            }
            effects.clear_phase();
            if self.held.is_some() {
                self.release = Some(false);
            }
            self.target = None;
        }
        Ok(())
    }

    /// 77A190、77A1AC 在活动对象注销时清 +347C，不抢占当前动作。离线对打传入自己的临时编号。
    pub(crate) fn retain_target(&mut self, scene: &[crate::action::Candidate]) {
        let Some(key) = self
            .target
            .or_else(|| self.held.map(|g| g.target))
            .or_else(|| self.thrown.as_ref().filter(|t| !t.created).map(|t| t.key))
        else {
            return;
        };
        let id = [(key >> 16) as u16, key as u16];
        if id[0] != 0 && !scene.iter().any(|c| c.network == Some(id)) {
            self.target = None;
            self.held = None;
            self.release = None;
            self.thrown = None;
        }
    }

    /// 已注销的受体不能在下一房间按复用的编号被再度绑定。
    pub(crate) fn leave_room(&mut self) {
        self.target = None;
        self.held = None;
        self.release = None;
        self.phase = Phase::Try;
        self.thrown = None;
    }
    /// 受击者在冲刺的每轮命中历史中都要排除。
    fn reset_hits(&self, r: &mut CharacterRuntime) {
        let history = &mut r.resources.motions.hit_history;
        history.reset_for_attack();
        if let Some(id) = self.target {
            // +48 的组合身份用作状态参数。命中历史必须和角色碰撞入口使用同一归属键。
            let key = match (id >> 16) as u16 {
                0x111 => crate::combat::hit_history::HitHistory::party_target([
                    (id >> 16) as u16,
                    id as u16,
                ]),
                0x211 => u32::from(id as u16),
                _ => id,
            };
            history.objects.insert(key);
        }
    }
    /// 768020、7680BE、76D9DB 在撤下旧动作前拒绝乱序或重复阶段。
    pub(crate) fn accepts(&self, r: &CharacterRuntime, args: &[i32]) -> bool {
        if !r.skills.skills.get(&SMASHER).is_some_and(|s| s.level > 0) {
            return false;
        }
        let active = r.action.state == state();
        match args {
            [0] => !active,
            [1, id] => {
                active
                    && self.phase == Phase::Try
                    && self.target.is_none_or(|key| key == *id as u32)
            }
            [2] => active && self.phase == Phase::Catch,
            [3, 0 | 1] => active && self.phase == Phase::Dash,
            _ => false,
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
        let level: [i32; 6] = std::array::from_fn(|i| {
            if i % 2 == 0 {
                skill.fixed_damage(i as i32, Some(modifier))
            } else {
                skill.attack_percent(i as i32, Some(modifier))
            }
        });
        self.phase = phase;
        let now = r.resources.now_ms;
        let facing = r.resources.facing;
        let stopped = MovementDirection::Stopped;
        match phase {
            Phase::Try => {
                self.target = None;
                self.thrown = None;
                self.release = None;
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
                    basic::multiply_skill_damage(attack, self.data[8]);
                }
                self.reset_hits(r);
                self.thrown = self
                    .target
                    .map(|id| body::Throw::new(id, level[5], level[4]))
                    .transpose()?;
                self.release = Some(true);
                let right = facing == MovementDirection::Right;
                // 76DFF3…76E0BF 强化抛出仅将主体垂直展开，负层跟随同一图形的锚点与寿命。
                let mut effect =
                    self.effects[usize::from(bonus)].independent(now, r.position(), right)?;
                if bonus {
                    effect.animation.set_flip_type(2);
                    effect
                        .attached
                        .push(crate::passive_object::AttachedAnimation {
                            offset: [0; 2],
                            scale: 1.,
                            ground: false,
                            path: self.effects[2].path.into(),
                            clock: self.effects[2].start(now)?,
                            layer: -1,
                        });
                }
                world.effects.push(effect);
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
        r.action.current_attack_skill = SMASHER;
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
            self.thrown = None;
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
                target.apply_state_notification(out.as_deref_mut())?;
            }
            // 75DB6E 对 +347C 的被抛者检查控制权，状态四在 75DD1C 的直击前发送。
            if thrown && target.runtime.controlling {
                let contact = self.thrown.as_mut().and_then(|t| t.contact(r));
                if out.is_none() {
                    self.install(
                        world,
                        r.network_identity,
                        Body::character(&target.runtime, id),
                        None,
                        true,
                        r.resources.now_ms,
                    )?;
                }
                return Ok(contact);
            }
        }
        Ok(None)
    }
}
