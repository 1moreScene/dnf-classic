//! 50F83C 与 50DEEA 分别进入公共状态入口和更新。怪物由控制端决定下一状态，其他端接收 05。
use crate::global::animation::{
    AnimationSetPause, GetAniFrameNumber, GetAnimationFrameIndex, IsEnd, IsPause,
    ProcAnimation, SetAnimationCurrentTimeByFrame,
};
use crate::global::motion::{GetOppositeDirection, SetVelocity, SetZVelocityByHeight};
mod constructor;
#[cfg(test)]
mod tests;

use super::*;
use crate::{
    character::{
        active_status::{ActiveStatus, ActiveStatuses},
        damage::{DamageFrames, DamageRuntime},
        movement::MovementAxisParameters,
        state::DamagePhase,
    },
    combat::hit_reaction::{HitRecoveryRule, living_character_reaction},
    physics::{AxisMotionState, BASE_GRAVITY, MotionAxis, control::PhysicsControlState},
};

pub(super) struct Parameters {
    pub(super) damage_sound: Option<String>,
    recovery: i32,
    rigidity: i32,
    frames: DamageFrames,
    rule: HitRecoveryRule,
}

/// 地图怪物与召唤物共用同一份 ETC 规则。
pub(in crate::dungeon) struct Rules {
    rule: HitRecoveryRule,
}

impl Rules {
    /// 904556 的硬直恢复上下限每份目录只解析一次。
    pub(in crate::dungeon) fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self { rule: HitRecoveryRule::load(pvf, false)? })
    }

    /// 55A11F 清零，907018、514AD8 安装 MOB 声明，7C22C0 选择的派生构造器最后赋值。
    pub(super) fn parameters(
        &self,
        mob: &Doc,
        info: &MapMonster,
        recovery: i32,
    ) -> Result<Parameters> {
        let frames = match constructor::frames(info.monster_index) {
            Some(frames) => frames,
            None => mob
                .last("[lie frame]")
                .map(|row| row.numbers())
                .transpose()?
                .unwrap_or_default(),
        };
        let [
            airborne_hold,
            airborne_end,
            landing_start,
            landing_end,
            recovery_start,
        ] = frames;
        Ok(Parameters {
            // 904037 → 5132D6：MOB 受击声音独立于攻击方 ATK 的 hit wav。
            // 7FDABB、803173 在 MOB 初始化之后覆盖 +1F7C，仍由 7A6E20 消费。
            damage_sound: match info.monster_index {
                1013 | 55010 => Some("R_AMAZONES_DMG".into()), // 8614B1
                id if attack_motion::ice_tiger::family(id) => Some("R_ICETIGER_DMG".into()), // 86C571
                500..=502 => Some("R_DENDROID_DMG".into()), // 81B0F1
                id if native_rtti::zombie(id)=>Some("ZOMBIE_DMG".into()), // 838BAB
                id if get_up::hunter(id)=>Some("HUNTER_DMG".into()), // 81D328
                // 82A641、82AD21、82AFF1 写 +1F7C，光精灵的受击和死亡标签在原构造中交叉。
                id if lower_spirit::Class::select(id)==Some(lower_spirit::Class::Naias)=>Some("WATERSOUL_DMG".into()),
                id if lower_spirit::Class::select(id)==Some(lower_spirit::Class::Stalker)=>Some("DARKSOUL_DMG".into()),
                id if lower_spirit::Class::select(id)==Some(lower_spirit::Class::Wisp)=>Some("LIGHTSOUL_DIE".into()),
                1038 | 1040..=1042 => Some("BELIEVER_DMG".into()),
                50|51 => Some("FLYDRAGON_DMG".into()),
                70..=72 | 50007 => Some("DRAGONMAN_DMG".into()),
                80..=84 => Some("AMOR_HIT".into()),
                // 814DE0 → 81001D 为 CNSoldier 写入 +1F7C。
                id if knights::expeller_start(id).is_some() => Some("AMOR_HIT".into()),
                id if native_rtti::hakudo(id)=>Some("R_HAKUDO_HIT".into()), // 878F25
                3000 => Some("R_ZIEG_DMG".into()),
                3002 => Some("LOTUS_DMG".into()), // 820AAA…820AB5
                1043 => Some("R_B_RELIGION_DMG".into()),
                _ => mob.last("[damage sound]").and_then(|row| row.values.first())
                    .filter(|sound| !sound.is_empty()).cloned(),
            },
            recovery,
            rigidity: mob
                .get("[rigidity]")
                .map(|_| mob.scaled("[rigidity]", info.monster_level.into()))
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
    pub(super) map_adjustment: i32,
    pub(super) pending_sounds: usize,
    pub(super) runtime: DamageRuntime,
    pub(super) arguments: Vec<i32>,
    pub(super) axes: Option<[MotionAxis; 3]>,
    pub(super) phase: DamagePhase,

    started: i32,
    paused_until: Option<i32>,
}

impl Reaction {
    /// 从按模板和等级缓存的数据构造独立状态。
    pub(super) fn new(p: &Parameters) -> Self {
        Self {
            pending_sounds: 0,
            map_adjustment: 0,
            runtime: DamageRuntime::new(p.frames, p.rule, p.recovery),
            arguments: Vec::new(),
            axes: None,
            phase: DamagePhase::Impact,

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
    /// 虚表+130读取原+184对象暂停位；已冻结的主体帧本身不等于部分/完全对象暂停。
    pub(super) fn object_paused(&self,now:i32)->bool {
        self.reaction.paused_until.is_some_and(|end|end.wrapping_sub(now)>0)
    }

    /// +1FD4 仅在状态 4 有效。先前落地留下的阶段不能用于站立中的唤醒。
    pub(super) fn damage_phase(&self) -> Option<DamagePhase> {
        (self.state == State::Damage).then_some(self.reaction.phase)
    }

    /// 528AD0 等待硬直和倒地的阶段切换。只有空闲的控制对象才直接进入睡眠姿态。
    pub(super) fn advance_sleep(&mut self, now: i32) -> Result<()> {
        if !self.finish_reaction(now)? && self.data.down.is_some() && self.held.is_none() {
            self.enter_reaction(State::Damage, ActiveStatuses::sleep_arguments(), now)?;
        }
        Ok(())
    }

    /// 52936C 从睡眠退出时重放倒地恢复。死亡和抓取中的目标保留当前动作。
    pub(super) fn end_sleep(&mut self, now: i32) -> Result<()> {
        if self.state == State::Damage && self.hp > 0 && self.held.is_none() {
            self.enter_reaction(State::Damage, ActiveStatuses::sleep_arguments(), now)?;
        }
        Ok(())
    }

    /// 77D4A0 只接受弹起后落地且处于首段的受击对象。
    pub(super) fn landed_after_bounce(&self) -> bool {
        self.state == State::Damage && self.reaction.runtime.landed_after_bounce(self.reaction.phase)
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
        let attack = match self.state {
            State::Attack(i) => self.data.skills[i].attack.clone(),
            _ => None,
        }
        .unwrap_or_default();
        let args = DamageRuntime::equipment_knockback_arguments(
            attack,
            facing(self.right),
            index as i32,
            self.data.reaction.rigidity,
        );
        self.enter_reaction(State::Knockback(index), args, now)
    }

    /// CNSpirit 的 826A8B 调用 +158(1,FFFF680C,0,1) 走 4A7141 的八向描边，82B270 离开状态三时关闭。
    pub fn hit_outline(&self) -> Option<[u8; 4]> {
        (self.hp > 0 && matches!(self.state, State::Knockback(_))
            && native_rtti::spirit(self.info.monster_index)
            && self.reaction.arguments.get(5) == Some(&2))
            .then(|| [0x0c, 0x68, 0xff, self.alpha()])
    }

    /// 4BE410 先检查反应和霸体，再由 4C1E82 决定受击动作。只有目标控制端抽取受击序号。
    #[cfg(test)]
    pub(super) fn react(
        &mut self, attack: &AttackInfo, direction: MovementDirection,
        rigidity: i32, counter: bool, character: bool, now: i32,
    ) -> Result<()> {
        self.react_with_body(None, attack, direction, rigidity, counter, character, now)
    }

    /// 708125…70827C 只有实际倒地才取角色本体覆写，不能改变死亡、霸体和硬直的处理。
    pub(super) fn react_with_body(
        &mut self,
        body: Option<&mut PlayerCharacter>,
        attack: &AttackInfo,
        direction: MovementDirection,
        rigidity: i32,
        counter: bool,
        character: bool,
        now: i32,
    ) -> Result<()> {
        if self.held.is_some() || !attack.reacts_to_hit(self.human_armor()) || self.statuses.as_ref().is_some_and(|s| s.frozen()) {
            return Ok(());
        }
        let armor = self.other_armor() || self.script_protects(character);
        let mut defense = self.monster_defense(attack, false).with_ice_wall(self.ice_wall,character);
        if self.tree.is_some() {self.tree_defense(attack,!character,&mut defense);}
        if defense.reaction_type(i16::from(armor), attack.ignore_super_armor) != 0 {
            if defense.kind == 1 {
                self.pause_object(attack.hit_integer, now)?;
            }
            return Ok(());
        }
        let previous = self.damage_phase();
        let Some(down) =
            living_character_reaction(attack, previous.is_some() || self.position()[2] > 0)?
        else {
            return Ok(());
        };
        let mode = self.training.map(|t| t.reaction).unwrap_or_default();
        let (next, args) = if (down || mode != super::TrainingReaction::Normal) && self.data.down.is_some() {
            let mut args = body.and_then(|p| crate::combat::character_hit::HitCharacter::body_fall_arguments(p, direction, previous))
                .unwrap_or_else(|| DamageRuntime::fall_arguments(attack, direction, previous, counter));
            match mode {
                super::TrainingReaction::Airborne => {
                    args[1] = DamagePhase::Impact.native_code().into();
                    // ATK 没有上挑力或要求先向下反弹时，改用原距离型入参，按目标自身身高浮空。
                    if args[4] <= 0 || attack.bounce != 0 {
                        args[2] = 0;
                        args[4] = self.hit_height();
                    }
                }
                super::TrainingReaction::Down => {
                    args[1] = DamagePhase::Recovery.native_code().into();
                    args[2] = 0;
                    args[4] = 0;
                }
                super::TrainingReaction::Normal => {}
            }
            (State::Damage, args)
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
            // 801610、8A2657 的翼龙与 8269C0、826AB0 的下级精灵在非霸体受击时将本次 ATK 的 [knuck back] 置 2。
            // 只覆盖 4C2032 生成的第六项，避免改变下一只受击者的脚本资料。
            let mut args=DamageRuntime::knockback_arguments(attack, direction, index as i32, rigidity);
            if !armor && (matches!(self.info.monster_index,50|51) || native_rtti::spirit(self.info.monster_index)) {
                args.truncate(5);
                args.push(2);
            }
            (State::Knockback(index),args)
        };
        self.queue_damage_sound(attack);
        self.enter_reaction(next, args, now)?;
        self.pause_reaction(attack.hit_integer, now)
    }

    /// 4C1E2B..4C1E82 → 7A6E20。延迟攻击消耗一次随机数，比较两侧均调用 +504。
    pub(super) fn queue_damage_sound(&mut self, attack: &AttackInfo) {
        if !self.active() {
            return;
        }
        if attack.hit_attack_type == 2 {
            let _ = self.reaction.runtime.random_value();
        }
        if self.data.reaction.damage_sound.is_some() {
            self.reaction.pending_sounds += 1;
        }
    }

    /// 4FB830 在观察端也执行命中停顿。响应一保留原动作，响应二不触发反馈，其余等待受击轴。
    pub(super) fn pause_remote_hit(&mut self, kind: i32, ms: i32, now: i32) -> Result<()> {
        match kind {
            1 => self.pause_object(ms, now),
            2 => Ok(()),
            _ => self.pause_reaction(ms, now),
        }
    }

    /// 945E2F..945E6C 同类暂停只允许延长。4A7960 暂停当前主体，受击运动沿用同一截止时间。
    pub(super) fn pause_object(&mut self, ms: i32, now: i32) -> Result<()> {
        if ms <= 0 || (IsPause(&self.animation) && self.reaction.paused_until.is_none()) {
            return Ok(());
        }
        self.pause_reaction(ms, now)?;
        AnimationSetPause(&mut self.animation, true, now)?;
        Ok(())
    }

    /// 主动动作没有受击轴。跨过截止帧时仅推进本帧未暂停的部分，受击轴由 advance_reaction 推进。
    pub(super) fn object_elapsed(&mut self, now: i32, dt: i32) -> Result<(i32, bool)> {
        if self.reaction.axes.is_none()
            && IsPause(&self.animation)
            && let Some(end) = self.reaction.paused_until
        {
            let elapsed = now.wrapping_sub(end);
            if elapsed < 0 {
                return Ok((0, true));
            }
            self.reaction.paused_until = None;
            AnimationSetPause(&mut self.animation, false, end)?;
            return Ok((elapsed.min(dt), false));
        }
        Ok((dt, false))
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
            AnimationSetPause(&mut self.animation, true, now)?;
        }
        Ok(())
    }

    /// 4CA481、4CA65E 复用角色的计时、重量和浮空计算。切换主体后按 4C9620 定位阶段帧。
    pub(super) fn enter_reaction(&mut self, next: State, args: Vec<i32>, now: i32) -> Result<()> {
        if matches!(next,State::Knockback(_)) && let Some(fall)=self.toy_fall() {
            return self.enter_reaction(State::Damage,fall,now);
        }
        if next == State::Damage {self.reaction.runtime.brawler.fall();self.enter_body_fall(&args);}
        // 每次受击从模板和仍有效的光环取硬直恢复，不能沿用上一次受击的值。
        self.reaction.runtime.recovery = self.equipment_value(34, self.data.reaction.recovery);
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
                let motion = self.reaction.runtime.knockback(&args,self.reaction.runtime.recovery)?;
                self.right = self.data.direction(direction == MovementDirection::Right);
                (motion.speed, motion.acceleration)
            }
            State::Damage => {
                ensure!(self.data.down.is_some(), "missing monster down motion");
                let previous = self.damage_phase();
                let fall = self.reaction.runtime.fall(
                    &args,
                    previous,
                    self.position(),
                    direction,
                    self.data.weight,
                    BASE_GRAVITY + self.reaction.map_adjustment,
                )?;

                self.reaction.phase = fall.phase;
                direction = fall.direction;
                if !fall.landed {
                    self.right = self.data.direction(direction == MovementDirection::Right);
                }
                seek = fall.frame;
                physics.set_acceleration(2, BASE_GRAVITY + self.reaction.map_adjustment)?;
                SetZVelocityByHeight(&mut physics, self.fall_distance(fall.distance))?;
                (self.reaction.runtime.horizontal_speed, 0)
            }
            _ => anyhow::bail!("invalid monster reaction state"),
        };
        let movement = MovementAxisParameters {
            straight_speed: speed,
            diagonal_speed: speed,
            acceleration,
        }
        .resolve(GetOppositeDirection(direction), false, 1000);
        SetVelocity(&mut physics, 0, movement.velocity)?;
        physics.set_acceleration(0, movement.acceleration)?;
        physics.stop_acceleration_at_zero_velocity(0)?;
        if let Some(s) = &mut self.summon {
            s.launch = None;
        }
        self.switch_at(next, now, seek)?;
        self.awake = true;
        // 05 可能早于本房第一帧，暂停和击退均从接收时刻起算。
        self.last.get_or_insert(now);
        self.reaction.started = now;
        self.reaction.arguments = args;
        self.reaction.axes = Some(physics.axes);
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
            if IsPause(&self.animation) {
                AnimationSetPause(&mut self.animation, false, end)?;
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
                map.can_place_instance(&footprint, self.data.floating_height, &[], &self.passage)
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
        if blocked && let Some(args) = self.body_rebound(axes[2].velocity) {
            self.enter_reaction(State::Damage,args,now)?;
        }
        Ok(())
    }

    /// 4CC670、4CCA05 由垂直速度决定何时离开上升帧。远端用 04 同步的速度，不请求新状态。
    pub(super) fn advance_body(&mut self, now: i32) -> Result<Vec<usize>> {
        let mut entered=std::mem::take(&mut self.pending_body_frames);
        entered.extend(self.advance_body_inner(now)?);
        // 4CC195 → 4CC35A 在同一段步行中也重新取速度。先结算旧时钟，再由 ADE170 保留帧进度。
        if self.state == State::Moving
            && native_rtti::goblin_goblin(self.info.monster_index)
            && !IsPause(&self.animation)
            && let Some(speed) = self.motion_speed(self.state)
        {
            entered.extend(self.animation.setSpeedRate(speed, now)?);
        }
        Ok(entered)
    }

    /// 受击时保留原落地阶段，速度覆盖提前进入的帧交给上一层统一派发。
    fn advance_body_inner(&mut self, now:i32)->Result<Vec<usize>> {
        let Some(axes) = self.reaction.axes else {
            return ProcAnimation(&mut self.animation, now);
        };
        if self.state != State::Damage || self.reaction.phase == DamagePhase::Recovery {
            return ProcAnimation(&mut self.animation, now);
        }
        let frames = self.reaction.runtime.frames;
        let (hold, end) = if self.reaction.phase == DamagePhase::Impact {
            (frames.getDownUpFrame(), frames.getDownDownFrame())
        } else {
            (frames.getDownBounceUpFrame(), frames.landing_end)
        };
        if (hold == end && end == frames.getDownLieFrame()) || hold < 0 || end < 0
            || hold as usize >= GetAniFrameNumber(&self.animation)
        {
            return ProcAnimation(&mut self.animation, now);
        }
        let descending = axes[2].velocity <= 0. && self.reaction.paused_until.is_none();
        // 4CC712 和 4CCA2A 只判断两项是否相等。人偶师的反弹值为 3、2，
        // 下落时仍从当前帧前进一步。超出 ANI 的定位交给 AD6F00 的累计时间处理。
        let limit = if descending && hold != end { end.max(hold + 1) } else { hold };
        self.animation.phase_end = Some(limit as usize);
        let mut entered = ProcAnimation(&mut self.animation, now)?;
        if descending
            && hold != end
            && !IsEnd(&self.animation)
            && GetAnimationFrameIndex(&self.animation) == Some(hold as usize)
        {
            SetAnimationCurrentTimeByFrame(&mut self.animation, hold + 1, now)?;
            let next = ProcAnimation(&mut self.animation, now)?;
            entered.extend(next.into_iter().filter(|&i| i > hold as usize));
        }
        Ok(entered)
    }

    /// 4CC643 与 4C96BD 在受击结束时查询同一个眩晕槽。
    pub(super) fn stunned(&self) -> bool {
        self.statuses.as_ref().is_some_and(|s| s.has(ActiveStatus::Stun))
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
            self.switch(if self.stunned() { State::Held } else { State::Waiting }, now)?;
            return Ok(true);
        }
        let phase = self.reaction.phase;
        if phase == DamagePhase::Recovery {
            // 4CCC34 → 4C9660 → 7A6B50 只禁止起身。此前的落地、反弹仍须执行。
            if IsEnd(&self.animation) && self.stunned() {
                self.switch(State::Held, now)?;
            } else if IsEnd(&self.animation) && !self.statuses.as_ref().is_some_and(|s| s.has(ActiveStatus::Sleep)) {
                if self.dragon_rise(now)? {return Ok(true)}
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
