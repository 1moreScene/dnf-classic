//! 512C75 的独立处理动作。与当前 ACT 分开保存，33h 使用原动作类型 13、下标零。
use crate::global::animation::{CreateAnimation, GetAnimationFrameIndex, ProcAnimation};
use super::*;
use crate::action::{Candidate, Command, Event, Key, Program, Subject};
use dnf_protocol::peer::BehaviorPacket;

pub(super) struct Definition {
    pub(super) program: Program,
    pub(super) creations: Vec<act::Creation>,
    animation: Option<Arc<AnimationClip>>,
}

pub(super) struct Execution {
    self_removed: bool,
    state: crate::action::State,
    vars: BTreeMap<String, i32>,
    animation: Option<CNRDAnimation>,
    events: Vec<(
        Event,
        Candidate,
        Option<Key>,
        Option<Key>,
        Option<Candidate>,
        i32,
    )>,
    pub(super) pending: Vec<(usize, Candidate, Candidate)>,
    removed: std::collections::HashMap<Key, Candidate>,
    pub(super) hit: Option<Key>,
    scene: Vec<Candidate>,
    receive_random: crate::random::SeededRandom,
}

impl Definition {
    /// 512BF7…512C98 按 MOB 相对目录装载一次。无 MOTION 时保留空主体，不能借用怪物动画。
    pub(super) fn load(pvf: &Archive, mob: &Doc, owner: &str, objects: &BTreeMap<u32, String>) -> Result<Option<Arc<Self>>> {
        let Some(path) = mob.resource(owner, "[proc action]", 0)? else {
            return Ok(None);
        };
        let doc = crate::action::playback_document(&pvf.read(&path)?)?;
        let mut program = Program::compile_for_proc(&doc).with_context(|| path.clone())?;
        let mut creations = Vec::new();
        act::Creation::bind(pvf, &path, &mut program, &mut creations, objects)?;
        let animation = doc
            .base_animation()
            .filter(|s| !s.is_empty())
            .map(|name| {
                let name = relative(&path, name)?;
                Ok::<_, anyhow::Error>(Arc::new(AnimationClip::from_animation(&Animation::parse(
                    &pvf.read(&name)?,
                )?)?))
            })
            .transpose()?;
        Ok(Some(Arc::new(Self {
            program,
            animation,
            creations,
        })))
    }
}

impl Execution {
    /// AE3270 只绑定主人，不调用 AE6C30；安装时不虚构 ON SET ACTION。
    pub(super) fn new(def: &Definition, now: i32) -> Result<Self> {
        Ok(Self {
            self_removed: false,
            state: crate::action::State::new(&def.program, now),
            vars: Default::default(),
            animation: def
                .animation
                .as_ref()
                .map(|clip| CreateAnimation(clip.clone(), now))
                .transpose()?,
            events: vec![],
            pending: vec![],
            removed: Default::default(),
            hit: None,
            scene: vec![],
            receive_random: crate::random::SeededRandom {
                seed: crate::random::INITIAL_GLOBAL_RANDOM_SEED,
            },
        })
    }

    /// 受击前的坐标和生命不能被随后击退或扣血覆盖，每次事件各保存一份。
    pub(super) fn record(&mut self, event: Event, me: Candidate, attacker: Option<Key>, now: i32) {
        self.events.push((event, me, self.hit, attacker, None, now));
    }

    /// 只接受对象登记表实际移除的身份。保留最后坐标供 33h 选择死亡受体。
    pub(super) fn unregister(
        &mut self,
        key: Key,
        me: Candidate,
        candidate: Option<Candidate>,
        now: i32,
    ) {
        if let Some(other) = candidate.or_else(|| self.scene.iter().find(|c| c.key == key).copied())
        {
            self.removed.insert(key, other);
            self.events
                .push((Event::Destroy, me, self.hit, None, Some(other), now));
        }
    }
}

impl Monster {
    /// AE5320 和 AE5820 不要求 +20 非空。无主体的处理动作仍接收真实受击及命中成功事件。
    fn proc_commands(
        &mut self,
        scene: &[Candidate],
        controller: bool,
        now: i32,
        random: &mut crate::random::SeededRandom,
    ) -> Result<Vec<(Candidate, Command)>> {
        let me = self.instance_candidate();
        let retiring = self.hp <= 0 && (self.death_ready() || self.act_destroyed);
        let (Some(def), Some(exec)) = (&self.data.proc_action, &mut self.proc_action) else {
            return Ok(vec![]);
        };
        for c in scene {
            exec.removed.remove(&c.key);
        }
        exec.scene = scene.to_vec();
        if !controller {
            exec.events.clear();
            return Ok(vec![]);
        }
        // 交接前只为核对 15h 暂存的声明不可由新控制席重放。
        exec.pending.clear();
        let mut events = std::mem::take(&mut exec.events);
        // AE68DC 自身注销同样抵达 AE6BFB。清掉来源前逐次执行，不能等频道确认后再找来源。
        if retiring && !exec.self_removed {
            exec.self_removed = true;
            events.push((Event::Destroy, me, exec.hit, self.control.recent_attacker, None, now));
        }
        let mut frame = -1;
        // AE7864 对空主体直接结束更新，不能给无 MOTION 的 Proc.act 人工增加 Tick 或第零帧。
        if let Some(clock) = &mut exec.animation {
            events.extend(ProcAnimation(clock, now)?.into_iter().map(|f| {
                (
                    Event::Frame(f),
                    me,
                    exec.hit,
                    self.control.recent_attacker,
                    None,
                    now,
                )
            }));
            frame = GetAnimationFrameIndex(clock).map_or(-1, |f| f as i32);
            events.push((
                Event::Tick,
                me,
                exec.hit,
                self.control.recent_attacker,
                None,
                now,
            ));
        }
        let mut output = vec![];
        for (event, origin, hit, attacker, removed, time) in events {
            let subject = Subject {
                me: origin,
                objects: scene,
                master: origin.master,
                hit,
                attacker,
                removed: removed.as_ref(),
                frame: if let Event::Frame(n) = event {
                    n as i32
                } else {
                    frame
                },
            };
            output.extend(
                exec.state
                    .dispatch(&def.program, event, time, &mut exec.vars, random, &subject)
                    .into_iter()
                    .map(|cmd| (origin, cmd)),
            );
        }
        Ok(output)
    }

    /// 处理动作与当前动作共用召唤队列、跨对象行为队列及属性附加消费者。
    fn apply_proc_commands(
        &mut self,
        commands: Vec<(Candidate, Command)>,
        controller: bool,
        now: i32,
        random: &mut crate::random::SeededRandom,
    ) -> Result<Vec<BehaviorPacket>> {
        let mut packets = vec![];
        for (me, command) in commands {
            match command {
                Command::Notify(trigger, behavior, targets) if controller => {
                    packets.push(BehaviorPacket {
                        source: self.identity(),
                        action: [13, 0],
                        trigger: trigger.try_into()?,
                        behavior: behavior.try_into()?,
                        targets,
                    })
                }
                Command::MonsterCreation(index) => self
                    .proc_action
                    .as_mut()
                    .unwrap()
                    .pending
                    .push((index, me, me)),
                Command::Directed(target, command)
                    if matches!(*command, Command::MonsterCreation(_)) =>
                {
                    if let Command::MonsterCreation(index) = *command {
                        self.proc_action
                            .as_mut()
                            .unwrap()
                            .pending
                            .push((index, me, target));
                    }
                }
                Command::Directed(target, command) => {
                    self.objects.directed.push((me, target, *command))
                }
                Command::Summon(s) if controller && s.is_monster() => {
                    self.act_summons.push(s.resolve(me, me, random)?)
                }
                Command::AttackAction(n, false) if controller => {
                    if let Ok(index) = usize::try_from(n.draw(random))
                        && let Some(slot) = self.data.attack_slot(index)
                    {
                        self.switch(State::Attack(slot), now)?;
                    }
                }
                Command::Appendage(effect) => {
                    self.objects
                        .directed
                        .push((me, me, Command::Appendage(effect)))
                }
                Command::Sound(tag) => {
                    self.objects
                        .outputs
                        .push((0, me.position, me.right, Command::Sound(tag)))
                }
                Command::Notify(..) => (),
                command => self.objects.directed.push((me, me, command)),
            }
        }
        Ok(packets)
    }
}

impl Battle {
    /// 每端保留独立状态，只有来源控制席执行事件。换动作不重置处理动作的计数和变量。
    pub(super) fn advance_proc_actions(
        &mut self,
        player: &mut PlayerCharacter,
        _others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        if self.monsters.iter().all(|m| m.proc_action.is_none()) {
            return Ok(());
        }
        let mut scene = player.objects.action_scene().to_vec();
        for m in &self.monsters {
            scene.retain(|c| c.network != Some(m.identity()));
            if let Some(c) = m.object_candidate() {
                scene.push(c);
            }
        }
        let local = self.local_actor();
        let seat = self
            .roster
            .members
            .iter()
            .position(|id| *id == Some(local))
            .unwrap_or_default() as u8;
        let online = self.roster.members.iter().flatten().count() > 1;
        for m in &mut self.monsters {
            if m.proc_action.is_none() {
                continue;
            }
            let controller = m.master() == Some(local) && m.active() && !m.acknowledged;
            let mut random = player.runtime.damage.random.borrow_mut();
            let commands = m.proc_commands(&scene, controller, now, &mut random)?;
            let packets = m.apply_proc_commands(commands, controller, now, &mut random)?;
            drop(random);
            if online {
                for packet in packets {
                    self.summons.created.push(packet.message()?);
                }
            }
            if controller && !m.proc_action.as_ref().unwrap().pending.is_empty() {
                let attack = m.attack_values();
                m.objects
                    .install_monster_source(m.instance_candidate(), &scene);
                for (index, origin, target) in
                    std::mem::take(&mut m.proc_action.as_mut().unwrap().pending)
                {
                    m.data.proc_action.as_ref().unwrap().creations[index].publish(
                        &mut m.objects,
                        origin,
                        target,
                        player,
                        seat,
                        &mut self.summons,
                        online,
                        &attack,
                        now,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// 946A52 → 4BB470 → 4A6D40 依动作类型 13 选择 +128；来源席位和目标表仍逐项校验。
    pub(super) fn receive_proc_behavior(
        &mut self,
        sender: u16,
        p: &BehaviorPacket,
        now: i32,
    ) -> Result<bool> {
        if sender == self.local_actor()
            || !self.roster.members.contains(&Some(sender))
            || p.action != [13, 0]
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.source && m.master() == Some(sender) && m.active() && !m.acknowledged
        }) else {
            return Ok(false);
        };
        let me = m.instance_candidate();
        let (Some(def), Some(exec)) = (&m.data.proc_action, &mut m.proc_action) else {
            return Ok(false);
        };
        let Some(keys) = p
            .targets
            .iter()
            .map(|id| {
                if *id == me.network.unwrap() {
                    Some(me.key)
                } else {
                    exec.scene
                        .iter()
                        .chain(exec.removed.values())
                        .find(|c| c.network == Some(*id))
                        .map(|c| c.key)
                }
            })
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(false);
        };
        let subject = Subject {
            me,
            objects: &exec.scene,
            master: me.master,
            hit: exec.hit,
            attacker: m.control.recent_attacker,
            removed: keys.iter().find_map(|k| exec.removed.get(k)),
            frame: -1,
        };
        if !exec.state.accepts_targets(
            &def.program,
            p.trigger.into(),
            p.behavior.into(),
            &subject,
            &keys,
        ) {
            return Ok(false);
        }
        let mut random = exec.receive_random;
        let commands = exec.state.receive(
            &def.program,
            p.trigger.into(),
            p.behavior.into(),
            &keys,
            crate::action::BehaviorContext {
                subject: &subject,
                vars: &mut exec.vars,
                random: &mut random,
                now,
            },
        )?;
        // 随机召唤只从独立的 16h 创建，33h 回放只交付本地属性及动作通知。
        exec.receive_random = random;
        m.apply_proc_commands(
            commands
                .into_iter()
                .filter(|c| match c {
                    Command::Summon(_) => false,
                    Command::Directed(_, cmd) => !matches!(**cmd, Command::Summon(_)),
                    _ => true,
                })
                .map(|cmd| (me, cmd))
                .collect(),
            false,
            now,
            &mut random,
        )?;
        Ok(true)
    }
}
