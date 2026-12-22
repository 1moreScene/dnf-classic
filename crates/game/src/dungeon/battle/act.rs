//! AF5050、AEB972、4FB5F0。脚本怪物按攻击动作的帧创建独立物件，控制者分配席位域标识。
use super::*;
use crate::{
    action::{Candidate, Create, Identity},
    passive_object::{ObjectDefinition, ObjectSpawn, moving},
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
        passive_network,
    },
};
use dnf_pvf::particle::ParticleDocument;

use crate::action::{ActionTarget, Command, Event, Program, Subject};

/// 对位移、换招或跨对象直接行为建立执行状态。保留原槽位和条件，不能把不支持的抓取检查当成通过。
pub(super) fn movement(
    doc: &dnf_pvf::action::ActionDocument,
    summon: bool,
    map: bool,
    scripted_objects: bool,
) -> Result<Option<Box<Program>>> {
    if !revival_actors::sends_directly(doc) && !doc.behaviors.iter().flatten().any(|d| {
        scripted_objects && matches!(d.tag.as_str(), "[CREATE PASSIVEOBJECT]" | "[PARTICLE]" | "[FLASH SCREEN]" | "[SHAKING]")
        || matches!(
            d.tag.as_str(),
            "[WIND APPENDAGE]" | "[SET SPEED]" | "[SET ACTION]" | "[SET FRAME]" | "[CHANGE ACTION FILE]"
        )
    }) {
        return Ok(None);
    }
    if summon {
        return Ok(Some(Box::new(Program::compile(doc)?)));
    }
    if !map
        || doc
            .triggers
            .iter()
            .flatten()
            .any(|d| d.tag == "[IS GRABABLE]")
        // 地图怪物的位移解释器无法独立执行吸血和移除类别。不能去掉这些指令后只执行跳帧和传送。
        || doc.behaviors.iter().any(|group| {
            group.iter().any(|d| matches!(d.tag.as_str(), "[HP APPENDAGE]" | "[REMOVE CATEGORY]"))
                || group.windows(2).any(|p| {
                    p[0].tag == "[SET ACTION]" && p[1].tag == "[DAMAGE]"
                })
        })
    {
        return Ok(None);
    }
    let mut controls = doc.clone();
    for group in &mut controls.behaviors {
        // AF8831、AF8894 的朝向开关由 FrameTriggers 按原触发条件写入实例。
        // 同一行为内的 SET ACTION 仍由 Movement 执行，朝向不能重复派发。
        group.retain(|d| !matches!(d.tag.as_str(),
            "[CHANGE DIRECTION BY TARGET]" | "[IS DIRECTION TO MOVE]"
        ));
    }
    controls.motion.clear();
    Ok(Some(Box::new(Program::monster_movement(&controls)?)))
}

/// 鹰犬首房喷火兵同一行为关掉目标转向并切换攻击，两套执行状态都必须保留。
#[test]
fn fireman_shoot_facing_and_attack() -> Result<()> {
    use crate::action::{FrameTriggers, TriggerAction, TriggerOverrides};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let doc = dnf_pvf::action::ActionDocument::parse_for_playback(
        &pvf.read("monster/newmonsters/ranjerus/fireman/action/shoot.act")?,
    )?;
    let triggers = FrameTriggers::read(&doc)?;
    let mut facing = Doc::parse(b"[is direction to move] 0")?.facing()?;
    let mut state = TriggerOverrides::default();
    triggers.enter(&mut state, &mut facing, TriggerAction::Attack(0), 0);
    assert!(facing.by_target);
    triggers.enter(&mut state, &mut facing, TriggerAction::Attack(0), 1);
    assert!(!facing.by_target);
    assert!(movement(&doc, false, true, false)?.unwrap().attack_successor(1));
    Ok(())
}

pub(super) struct Movement {
    pub(super) state: crate::action::State,
    pub(super) winds: Vec<(dnf_protocol::peer::BehaviorPacket, [i32;5], i32)>,
    pub(super) winds_received: std::collections::BTreeSet<(u16, u16)>,
    vars: BTreeMap<String, i32>,
    start: i32,
    pub(super) initial: Vec<usize>,
    pub(super) velocity: [f32; 3],
    entering: bool,
    pub(super) damage: usize,
    creations: Vec<usize>,
    pub(super) successes: Vec<Option<crate::action::Key>>,
    pub(super) hit: Option<crate::action::Key>,
    next: Option<State>,
    /// 远端已经越过触发点但还在等待 05 时，接管后只提交一次。
    pending: Option<State>,
}

impl Movement {
    /// AEB490 的下一状态与参数只属于当前动作。被打断后不继承这次动作的计时和速度。
    pub(super) fn new(program: &Program, start: i32) -> Self {
        Self {
            state: crate::action::State::new(program, start),
            winds: Vec::new(),
            winds_received: Default::default(),
            vars: BTreeMap::new(),
            start,
            initial: Vec::new(),
            velocity: [0.; 3],
            entering: true,
            damage: 0,
            creations: Vec::new(),
            successes: Vec::new(),
            hit: None,
            next: None,
            pending: None,
        }
    }
}

impl Monster {
    /// Z 速度属于物理对象。切招和主体播完时仍可离地，直到落地或受击接管。
    pub(super) fn advance_act_height(&mut self, dt: i32, controller: bool) -> Result<()> {
        let Some(velocity) = self.act_vertical else {
            return Ok(());
        };
        if controller && dt > 0 {
            let mut z = crate::physics::MotionAxis {
                position: self.position[2],
                velocity,
                acceleration: crate::physics::BASE_GRAVITY,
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
        let Some(exec) = &mut self.act_movement else {
            return Ok(false);
        };
        let Some(program) = self
            .changed_motion
            .as_deref()
            .unwrap_or_else(|| self.data.motion(self.state))
            .movement
            .as_deref()
        else {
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
                    map.can_place_instance(&footprint, self.data.floating_height, &[], &self.passage)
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
        // 同帧的每一次成功判交都保留当时的目标，不能让最后一个覆盖较早的同类命中。
        let frames = std::mem::take(&mut exec.entering)
            .then_some((Event::Enter, start))
            .into_iter()
            .chain(exec.initial.drain(..).map(|f| (Event::Frame(f), start)))
            .map(|(event, time)| (event, time, None))
            .chain(
                exec.successes
                    .drain(..)
                    .map(|hit| (Event::AttackSuccess, now, hit)),
            )
            .chain(std::iter::repeat_n((Event::Damage, now, None), std::mem::take(&mut exec.damage)))
            .chain(blocked.into_iter().enumerate().filter_map(|(axis, hit)| {
                hit.then_some((Event::MoveCollision(Some(axis)), now, None))
            }))
            .chain(entered.iter().map(|&f| (Event::Frame(f), now, None)))
            .chain([(Event::Tick, now, None)]);
        for (event, time, hit) in frames {
            if next.is_some() {
                break;
            }
            let subject = Subject {
                me,
                master: me.master,
                hit,
                attacker: None,
                removed: None,
                objects: scene,
                frame: match event {
                    Event::Frame(f) => f as i32,
                    _ => self.animation.frame.map_or(-1, |f| f as i32),
                },
            };
            for command in
                exec.state
                    .dispatch(program, event, time, &mut exec.vars, random, &subject)
            {
                match command {
                    // AED095 取接收者当前 ACT。发送者与接收者可以属于不同控制席。
                    Command::Directed(target, command)
                        if matches!(*command, Command::SendBehavior(_)) && target.network.is_some() =>
                    {
                        self.objects.directed.push((me, target, *command));
                    }
                    Command::Notify(trigger, behavior, targets) if controller => {
                        if let Some(params) = program.wind(behavior)
                            && let State::Attack(i) = self.state
                            && let Some(source) = me.network
                        {
                            let packet = dnf_protocol::peer::BehaviorPacket {
                                source, action: [9, self.data.skills[i].index.try_into()?],
                                trigger: trigger.try_into()?, behavior: behavior.try_into()?, targets,
                            };
                            exec.winds.push((packet, params, time));
                        }
                    }
                    Command::MonsterCreation(index) if controller => exec.creations.push(index),
                    Command::Particle(..) | Command::Shake(_) | Command::Flash(_) if self.data.scripted_objects => {
                        self.objects.outputs.push((0, me.position, me.right, command));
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
                    Command::Speed(values, _) if controller => {
                        for (axis, n) in values.iter().enumerate() {
                            if let Some(n) = n {
                                let speed = n.draw(random);
                                exec.velocity[axis] = if axis == 0 && !me.right {
                                    speed.wrapping_neg()
                                } else {
                                    speed
                                } as f32;
                                if axis == 2 {
                                    self.act_vertical = Some(exec.velocity[axis]);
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
                    Command::SetAction(ActionTarget::Stand) => next = Some(State::Waiting),
                    Command::AtEnd(ActionTarget::Stand) => exec.next = Some(State::Waiting),
                    _ => {}
                }
            }
        }
        // AE7962..AE799D 以状态八和保存的原下标提交 05。
        if next.is_none() && self.animation.finished {
            next = exec.next;
        }
        if let Some(state) = next {
            if !controller {
                exec.pending = Some(state);
                return Ok(false);
            }
            self.walking_velocity = [0.; 2];
            self.switch(state, now)?;
            return Ok(true);
        }
        if let Some(frame) = seek
            && self.animation.frame != Some(frame as usize)
        {
            self.seek_attack_frame(frame, now, entered)?;
        }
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
            && let Some(from) = self.animation.frame
        {
            let skill = &self.data.skills[i];
            for (item, used) in self
                .changed_motion
                .as_deref()
                .unwrap_or(&skill.motion)
                .creations
                .iter()
                .zip(&mut self.thrown[skill.throws.len()..])
            {
                if item.frame.is_none() && frame < from as i32 {
                    *used = false;
                } else if item.frame.is_some_and(|n| from < n && (n as i32) < frame) {
                    *used = true;
                }
            }
        }
        // AEF14A → AE45E0 按主体时间减去挂接帧时间重定位各子动画。已播放完的附件也可再次出现。
        let motion = self.attack_body();
        if !motion.attached.is_empty() {
            let elapsed = self.animation.frame_time_ms(frame);
            let mut layers = Vec::new();
            let mut next = 0;
            for (clip, offset) in motion.attached.iter().take_while(|(c, _)| c.frame <= frame) {
                next += 1;
                let mut sub = clip.start(now, self.animation.rotation)?;
                sub.clock.change_speed(self.animation.speed_percent, now)?;
                let age = elapsed - self.animation.frame_time_ms(clip.frame);
                if age >= 0 {
                    sub.clock.seek_elapsed(age, now)?;
                    sub.clock.advance(now)?;
                    if !sub.clock.finished {
                        layers.push((sub, *offset));
                    }
                }
            }
            layers.sort_by_key(|(sub, _)| sub.layer);
            self.attached = layers;
            self.next_attachment = next;
        }
        self.animation.seek_to_frame(frame, now)?;
        let mut frames = self.animation.advance(now)?;
        frames.retain(|&f| f >= frame as usize);
        self.enter_triggers(&frames, now, false)?;
        *entered = frames;
        Ok(())
    }
}

pub(super) struct Creation {
    frame: Option<usize>,
    data: Create,
    definition: Arc<ObjectDefinition>,
    particle: Option<Arc<ParticleDocument>>,
}

impl Creation {
    /// 只从原 ACT 的目录解析 PTL。运动脚本与 OBJ 定义随怪物模板缓存。
    pub(super) fn load(pvf: &Archive, owner: &str, frame: Option<usize>, mut data: Create, previous: &[Self]) -> Result<Self> {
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
            Arc::new(ObjectDefinition::load(pvf, data.index)?)
        };
        Ok(Self {
            frame,
            data,
            definition,
            particle,
        })
    }

    /// 4FA3A0、4FA610。双方根据当前动作还原同一份位置和运动块，核对成功后才登记实例。
    fn install(
        &self,
        world: &mut ObjectWorld,
        me: Candidate,
        attack: &AttackerDamageProperties,
        id: Identity,
        now: i32,
        received: Option<&PeerMessage>,
    ) -> Result<Option<PeerMessage>> {
        let owner = me.network.context("missing monster identity")?;
        let mut data = self.data.clone();
        data.place(me, me, me);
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
            PeerMessage {
                kind: 2,
                opcode: CREATE_PASSIVE_OBJECT,
                body: p.encode_particle()?,
            }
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
            definition: self.definition.clone(),
            level: data.level,
            master: Some(me.key),
        };
        let binding = Some((id[0], Some(id[1])));
        world.install_monster_source(me);
        // 同一怪物换主后，早先的物件仍归原发射者。仅给新实例设置接收标志。
        let previous = std::mem::replace(&mut world.remote, received.is_some());
        let result = if let Some(motion) = motion {
            world.spawn_registered(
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
        world
            .instances
            .last_mut()
            .context("missing ACT projectile")?
            .inherit_monster(attack);
        Ok(Some(message))
    }
}

impl Monster {
    /// 仅实际进入过的攻击帧可以创建，每次切换动作时清空消费记录。
    pub(super) fn act_creations(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        i: usize,
        now: i32,
        frame: usize,
    ) -> Result<()> {
        let skill = &self.data.skills[i];
        let motion = self.changed_motion.as_deref().unwrap_or(&skill.motion);
        let mut pending = self.act_movement.as_mut().map(|e| std::mem::take(&mut e.creations)).unwrap_or_default();
        let used = &self.thrown[skill.throws.len()..];
        pending.extend(motion.creations.iter().enumerate().filter_map(|(i,c)| {
            (c.frame.is_some_and(|n| n <= frame) && !used[i]).then_some(i)
        }));
        if pending.is_empty() {
            return Ok(());
        }
        let Some(me) = self.object_candidate() else {
            return Ok(());
        };
        let attack = self.attack_values();
        let used = &mut self.thrown[skill.throws.len()..];
        for index in pending {
            let c = &motion.creations[index];
            let done = &mut used[index];
            let uid = summon::allocate(player, &Default::default())?;
            let id = [passive_network(party.seat), uid];
            if let Some(message) = c.install(&mut self.objects, me, &attack, id, now, None)? {
                *done = true;
                self.objects.published.insert(id);
                player.objects.summon_ids.insert(uid);
                party.summons.shots.insert(id);
                if !party.others.is_empty() {
                    party.summons.created.push(message);
                }
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 946928 的来源为独立物件，召唤怪物换主后仍按物件创建时的控制席位接收。
    pub fn receive_monster_behavior(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::BehaviorPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor() || p.source[0] != passive_network(seat as u8) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.objects
                .instances
                .iter()
                .any(|o| !o.dead && o.peer_id == Some(p.source))
        }) else {
            return Ok(false);
        };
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
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        let Some(me) = m.object_candidate() else {
            return Ok(false);
        };
        let attack = m.attack_values();
        let skill = &m.data.skills[i];
        let used = &mut m.thrown[skill.throws.len()..];
        for (c, done) in m
            .changed_motion
            .as_deref()
            .unwrap_or(&skill.motion)
            .creations
            .iter()
            .zip(used)
        {
            if !*done
                && c.install(&mut m.objects, me, &attack, id, now, Some(packet))?
                    .is_some()
            {
                *done = true;
                return Ok(true);
            }
        }
        Ok(false)
    }
}
