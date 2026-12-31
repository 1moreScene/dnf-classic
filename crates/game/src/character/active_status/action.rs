//! CNRDActiveStatus 在控制端通过公共状态队列驱动动作，接收端只执行状态通知。
use crate::character::damage::FallKind;
use crate::global::animation::GetCurrentAnimation;
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::object::{GetState, GetXPos};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::IsValidActiveStatus;
use super::{ActiveStatus, ActiveStatus::*, CharacterRuntime, CharacterState, Result};
use crate::{
    character::action_entry::ActionMotion,
    world::{CNRDMap, PassiveObjectCollision},
};
use dnf_protocol::peer::InputShakePacket;

impl super::ActiveStatuses {
    /// 525CD0、527190 的冰冻和石化立即请求状态九，52988C 的眩晕要等受击结束。
    pub(crate) fn requires_fixed_pose(&self, reacting: bool) -> bool {
        if reacting { self.frozen() } else { self.immobilized() }
    }

    /// 528AD0 等待倒地，5298C9 在首次进入状态九后置 +A8，眩晕中再次受击不重新暂停。
    pub(crate) fn wait_for_action(&mut self, kind: ActiveStatus, ready: bool, now: i32) {
        let slot = &mut self.slots[kind as usize];
        if !slot.is_active() || slot.is_paused() {
            return;
        }
        if !ready && kind == Sleep {
            slot.waiting_at.get_or_insert(now);
        } else if ready && let Some(at) = slot.waiting_at.take() {
            for v in &mut slot.instances {
                v.started = v.started.wrapping_add(now.wrapping_sub(at));
            }
        }
    }

    /// 4C01BC 在本次攻击的异常槽之前处理旧睡眠。526D53 的命中后检查独立进行。
    pub(crate) fn wakes_on_attack(
        &self,
        phase: Option<crate::character::state::DamagePhase>,
        reaction: i32,
    ) -> bool {
        phase == Some(crate::character::state::DamagePhase::Recovery)
            && reaction != 0
            && self.has(Sleep)
    }

    /// 528B9E 和 52936C 进入睡眠及结束睡眠使用相同的状态 4 恢复参数。
    pub(crate) fn sleep_arguments() -> Vec<i32> {
        FallKind::Distance.recovery()
    }
}

impl CharacterRuntime {
    /// 4C40CC 与 4C4101 检查普通角色受击动作。状态九是被固定的受击姿态，实际倒地为四。
    pub(super) fn supports_status_action(&self, kind: ActiveStatus) -> bool {
        let motions = &self.resources.motions;
        match kind {
            Freeze | Stone => motions.body_motion(ActionMotion::Damage1, 0).is_some(),
            Sleep => {
                GetState(&self.action) != CharacterState::Down
                    && motions.body_motion(ActionMotion::DamageDown, 0).is_some()
            }
            _ => true,
        }
    }

    /// 525CD0、527190、528AD0、52988C 先看当前及待收动作，再决定计时与请求。
    pub(super) fn update_status_actions(&mut self) {
        use CharacterState::{Damage, Dead, Down, Knockback};
        let now = self.resources.now_ms;
        let state = GetState(&self.action);
        let pending = self.queue.getSendState();
        let states = &mut self.resources.statuses;
        // 进入相应动作后才启动计时，在被击飞或硬直期间不提前消耗眩晕。
        for (kind, needed) in [(Sleep, Damage), (Stun, Down)] {
            states.wait_for_action(kind, state == needed, now);
        }
        let reacting = |s| matches!(s, Knockback | Damage | Dead);
        let busy = reacting(state) || pending.is_some_and(reacting);
        if states.requires_fixed_pose(busy) {
            if state != Down && pending != Some(Down) {
                AddSetStatePacketActiveObject(&mut self.queue, Down, vec![], 0, self.controlling);
            }
        } else if states.has(Sleep) && !busy {
            AddSetStatePacketActiveObject(
                &mut self.queue,
                Damage,
                super::ActiveStatuses::sleep_arguments(),
                3,
                self.controlling,
            );
        }
    }

    /// 52936C、529431、5294C6、527C00 的结束动作，仍按优先级与同帧的新命中仲裁。
    pub(super) fn end_status_action(&mut self, kind: ActiveStatus) {
        use CharacterState::{Damage, Down, Standing};
        if self.hp.dead {
            return;
        }
        if kind == Sleep && GetState(&self.action) == Damage {
            AddSetStatePacketActiveObject(
                &mut self.queue,
                Damage,
                super::ActiveStatuses::sleep_arguments(),
                3,
                self.controlling,
            );
        }
        // 529431、5294C6、527C00 分别请求恢复。+494 的剩余状态检查只控制挣脱输入。
        if matches!(kind, Freeze | Stone | Stun)
            && (GetState(&self.action) == Down
                || self.queue.getSendState() == Some(Down))
        {
            AddSetStatePacketActiveObject(&mut self.queue, Standing, vec![], 0, self.controlling);
        }
    }

    /// 4C8AD0 本机每第三次输入同时派发本地事件及 UDPPACKET_INPUT_SHAKE。
    pub(crate) fn input_shake(&mut self) {
        let states = &mut self.resources.statuses;
        if !self.controlling || !states.accepts_shake() {
            return;
        }
        states.shake_inputs = (states.shake_inputs + 1) % 3;
        if states.shake_inputs == 0 {
            if let Some(identity) = self.network_identity {
                states.outgoing_shakes.push(InputShakePacket { identity });
            }
            states.shake();
        }
    }

    /// 4BC190 切换两种受击姿态。4BC0A0 水平交替试移一像素，受阻时反查另一侧。
    pub(crate) fn apply_shake_feedback(
        &mut self,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> Result<()> {
        if self.resources.statuses.feedback.is_empty() {
            return Ok(());
        }
        for kind in std::mem::take(&mut self.resources.statuses.feedback) {
            if GetState(&self.action) != CharacterState::Down || !IsValidActiveStatus(self, kind) {
                continue;
            }
            if kind == Stun {
                let motions = &mut self.resources.motions;
                let Some((body, _)) = GetCurrentAnimation(motions) else {
                    continue;
                };
                let other = match body.action {
                    ActionMotion::Damage1 => ActionMotion::Damage2,
                    ActionMotion::Damage2 => ActionMotion::Damage1,
                    _ => continue,
                };
                if let Some(next) = motions.body_motion(other, 0) {
                    motions.setCurrentAnimation(Some(next))?;
                    motions.restart(self.resources.now_ms)?;
                    motions.set_paused(true, self.resources.now_ms)?;
                }
            } else {
                let mut direction = self.resources.statuses.shake_right;
                self.physics.axes[0].position =
                    self.shake_position(GetXPos(self), &mut direction, map, objects) as f32;
                self.resources.statuses.shake_right = direction;
            }
        }
        Ok(())
    }

    /// 4BC0A0 由冰冻、石化及 6C9F46 的触手拘束共用。不能穿过房间边界。
    pub(crate) fn shake_position(
        &self,
        x: i32,
        direction: &mut bool,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) -> i32 {
        if GetState(&self.action) != CharacterState::Down {
            return x;
        }
        for _ in 0..2 {
            let mut footprint = self.collision_footprint();
            let right = &mut *direction;
            footprint.position[0] = x;
            footprint.position[0] += if *right { 1 } else { -1 };
            *right = !*right;
            if map.is_none_or(|m| {
                IsMovablePosCollisionObject(m, &footprint, self.floating_height, objects)
            }) {
                return footprint.position[0];
            }
        }
        x
    }
}
