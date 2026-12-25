//! 81D430 的跳跃沿用 4CBD70 完成链，81D610 在 6 → 0 才调用 +6F0。
use super::*;
use crate::character::{
    StateRequestQueue,
    lifecycle::{CommonActionLifecycle, LifecycleEffect, MotionSnapshot},
    movement::jumping_parameters,
    state::{CharacterState, JumpMode, JumpPhase},
};
use crate::physics::{AxisMotionState, BASE_GRAVITY, GravityParameters, compute_lift_velocity};

impl Monster {
    /// 81D457 先发声，81DD32、81DE69 的 +301D 开关只允许两类进入状态六。
    pub(in crate::dungeon::battle) fn start_hunter_jump(&mut self, now: i32) -> Result<()> {
        self.native.sounds.push("HUNT_JUMP");
        if self.data.jump_motion.is_some() {
            self.switch(State::Jump(JumpPhase::Preparing), now)?;
        }
        Ok(())
    }

    /// 81D499 取能力表当前跳跃力。落地参数由公共完成链写零。
    fn jump_power(&self, phase: JumpPhase) -> i32 {
        if phase == JumpPhase::Landing {
            0
        } else {
            self.equipment_value(8, self.data.attack_motion.jump.unwrap().0)
        }
    }

    /// 05 的三个参数由角色与怪物共用的阶段编码器生成。
    pub(in crate::dungeon::battle) fn jump_arguments(&self, phase: JumpPhase) -> Vec<i32> {
        phase.arguments(JumpMode::Normal, self.jump_power(phase))
    }

    /// 05 安装当前阶段，位置和三轴由随后的 04 校正，不在接收端重抽方向或产生爆炸。
    pub(in crate::dungeon::battle) fn receive_monster_jump(
        &mut self,
        args: &[i32],
        now: i32,
    ) -> Result<bool> {
        if self.hp <= 0 || self.data.jump_motion.is_none() || args.len() != 3 {
            return Ok(false);
        }
        let phase = JumpPhase::from_native(args[0]);
        if matches!(phase, JumpPhase::Unrecognized(_)) || args != self.jump_arguments(phase) {
            return Ok(false);
        }
        self.sync.resuming = false;
        if self.state != State::Jump(phase) {
            if phase == JumpPhase::Preparing {
                self.start_hunter_jump(now)?;
            } else {
                self.install_jump_phase(phase, now, &mut vec![])?;
            }
        }
        Ok(true)
    }

    /// 81D2DE 赋值起跳帧 1、下落帧 3、落地帧 5。阶段内定位不重建 ANI 和装备层。
    fn install_jump_phase(
        &mut self,
        phase: JumpPhase,
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        if !matches!(self.state, State::Jump(_)) {
            self.switch(State::Jump(phase), now)?;
        }
        self.state = State::Jump(phase);
        self.state_changed = true;
        if phase == JumpPhase::Landing {
            self.attack_motion.axes = None;
        }
        self.seek_attack_frame(
            if phase == JumpPhase::Landing { 5 } else { 1 },
            now,
            entered,
        )
    }

    /// 81D891 每次进入状态六重新读取 +2430。两个轴分别比较，等距时走左和上。
    pub(in crate::dungeon::battle) fn advance_monster_jump(
        &mut self,
        phase: JumpPhase,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        if phase == JumpPhase::Airborne {
            self.fly(map, dt)?;
        }
        let vz = self.attack_motion.axes.map_or(0., |a| a[2].velocity);
        let motion_state = if self.position[2] <= 0. && vz < 0. {
            AxisMotionState::Blocked
        } else {
            AxisMotionState::Accelerating
        };
        let power = self.jump_power(phase);
        let mut queue = StateRequestQueue::new(MONSTER);
        let lifecycle = CommonActionLifecycle {
            state: CharacterState::Jump,
            controlling: party.controller,
            animation: self.animation.frame.map(|f| MotionSnapshot {
                frame: f as i32,
                finished: self.animation.finished,
                is_jump_motion: true,
            }),
            compound_animation: false,
            jump_phase: phase,
            jump_mode: JumpMode::Normal,
            jump_end_ms: 0,
            now_ms: now,
            jump_start_frame: 1,
            jump_fall_frame: 3,
            jump_power: power,
            vertical_velocity: vz,
            vertical_motion_state: motion_state,
            desired_horizontal: MovementDirection::Stopped,
            facing: facing(self.right),
            jump_attack_count: 0,
            air_turn_lock: 0,
        };
        for effect in lifecycle.process_completion(&mut queue) {
            if let LifecycleEffect::SeekBodyFrame(frame) = effect
                && self.animation.frame != Some(frame as usize)
            {
                self.seek_attack_frame(frame, now, entered)?;
            }
        }
        if !party.controller {
            return Ok(());
        }
        if phase == JumpPhase::Preparing && self.control.target.is_none() {
            return self.switch(State::Waiting, now);
        }
        let Some(req) = queue.pending else {
            return Ok(());
        };
        if req.state == CharacterState::Standing {
            return self.switch(State::Waiting, now);
        }
        let next = JumpPhase::from_native(req.arguments[0]);
        let key = self.control.target;
        let target = std::iter::once(player)
            .chain(party.others.iter().copied())
            .chain(apcs.iter().map(|a| &a.player))
            .find(|a| {
                a.runtime
                    .network_identity
                    .map(crate::action::Key::Character)
                    == key
                    && !a.runtime.hp.dead
            })
            .map(|a| a.runtime.position())
            .or_else(|| {
                party
                    .before
                    .iter()
                    .chain(party.after)
                    .find(|m| Some(crate::action::Key::Monster(m.identity())) == key && m.hp > 0)
                    .map(|m| m.position())
            });
        let Some(target) = target else {
            return self.switch(State::Waiting, now);
        };
        self.install_jump_phase(next, now, entered)?;
        if next == JumpPhase::Airborne {
            let (_, speed) = self.data.attack_motion.jump.unwrap();
            let mut physics = self.attack_physics();
            // 4CA0D0 经 4C9260 设置普通跳跃重力。平面速度的来源 1 仍包含装备和异常修正。
            let gravity = GravityParameters {
                base_gravity: BASE_GRAVITY,
                actor_adjustment: 0,
                map_adjustment: Some(0),
                jump_speed: speed,
                jump_speed_multiplier: 1.,
            };
            physics.set_acceleration(2, gravity.acceleration(false)?)?;
            physics.set_velocity(
                2,
                compute_lift_velocity(req.arguments[2], self.data.weight, speed)?,
            )?;
            let [x, y, _] = self.position();
            self.right = target[0] > x;
            let directions = [
                facing(self.right),
                if target[1] > y {
                    MovementDirection::Down
                } else {
                    MovementDirection::Up
                },
            ];
            let rate = self.movement_rate();
            for (i, params) in jumping_parameters(false, [1., 1.])?.into_iter().enumerate() {
                physics.set_velocity(i, params.resolve(directions[i], true, rate).velocity)?;
            }
            self.attack_motion.axes = Some(physics.axes);
        }
        Ok(())
    }
}

impl Battle {
    /// 501AA0 校验公共头后，81D96B 的 10h 直接进入 81D430，不读取随机值。
    pub(in crate::dungeon::battle) fn receive_hunter_jump(
        &mut self,
        sender: u16,
        p: &MonsterMessagePacket,
        now: i32,
    ) -> Result<bool> {
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.object
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
                && m.data.get_up.as_ref().is_some_and(|d| d.route.hunter())
        }) else {
            return Ok(false);
        };
        if !p.arguments.is_empty() || matches!(m.state, State::Jump(_)) {
            return Ok(false);
        }
        m.start_hunter_jump(now)?;
        Ok(true)
    }
}
