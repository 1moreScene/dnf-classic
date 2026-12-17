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

pub(super) struct Movement {
    state: crate::action::State,
    vars: BTreeMap<String, i32>,
    start: i32,
    pub(super) initial: Vec<usize>,
    pub(super) velocity: [f32; 2],
    next: Option<State>,
    /// 远端已经越过触发点但还在等待 05 时，接管后只提交一次。
    pending: Option<State>,
}

impl Movement {
    /// AEB490 的下一状态与参数只属于当前动作。被打断后不继承这次动作的计时和速度。
    pub(super) fn new(program: &Program, start: i32) -> Self {
        Self {
            state: crate::action::State::new(program, start),
            vars: BTreeMap::new(),
            start,
            initial: Vec::new(),
            velocity: [0.; 2],
            next: None,
            pending: None,
        }
    }
}

impl Monster {
    /// AEC8C8 按接收者的方向写 X，Y 不取反。04 持续校正副本，05 负责动作切换。
    pub(super) fn advance_act_movement(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &[usize],
        controller: bool,
        random: &mut crate::random::SeededRandom,
    ) -> Result<bool> {
        use crate::physics::{AxisMotionState, MotionAxis};
        let Some(me) = self.object_candidate() else {
            return Ok(false);
        };
        let mut footprint = self.footprint();
        let Some(exec) = &mut self.act_movement else {
            return Ok(false);
        };
        let Some(program) = self.data.motion(self.state).movement.as_deref() else {
            return Ok(false);
        };
        // 先走完上一帧的速度，再处理本次刚进入的帧，不把新速度追溯到前一段时间。
        for (axis, v) in exec.velocity.iter_mut().enumerate() {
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
                    map.can_place_character(&footprint, footprint.position[2], &[])
                }),
            )?;
            self.position[axis] = motion.position;
            footprint.position[axis] = crate::physics::round_coordinate(motion.position);
            if result == AxisMotionState::Blocked {
                *v = 0.;
            }
        }
        // 06 不重启动作。副本同样需要第零帧的 DIM 和触发开关，但不能推进控制端的随机序列。
        let mut replica_random = *random;
        let random = if controller { random } else { &mut replica_random };
        let mut next = exec.pending.take();
        let start = exec.start;
        let frames = exec
            .initial
            .drain(..)
            .map(|f| (Event::Frame(f), start))
            .chain(entered.iter().map(|&f| (Event::Frame(f), now)))
            .chain([(Event::Tick, now)]);
        for (event, time) in frames {
            if next.is_some() {
                break;
            }
            let subject = Subject {
                me,
                master: me.master,
                hit: None,
                attacker: None,
                removed: None,
                objects: &[],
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
                    Command::Speed(values, _) if controller => {
                        for (axis, n) in values.iter().take(2).enumerate() {
                            if let Some(n) = n {
                                let speed = n.draw(random);
                                exec.velocity[axis] = if axis == 0 && !me.right {
                                    speed.wrapping_neg()
                                } else {
                                    speed
                                } as f32;
                            }
                        }
                    }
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
        Ok(false)
    }
}

pub(super) struct Creation {
    frame: usize,
    data: Create,
    definition: Arc<ObjectDefinition>,
    particle: Option<Arc<ParticleDocument>>,
}

impl Creation {
    /// 只从原 ACT 的目录解析 PTL。运动脚本与 OBJ 定义随怪物模板缓存。
    pub(super) fn load(pvf: &Archive, owner: &str, frame: usize, data: Create) -> Result<Self> {
        let particle = (!data.particle.is_empty())
            .then(|| moving::load_motion(pvf, &relative(owner, &data.particle)?))
            .transpose()?;
        let definition = Arc::new(ObjectDefinition::load(pvf, data.index)?);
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
        if !skill
            .motion
            .creations
            .iter()
            .zip(&self.thrown[skill.throws.len()..])
            .any(|(c, done)| !done && c.frame <= frame)
        {
            return Ok(());
        }
        let Some(me) = self.object_candidate() else {
            return Ok(());
        };
        let attack = self.attack_values();
        let used = &mut self.thrown[skill.throws.len()..];
        for (c, done) in skill.motion.creations.iter().zip(used) {
            if *done || frame < c.frame {
                continue;
            }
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
        Ok(true)
    }

    /// 只有当前召唤怪物控制者可发送动作声明中的 15，拒绝重放、冒用席位和篡改运动参数。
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
            .find(|m| m.identity() == owner && m.summon.is_some() && m.master() == Some(sender))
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
        for (c, done) in skill.motion.creations.iter().zip(used) {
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
