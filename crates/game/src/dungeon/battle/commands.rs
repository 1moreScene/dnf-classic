//! 0x34 第三种消息的发起者是 AI 怪物，接收实例与控制角色通过原对象号查找。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use crate::action::{self, Command, Event, Key, Message, Subject};
use dnf_protocol::peer::{SummonCommand, SummonCommandPacket};

impl Motion {
    /// 一个 ACT 同时切换受体的动作并发攻击命令时，两项必须沿同一触发序列执行。
    pub(super) fn ordered_attack_commands(&self) -> bool {
        self.messages.is_some() && self.movement.as_ref().is_some_and(|p| {
            p.declarations().any(|c| matches!(c, Command::SetAction(action::ActionTarget::Stand)))
        })
    }
}

pub(super) struct Order {
    pub command: i32,
    pub(super) focus: Option<[u16; 2]>,
    end: Option<i32>,
}
impl Order {
    /// 544DC0 正时长才启动计时，546CA7 在达到时长时一并撤销命令与指定目标。
    pub(super) fn new(command: i32, duration: i32, focus: Option<[u16; 2]>, now: i32) -> Self {
        Self {
            command,
            focus,
            end: (duration > 0).then(|| now.wrapping_add(duration)),
        }
    }
    /// BC3B90 的时差使用带符号整数。
    fn expired(&self, now: i32) -> bool {
        self.end.is_some_and(|end| now.wrapping_sub(end) >= 0)
    }
}
pub(super) struct Execution {
    state: action::State,
    events: Vec<Event>,
    vars: BTreeMap<String, i32>,
}
impl Monster {
    /// AED88D…AED8EE 由受体控制端直接提交状态 8。此处使用已抽出的原槽，不再经过 34h 待机门。
    pub(super) fn directed_attack(&mut self, index: i32, now: i32) -> Result<()> {
        if let Ok(index) = usize::try_from(index)
            && let Some(slot) = self.data.attack_slot(index)
        {
            self.switch(State::Attack(slot), now)?;
        }
        Ok(())
    }

    /// 切换动作时重置次数和执行时间，仅为带消息的动作分配执行状态。
    pub(super) fn start_commands(&mut self, now: i32) {
        self.commands = self.attack_body().messages.as_ref().map(|program| {
            Box::new(Execution {
                state: action::State::new(program, now),
                events: vec![Event::Enter],
                vars: Default::default(),
            })
        });
    }
    /// 无主体的命令 ACT 也要先派发进入事件，再在下一次逻辑更新还原站立。
    pub(super) fn command_pending(&self) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|exec| !exec.events.is_empty())
    }

    /// 帧跳过时仍按经过的全部帧派发，禁止反复派发正在显示的帧。
    pub(super) fn command_frames(&mut self, frames: &[usize]) {
        if let Some(exec) = &mut self.commands {
            exec.events.extend(frames.iter().copied().map(Event::Frame));
        }
    }
    /// 7ACAB4 → 546C80 本轮思考后再清除到期命令，不触发 544DC0 的发言。
    pub(super) fn command_focus(&mut self, now: i32) -> Option<[u16; 2]> {
        if self.order.as_ref().is_some_and(|o| o.expired(now)) {
            let old = self.script_target();
            self.order = None;
            self.script_target_changed(old, false);
        }
        self.order.as_ref()?.focus
    }
    /// AEDDDF 将三个操作数按 1、3、2 的顺序交给 7AB880。
    fn issue(
        &mut self,
        objects: &[action::Candidate],
        now: i32,
        random: &mut crate::random::SeededRandom,
        out: &mut Vec<([u16; 2], SummonCommand)>,
    ) {
        let Some(me) = self.object_candidate() else {
            return;
        };
        let Some(program) = &self
            .changed_motion
            .as_deref()
            .unwrap_or_else(|| self.data.motion(self.state))
            .messages
        else {
            return;
        };
        let master = self.source().map(|id| {
            if id[0] == 0x111 {
                Key::Character(id)
            } else {
                Key::Monster(id)
            }
        });
        let ordered = self.attack_body().ordered_attack_commands();
        let Some(exec) = &mut self.commands else {
            return;
        };
        let current = GetAnimationFrameIndex(&self.animation).unwrap_or_default();
        let mut s = Subject {
            frame: current as i32,
            me,
            objects,
            master,
            hit: None,
            attacker: None,
            removed: None,
        };
        for event in exec.events.drain(..).chain([Event::Tick]) {
            s.frame = if let Event::Frame(n) = event {
                n as i32
            } else {
                current as i32
            };
            for cmd in exec
                .state
                .dispatch(program, event, now, &mut exec.vars, random, &s)
            {
                let (target, command) = match cmd {
                    Command::Directed(target, cmd) => (target, *cmd),
                    cmd => (me, cmd),
                };
                if let (Some(identity), Command::Message(Message::Attack(slot))) =
                    (target.network, &command)
                {
                    if !ordered {
                        out.push((identity, SummonCommand::Attack(*slot)));
                    }
                    continue;
                }
                let (
                    Some(identity),
                    Command::Message(Message::Etc([command, use_target, duration])),
                ) = (target.network, command)
                else {
                    continue;
                };
                let focus = if use_target == 1 {
                    me.ai_target.and_then(|key| match key {
                        Key::Monster(id) | Key::Character(id) => Some(id),
                        _ => None,
                    })
                } else {
                    None
                };
                out.push((
                    identity,
                    SummonCommand::Etc {
                        command,
                        duration,
                        focus,
                    },
                ));
            }
        }
    }
}
impl Battle {
    /// 只有消息发送者的控制端执行选择器。无需消息时不建立房间快照。
    pub(super) fn dispatch_commands(&mut self, player: &mut PlayerCharacter, now: i32) {
        let local = self.local_actor();
        // 副本只播放动作。清除本地积压事件，避免换控制者后补发旧帧命令。
        let mut pending = false;
        for m in &mut self.monsters {
            let controlled = m.master() == Some(local) && m.active() && m.hp > 0 && !m.acknowledged;
            if let Some(exec) = &mut m.commands {
                if controlled {
                    pending = true;
                } else {
                    exec.events.clear();
                }
            }
        }
        if !pending {
            return;
        }
        // AFE35E…AFE3B9 的 CHARACTER 从活动表选 111h，不能只提供 211h。
        // 角色沿用本帧 ACT 快照。怪物取更新后的实例，避免把旧坐标或已注销对象重复计数。
        let objects: Vec<_> = player.objects.action_scene().iter()
            .filter(|c| matches!(c.kind, action::Kind::Character(_) | action::Kind::Apc))
            .copied()
            .chain(self.monsters.iter().filter_map(Monster::object_candidate))
            .collect();
        let mut out = vec![];
        for m in &mut self.monsters {
            if m.master() == Some(local) && m.commands.is_some() {
                m.issue(
                    &objects,
                    now,
                    &mut player.runtime.damage.random.borrow_mut(),
                    &mut out,
                );
            }
        }
        for (target, command) in out {
            self.publish_ai_command(None, target, command, now);
        }
    }
    /// AEDBE8 由来源发命令，按受体实际控制席切换动作、发布 34h。
    pub(super) fn publish_ai_command(
        &mut self,
        passive: Option<[u16; 2]>,
        target: [u16; 2],
        command: SummonCommand,
        now: i32,
    ) {
        let Some(controller) = self.monsters.iter()
            .find(|m| m.identity() == target)
            .and_then(Monster::master) else {
            return;
        };
        let packet = SummonCommandPacket { target, controller, command };
        if self.apply_ai_command(packet, now) {
            if let Some(source) = passive {
                self.summons.passive_attacks.push((source, packet));
            } else {
                self.summons.created.push(packet.message());
            }
        }
    }
    /// 943177、4F90D0 先按完整实例标识查找，再核对目标控制者。跳过已退场对象。
    fn apply_ai_command(&mut self, p: SummonCommandPacket, now: i32) -> bool {
        if let SummonCommand::Attack(n) = p.command {
            let Some(target) = self.monsters.iter_mut().find(|m| {
                m.identity() == p.target
                    && m.master() == Some(p.controller)
                    && m.active()
                    && m.hp > 0
                    && !m.acknowledged
            }) else {
                return false;
            };
            let Some(slot) = usize::try_from(n)
                .ok()
                .and_then(|n| target.data.attack_slot(n))
            else {
                return false;
            };
            // 7AC579、7AC586 只允许受体控制席在状态 0 立即请求攻击。忙碌时消费消息，
            // 不排队，也不抢占尚在执行的动作。7AC5BB、7AC5C5 从控制席提交 05。
            return p.controller != self.roster.local
                || target.state_packet().state != 0
                || target.switch(State::Attack(slot), now).is_ok();
        }
        let SummonCommand::Etc {
            command,
            duration,
            focus,
        } = p.command
        else {
            return false;
        };
        // 7AC667…7AC6A6 找不到指定实例时仍安装命令，只把 +308 留空。
        let focus = focus.filter(|&id| {
            self.roster.members.iter().flatten().any(|&actor| [0x111, actor] == id)
                || self.apcs.iter().any(|a| !a.acknowledged && a.identity() == id)
                || self.monsters.iter().any(|m| !m.acknowledged && m.identity() == id)
        });
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.target
                && m.master() == Some(p.controller)
                && m.active()
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return false;
        };
        let old = m.script_target();
        m.order = Some(Order::new(command, duration, focus, now));
        m.script_target_changed(old, true);
        true
    }
    /// 只接受本房间其他控制者从带有同一命令的已登记 ACT 发来的请求。
    pub fn receive_ai_command(&mut self, sender: u16, p: SummonCommandPacket, now: i32) -> bool {
        if let SummonCommand::Attack(n) = p.command {
            let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
                return false;
            };
            if sender == self.local_actor()
                || !self.monsters.iter().any(|m| m.identity() == p.target && m.master() == Some(p.controller))
            {
                return false;
            }
            // 946A52 在远端执行物件的 33h。它只证明该来源选中了这个受体和槽，
            // 34h 才是攻击请求。消费一次，不能据此请求同房其他实例或槽。
            let network = dnf_protocol::peer::passive_network(seat as u8);
            let from_passive = self.monsters.iter_mut().any(|m| {
                let Some(i) = m.objects.directed.iter().position(|(source, target, command)| {
                    matches!(source.key, Key::Passive(..))
                        && source.network.is_some_and(|id| id[0] == network)
                        && target.key == Key::Monster(p.target)
                        && matches!(command, Command::Message(Message::Attack(slot)) if *slot == n)
                }) else {
                    return false;
                };
                m.objects.directed.remove(i);
                true
            });
            if !from_passive && !self.monsters.iter().any(|m| {
                m.master() == Some(sender)
                    && m.active()
                    && !m.acknowledged
                    && m.attack_body().messages.as_ref().is_some_and(|program| {
                        program.declarations().any(
                            |c| matches!(c, Command::Message(Message::Attack(id)) if *id == n),
                        )
                    })
            }) {
                return false;
            }
            return self.apply_ai_command(p, now);
        }
        let SummonCommand::Etc {
            command,
            duration,
            focus,
        } = p.command
        else {
            return false;
        };
        if sender == self.local_actor()
            || !self.roster.members.contains(&Some(sender))
            || !self.monsters.iter().any(|m| {
                m.master() == Some(sender)
                    && m.active()
                    && !m.acknowledged
                    && m.attack_body().messages.as_ref().is_some_and(|program| {
                        program.has_order(command, duration, focus.is_some())
                    })
            })
        {
            return false;
        }
        self.apply_ai_command(p, now)
    }
}
#[cfg(test)]
#[path = "commands_test.rs"]
mod tests;

impl Battle {
    /// 被动对象与其 33h 回放共用受体判定，攻击请求仍由目标控制者切换动作并发布 05h。
    pub fn passive_monster_action(
        &mut self,
        source: action::Candidate,
        id: [u16; 2],
        command: Command,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id && m.active() && m.hp > 0 && !m.acknowledged)
        else {
            return Ok(());
        };
        // AEF420、AF0B54 对活动对象逐项处理。33h 已选定受体，保留实际来源供删除时比对。
        // 即使控制席发生移交，仍按收到的行为时刻维护本实例的能力与期限。
        if let Command::Appendage(effect @ (action::Appendage::Change { .. }
            | action::Appendage::Delete { .. })) = command
        {
            m.act_attributes.get_or_insert_with(Default::default).Append(source, effect, now);
            return Ok(());
        }
        let Some(controller) = m.master() else {
            return Ok(());
        };
        match command {
            Command::MoveTo(pos) => {
                if let Some(position) = super::act::teleport_position(
                    map,
                    m.footprint(),
                    m.data.floating_height,
                    &m.passage,
                    pos,
                ) {
                    m.set_attack_position(position);
                    m.act_vertical = None;
                }
            }
            _ if m.state == State::ComeIn => {}
            Command::Restore(n, percent) if controller == self.roster.local => {
                m.assign_act_hp(super::act::restored(m.hp, m.max_hp(), n, percent), now)?;
            }
            Command::AttackAction(action::Number::Fixed(index), false) if controller == self.roster.local => {
                m.directed_attack(index, now)?;
            }
            Command::SetAction(action::ActionTarget::Stand) if controller == self.roster.local => {
                m.switch(State::Waiting, now)?;
            }
            Command::Message(Message::Attack(n)) => {
                self.apply_ai_command(
                    SummonCommandPacket {
                        target: id,
                        controller,
                        command: SummonCommand::Attack(n),
                    },
                    now,
                );
            }
            _ => {}
        }
        Ok(())
    }
}
