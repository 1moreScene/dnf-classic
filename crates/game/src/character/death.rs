//! 原 4CA0D0 case 5 及 4CBD70 的普通角色死亡动作；当前主体不替换、不重新开始。
use crate::character::damage::FallKind;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion},
    movement::{MovementAxisParameters, MovementDirection},
    movement_control::MovementAxisControl,
    runtime::CharacterRuntime,
    state::{CharacterState, DamagePhase},
};
use anyhow::{Result, ensure};
use serde::Serialize;

/// 死亡动作输出与 HP 变为零分开；仅记录当前角色实际产生的声音和碰撞开关。
#[derive(Clone, Debug, Serialize)]
pub enum DeathOutput {
    Sound(String),
    HitEnabled(bool),
    AttackEnabled(bool),
}
impl CharacterRuntime {
    /// 4ED097 → 4ED210。状态五以 +1E28 计时，满一秒才经 +70C 上报本机角色。
    pub fn death_report_due(&self) -> bool {
        IsMyControlObject(self)
            && self.hp.dead
            && GetState(&self.action) == CharacterState::Dead
            && self.resources.GetStateTimer()
                >= 1000
    }

    /// 原角色死后先完成倒地，缺少倒地主体才直接请求死亡；未控制对象等对等状态通知。
    pub(crate) fn update_death_request(&mut self) -> Result<()> {
        if !IsMyControlObject(self)
            || !self.hp.dead
            || matches!(
                GetState(&self.action),
                CharacterState::Damage
                    | CharacterState::Dead
                    | CharacterState::PickUp
                    | CharacterState::Down
            )
            || self.queue.pending.as_ref().is_some_and(|request| {
                matches!(
                    request.state,
                    CharacterState::Damage
                        | CharacterState::Dead
                        | CharacterState::PickUp
                        | CharacterState::Down
                )
            })
        {
            return Ok(());
        }
        self.request_fatal_fall();
        Ok(())
    }

    /// 抓取已在碰撞阶段解除后，处理没有附加对象继续维护的致死状态九（如眩晕）。
    pub fn release_dead_hold(&mut self) {
        if IsMyControlObject(self)
            && !self.held_desperado_actor()
            && self.hp.dead
            && GetState(&self.action) == CharacterState::Down
            && self.queue.pending.is_none()
        {
            self.request_fatal_fall();
        }
    }

    /// 4CBF1E…4CBFD6。使用共有倒地动作，缺失倒地主体时才直接进入死亡。
    fn request_fatal_fall(&mut self) {
        if self
            .resources
            .motion_handle(ActionMotion::DamageDown, 0)
            .is_none()
        {
            AddSetStatePacketActiveObject(&mut self.queue, CharacterState::Dead, vec![0], 3, true);
        } else {
            // 原 D26250/D26254 的两个只读整数均为四百；不是从动作表现反推的数值。
            AddSetStatePacketActiveObject(
                &mut self.queue,
                CharacterState::Damage,
                FallKind::Power.impact(400, 400),
                3,
                true,
            );
        }
    }
    /// 原死亡状态入口保留主体和竖直物理，只清空两个水平轴并暂停当前主体。
    pub(crate) fn enter_death(&mut self, mut request: ActionEntryRequest) -> Result<bool> {
        ensure!(
            !request.arguments.is_empty(),
            "death state argument missing"
        );
        let old = GetState(&self.action);
        self.character.begin_common_entry(old, &mut self.resources);
        self.action.begin_common_entry(&mut self.resources);
        // 原先查询来源角色并遍历活动附加效果；当前初始对象没有注册这两类消费者。
        self.death_outputs
            .push(DeathOutput::Sound(self.resources.death_sound.clone()));
        self.resources
            .play_attack_sound(&self.resources.death_sound.clone());
        self.resources.stop_sound_group(0);
        self.death_outputs.push(DeathOutput::HitEnabled(false));
        self.hit_enabled = false;
        self.death_outputs.push(DeathOutput::AttackEnabled(false));
        self.attack_enabled = false;
        self.resources
            .motions
            .set_paused(true, self.resources.now_ms)?;
        for axis in 0..2 {
            self.movement.SetStaticMoveInfo(
                axis,
                MovementAxisControl {
                    parameters: MovementAxisParameters {
                        straight_speed: 0,
                        diagonal_speed: 0,
                        acceleration: 0,
                    },
                    accept_direction_input: false,
                    stop_at_zero_velocity: false,
                },
                &mut self.physics,
            )?;
        }
        self.movement.SetStaticSpeedInfo(
            [0, 0],
            [1000, 1000],
            [1.; 2],
            &mut self.physics,
            &mut self.resources,
        )?;
        self.movement.set_directions(
            [MovementDirection::Stopped; 2],
            false,
            &mut self.physics,
            &mut self.resources,
        )?;
        request.reset_body_motion = false;
        self.action
            .finish_common_entry(request, &mut self.resources)?;
        self.character.finish_common_entry(
            &mut self.action,
            CharacterState::Dead,
            &mut self.resources,
        )?;
        Ok(true)
    }
    /// 原 4CCBE0 后倒地恢复阶段的致死门，无须等待起身动画结束。
    pub(crate) fn request_dead_after_landing(&mut self) -> bool {
        if IsMyControlObject(self)
            && self.hp.dead
            && crate::global::state::GetDownState(&self.action) == DamagePhase::Recovery
        {
            AddSetStatePacketActiveObject(&mut self.queue, CharacterState::Dead, vec![1], 3, true);
            return true;
        }
        false
    }
}
