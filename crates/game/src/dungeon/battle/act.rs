//! AF5050、AEB972、4FB5F0。脚本怪物按攻击动作的帧创建独立物件，控制者分配席位域标识。
use crate::global::animation::{
    GetAnifRotateAngle, GetAnimationFrameIndex, GetFrameStartTime, IsEnd, ProcAnimation,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::status::IsSetActiveStatus;
use super::*;
use crate::{
    action::{Candidate, Create, Identity},
    passive_object::{ObjectDefinition, ObjectSpawn, moving},
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
        passive_network,
    },
};
use dnf_pvf::particle::ParticleDocument;

use crate::action::{ActionTarget, Appendage, Command, Event, Program, Subject};

/// AEC051 对发动者与 MOVE TARGET 共用同一落点查找和通行检查。
pub(super) fn teleport_position(
    map: &CNRDMap,
    footprint: CollisionFootprint,
    floating: i32,
    passage: &crate::world::ObjectPassList,
    [x, y, z]: [i32; 3],
) -> Option<[i32; 3]> {
    if z < 0 {
        return None;
    }
    let [x, y] = crate::global::motion::SimpleMoveToNearMovablePos([x, y], 200, |x, y| {
        let footprint = CollisionFootprint { position: [x, y, z], ..footprint };
        map.can_place_instance(&footprint, floating, &[], passage)
    })?;
    Some([x, y, z])
}

/// AE79B7…AE79F9 以 +484 返回值为自定义动作基址，动作槽由 SET ACTION 参数提供。
pub(super) fn custom_slots(
    motion: &super::Motion,
    work: &mut std::collections::BTreeSet<usize>,
    count: usize,
) {
    if let Some(program) = &motion.movement {
        for cmd in program.declarations() {
            match cmd {
                Command::SetAction(ActionTarget::Custom(n))
                | Command::AtEnd(ActionTarget::Custom(n)) => {
                    work.insert(*n);
                }
                Command::SelectCustom(options) => work.extend(options.iter().copied()),
                // 只展开 MOB 实际存在的槽，抽签仍发生在动作实例的行为执行时。
                Command::RandomCustom([lo, hi]) => {
                    work.extend(*lo as usize..(*hi as usize + 1).min(count));
                }
                _ => {}
            }
        }
    }
}

/// 对位移、换招或跨对象直接行为建立执行状态。保留原槽位和条件，不能把不支持的抓取检查当成通过。
pub(super) fn movement(
    doc: &dnf_pvf::action::ActionDocument,
    proc_available: bool,
) -> Result<Option<Box<Program>>> {
    if doc.behaviors.is_empty() && doc.triggers.is_empty() {
        return Ok(None);
    }
    let mut controls = doc.clone();
    controls.motion.clear();
    Ok(Some(Box::new(Program::monster_movement(
        &controls,
        proc_available,
    )?)))
}

#[derive(Default, Clone)]
pub(super) struct AttackState {
    pub(super) file: Option<String>,
    pub(super) disabled: bool,
}

#[derive(Default)]
pub(super) struct Movement {
    pub(super) can_change_height: bool,
    pub(super) attack: AttackState,
    pub(super) frames: Vec<(usize, AttackState)>,
    pub(super) resets: Vec<usize>,
    pub(super) evaluated: bool,
    pub(super) state: crate::action::State,
    pub(super) winds: Vec<(dnf_protocol::peer::BehaviorPacket, [i32; 5], i32)>,
    // 13h 成功命中的受体用于核对同一攻击的 33h。一次攻击可以有多个目标，未命中不登记。
    pub(super) confirmed_hits: std::collections::BTreeSet<Identity>,
    /// 只有当前 ACT 监听本体接触时，才保留异席 13h 需要的判交帧。
    pub(super) contacts: Option<Box<act_target::Contacts>>,
    pub(super) behaviors_received: std::collections::BTreeSet<(u16, u16, usize)>,
    pub(super) vars: BTreeMap<String, i32>,
    start: i32,
    pub(super) initial: Vec<usize>,
    pub(super) velocity: [f32; 3],
    /// AED9F9 之后同一组 SET SPEED 对新状态生效，前一帧残余速度不沿用。
    pub(super) next_velocity: Option<(State, [Option<f32>; 3])>,
    entering: bool,
    pub(super) damage: usize,
    pub(super) creations: Vec<(usize, Candidate, Candidate)>,
    // 由 33h 确认的接收端声明，与本机待发布队列隔离，换主时不能重新发射。
    pub(super) received_creations: Vec<(usize, Candidate, Candidate)>,
    /// 自身 ACT 先进入了创建帧时保留现场时钟。换动作随 Movement 释放，不跨怪物或动作复用。
    summoner_frames: BTreeMap<usize, i32>,
    casting: Option<(i32, i32)>,
    last_hit: Option<crate::action::Key>,
    pub(super) successes: Vec<(Option<crate::action::Key>, Option<usize>)>,
    pub(super) targets: act_target::Targets,
    pub(super) teleported: bool,
    pub(super) hit: Option<crate::action::Key>,
    next: Option<State>,
    /// 远端已经越过触发点但还在等待 05 时，接管后只提交一次。
    pub(super) pending: Option<State>,
}

impl Movement {
    /// AEB490 的下一状态与参数只属于当前动作。被打断后不继承这次动作的计时和速度。
    pub(super) fn new(program: &Program, start: i32) -> Self {
        Self {
            // 仅有震屏、创建或切换攻击资料的 ACT 不授予 04 改变高度的能力。
            can_change_height: program.declarations().any(|cmd| {
                matches!(cmd, Command::Speed([_, _, Some(_)], _) | Command::Teleport(_))
                    || matches!(cmd, Command::Force(spec) if spec.moves_source())
            }),
            attack: Default::default(),
            frames: Vec::new(),
            resets: Vec::new(),
            evaluated: false,
            state: crate::action::State::new(program, start),
            winds: Vec::new(),
            confirmed_hits: Default::default(),
            contacts: program.observes_attack_success().then(Box::default),
            behaviors_received: Default::default(),
            vars: BTreeMap::new(),
            start,
            initial: Vec::new(),
            velocity: [0.; 3],
            next_velocity: None,
            entering: true,
            damage: 0,
            creations: Vec::new(),
            received_creations: Vec::new(),
            summoner_frames: BTreeMap::new(),
            casting: None,
            last_hit: None,
            successes: Vec::new(),
            targets: Default::default(),
            teleported: false,
            hit: None,
            next: None,
            pending: None,
        }
    }
}

impl Monster {
    /// 即使 STAND 只有 ANI，也须由公共轴积分速度。换招或落地后释放没有指令的执行状态。
    pub(super) fn install_act_velocity(&mut self, state: State, next: Option<(State, [Option<f32>; 3])>) {
        let Some((expected, speed)) = next else { return };
        if expected != state { return; }
        let exec = self.act_movement.get_or_insert_with(Default::default);
        for (axis, value) in speed.into_iter().enumerate() {
            if let Some(value) = value {
                exec.velocity[axis] = value;
                if axis == 2 {
                    self.act_vertical = Some(value);
                }
            }
        }
    }

    /// 4BACF0、4BAD20 使用活动对象时钟，切换动作时 AE6C90 清除未完成的读条。
    pub fn casting_gauge_width(&self) -> Option<i32> {
        if let Some(width) = self.tree_gauge().or_else(||self.knight_gauge_width())
            .or_else(|| self.ritual_gauge()).or_else(|| self.zepplin_unload_gauge()) {
            return Some(width);
        }
        let (start, duration) = self.act_movement.as_ref()?.casting?;
        let elapsed = self.last?.wrapping_sub(start);
        (elapsed >= 0 && elapsed < duration)
            .then(|| crate::character::casting::gauge_width(elapsed, duration))
    }
    /// Z 速度属于物理对象。切招和主体播完时仍可离地，直到落地或受击接管。
    pub(super) fn advance_act_height(&mut self, dt: i32, controller: bool) -> Result<()> {
        let Some(velocity) = self.act_vertical else {
            return Ok(());
        };
        if controller && dt > 0 {
            let mut z = crate::physics::MotionAxis {
                position: self.position[2],
                velocity,
                acceleration: crate::physics::BASE_GRAVITY + self.reaction.map_adjustment,
                acceleration_remaining_ms: -1,
            };
            z.advance(dt, None)?;
            self.position[2] = z.position.max(0.);
            self.act_vertical = (z.position > 0.).then_some(z.velocity);
        }
        Ok(())
    }

    /// AEC8C8 按接收者的方向写 X，Y 不取反。04 持续校正副本，05 负责动作切换。
    pub(super) fn advance_act_movement(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        scene: &[Candidate],
        random: &mut crate::random::SeededRandom,
    ) -> Result<bool> {
        use crate::physics::{AxisMotionState, MotionAxis};
        let Some(mut me) = self.object_candidate() else {
            return Ok(false);
        };
        let mut footprint = self.footprint();
        let action = self.action_slot(self.state);
        let Some(exec) = &mut self.act_movement else {
            return Ok(false);
        };
        // 先走完上一帧的速度，再处理本次刚进入的帧，不把新速度追溯到前一段时间。
        exec.velocity[2] = self.act_vertical.unwrap_or_default();
        let mut blocked = [false; 2];
        for (axis, v) in exec.velocity[..2].iter_mut().enumerate() {
            if *v == 0. || dt == 0 {
                continue;
            }
            let mut motion = MotionAxis {
                position: self.position[axis],
                velocity: *v,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            };
            let result = motion.advance(
                dt,
                Some(&mut |value| {
                    footprint.position[axis] = value;
                    map.can_place_instance(
                        &footprint,
                        self.data.floating_height,
                        &[],
                        &self.passage,
                    )
                }),
            )?;
            self.position[axis] = motion.position;
            footprint.position[axis] = crate::physics::round_coordinate(motion.position);
            if result == AxisMotionState::Blocked {
                // 520F08 → 4C8A70 → 4F9130，保留实际受阻轴，每轴只回调一次。
                blocked[axis] = controller;
                *v = 0.;
            }
        }
        let motion = self
            .changed_motion
            .as_deref()
            .unwrap_or_else(|| self.data.motion(self.state));
        let Some(program) = motion.movement.as_deref() else {
            if self.act_vertical.is_none() {
                self.act_movement = None;
            }
            return Ok(self.act_vertical.is_some());
        };
        // 06 不重启动作。副本同样需要第零帧的 DIM 和触发开关，但不能推进控制端的随机序列。
        let mut replica_random = *random;
        let random = if controller {
            random
        } else {
            &mut replica_random
        };
        let mut next = exec.pending.take();
        let start = exec.start;
        me.position = footprint.position;
        me.position[2] = self.position[2] as i32;
        me.velocity = Some(exec.velocity);
        let mut seek = None;
        let mut color_changed = false;
        // 同帧的每一次成功判交都保留当时的目标，不能让最后一个覆盖较早的同类命中。
        exec.evaluated = true;
        exec.frames.clear();
        exec.resets.clear();
        let frames = std::mem::take(&mut exec.entering)
            .then_some((Event::Enter, start))
            .into_iter()
            .chain(exec.initial.drain(..).map(|f| (Event::Frame(f), start)))
            .map(|(event, time)| (event, time, None))
            .chain(
                exec.successes
                    .drain(..)
                    .map(|hit| (Event::AttackSuccess, now, Some(hit))),
            )
            .chain(std::iter::repeat_n(
                (Event::Damage, now, None),
                std::mem::take(&mut exec.damage),
            ))
            .chain(blocked.into_iter().enumerate().filter_map(|(axis, hit)| {
                hit.then_some((Event::MoveCollision(Some(axis)), now, None))
            }))
            .chain(entered.iter().map(|&f| (Event::Frame(f), now, None)))
            .chain([(Event::Tick, now, None)]);
        for (event, time, hit) in frames {
            if next.is_some() {
                break;
            }
            if let Some((key, _)) = hit {
                exec.last_hit = key;
            }
            let subject = Subject {
                me,
                master: me.master,
                hit: exec.last_hit,
                attacker: self.control.recent_attacker,
                removed: None,
                objects: scene,
                frame: match event {
                    Event::Frame(f) => f as i32,
                    _ => hit
                        .and_then(|(_, frame)| frame)
                        .or(GetAnimationFrameIndex(&self.animation))
                        .map_or(-1, |f| f as i32),
                },
            };
            let mut received_appendage = false;
            for command in exec.state.dispatch_with_triggers(
                program,
                event,
                crate::action::BehaviorContext {
                    subject: &subject,
                    vars: &mut exec.vars,
                    random,
                    now: time,
                },
                Some((action, &mut self.trigger_overrides)),
            ) {
                // AEC319…AEC3CB 先由行为的参照对象换算坐标，再决定移动谁。
                // [TARGET] 和 [MOVE ME] 同时存在时，参照目标也不改变受控怪物的身份。
                let teleport = match &command {
                    Command::Teleport(t) => Some((t, me)),
                    Command::Directed(target, cmd) => match cmd.as_ref() {
                        Command::Teleport(t) if t.move_me => Some((t, *target)),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some((t, reference)) = teleport {
                    if controller {
                        let (dest, _) = t.resolve(me, reference, random, None);
                        if let Some(position) = teleport_position(
                            map, footprint, self.data.floating_height, &self.passage, dest,
                        ) {
                            me.position = position;
                            self.position = position.map(|v| v as f32);
                            exec.teleported = true;
                        }
                    }
                    continue;
                }
                match command {
                    // 控制席选出的受体同时接收同一行为的附加和创建。观察席的距离快照可能已改变。
                    Command::Notify(trigger, behavior, _) if !controller => {
                        received_appendage = matches!(self.state, State::Attack(_))
                            && self.changed_motion.is_none()
                            && program.behavior_appendages(behavior).next().is_some()
                            && !program.monster_target_creations(trigger, behavior).is_empty();
                    }
                    Command::Directed(_, ref cmd)
                        if received_appendage && matches!(**cmd, Command::Appendage(_)) => {}
                    // 相邻帧可落在同一次更新中。保留先站立、再攻击及相反顺序，不另由消息表重复执行。
                    Command::Directed(target, command)
                        if controller && matches!(*command, Command::Message(crate::action::Message::Attack(_)))
                            && motion.ordered_attack_commands() =>
                    {
                        self.objects.directed.push((me, target, *command));
                    }
                    command @ Command::Message(crate::action::Message::Attack(_))
                        if controller && motion.ordered_attack_commands() =>
                    {
                        self.objects.directed.push((me, me, command));
                    }
                    // AED095 取接收者当前 ACT。发送者与接收者可以属于不同控制席。
                    Command::Directed(target, command)
                        if matches!(
                            *command,
                            Command::CurseAura(_) | Command::IceAura(_)
                                | Command::Camouflage(..)
                                | Command::SendBehavior(_)
                                | Command::Appendage(_)
                                | Command::Restore(..)
                                | Command::RestoreMp(..)
                                | Command::ActiveStatus(_)
                                | Command::Speech(_)
                                | Command::Flash(_)
                                | Command::Direction(_)
                                | Command::DirectionFromSource(_)
                                | Command::Destroy
                                | Command::SetHp(_)
                                | Command::SetAction(ActionTarget::Stand)
                                | Command::AttackAction(_, false)
                        ) && target.network.is_some()
                            && !(matches!(*command, Command::Destroy | Command::SetHp(_))
                                && matches!(target.kind, crate::action::Kind::Passive(_))) =>
                    {
                        self.objects.directed.push((me, target, *command));
                    }
                    Command::Notify(trigger, behavior, targets) if controller => {
                        if (program.hold_frame(trigger, behavior).is_some()
                            || program.destroys(behavior)
                            || !program.monster_target_creations(trigger,behavior).is_empty())
                            && let State::Attack(i) = self.state
                            && let Some(source) = me.network
                        {
                            exec.targets
                                .packets
                                .push(dnf_protocol::peer::BehaviorPacket {
                                    source,
                                    action: [9, self.data.skills[i].index.try_into()?],
                                    trigger: trigger.try_into()?,
                                    behavior: behavior.try_into()?,
                                    targets,
                                });
                        } else if let Some(params) = program.wind(behavior)
                            && let State::Attack(i) = self.state
                            && let Some(source) = me.network
                        {
                            let packet = dnf_protocol::peer::BehaviorPacket {
                                source,
                                action: [9, self.data.skills[i].index.try_into()?],
                                trigger: trigger.try_into()?,
                                behavior: behavior.try_into()?,
                                targets,
                            };
                            exec.winds.push((packet, params, time));
                        }
                    }
                    Command::MonsterCreation(index) if controller => {
                        exec.creations.push((index, me, me))
                    }
                    Command::MonsterCreation(index) => {
                        // AEB9B3、AEBB18 在执行 ACT 时创建。若 15h 后到，不能从收包时重算
                        // 召唤物件的落地、帧号和等待时间。只记录本席实际经过的自身创建指令。
                        let summoner = motion.creations.get(index).is_some_and(|c|
                            c.warning.is_none() && c.alternatives.is_empty()
                            && c.definition.basic_program().is_some_and(|p|
                                p.declarations().any(|cmd| matches!(cmd, Command::Summon(s) if s.is_monster()))));
                        if summoner && exec.summoner_frames.insert(index, time).is_none() {
                            // 15h 可先于本席进入该帧。首次经过只校准时钟，不重开已消费的创建。
                            // 之后 ACT 实际再次触发同一行时，才按下方的普通规则重置次数。
                            continue;
                        }
                        if let Some(used) =
                            self.thrown.get_mut(if let State::Attack(i) = self.state {
                                self.data.skills[i].throws.len() + index
                            } else {
                                index
                            })
                        {
                            *used = false;
                        }
                    }
                    Command::Appendage(
                        effect @ (Appendage::Change { .. }
                        | Appendage::Delete { .. }
                        | Appendage::HellOfHeal { .. }),
                    ) => {
                        self.act_attributes
                            .get_or_insert_with(Default::default)
                            .Append(me, effect, time);
                    }
                    Command::Summon(s) if controller && s.is_monster() => {
                        self.act_summons.push(s.resolve(me, me, random)?);
                    }
                    Command::ClearForce => exec.targets.clear_force(),
                    Command::Directed(target, command) => match *command {
                        Command::Force(spec) if spec.moves_source() => {
                            exec.targets.bind_source(
                                subject.frame, target, &spec, &self.objects.hold_targets, random,
                            );
                        }
                        Command::Summon(s)
                            if controller && target.key == me.key && s.is_monster() =>
                        {
                            self.act_summons.push(s.resolve(me, target, random)?);
                        }
                        Command::MonsterCreation(index) if controller => {
                            exec.creations.push((index, me, target))
                        }
                        Command::Destroy
                            if controller
                                && matches!(target.key, crate::action::Key::Passive(..)) =>
                        {
                            if let Some(obj) = self.objects.instances.iter_mut().find(|o| {
                                !o.dead && o.peer_id.is_some() && o.peer_id == target.network
                            }) {
                                obj.destroy()?;
                            }
                        }
                        Command::Shake(_) => {
                            self.objects
                                .outputs
                                .push((0, target.position, target.right, *command))
                        }
                        cmd => exec.targets.command(me, target, cmd, subject.frame, random),
                    },
                    Command::Speech(text) => self.speech.push(speech::Request::Action(text)),
                    Command::Particle(..) | Command::Shake(_) | Command::Flash(_) => {
                        self.objects
                            .outputs
                            .push((0, me.position, me.right, command));
                    }
                    Command::ChangeActionFile(slot, path) => {
                        if path.is_empty() {
                            self.action_files.remove(&slot);
                        } else {
                            let replacement = self
                                .data
                                .action_files
                                .get(&(slot, path))
                                .context("unloaded action file")?;
                            self.action_files.insert(slot, replacement.clone());
                        }
                    }
                    Command::Category(id, add) if id > 0 => self.data.display.change_category(
                        &mut self.dynamic_display, &mut self.fixed_origin, me.position, id, add,
                    ),
                    Command::AddLayer(fields) => {
                        // AF0F58 在来源对象解析四个参数，层级相同保留插入次序。
                        let [priority, slot, x, y] = fields.map(|v| v.draw(random));
                        if let Some(m) = self.data.layer_motions.get(&slot) {
                            Self::attach_layer(&mut self.attached, m, priority, [x, y], time)?;
                        }
                    }
                    Command::RemoveLayer(slot) => {
                        // 4A7C50 按动画实例查找，只移除第一个匹配节点。
                        if let Some(m) = self.data.layer_motions.get(&slot)
                            && let Some(i) = self
                                .attached
                                .iter()
                                .position(|(a, _)| Arc::ptr_eq(&a.clock.clip, &m.clip))
                        {
                            self.attached.remove(i);
                        }
                    }
                    Command::Casting([duration, behavior]) if duration >= 0 && behavior >= 1 => {
                        // AE7AB8 相同 ACT 跳过 +184，不把行为号直接当作无条件帧触发器。
                        exec.casting = Some((time, duration));
                    }
                    Command::FaceTarget(v) => self.facing.by_target = v,
                    Command::FaceMovement(v) => self.facing.movement = i32::from(v),
                    Command::SelectedTarget(_) | Command::CurseAura(_) | Command::IceAura(_) | Command::Camouflage(..) | Command::PartyTarget(_) => {
                        self.objects.directed.push((me, me, command));
                    }
                    Command::HpAura(spec) => {
                        self.aura = Some(Aura {
                            spec,
                            start: time,
                            last: time,
                            scan: None,
                            members: vec![],
                        })
                    }
                    Command::Direction(to) if controller => {
                        me.right = to.unwrap_or(!me.right);
                        self.right = me.right;
                    }
                    Command::DirectionToTarget if controller => {
                        if let Some(t) = scene
                            .iter()
                            .find(|t| Some(t.key) == me.ai_target && t.alive)
                        {
                            me.right = t.position[0] > me.position[0];
                            self.right = me.right;
                        }
                    }
                    Command::Speed(values, _) if controller => {
                        for (axis, n) in values.iter().enumerate() {
                            if let Some(n) = n {
                                let speed = n.draw(random);
                                let value = if axis == 0 && !me.right {
                                    speed.wrapping_neg()
                                } else {
                                    speed
                                } as f32;
                                if let Some(state) = next {
                                    exec.next_velocity.get_or_insert((state, [None; 3])).1[axis] = Some(value);
                                } else {
                                    exec.velocity[axis] = value;
                                    if axis == 2 {
                                        self.act_vertical = Some(value);
                                    }
                                }
                            }
                        }
                    }
                    Command::Frame(frame) if frame >= 0 => seek = Some(frame),
                    Command::AttackAction(n, end) => {
                        if let Ok(index) = usize::try_from(n.draw(random))
                            && let Some(slot) = self.data.attack_slot(index)
                        {
                            if end {
                                exec.next = Some(State::Attack(slot));
                            } else {
                                next = Some(State::Attack(slot));
                            }
                        }
                    }
                    Command::SetAction(ActionTarget::Custom(n))
                        if self.data.custom.contains_key(&n) =>
                    {
                        next = Some(State::Custom(n))
                    }
                    Command::AtEnd(ActionTarget::Custom(n))
                        if self.data.custom.contains_key(&n) =>
                    {
                        exec.next = Some(State::Custom(n))
                    }
                    Command::ColorChange(params) => {
                        color_changed = true;
                        crate::action::ColorEffect::apply(&mut self.act_color, params, time)
                    }
                    Command::ChangeAttack(file) => exec.attack.file = Some(file),
                    Command::AttackRect(Some(on)) => exec.attack.disabled = !on,
                    Command::AttackRect(None) => {
                        if let Event::Frame(f) = event {
                            exec.resets.push(f);
                        } else {
                            self.consumed = false;
                            self.grass_history.reset_for_attack();
                            exec.confirmed_hits.clear();
                            if let Some(contacts) = &mut exec.contacts {
                                contacts.reset();
                            }
                        }
                    }
                    Command::Grabable(value) => crate::global::state::SetGrabable(&mut self.grab_disabled, value),
                    // ME 不带 Directed 包装。由同一受体控制端提交，避免跨对象和自身各算一次。
                    Command::Restore(..) | Command::RestoreMp(..) | Command::ActiveStatus(_) => {
                        self.objects.directed.push((me, me, command));
                    }
                    Command::Destroy if controller => {
                        self.objects.directed.push((me, me, Command::Destroy))
                    }
                    Command::SetHp(value) if controller => {
                        self.objects.directed.push((me, me, Command::SetHp(value)))
                    }
                    Command::SetAction(ActionTarget::Stand) => next = Some(State::Waiting),
                    Command::AtEnd(ActionTarget::Stand) => exec.next = Some(State::Waiting),
                    _ => {}
                }
            }
            // 跳帧时保留每帧完成后的攻击资料，后一个行为不能回写前面的判交。
            if let Event::Frame(f) = event {
                exec.frames.push((f, exec.attack.clone()));
            } else if let Some((_, state)) = exec.frames.last_mut() {
                *state = exec.attack.clone();
            }
        }
        // AE78F2 在本次触发器之后处理强制位置。只写本体，不给参照角色设置零重力或 HOLD。
        if let Some(dest) = exec.targets.source_position(me, scene, &self.animation, |pos| {
            footprint.position = pos;
            map.can_place_instance(&footprint, self.data.floating_height, &[], &self.passage)
        }) {
            self.position = dest.map(|v| v as f32);
            if dest[2] > 0 {
                self.act_vertical.get_or_insert(0.);
            }
        }
        // AE78F7..AE799D 仅非循环主动画结束才提交 END。立即换动作不受此限制。
        if next.is_none() && !self.animation.clip.looping && IsEnd(&self.animation) {
            next = exec.next;
        }
        if let Some(state) = next {
            // 同帧先创建再换招时，旧动作的创建必须在 switch 清空执行状态之前提交。
            if !controller || !exec.creations.is_empty() {
                exec.pending = Some(state);
                if color_changed { self.sync_action_size(now); }
                return Ok(false);
            }
            self.walking_velocity = [0.; 2];
            self.switch(state, now)?;
            return Ok(true);
        }
        if let Some(frame) = seek
            && GetAnimationFrameIndex(&self.animation) != Some(frame as usize)
        {
            self.seek_attack_frame(frame, now, entered)?;
            if let Some(exec) = &mut self.act_movement {
                exec.start = now;
                exec.initial.extend(entered.iter().copied());
            }
        }
        if color_changed { self.sync_action_size(now); }
        Ok(false)
    }

    /// 4C9620 定位后仅提交目的帧，跳过的攻击框、声音和物件不得重复触发。
    pub(super) fn seek_attack_frame(
        &mut self,
        frame: i32,
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        if let State::Attack(i) = self.state
            && let Some(from) = GetAnimationFrameIndex(&self.animation)
        {
            let skill = &self.data.skills[i];
            if frame < from as i32 {
                // 只有 ACT 的逐帧创建可重入，投掷声明的音效和定点物件保留已用位。
                let start = skill.throws.len();
                let end = start + self.attack_body().creations.len();
                self.thrown[start..end].fill(false);
                if let Some(exec) = &mut self.act_movement {
                    exec.summoner_frames.clear();
                }
            }
        }
        // AEF14A → AE45E0 按主体时间减去挂接帧时间重定位各子动画。已播放完的附件也可再次出现。
        let motion = self.attack_body();
        if !motion.attached.is_empty() {
            let elapsed = GetFrameStartTime(&self.animation, frame);
            let mut layers = Vec::new();
            let mut next = 0;
            for layer in motion.attached.iter().take_while(|l| l.clip.frame <= frame) {
                next += 1;
                let mut sub = layer.start(now, GetAnifRotateAngle(&self.animation))?;
                sub.clock.setSpeedRate(self.animation.speed_percent, now)?;
                let age = elapsed - GetFrameStartTime(&self.animation, layer.clip.frame);
                if age >= 0 {
                    sub.clock.seek_elapsed(age, now)?;
                    ProcAnimation(&mut sub.clock, now)?;
                    if !IsEnd(&sub.clock) {
                        layers.push((sub, layer.offset));
                    }
                }
            }
            self.retain_action_layers();
            self.attached.extend(layers);
            self.attached.sort_by_key(|(sub, _)| sub.layer);
            self.next_attachment = next;
        }
        SetAnimationCurrentTimeByFrame(&mut self.animation, frame, now)?;
        let mut frames = ProcAnimation(&mut self.animation, now)?;
        frames.retain(|&f| f >= frame as usize);
        self.trigger_overrides.restart_frames();
        if let Some(exec) = &mut self.act_movement {
            exec.state.restart_frames();
        }
        self.enter_triggers(&frames, now, false)?;
        *entered = frames;
        Ok(())
    }
}

pub(super) struct Creation {
    alternatives: Vec<Arc<ObjectDefinition>>,
    warning: Option<crate::passive_object::MonsterWarning>,
    data: Create,
    definition: Arc<ObjectDefinition>,
    particle: Option<Arc<ParticleDocument>>,
}

/// 15h 中被创建物件的参数。带预警时，坐标和有符号速度从附加区的子对象头读取。
#[derive(Clone, Copy)]
struct ReceivedCreation {
    index: u32,
    position: [i32; 3],
    speed: Option<i16>,
}

impl Creation {
    /// 同一 OBJ 也可能由起身等原生入口创建。当前 ACT 声明的定点 15h 须交回本动作逐项校验。
    pub(super) fn stationary_index(&self, index: u16) -> bool {
        self.warning.is_none()
            && self.particle.is_none()
            && (self.definition.index == u32::from(index)
                || self.alternatives.iter().any(|d| d.index == u32::from(index)))
    }

    /// 动作和独立处理动作按各自文件目录绑定同一套创建声明。
    pub(super) fn bind(
        pvf: &Archive,
        owner: &str,
        program: &mut Program,
        out: &mut Vec<Self>,
        objects: &BTreeMap<u32, String>,
    ) -> Result<()> {
        program.bind_monster_objects(owner, objects, |data| {
            let index = out.len();
            out.push(Self::load(pvf, owner, data, out, objects)?);
            Ok(index)
        })
    }

    /// 只从原 ACT 的目录解析 PTL。运动脚本与 OBJ 定义随怪物模板缓存。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        mut data: Create,
        previous: &[Self],
        objects: &BTreeMap<u32, String>,
    ) -> Result<Self> {
        let load = |id| -> Result<_> {
            let (path, doc) = dnf_pvf::passive_object::PassiveObjectDocument::load_indexed(pvf, id, objects)?;
            Ok(Arc::new(ObjectDefinition::from_document(pvf, id, path, doc)?))
        };
        if let Err(error) = data.check_particle(pvf, owner) {
            eprintln!("{owner}: {error:#}");
        }
        let particle = (!data.particle.is_empty())
            .then(|| moving::load_motion(pvf, &relative(owner, &data.particle)?))
            .transpose()?;
        // 同一动作的多批物件共享定义。位置、命中历史和计时仍属于各自的实例。
        let definition = if let Some(other) = previous.iter().find(|c| c.data.index == data.index) {
            other.definition.clone()
        } else {
            load(data.index)?
        };
        let mut alternatives = Vec::new();
        for &id in &data.choices {
            let value = if id == data.index {
                definition.clone()
            } else {
                load(id)?
            };
            alternatives.push(value);
        }
        Ok(Self {
            alternatives,
            warning: data
                .warning_parameters
                .as_ref()
                .map(|params| crate::passive_object::MonsterWarning::load(pvf, params))
                .transpose()?,
            data,
            definition,
            particle,
        })
    }

    /// 两类 ACT 都从本地控制席分配 15h 标识，只有实际安装成功才登记和广播。
    pub(super) fn publish(
        &self,
        world: &mut ObjectWorld,
        origin: Candidate,
        target: Candidate,
        player: &mut PlayerCharacter,
        seat: u8,
        registry: &mut summon::Registry,
        online: bool,
        attack: &AttackerDamageProperties,
        now: i32,
    ) -> Result<bool> {
        let uid = summon::allocate(player, &Default::default())?;
        let id = [passive_network(seat), uid];
        if let Some(message) = self.install(
            world,
            origin,
            target,
            Some(&mut player.runtime.damage.random.borrow_mut()),
            attack,
            id,
            now,
            None,
        )? {
            if let Some([_, controller]) = player.runtime.network_identity {
                last_action::Source::register_child(registry, controller, world)?;
            }
            world.published.insert(id);
            player.objects.summon_ids.insert(uid);
            registry.shots.insert(id);
            if online {
                registry.created.push(message);
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// 4FAA40 写入 24 字节预警头，只有实际携带 PTL 才附加 103 字节。坐标和索引须读取子对象。
    fn received_creation(&self, packet: &PeerMessage) -> Option<ReceivedCreation> {
        if self.warning.is_some() {
            use dnf_protocol::peer::WarningData;
            let header = if self.particle.is_some() {
                let p = StationaryObjectPacket::<127>::decode_body(&packet.body).ok()?;
                WarningData::act_header(&p.data).ok()?
            } else {
                let p = StationaryObjectPacket::<24>::decode_body(&packet.body).ok()?;
                WarningData::act_header(&p.data).ok()?
            };
            Some(ReceivedCreation {
                index: header.index.into(),
                position: header.position.map(i32::from),
                speed: Some(header.speed),
            })
        } else if self.particle.is_some() {
            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&packet.body).ok()?;
            Some(ReceivedCreation { index: p.index.into(), position: p.motion.position, speed: None })
        } else {
            let p = StationaryObjectPacket::<0>::decode_body(&packet.body).ok()?;
            Some(ReceivedCreation { index: p.index.into(), position: p.position.map(i32::from), speed: None })
        }
    }

    /// 4FA3A0、4FA610。双方根据当前动作还原同一份位置和运动块，核对成功后才登记实例。
    fn install(
        &self,
        world: &mut ObjectWorld,
        me: Candidate,
        target: Candidate,
        mut random: Option<&mut crate::random::SeededRandom>,
        attack: &AttackerDamageProperties,
        id: Identity,
        now: i32,
        received: Option<&PeerMessage>,
    ) -> Result<Option<PeerMessage>> {
        let owner = me.network.context("missing monster identity")?;
        let mut data = self.data.clone();
        let from_peer = received.and_then(|packet| self.received_creation(packet));
        // 发送端抽一次，接收端只核对声明范围，随后还须逐字节核对位置、运动块和等级。
        let definition = if self.alternatives.is_empty() {
            self.definition.clone()
        } else if let Some(rng) = random.as_deref_mut() {
            self.alternatives[rng.next_value() as usize % self.alternatives.len()].clone()
        } else {
            let Some(peer) = from_peer else { return Ok(None) };
            let Some(found) = self.alternatives.iter().find(|a| a.index == peer.index)
            else {
                return Ok(None);
            };
            found.clone()
        };
        data.index = definition.index;
        data.choices.clear();
        if let Some(coords) = data.coordinates.take() {
            if let Some(random) = random.as_deref_mut() {
                data.position = coords.map(|n| n.draw(random));
            } else {
                let Some(peer) = from_peer else { return Ok(None) };
                let Some(delta) = data.received_offset(&coords, me, target, peer.position) else {
                    return Ok(None);
                };
                data.position = delta;
            }
        }
        if let Some(warning) = &self.warning {
            // AEB8FC → AE34A0 在坐标之后读取速度。接收席不重抽，仍由 install 逐字节核对整包。
            let mut params = warning.params;
            let speed = &data.warning_parameters.as_ref().context("missing ACT warning")?[2];
            params[2] = if let Some(rng) = random {
                speed.draw(rng)
            } else {
                let Some(value) = from_peer.and_then(|peer| peer.speed).map(i32::from) else {
                    return Ok(None);
                };
                if !speed.contains(value) {
                    return Ok(None);
                }
                value
            };
            data.warning = Some(params);
            data.place(me, target, me);
            return warning.install(
                world,
                me,
                id,
                definition,
                self.particle.clone(),
                data,
                now,
                received,
            );
        }
        data.place(me, target, me);
        let direction = data.direction.context("missing ACT direction")?;
        let index = data.index.try_into()?;
        let right = direction.initial_right();
        let motion = self
            .particle
            .as_ref()
            .map(|d| moving::movement(d, data.position, right))
            .transpose()?;
        let message = if let Some(motion) = &motion {
            let p = PassiveObjectPacket::<ParticleMovement> {
                owner,
                identity: id,
                secondary: [u16::MAX, 0],
                index,
                parameter: data.level,
                data: vec![],
                motion: motion.clone(),
            };
            crate::global::projectile::SendCreatePassiveObjectPacketParticleInfo(&p)?
        } else {
            StationaryObjectPacket {
                owner: Some(owner),
                identity: id,
                index,
                parameter: data.level,
                direction,
                position: data.position.map(|n| n as i16),
                data: [],
            }
            .message()
        };
        if received.is_some_and(|p| {
            p.kind != message.kind || p.opcode != message.opcode || p.body != message.body
        }) {
            return Ok(None);
        }
        let spawn = ObjectSpawn {
            definition,
            level: data.level,
            master: Some(me.key),
        };
        let binding = Some((id[0], Some(id[1])));
        // 同表可同时包含不同发射席的实例。这里只设置新实例的接收标志。
        let previous = std::mem::replace(&mut world.remote, received.is_some());
        let result = if let Some(motion) = motion {
            crate::global::projectile::AddObject(world,
                spawn,
                self.particle.clone(),
                moving::initial_motion(&motion, now),
                false,
                binding,
            )
        } else {
            world.stationary_with_binding(spawn, data.position, right, now, binding)
        };
        world.remote = previous;
        result?;
        let object = world
            .instances
            .last_mut()
            .context("missing ACT projectile")?;
        object.inherit_monster(attack);
        // 4AA444 用直接父怪物的等级修正基础 ATK 异常槽，ACT 的 LEVEL 仍为工厂参数。
        if let crate::action::Key::Monster(creator) = me.key {
            object.set_monster_creator(creator);
        }
        Ok(Some(message))
    }
}

impl Monster {
    /// 每次换动作清空消费记录。按声明的顺序保留同帧传送前后的坐标。
    pub(super) fn act_creations(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let offset = if let State::Attack(i) = self.state {
            self.data.skills[i].throws.len()
        } else {
            0
        };
        let motion = self
            .changed_motion
            .as_deref()
            .unwrap_or_else(|| self.attack_motion.body(&self.data, self.state));
        let pending = self
            .act_movement
            .as_mut()
            .map(|e| std::mem::take(&mut e.creations))
            .unwrap_or_default();
        let Some(me) = self.object_candidate() else {
            return Ok(());
        };
        if pending.is_empty() {
            return Ok(());
        }
        let attack = self.attack_values();
        let used = &mut self.thrown[offset..];
        self.objects
            .install_monster_source(me, player.objects.action_scene());
        for (index, origin, target) in pending {
            let c = &motion.creations[index];
            let done = &mut used[index];
            *done = c.publish(
                &mut self.objects,
                origin,
                target,
                player,
                party.seat,
                party.summons,
                !party.others.is_empty(),
                &attack,
                now,
            )?;
        }
        Ok(())
    }
}

impl Battle {
    /// 946928 的来源为独立物件，核对该实例适用的控制席位。
    pub fn receive_monster_behavior(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::BehaviorPacket,
        now: i32,
    ) -> Result<bool> {
        self.receive_behavior_in_scene(sender, p, now, &[])
    }

    /// 946928 依房间中实际对象身份还原受体，不能从 15h 提供的坐标反推 33h 的选择结果。
    pub fn receive_monster_behavior_in_room(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::BehaviorPacket,
        now: i32,
        world: &ObjectWorld,
    ) -> Result<bool> {
        self.receive_behavior_in_scene(sender, p, now, world.action_scene())
    }

    /// 处理动作、攻击动作和独立被动对象按原动作号与控制席分流。
    fn receive_behavior_in_scene(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::BehaviorPacket,
        now: i32,
        scene: &[Candidate],
    ) -> Result<bool> {
        if p.action == [13, 0] {
            return self.receive_proc_behavior(sender, p, now);
        }
        if self.receive_act_destruction(sender, p, scene)? {
            return Ok(true);
        }
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor() || !self.monster_projectile_sender(sender, p.source)
            .unwrap_or(p.source[0] == passive_network(seat as u8)) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.objects
                .instances
                .iter()
                .any(|o| !o.dead && o.peer_id == Some(p.source))
        }) else {
            return Ok(self.summons.last_sources.get_mut(&p.source)
                .is_some_and(|source| source.receive_landing_behavior(sender, p, &mut self.monsters)));
        };
        // 33h 可以早于本帧 advance_projectiles。按房间最新物件快照核对跨表行为。
        if !scene.is_empty() && p.targets.iter().any(|id| *id != p.source) {
            m.objects.install_monster_source(m.instance_candidate(), scene);
        }
        let previous = std::mem::replace(&mut m.objects.remote, true);
        let result = m.objects.receive_behavior(p, now);
        m.objects.remote = previous;
        result?;
        // 接收端 33 只核对本次声明。16 单独登记怪物，不能把回放命令留到下一帧再执行。
        if let Some(source) = self.summons.last_sources.get_mut(&p.source) {
            for (_, _, cmd) in m.objects.directed.extract_if(.., |(_, target, cmd)| {
                target.network == Some(p.source) && matches!(cmd, Command::SpawnSummon(_))
            }) {
                if let Command::SpawnSummon(spec) = cmd {
                    source.triggered(&spec)?;
                }
            }
        }
        Ok(true)
    }

    /// 只有当前怪物控制者可发送动作声明中的 15，拒绝重放、冒用席位和篡改运动参数。
    pub fn receive_summon_creation(
        &mut self,
        sender: u16,
        owner: Identity,
        id: Identity,
        packet: &PeerMessage,
        now: i32,
    ) -> Result<bool> {
        self.receive_creation(sender, owner, id, packet, now, &[])
    }

    /// ACT 的目标允许为控制者选中的角色，校验时使用本房间候选，不直接信任包中的出生点。
    pub fn receive_monster_creation(
        &mut self,
        sender: u16,
        owner: Identity,
        id: Identity,
        packet: &PeerMessage,
        now: i32,
        world: &ObjectWorld,
    ) -> Result<bool> {
        self.receive_creation(sender, owner, id, packet, now, world.action_scene())
    }

    /// 召唤怪和地图怪共用席位、原动作及创建记录校验。
    fn receive_creation(
        &mut self,
        sender: u16,
        owner: Identity,
        id: Identity,
        packet: &PeerMessage,
        now: i32,
        scene: &[Candidate],
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || id[0] != passive_network(seat as u8)
            || id[1] == u16::MAX
            || self.has_object(id)
            || self.summons.impacts.contains_key(&id)
        {
            return Ok(false);
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == owner && m.master() == Some(sender))
        else {
            return Ok(false);
        };
        if m.data.braze.is_some() || m.luis_departure_limit().is_some() {
            return m.receive_meteor_warning(id, packet, now);
        }
        let offset = if let State::Attack(i) = m.state {
            m.data.skills[i].throws.len()
        } else {
            0
        };
        // 退出回调也可以在来源 HP 归零后创建物件，仍须有先行 33h 的精确声明。
        if m.acknowledged || !m.active() {return Ok(false);}
        let me = m.instance_candidate();
        let attack = m.attack_values();
        m.objects.install_monster_source(me, scene);
        // 独立处理动作的 33h 先确认行为和受体，随后只消费一条与 15h 完整匹配的声明。
        if let (Some(def), Some(exec)) = (&m.data.proc_action, &mut m.proc_action) {
            for (i, &(index, origin, target)) in exec.pending.iter().enumerate() {
                if def.creations[index]
                    .install(
                        &mut m.objects,
                        origin,
                        target,
                        None,
                        &attack,
                        id,
                        now,
                        Some(packet),
                    )?
                    .is_some()
                {
                    last_action::Source::register_child(&mut self.summons, sender, &m.objects)?;
                    exec.pending.remove(i);
                    return Ok(true);
                }
            }
        }
        if !me.alive {return Ok(false);}
        if let Some(exec)=&mut m.act_movement {
            let motion=m.changed_motion.as_deref().unwrap_or_else(|| m.attack_motion.body(&m.data,m.state));
            for (i,&(index,origin,target)) in exec.received_creations.iter().enumerate() {
                let Some(creation) = motion.creations.get(index) else { continue };
                if creation.install(&mut m.objects,origin,target,None,&attack,id,now,Some(packet))?.is_some(){
                    exec.received_creations.remove(i);
                    last_action::Source::register_child(&mut self.summons,sender,&m.objects)?;
                    return Ok(true);
                }
            }
        }
        let used = &mut m.thrown[offset..];
        let motion = m
            .changed_motion
            .as_deref()
            .unwrap_or_else(|| m.attack_motion.body(&m.data, m.state));
        for (index, (c, done)) in motion.creations.iter().zip(used).enumerate() {
            if *done || motion.movement.as_ref().is_some_and(|p| p.needs_creation_dispatch(index)) {
                continue;
            }
            let targets = std::iter::once(me).chain(scene.iter().copied().filter(|a| {
                a.alive
                    && (Some(a.key) == me.ai_target
                        || c.warning.is_some()
                            && matches!(a.kind, crate::action::Kind::Character(_)))
            }));
            for target in targets {
                let start = m.act_movement.as_ref()
                    .and_then(|exec| exec.summoner_frames.get(&index).copied())
                    .filter(|&time| now.wrapping_sub(time) >= 0)
                    .unwrap_or(now);
                if c.install(
                    &mut m.objects,
                    me,
                    target,
                    None,
                    &attack,
                    id,
                    start,
                    Some(packet),
                )?
                .is_some()
                {
                    *done = true;
                    last_action::Source::register_child(&mut self.summons, sender, &m.objects)?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// 5EA470 一个施术者的同类附加只保留一份，存续时间独立于当前动作。
pub(super) struct Aura {
    spec: crate::action::HpAura,
    start: i32,
    last: i32,
    scan: Option<i32>,
    members: Vec<Identity>,
}
impl Monster {
    /// 5E8740 先扫描范围，到期帧仍检查严格大于间隔的 HP 请求。只由受体的控制席结算。
    pub(super) fn advance_aura(
        &mut self,
        player: &mut PlayerCharacter,
        apcs: &mut [Apc],
        now: i32,
    ) -> Result<()> {
        if self.aura.is_none() {
            return Ok(());
        }
        let Some(me) = self.object_candidate() else {
            self.aura = None;
            return Ok(());
        };
        let aura = self.aura.as_mut().unwrap();
        let spec = aura.spec;
        let scan = crate::character::equipment_effects::scan_due(&mut aura.scan, now, 100);
        if scan {
            aura.members.clear();
        }
        let due = now.wrapping_sub(aura.last) > spec.period;
        if due {
            aura.last = now;
        }
        let team = player.runtime.combat_team();
        for (target, team) in std::iter::once((player, team)).chain(
            apcs.iter_mut()
                .filter(|a| !a.acknowledged && !a.unsummoning())
                .map(|a| (&mut a.player, a.team)),
        ) {
            let r = &mut target.runtime;
            let Some(id) = r.network_identity else {
                continue;
            };
            if r.hp.dead || !IsMyControlObject(r) {
                continue;
            }
            if scan
                && (spec.team == 2 || (me.team != Some(team.into())) == (spec.team == 1))
                && crate::character::equipment_effects::object_in_range(
                    me.position,
                    r.position(),
                    spec.radius,
                )
            {
                aura.members.push(id);
            }
            if due && aura.members.contains(&id) {
                let delta = if spec.percent {
                    let base = if spec.maximum {
                        r.attributes.integer("[hp max]")?
                    } else {
                        r.hp.value
                    };
                    (spec.amount as f64 * 0.01) as f32 * base as f32
                } else {
                    spec.amount as f32
                };
                r.request_hp(
                    crate::numeric::truncate_i32(f64::from(r.hp.value) + f64::from(delta)),
                    true,
                )?;
            }
        }
        if spec.duration > 0 && now.wrapping_sub(aura.start) >= spec.duration {
            self.aura = None;
        }
        Ok(())
    }
}

impl Battle {
    /// AECD64、AEFFB3。选中的受体可能位于来源之前，整帧完成后才改写受体，避免二次推进。
    pub(super) fn resolve_act_targets(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        let network = self.roster.members.iter().position(|v| *v == Some(local))
            .map(|seat| passive_network(seat as u8));
        let mut requests = Vec::new();
        for m in &mut self.monsters {
            if m.objects.directed.is_empty() {
                continue;
            }
            let instances = &m.objects.instances;
            requests.extend(m.objects.directed.extract_if(.., |(source, target, c)| {
                if let Command::Message(crate::action::Message::Attack(_)) = c {
                    if !matches!(target.key, crate::action::Key::Monster(_)) {
                        return false;
                    }
                    if matches!(source.key, crate::action::Key::Passive(..)) {
                        // AEDB4D 由来源控制端发出。33h 接收席保留已核对的指令供 34h
                        // 消费，来源退场仍未收到则清理。无网络号的单机来源直接处理。
                        return source.network.is_none_or(|id| {
                            Some(id[0]) == network || !instances.iter().any(|o| !o.dead && o.peer_id == Some(id))
                        });
                    }
                    return matches!(source.key, crate::action::Key::Monster(_));
                }
                matches!(
                    c,
                    Command::CurseAura(_) | Command::IceAura(_)
                        | Command::Camouflage(..)
                        | Command::PartyTarget(_)
                        | Command::SelectedTarget(_)
                        | Command::Restore(..)
                        | Command::RestoreMp(..)
                        | Command::Appendage(_)
                        | Command::ActiveStatus(_)
                        | Command::Speech(_)
                        | Command::Flash(_)
                        | Command::Direction(_)
                        | Command::DirectionFromSource(_)
                        | Command::Destroy
                        | Command::SetHp(_)
                        | Command::SetAction(ActionTarget::Stand)
                        | Command::AttackAction(_, false)
                )
            }));
        }
        for (source, recipient, command) in requests {
            // AF1169、AF13C3 取 ACT 的 +7C 来源。各席更新自身脚本引用，20h 只同步基类 +2430。
            if matches!(command, Command::SelectedTarget(_) | Command::PartyTarget(_)) {
                let crate::action::Key::Monster(owner) = source.key else { continue };
                let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == owner && !m.acknowledged)
                else { continue };
                let scene = player.objects.action_scene();
                match command {
                    Command::SelectedTarget(key) => m.set_act_target(key, scene),
                    Command::PartyTarget(args) => m.set_party_target(args, &self.roster.members, scene),
                    _ => unreachable!(),
                }
                player.objects.update_ai_target(source.key, m.action_target());
                continue;
            }
            let Some(id) = recipient.network else {
                continue;
            };
            if let Command::Message(crate::action::Message::Attack(slot)) = command {
                let passive = match source.key {
                    crate::action::Key::Passive(..) => source.network,
                    _ => None,
                };
                if passive.is_none_or(|source| Some(source[0]) == network) {
                    self.publish_ai_command(passive, id, dnf_protocol::peer::SummonCommand::Attack(slot), now);
                }
                continue;
            }
            // AF0D13 按实际受体逐个调用 +568。显示由各客户端处理，不经 HP 控制席。
            if let Command::Speech(text) = command {
                if let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == id && !m.acknowledged) {
                    m.speech.push(speech::Request::Action(text));
                }
                continue;
            }
            // 处理动作也能销毁 MAP 实例。由其控制者经公共 17h 注销，下一帧不再选中。
            if id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK && matches!(command, Command::Destroy) {
                self.summons.map_behaviors.push((id, command));
                continue;
            }
            let origin = self
                .monsters
                .iter()
                .find(|m| Some(m.identity()) == source.network);
            let status_source = origin.map(Monster::status_source);
            // 受体各自保留显示和计时，只有受体所在控制端结算即时攻击。
            if matches!(command, Command::CurseAura(_) | Command::IceAura(_) | Command::Camouflage(..)) {
                if let Some(resources) = origin.map(|m| m.data.act_resources.clone())
                    && let Some(m) = self
                        .monsters
                        .iter_mut()
                        .find(|m| m.identity() == id && m.hp > 0 && !m.acknowledged)
                {
                    m.act_effects.apply(command, &resources, now)?;
                }
                continue;
            }
            // AEFFB3 和 AF694C 的操作数在实际受体交付。属性附加独立计时，生命和异常由受体控制席请求。
            if let Some(target) = std::iter::once(&mut *player)
                .chain(
                    self.apcs
                        .iter_mut()
                        .filter(|a| !a.acknowledged)
                        .map(|a| &mut a.player),
                )
                .find(|p| p.runtime.network_identity == Some(id) && !p.runtime.hp.dead)
            {
                let r = &mut target.runtime;
                match &command {
                    Command::Appendage(effect) => r.appendages.Append(source, effect.clone(), now),
                    Command::ActiveStatus(slot) if IsMyControlObject(r) => {
                        if let Some(source) = status_source {
                            IsSetActiveStatus(r, slot, source)?;
                        }
                    }
                    Command::Direction(value) if IsMyControlObject(r) => {
                        r.resources.facing = facing(
                            value.unwrap_or(GetDirection(&r.resources) != MovementDirection::Right),
                        );
                    }
                    Command::DirectionFromSource(reverse) if IsMyControlObject(r) => {
                        r.resources.facing = facing(source.right != *reverse);
                    }
                    Command::Flash(parameters) if IsMyControlObject(r) => {
                        target.effects.act_flash(source.position, now, *parameters);
                    }
                    Command::Restore(n, percent) if IsMyControlObject(r) => {
                        r.request_hp(
                            restored(r.hp.value, r.attributes.integer("[hp max]")?, *n, *percent),
                            true,
                        )?;
                    }
                    Command::RestoreMp(n, percent) if IsMyControlObject(r) => {
                        let env = &mut target.skill_environment;
                        env.dead = r.hp.dead;
                        let mp = &mut target.usage.mp;
                        mp.sendSetMpPacket(restored(mp.value, env.maximum_mp, *n, *percent), true, env)?;
                    }
                    Command::SetHp(value) if IsMyControlObject(r) => {
                        let value = value.draw(&mut r.damage.random.borrow_mut());
                        r.assign_hp(value, true);
                    }
                    _ => (),
                }
                continue;
            }
            let Some(m) = self.monsters.iter_mut().find(|m| {
                m.identity() == id && m.master() == Some(local) && m.hp > 0 && !m.acknowledged
            }) else {
                continue;
            };
            match command {
                Command::Restore(n, percent) => {
                    m.assign_act_hp(restored(m.hp, m.max_hp(), n, percent), now)?
                }
                Command::RestoreMp(n, percent) => {
                    m.restore_act_mp(restored(m.mp(), m.max_mp(), n, percent), now)?
                }
                Command::ActiveStatus(slot) => {
                    if let Some(origin) = status_source {
                        m.install_hit_statuses(
                            &mut player.runtime,
                            std::slice::from_ref(&slot),
                            source.network.context("missing ACT status source")?,
                            Some(origin),
                            now,
                            None,
                            false,
                            false,
                        )?;
                    }
                }
                Command::SetAction(ActionTarget::Stand) => m.switch(State::Waiting, now)?,
                Command::AttackAction(crate::action::Number::Fixed(index), false) => {
                    m.directed_attack(index, now)?;
                }
                Command::Destroy => m.request_act_destroy(now)?,
                Command::SetHp(crate::action::Number::Fixed(value)) => {
                    m.assign_act_hp(value, now)?
                }
                Command::Appendage(effect) => m
                    .act_attributes
                    .get_or_insert_with(Default::default)
                    .Append(source, effect, now),
                _ => (),
            }
        }
        for m in &mut self.monsters {
            if !m.act_attributes.as_ref().is_some_and(|v| v.pulling()) {
                continue;
            }
            let Some(me) = m.object_candidate() else {
                continue;
            };
            let mut foot = m.footprint();
            let result = m.act_attributes.as_mut().unwrap().advance(
                me,
                player.objects.action_scene(),
                now,
                |position| {
                    foot.position = position;
                    map.can_place_instance(&foot, m.data.floating_height, &[], &m.passage)
                },
            );
            if let Some(pos) = result.position {
                m.position = pos.map(|v| v as f32);
            }
        }
        Ok(())
    }
}

/// 恢复百分数以受体最大 HP 为基准，和 OBJ 的 RESTORE 使用同一截断顺序。
pub(super) fn restored(hp: i32, max: i32, n: i32, percent: bool) -> i32 {
    let delta = if percent {
        i64::from(max) * i64::from(n) / 100
    } else {
        i64::from(n)
    };
    (i64::from(hp) + delta).clamp(0, i64::from(max.max(0))) as i32
}

#[cfg(test)]
include!("act_test.rs");
