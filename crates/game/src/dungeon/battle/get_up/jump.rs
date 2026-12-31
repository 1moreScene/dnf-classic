//! 81D430 的跳跃沿用 4CBD70 完成链，81D610 在 6 → 0 才调用 +6F0。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::motion::{SetVelocity, SetZVelocity};
use super::*;
use crate::character::{
    StateRequestQueue,
    lifecycle::{CommonActionLifecycle, LifecycleEffect, MotionSnapshot},
    movement::jumping_parameters,
    state::{CharacterState, JumpMode, JumpPhase},
};
use crate::physics::{AxisMotionState, BASE_GRAVITY, GravityParameters, compute_lift_velocity};

impl Monster {
    /// 7F14D0、86713E 的跳跃来自方向选择，不要求空中继续持有攻击目标。
    pub(in crate::dungeon::battle) fn directional_jump(&self) -> bool {
        self.warrior_jump().is_some() || native_rtti::spider_jump(self.info.monster_index)
    }

    /// 7F1713…7F1776 两轴未全部停止时提交状态六。与 50B660 同轮的攻击请求可以覆盖它。
    pub(in crate::dungeon::battle) fn start_spider_jump(
        &mut self,
        walk: Walk,
        now: i32,
    ) -> Result<bool> {
        if !native_rtti::spider_jump(self.info.monster_index) {
            return Ok(false);
        }
        if let Walk::Direction(step) = walk
            && step != [0; 2]
            && self.data.jump_motion.is_some()
            && matches!(self.state, State::Waiting | State::Moving)
            && !self
                .statuses
                .as_ref()
                .is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::Hold))
        {
            self.native_ai_mode.jump_direction = step;
            if step[0] != 0 {
                self.right = step[0] > 0;
            }
            self.switch(State::Jump(JumpPhase::Preparing), now)?;
        }
        // 停止或者已提交跳跃时均不能再用步行动画移动一次。
        Ok(true)
    }

    /// 7EFF6A…7F0082 的直行、斜行速度分别截断。纵向有输入时单独取一次余数。
    fn spider_jump_velocity(&mut self, rate: i32) -> [f32; 2] {
        use crate::character::movement::MovementAxisParameters;
        let [x, y] = self.native_ai_mode.jump_direction;
        let diagonal = x != 0 && y != 0;
        let small = y != 0 && self.reaction.runtime.random_value() as i32 % 100 >= 50;
        let axis = |direction, divisor| {
            MovementAxisParameters {
                straight_speed: rate / (4 * divisor),
                diagonal_speed: rate / (10 * divisor),
                acceleration: 0,
            }
            .resolve(direction, diagonal, rate)
            .velocity
        };
        [
            if x == 0 { 0. } else { axis(facing(x > 0), 1) },
            if y == 0 {
                0.
            } else {
                axis(
                    if y > 0 {
                        MovementDirection::Down
                    } else {
                        MovementDirection::Up
                    },
                    if small { 2 } else { 1 },
                )
            },
        ]
    }

    /// 8658D3…8658E3 为 0、1、2，81D2DE…81D2F2 为 1、3、5。
    fn monster_jump_frames(&self) -> [i32; 3] {
        if native_rtti::spider_jump(self.info.monster_index) {
            // 7EFE4B…7EFE5B 写入 +2010、+2014、+2018。
            [0, 2, 3]
        } else if self.warrior_jump().is_some() {
            [0, 1, 2]
        } else {
            [1, 3, 5]
        }
    }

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
            self.equipment_value(stat::JUMP_POWER, self.data.attack_motion.jump.unwrap().0)
        }
    }

    /// 05 的三个参数由角色与怪物共用的阶段编码器生成。
    pub(in crate::dungeon::battle) fn jump_arguments(&self, phase: JumpPhase) -> Vec<i32> {
        // 8671B7、8671C6、8671D5 首包三个零，4CCD0E 在转入腾空时才读取实际跳跃力。
        let power = if phase == JumpPhase::Preparing && self.warrior_jump().is_some() {
            0
        } else {
            self.jump_power(phase)
        };
        phase.arguments(JumpMode::Normal, power)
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
                if self.warrior_jump().is_some() {
                    self.switch(State::Jump(phase), now)?;
                } else {
                    self.start_hunter_jump(now)?;
                }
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
        let previous = self.state;
        self.state = State::Jump(phase);
        if self.info.monster_index == 50089 && self.state != previous {
            self.request_speech_with_chance(24, Some(5), Some(5));
        }
        self.state_changed = true;
        if phase == JumpPhase::Landing {
            self.attack_motion.axes = None;
        }
        let [start, _, landing] = self.monster_jump_frames();
        self.seek_attack_frame(
            if phase == JumpPhase::Landing {
                landing
            } else {
                start
            },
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
        let [start, fall, _] = self.monster_jump_frames();
        let mut queue = StateRequestQueue::new(MONSTER);
        let lifecycle = CommonActionLifecycle {
            state: CharacterState::Jump,
            controlling: party.controller,
            animation: GetAnimationFrameIndex(&self.animation).map(|f| MotionSnapshot {
                frame: f as i32,
                finished: IsEnd(&self.animation),
                is_jump_motion: true,
            }),
            compound_animation: false,
            jump_phase: phase,
            jump_mode: JumpMode::Normal,
            jump_end_ms: 0,
            now_ms: now,
            jump_start_frame: start,
            jump_fall_frame: fall,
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
                && GetAnimationFrameIndex(&self.animation) != Some(frame as usize)
            {
                self.seek_attack_frame(frame, now, entered)?;
            }
        }
        if !party.controller {
            return Ok(());
        }
        if phase == JumpPhase::Preparing
            && self.control.target.is_none()
            && !self.directional_jump()
        {
            return self.switch(State::Waiting, now);
        }
        let Some(req) = queue.pending else {
            return Ok(());
        };
        if req.state == CharacterState::Standing {
            self.switch(State::Waiting, now)?;
            return self.warrior_landing(player, party, apcs, now);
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
        if target.is_none() && !self.directional_jump() {
            return self.switch(State::Waiting, now);
        }
        self.install_jump_phase(next, now, entered)?;
        if next == JumpPhase::Airborne {
            let (_, speed) = self.data.attack_motion.jump.unwrap();
            let mut physics = self.attack_physics();
            // 4CA0D0 经 4C9260 设置普通跳跃重力。平面速度的来源 1 仍包含装备和异常修正。
            let gravity = GravityParameters {
                base_gravity: BASE_GRAVITY,
                actor_adjustment: 0,
                map_adjustment: Some(self.reaction.map_adjustment),
                jump_speed: speed,
                jump_speed_multiplier: 1.,
            };
            physics.set_acceleration(2, gravity.acceleration(false)?)?;
            SetZVelocity(
                &mut physics,
                compute_lift_velocity(req.arguments[2], self.data.weight, speed)?,
            )?;
            if native_rtti::spider_jump(self.info.monster_index) {
                for (i, velocity) in self
                    .spider_jump_velocity(self.movement_rate())
                    .into_iter()
                    .enumerate()
                {
                    SetVelocity(&mut physics, i, velocity)?;
                }
                self.attack_motion.axes = Some(physics.axes);
                return Ok(());
            }
            let directions = if self.warrior_jump().is_some() {
                self.warrior_jump_axes()
                    .unwrap_or([MovementDirection::Stopped; 2])
            } else {
                let [x, y, _] = self.position();
                let target = target.context("missing jump target")?;
                self.right = target[0] > x;
                [
                    facing(self.right),
                    if target[1] > y {
                        MovementDirection::Down
                    } else {
                        MovementDirection::Up
                    },
                ]
            };
            let rate = self.movement_rate();
            let diagonal = !directions.contains(&MovementDirection::Stopped);
            for (i, params) in jumping_parameters(false, [1., 1.])?.into_iter().enumerate() {
                SetVelocity(
                    &mut physics,
                    i,
                    params.resolve(directions[i], diagonal, rate).velocity,
                )?;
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
