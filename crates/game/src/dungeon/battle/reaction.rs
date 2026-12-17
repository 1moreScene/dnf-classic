//! 50F83C 与 50DEEA 分别进入公共状态入口和更新。怪物由控制端决定下一状态，其他端接收 05。
use super::*;
use crate::{
    character::{
        damage::{DamageFrames, DamageRuntime},
        movement::MovementAxisParameters,
        state::DamagePhase,
    },
    combat::hit_reaction::{HitRecoveryRule, living_character_reaction},
    physics::{AxisMotionState, BASE_GRAVITY, MotionAxis, control::PhysicsControlState},
};

pub(super) struct Parameters {
    recovery: i32,
    rigidity: i32,
    frames: DamageFrames,
    rule: HitRecoveryRule,
}

/// 地图怪物与召唤物共用同一份 ETC 规则和同版本 PVF 的倒地动作范例。
pub(in crate::dungeon) struct Rules {
    rule: HitRecoveryRule,
    example: Option<(Vec<i32>, [i32; 5])>,
}

impl Rules {
    /// 每份目录只解析一次。范例仅用于时序完全相同且未声明阶段的动作，不覆盖 MOB 自身的声明。
    pub(in crate::dungeon) fn load(pvf: &Archive) -> Result<Self> {
        let source = "monster/goblin/sample.mob";
        let example = if pvf.find(source).is_ok() {
            let doc = Doc::parse(&pvf.read(source)?)?;
            let path = doc
                .resource(source, "[down motion]", 0)?
                .context("missing sample down motion")?;
            let animation = Animation::parse(&pvf.read(&path)?)?;
            let clip = AnimationClip::from_animation(&animation)?;
            Some((
                clip.frames.iter().map(|f| f.delay_ms).collect(),
                doc.field("[lie frame]")?.numbers()?,
            ))
        } else {
            None
        };
        Ok(Self {
            rule: HitRecoveryRule::load(pvf, false)?,
            example,
        })
    }

    /// 904556 读硬直恢复上下限。907018、514AD8 依次安装浮空、落地、恢复五个阶段帧。
    pub(super) fn parameters(
        &self,
        mob: &Doc,
        level: u8,
        recovery: i32,
        down: Option<&Motion>,
    ) -> Result<Parameters> {
        let frames = if let Some(row) = mob.last("[lie frame]") {
            row.numbers()?
        } else if let (Some(m), Some((timing, frames))) = (down, &self.example)
            && m.clip
                .frames
                .iter()
                .map(|f| f.delay_ms)
                .eq(timing.iter().copied())
        {
            // 这是同版资源对照，尚未证实 EXE 对缺省声明的全部处理。
            *frames
        } else {
            // 55A11F…55A13F 初始化未声明的五个值。
            [0; 5]
        };
        let [
            airborne_hold,
            airborne_end,
            landing_start,
            landing_end,
            recovery_start,
        ] = frames;
        Ok(Parameters {
            recovery,
            rigidity: mob
                .get("[rigidity]")
                .map(|_| mob.scaled("[rigidity]", level.into()))
                .transpose()?
                .unwrap_or_default(),
            frames: DamageFrames {
                airborne_hold,
                airborne_end,
                landing_start,
                landing_end,
                recovery_start,
            },
            rule: self.rule,
        })
    }
}

/// 怪物不依赖 Damage1/2 的帧长计时。保留 05 原始参数，控制权转移时不再随机选择主体。
pub(super) struct Reaction {
    pub(super) runtime: DamageRuntime,
    pub(super) arguments: Vec<i32>,
    pub(super) axes: Option<[MotionAxis; 3]>,
    phase: DamagePhase,
    bounced: bool,
    started: i32,
    paused_until: Option<i32>,
}

impl Reaction {
    /// 从按模板和等级缓存的数据构造独立状态。
    pub(super) fn new(p: &Parameters) -> Self {
        Self {
            runtime: DamageRuntime::new(p.frames, p.rule, p.recovery),
            arguments: Vec::new(),
            axes: None,
            phase: DamagePhase::Impact,
            bounced: false,
            started: 0,
            paused_until: None,
        }
    }

    /// 站立、主动动作和死亡均释放上一击的轴参数。
    pub(super) fn clear(&mut self) {
        self.axes = None;
        self.arguments.clear();
        self.paused_until = None;
    }
}

impl Monster {
    /// 77D4A0 只接受弹起后落地且处于首段的受击对象。
    pub(super) fn landed_after_bounce(&self) -> bool {
        self.state == State::Damage && self.reaction.bounced
            && self.reaction.phase == DamagePhase::Impact
            && !matches!(self.reaction.runtime.kind, 2 | 3)
    }
    /// 46E6A6..46E882 读取目标自己的 ATK 和朝向，固定传第六项 1，走原状态 3 的控制与同步。
    pub fn equipment_knockback(
        &mut self,
        local: u16,
        owner_knockback: bool,
        now: i32,
    ) -> Result<()> {
        if self.master() != Some(local) || !self.active() || self.acknowledged || self.hp <= 0 {
            return Ok(());
        }
        let index = match &self.data.damage {
            [None, None] => return Ok(()),
            [Some(_), None] => 0,
            [None, Some(_)] => 1,
            _ if owner_knockback => usize::from(self.state == State::Knockback(0)),
            _ => (self.reaction.runtime.random_value() & 1) as usize,
        };
        let mut attack = match self.state {
            State::Attack(i) => self.data.skills[i].attack.clone(),
            _ => None,
        }
        .unwrap_or_default();
        if attack.hit_attack_type == 2 {
            attack.hit_attack_type = 3;
        }
        attack.knuck_back = 1;
        let args = DamageRuntime::knockback_arguments(
            &attack,
            facing(self.right),
            index as i32,
            self.data.reaction.rigidity,
        );
        self.enter_reaction(State::Knockback(index), args, now)
    }

    /// 4BE410 先检查反应和霸体，再由 4C1E82 决定受击动作。只有目标控制端抽取受击序号。
    pub(super) fn react(
        &mut self,
        attack: &AttackInfo,
        direction: MovementDirection,
        rigidity: i32,
        now: i32,
    ) -> Result<()> {
        if !attack.reacts_to_hit(self.human_armor()) || self.statuses.as_ref().is_some_and(|s| s.frozen()) {
            return Ok(());
        }
        let armor = self.animation.current_frame().and_then(|f| f.damage_type) == Some(1);
        if armor && attack.ignore_super_armor == 0 {
            return Ok(());
        }
        let previous = (self.state == State::Damage).then_some(self.reaction.phase);
        let Some(down) =
            living_character_reaction(attack, previous.is_some() || self.position()[2] > 0)?
        else {
            return Ok(());
        };
        let (next, args) = if down && self.data.down.is_some() {
            (
                State::Damage,
                DamageRuntime::fall_arguments(attack, direction, previous),
            )
        } else {
            let index = match &self.data.damage {
                [None, None] => return Ok(()),
                [Some(_), None] => 0,
                [None, Some(_)] => 1,
                _ => match self.state {
                    State::Knockback(i) => 1 - i,
                    _ => (self.reaction.runtime.random_value() & 1) as usize,
                },
            };
            (
                State::Knockback(index),
                DamageRuntime::knockback_arguments(attack, direction, index as i32, rigidity),
            )
        };
        self.enter_reaction(next, args, now)?;
        self.pause_reaction(attack.hit_integer, now)
    }

    /// 4FB830 的命中暂停同时冻结受击主体、硬直计时和击退，不妨碍下一次真实命中。
    pub(super) fn pause_reaction(&mut self, pause: i32, now: i32) -> Result<()> {
        if pause > 0
            && self
                .reaction
                .paused_until
                .is_none_or(|end| end.wrapping_sub(now) < pause)
        {
            self.reaction.paused_until = Some(now.wrapping_add(pause));
        }
        if self.reaction.axes.is_some()
            && self
                .reaction
                .paused_until
                .is_some_and(|end| end.wrapping_sub(now) > 0)
        {
            self.animation.set_paused(true, now)?;
        }
        Ok(())
    }

    /// 4CA481、4CA65E 复用角色的计时、重量和浮空计算。切换主体后按 4C9620 定位阶段帧。
    pub(super) fn enter_reaction(&mut self, next: State, args: Vec<i32>, now: i32) -> Result<()> {
        // 每次受击从模板和仍有效的光环取硬直恢复，不能沿用上一次受击的值。
        self.reaction.runtime.recovery = self.equipment_value(30, self.data.reaction.recovery);
        let mut direction = match args.first() {
            Some(0) => MovementDirection::Left,
            Some(1) => MovementDirection::Right,
            Some(4) => facing(self.right),
            _ => anyhow::bail!("invalid monster hit direction"),
        };
        let mut physics = PhysicsControlState {
            axes: self.position.map(|position| MotionAxis {
                position,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            }),
            owner_attached: true,
            locally_controlled: true,
            synchronization_needed: 0,
        };
        let mut seek = None;
        let (speed, acceleration) = match next {
            State::Knockback(i) => {
                ensure!(
                    matches!(args.len(), 5 | 6)
                        && self.data.damage.get(i).is_some_and(Option::is_some)
                        && args[2] == i as i32,
                    "invalid monster knockback"
                );
                let motion = self.reaction.runtime.knockback(&args)?;
                self.right = direction == MovementDirection::Right;
                (motion.speed, motion.acceleration)
            }
            State::Damage => {
                ensure!(self.data.down.is_some(), "missing monster down motion");
                let previous = (self.state == State::Damage).then_some(self.reaction.phase);
                let fall = self.reaction.runtime.fall(
                    &args,
                    previous,
                    self.position(),
                    direction,
                    self.data.weight,
                    BASE_GRAVITY,
                )?;
                // 4CA73F 的 +1FE0 在弹起时设置，在连续落地分段间保留。
                self.reaction.bounced = matches!(self.reaction.runtime.kind, 2 | 3)
                    || (fall.landed && self.reaction.bounced);
                self.reaction.phase = fall.phase;
                direction = fall.direction;
                if !fall.landed {
                    self.right = direction == MovementDirection::Right;
                }
                seek = fall.frame;
                physics.set_acceleration(2, BASE_GRAVITY)?;
                physics.set_vertical_distance_velocity(fall.distance)?;
                (self.reaction.runtime.horizontal_speed, 0)
            }
            _ => anyhow::bail!("invalid monster reaction state"),
        };
        let movement = MovementAxisParameters {
            straight_speed: speed,
            diagonal_speed: speed,
            acceleration,
        }
        .resolve(direction.opposite(), false, 1000);
        physics.set_velocity(0, movement.velocity)?;
        physics.set_acceleration(0, movement.acceleration)?;
        physics.stop_acceleration_at_zero_velocity(0)?;
        if let Some(s) = &mut self.summon {
            s.launch = None;
        }
        self.switch(next, now)?;
        self.awake = true;
        // 05 可能早于本房第一帧，暂停和击退均从接收时刻起算。
        self.last.get_or_insert(now);
        self.reaction.started = now;
        self.reaction.arguments = args;
        self.reaction.axes = Some(physics.axes);
        if let Some(frame) = seek {
            self.animation.seek_to_frame(frame, now)?;
            self.animation.advance(now)?;
        }
        self.pause_reaction(0, now)
    }

    /// 受击运动和状态时钟共用暂停边界，原 520B50 的单轴通行检查阻止穿墙。
    pub(super) fn advance_reaction(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        controller: bool,
    ) -> Result<()> {
        let Some(mut axes) = self.reaction.axes else {
            return Ok(());
        };
        let mut elapsed = dt.min(now.wrapping_sub(self.reaction.started).max(0));
        if let Some(end) = self.reaction.paused_until {
            let remaining = now.wrapping_sub(end);
            let active = remaining.clamp(0, elapsed);
            self.reaction.started = self.reaction.started.wrapping_add(elapsed - active);
            if remaining < 0 {
                return Ok(());
            }
            self.reaction.paused_until = None;
            if self.animation.is_paused() {
                self.animation.set_paused(false, end)?;
            }
            elapsed = active;
        }
        if !controller || elapsed == 0 {
            return Ok(());
        }
        let mut footprint = self.footprint();
        let x = &mut axes[0];
        let decelerating = x.acceleration != 0;
        let blocked = x.advance(
            elapsed,
            Some(&mut |v| {
                footprint.position[0] = v;
                map.can_place_character(&footprint, footprint.position[2], &[])
            }),
        )? == AxisMotionState::Blocked;
        if decelerating && x.acceleration_remaining_ms == 0 {
            x.velocity = 0.;
        }
        if blocked {
            x.acceleration = 0;
            x.acceleration_remaining_ms = 0;
            x.velocity = 0.;
            let hit = &mut self.reaction.runtime;
            if self.state == State::Damage
                && self.reaction.phase == DamagePhase::Impact
                && hit
                    .impact_start_x
                    .is_some_and(|start| start != x.position as i32)
            {
                hit.horizontal_speed /= -5;
                x.velocity = hit.horizontal_speed as f32;
                hit.impact_start_x = None;
            }
        }
        self.position[0] = x.position;
        if self.state == State::Damage {
            axes[2].advance(elapsed, None)?;
            axes[2].position = axes[2].position.max(0.);
            self.position[2] = axes[2].position;
            let hit = &mut self.reaction.runtime;
            hit.max_height = hit.max_height.max(self.position[2] as i32);
        }
        self.reaction.axes = Some(axes);
        Ok(())
    }

    /// 原 4CC670 的下降段由两端的动画共同消费，接收端用 04 同步的轴方向切帧，不产生新的状态请求。
    pub(super) fn advance_reaction_frame(&mut self, now: i32) -> Result<()> {
        let Some(axes) = self.reaction.axes else {
            return Ok(());
        };
        let phase = self.reaction.phase;
        if self.state != State::Damage
            || phase == DamagePhase::Recovery
            || self.reaction.paused_until.is_some()
            || axes[2].velocity > 0.
            || axes[2].position <= 0.
        {
            return Ok(());
        }
        let frames = self.reaction.runtime.frames;
        let (hold, end) = if phase == DamagePhase::Impact {
            (frames.airborne_hold, frames.airborne_end)
        } else {
            (frames.landing_start, frames.landing_end)
        };
        if hold != end && self.animation.frame == usize::try_from(hold).ok() {
            self.animation.seek_to_frame(hold + 1, now)?;
            self.animation.advance(now)?;
        }
        Ok(())
    }

    /// 4CC623 的状态 3 看硬直时钟，4CC670 的状态 4 看落地与恢复帧。只有控制端请求新状态。
    pub(super) fn finish_reaction(&mut self, now: i32) -> Result<bool> {
        let Some(axes) = self.reaction.axes else {
            return Ok(false);
        };
        if self.reaction.paused_until.is_some() {
            return Ok(true);
        }
        let hit = &self.reaction.runtime;
        if matches!(self.state, State::Knockback(_)) {
            if now.wrapping_sub(self.reaction.started) < hit.knockback_duration_ms {
                return Ok(true);
            }
            self.switch(State::Waiting, now)?;
            return Ok(true);
        }
        let phase = self.reaction.phase;
        if phase == DamagePhase::Recovery {
            if self.animation.finished {
                self.switch(
                    if self.data.sitting.is_some() {
                        State::Sitting
                    } else {
                        State::Waiting
                    },
                    now,
                )?;
            }
        } else if axes[2].velocity <= 0. && axes[2].position <= 0. {
            let args = hit.landing_arguments(phase);
            self.enter_reaction(State::Damage, args, now)?;
        }
        Ok(true)
    }
}
