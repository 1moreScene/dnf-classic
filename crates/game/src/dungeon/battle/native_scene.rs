//! 原生对象的活动接口和场景库存按帧共享；不为每颗投射物重扫整张地图。
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::state::{AddSetStatePacketActiveObject, AddSetStatePacketCollisionObject};
use crate::global::status::{IsSetActiveStatus, IsValidActiveStatus, sendSetActiveStatusPacket};
use super::*;
use crate::action::{Candidate, Key, Kind};
use crate::character::active_status::ActiveStatus;
use crate::passive_object::NativeTarget;
use crate::passive_object::{NativeTargetAction, NativeTargetCommand};
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

impl summon::Registry {
    /// 4FC5B0 → 4FD040。来源已核实强制改态资格后，将受体的 05 排在同批创建之后。
    pub(super) fn queue_target_state(
        &mut self,
        [network_id, object_id]: [u16; 2],
        state: u8,
        arguments: Vec<i32>,
    ) -> Result<()> {
        self.created.push(ObjectMessage::State(SetStatePacket {
            network_id, object_id, state, arguments,
        }).message()?);
        Ok(())
    }
}

/// 同帧多个原生回调按实际受体当前生命串行求值，避免共享快照让后一次覆盖前一次扣减。
fn hp_request(current: i32, value: i32, damage: i32) -> i32 {
    if value.wrapping_add(damage) == current || value == 0 && current <= damage {
        value
    } else {
        current.wrapping_sub(damage).max(0)
    }
}

/// 4FC5B0 的强制门允许对远端副本排队；4FD040 发送后仍由同一角色入口实际切状态。
fn actor_command(
    p: &mut PlayerCharacter,
    command: NativeTargetAction,
    map: &CNRDMap,
) -> Result<()> {
    let r = &mut p.runtime;
    match command {
        NativeTargetAction::ElementTolerance { change, sound } if IsMyControlObject(r) => {
            r.change_element_tolerance(change, sound)?;
        }
        NativeTargetAction::TryActiveStatus { slot, source } => {
            IsSetActiveStatus(r, &slot, source)?;
        }
        NativeTargetAction::ActiveStatus {
            slot,
            source,
            request,
        } => {
            if request {
                sendSetActiveStatusPacket(r, &slot, source)?;
            } else {
                r.set_active_status(
                    ActiveStatus::from_id(slot.status)?,
                    slot.level,
                    slot.duration,
                    &slot.parameters,
                    source,
                )?;
            }
        }
        NativeTargetAction::State {
            state,
            arguments,
            priority,
            force,
            diagnostic,
            submit,
        } => {
            ensure!(diagnostic == 0, "unexpected native state diagnostic");
            if AddSetStatePacketCollisionObject(
                &mut r.queue,
                crate::character::state::CharacterState::from_native(state.into()),
                arguments,
                priority,
                r.controlling,
                force,
            ) {
                if submit {
                    p.apply_state_notification(None)?;
                }
            }
        }
        NativeTargetAction::Hp { value, damage, .. } if IsMyControlObject(r) => {
            r.request_hp(hp_request(r.hp.value, value, damage), false)?;
        }
        NativeTargetAction::NativeChange { source, category, changes } => {
            r.appendages.set_classified_change(source, category, changes)
        }
        NativeTargetAction::Position { position, forced } => {
            let foot = crate::world::CollisionFootprint {
                position,
                ..r.collision_footprint()
            };
            if forced || IsMovablePosCollisionObject(map, &foot, r.floating_height, &[]) {
                for (a, p) in r.physics.axes.iter_mut().zip(position) {
                    a.position = p as f32;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// 角色本体使用实际身份、生命和队伍；快照中的旧位置不能覆盖当前物理实例。
pub(super) fn character(p: &PlayerCharacter, kind: Kind, team: u16) -> Option<NativeTarget> {
    let r = &p.runtime;
    if !r.on_field() {
        return None;
    }
    let id = r.network_identity?;
    Some(NativeTarget {
        candidate: Candidate {
            key: Key::Character(id),
            network: Some(id),
            kind,
            team: Some(team.into()),
            position: r.position(),
            right: GetDirection(&r.resources) == MovementDirection::Right,
            level: r.level.into(),
            hp: Some(r.hp.value),
            max: r.attributes.integer("[hp max]").ok(),
            mp: Some(p.usage.mp.value),
            alive: !r.hp.dead,
            confused: IsValidActiveStatus(r, ActiveStatus::Confuse),
            master: None,
            ai_target: None,
            attack: Some((&r.resources.motions.attack).into()),
            velocity: Some(r.physics.axes.map(|a| a.velocity)),
        },
        state: GetState(&r.action).native_code(),
        height: r.height,
        sleeping: IsValidActiveStatus(r, ActiveStatus::Sleep),
        grabbable: r.scene_allows_hit() && crate::character::grab::Grab::eligible(r),
    })
}

/// 原活动表按帧共享的三个接口域；角色与物件复制Arc而不逐弹重新扫描。
struct ActorInventory {feet:Vec<crate::character::grab::HoldFoot>,reference_hp:i32,targets:Arc<[NativeTarget]>,holds:Arc<[crate::passive_object::HoldTarget]>,scene:Arc<[Candidate]>,
    camouflaged:Option<Arc<[Key]>>}
impl ActorInventory {
    /// 安装身份与引用库存不改变该角色及其既有物件的控制标志。
    fn install(&self,player:&mut PlayerCharacter) {
        player.objects.bind_hold_feet(&self.feet);
        player.check_grab_target(&self.scene);
        player.objects.reference_hp = Some(self.reference_hp);
        player.objects.camouflaged_targets=self.camouflaged.clone();
        player.objects.hold_targets=self.holds.clone();player.objects.install_native_targets(self.targets.clone());
        if let Some(id)=player.runtime.network_identity {player.objects.install_native_scene(id,self.scene.clone());}
    }
}

impl Battle {
    /// 延迟状态在同一受体的公共优先级队列合并，显式 +2A4 是独立提交点，不能逐条提前执行。
    fn native_state_requests(
        &self,
        requests: Vec<(Candidate, NativeTargetCommand)>,
        player: &PlayerCharacter,
    ) -> Result<Vec<(Candidate, NativeTargetCommand)>> {
        use crate::character::{StateRequestQueue, state::CharacterState};
        let mut queues: Vec<(Key, (StateRequestQueue, bool, bool, Candidate))> = Vec::new();
        let mut ready = Vec::new();
        for (source, c) in requests {
            let NativeTargetAction::State {
                state,
                arguments,
                priority,
                force,
                diagnostic,
                submit,
            } = c.action
            else {
                ready.push((source, c));
                continue;
            };
            ensure!(diagnostic == 0, "unexpected native state diagnostic");
            let at = if let Some(at) = queues.iter().position(|(target, _)| *target == c.target) {
                at
            } else {
                let actor = if player.runtime.network_identity.map(Key::Character) == Some(c.target)
                {
                    Some(player)
                } else {
                    self.apcs
                        .iter()
                        .find(|a| Key::Character(a.identity()) == c.target)
                        .map(|a| &a.player)
                };
                let value = if let Some(p) = actor {
                    (
                        p.runtime.queue.clone(),
                        IsMyControlObject(&p.runtime),
                        false,
                        source,
                    )
                } else {
                    let monster = self
                        .monsters
                        .iter()
                        .find(|m| Key::Monster(m.identity()) == c.target);
                    let mut queue =
                        StateRequestQueue::new(if matches!(c.target, Key::Monster(_)) {
                            MONSTER
                        } else {
                            0x111
                        });
                    if monster.is_some_and(|m| m.hp <= 0) {
                        AddSetStatePacketActiveObject(
                            &mut queue,
                            CharacterState::Dead,
                            Vec::new(),
                            3,
                            true,
                        );
                    }
                    (
                        queue,
                        monster.is_some_and(|m| m.master() == Some(self.local_actor())),
                        false,
                        source,
                    )
                };
                queues.push((c.target, value));
                queues.len() - 1
            };
            let (queue, controlled, touched, sender) = &mut queues[at].1;
            if AddSetStatePacketCollisionObject(
                queue,
                CharacterState::from_native(state.into()),
                arguments,
                priority,
                *controlled,
                force,
            ) {
                *touched = true;
                *sender = source;
                if submit && let Some(r) = queue.unsent().cloned() {
                    ready.push((
                        source,
                        NativeTargetCommand {
                            target: c.target,
                            action: NativeTargetAction::State {
                                state: r.state.native_code() as u8,
                                arguments: r.arguments,
                                priority: r.priority,
                                force,
                                diagnostic,
                                submit: true,
                            },
                        },
                    ));
                    queue.acknowledge(r.state);
                    *touched = false;
                }
            }
        }
        for (target, (queue, _, touched, source)) in queues {
            if touched && let Some(r) = queue.unsent() {
                ready.push((
                    source,
                    NativeTargetCommand {
                        target,
                        action: NativeTargetAction::State {
                            state: r.state.native_code() as u8,
                            arguments: r.arguments.clone(),
                            priority: r.priority,
                            force: true,
                            diagnostic: 0,
                            submit: true,
                        },
                    },
                ));
            }
        }
        Ok(ready)
    }

    /// 13 回调与已销毁物件的最后释放统一交付，不因来源从世界表移出而丢弃。
    pub(super) fn resolve_native_target_commands(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let requests = self
            .monsters
            .iter_mut()
            .filter(|m| m.objects.needs_native_target_collection())
            .flat_map(|m| m.objects.take_native_target_commands())
            .collect::<Vec<_>>();
        self.dispatch_native_commands(requests, player, map, now)
    }

    /// 角色表在所有怪物之后更新，含只有 APC 的任务房。逐帧收取一次，保留销毁回调的释放请求。
    pub(super) fn resolve_apc_target_commands(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let requests = self.apcs.iter_mut()
            .map(|a| &mut a.player.objects)
            .chain(std::iter::once(&mut player.objects))
            .filter(|world| world.needs_native_target_collection())
            .flat_map(|world| world.take_native_target_commands())
            .collect::<Vec<_>>();
        if requests.is_empty() {
            return Ok(());
        }
        self.dispatch_native_commands(requests, player, map, now)
    }

    /// 共用控制席位、身份、状态优先级和延后交给其他队员的请求列表。
    fn dispatch_native_commands(
        &mut self,
        requests: Vec<(Candidate, NativeTargetCommand)>,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        // 每只怪物动作后都要检查，同帧前一次尚未交给受体的指令不能丢。
        if requests.is_empty() && self.summons.native_targets.is_empty() {
            return Ok(());
        }
        let mut requests = self.native_state_requests(requests, player)?;
        // 6C34E0 的来源是受体自身，火球或发射者注销不撤销附加。
        requests.retain(|(_,c)|{
            if let NativeTargetAction::FireballCounter{started}=c.action {
                self.fireball_counters.attach(c.target,started);
                false
            } else {true}
        });
        let local = self.local_actor();
        let seat = self
            .roster
            .members
            .iter()
            .position(|a| *a == Some(local))
            .context("missing native command seat")? as u8;
        for (source, c) in &requests {
            let target_control =
                player.runtime.network_identity.map(Key::Character) == Some(c.target)
                    && IsMyControlObject(&player.runtime)
                    || self.apcs.iter().any(|a| {
                        Key::Character(a.identity()) == c.target && IsMyControlObject(&a.player.runtime)
                    })
                    || self.monsters.iter().any(|m| {
                        Key::Monster(m.identity()) == c.target && m.master() == Some(local)
                    });
            if (source
                .network
                .is_some_and(|id| id[0] == dnf_protocol::peer::passive_network(seat))
                || target_control)
                && let NativeTargetAction::State {
                    state, arguments, ..
                } = &c.action
                && let Some(id) = match c.target {
                    Key::Character(id) | Key::Monster(id) => Some(id),
                    _ => None,
                }
            {
                self.summons.queue_target_state(id, *state, arguments.clone())?;
            }
            if let NativeTargetAction::Hp {
                value,
                damage,
                number: true,
            } = &c.action
            {
                let target =
                    if player.runtime.network_identity.map(Key::Character) == Some(c.target) {
                        character(player, Kind::Character(0), player.runtime.combat_team())
                            .map(|t| (t.candidate, IsMyControlObject(&player.runtime)))
                    } else if let Some(a) = self
                        .apcs
                        .iter()
                        .find(|a| Key::Character(a.identity()) == c.target)
                    {
                        Some((a.candidate()?, IsMyControlObject(&a.player.runtime)))
                    } else if let Some(m) = self
                        .monsters
                        .iter()
                        .find(|m| Key::Monster(m.identity()) == c.target)
                    {
                        Some((m.instance_candidate(), m.master() == Some(local)))
                    } else {
                        self.monsters
                            .iter()
                            .flat_map(|m| m.vapor.scene.iter())
                            .find(|t| t.key == c.target)
                            .copied()
                            .map(|c| (c, false))
                    };
                if let (Some(source), Some((target, controlled))) = (source.network, target)
                    && let Some(id) = target.network
                {
                    let before = target.hp.unwrap_or_default();
                    // 6C5B10 的 14 由物件控制席发布，远端受体保留当时缓存 HP；两项显示整数均为原 damage。
                    let mut report = crate::combat::damage_number::report(
                        source,
                        id,
                        CollisionBox {
                            origin: target.position.map(|v| v as f32),
                            size: [0.; 3],
                        },
                        crate::combat::damage::DamageCalculationResult {
                            damage: *damage,
                            critical: true,
                            recorded_additional_damage: 0,
                        },
                        before,
                        if controlled {
                            hp_request(before, *value, *damage)
                        } else {
                            before
                        },
                        0,
                    );
                    report.applied = crate::global::math::Abs(*damage);
                    self.summons.native_reports.push((report, target.position));
                    if self.roster.members.iter().flatten().count() > 1 {
                        self.summons.created.push(report.message());
                    }
                    if player.runtime.network_identity == Some(id) {
                        player.runtime.record_damage_report(report)?;
                        player.runtime.damage.reports.pop();
                    }
                }
            }
        }
        self.summons.native_targets.extend(requests);
        self.apply_native_actor_commands(player, map)?;
        for a in &mut self.apcs {
            let key = Key::Character(a.identity());
            for (_, c) in self
                .summons
                .native_targets
                .extract_if(.., |(_, c)| c.target == key)
            {
                actor_command(&mut a.player, c.action, map)?;
            }
        }
        for m in &mut self.monsters {
            if self.summons.native_targets.is_empty() {
                break;
            }
            let key = Key::Monster(m.identity());
            for (_, c) in self
                .summons
                .native_targets
                .extract_if(.., |(_, c)| c.target == key)
            {
                match c.action {
                    NativeTargetAction::ElementTolerance{change,sound} if m.master()==Some(local) => {
                        m.change_element_tolerance(change,sound);
                    }
                    NativeTargetAction::TryActiveStatus{slot,source} => {
                        if m.master()==Some(local)&&!m.acknowledged&&m.hp>0
                            &&let Some(id)=source.identity {
                            m.install_hit_statuses(&mut player.runtime,&[slot],id,Some(source),
                                now,None,false,false)?;
                        }
                    }
                    NativeTargetAction::ActiveStatus{slot,source,request} => {
                        if m.acknowledged || m.hp<=0 && slot.level>0 {continue;}
                        let controlled=m.master()==Some(local);
                        if request && !controlled {continue;}
                        let id=m.identity();
                        let states=m.monster_statuses(&player.runtime.resources.statuses);
                        let kind=ActiveStatus::from_id(slot.status)?;
                        if request {states.request_monster_status(id,kind,&slot,source,now)?;}
                        else {states.set_monster(kind,&slot,source,now)?;}
                    }
                    NativeTargetAction::State {
                        state, arguments, ..
                    } if !m.acknowledged => {
                        m.receive(
                            map,
                            ObjectMessage::State(SetStatePacket {
                                network_id: m.identity()[0],
                                object_id: m.identity()[1],
                                state,
                                arguments,
                            }),
                        )?;
                    }
                    NativeTargetAction::Hp { value, damage, .. } if m.master() == Some(local) => {
                        m.assign_act_hp(hp_request(m.hp, value, damage), now)?
                    }
                    NativeTargetAction::NativeChange { source, category, changes } => m
                        .act_attributes
                        .get_or_insert_with(Default::default)
                        .set_classified_change(source, category, changes),
                    NativeTargetAction::Position { position, forced } => {
                        let foot = crate::world::CollisionFootprint {
                            position,
                            ..m.footprint()
                        };
                        if forced
                            || IsMovablePosCollisionObject(map, &foot, m.data.floating_height, &[])
                        {
                            m.position = position.map(|v| v as f32);
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// 原生固定生命回调的 14 与普通伤害共用报文和数字消费者，不把显示回报再当一次扣血。
    pub fn take_native_damage_reports(
        &mut self,
    ) -> Vec<(dnf_protocol::peer::HpDamagePacket, [i32; 3])> {
        std::mem::take(&mut self.summons.native_reports)
    }

    /// 客户端逐个给出已装入的角色副本，源控制席可按 force 门同步其姿态；HP 仍只在受体控制席请求。
    pub fn apply_native_actor_commands(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
    ) -> Result<()> {
        let Some(id) = player.runtime.network_identity else {
            return Ok(());
        };
        for (_, c) in self
            .summons
            .native_targets
            .extract_if(.., |(_, c)| c.target == Key::Character(id))
        {
            actor_command(player, c.action, map)?;
        }
        Ok(())
    }

    /// 942D5D 允许原生物件控制席发送目标的强制 05；报文无创建者字段，只能核对该席已存在的声明能力。
    pub fn receive_native_state(
        &mut self,
        sender: u16,
        p: &SetStatePacket,
        actor: &mut PlayerCharacter,
        map: &CNRDMap,
    ) -> Result<Option<bool>> {
        self.receive_native_state_for(sender, p, std::iter::once(actor), map)
    }

    /// 05h 强制状态的许可只与发出席和物件声明有关，确认一次后再按双标识取实际受体。
    pub fn receive_native_state_for<'a>(
        &'a mut self,
        sender: u16,
        p: &SetStatePacket,
        actors: impl Iterator<Item = &'a mut PlayerCharacter>,
        map: &CNRDMap,
    ) -> Result<Option<bool>> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || !self
                .monsters
                .iter()
                .any(|m| m.objects.permits_native_state(seat as u8, p))
        {
            return Ok(None);
        }
        let id = [p.network_id, p.object_id];
        let mut actors = actors;
        let actor = actors.find(|a| a.runtime.network_identity == Some(id)).or_else(|| {
            self.apcs.iter_mut().find(|a| a.identity() == id && !a.acknowledged)
                .map(|a| &mut a.player)
        });
        if let Some(actor) = actor {
            actor_command(
                actor,
                NativeTargetAction::State {
                    state: p.state,
                    arguments: p.arguments.clone(),
                    priority: 3,
                    force: true,
                    diagnostic: 0,
                    submit: true,
                },
                map,
            )?;
            return Ok(Some(true));
        }
        if let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id && !m.acknowledged)
        {
            return m.receive(map, ObjectMessage::State(p.clone())).map(Some);
        }
        Ok(None)
    }

    /// 944B2E 的原生源控制席 14 可指向其他席位；只让非控制副本写 HP，控制受体仍由 13 的 +40C 扣血。
    pub fn receive_native_damage(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::HpDamagePacket,
        actor: &mut PlayerCharacter,
        map: &CNRDMap,
    ) -> Result<Option<bool>> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor() {
            return Ok(None);
        }
        if p.attacker[0] != dnf_protocol::peer::passive_network(seat as u8) {
            // 944B2E 在角色、APC 及怪物控制端只显示。先找到受体再消费本次 13 的记录。
            if !p.critical || p.hp <= 0 || p.damage != p.hp - p.hp / 3 {
                return Ok(None);
            }
            if actor.runtime.network_identity != Some(p.target)
                && !self.apcs.iter().any(|a| a.identity() == p.target && !a.acknowledged)
                && !self.monsters.iter().any(|m| m.identity() == p.target && !m.acknowledged)
            {
                return Ok(None);
            }
            if !self.monsters.iter_mut().any(|m| m.identity() == p.attacker
                && m.master() == Some(sender) && !m.acknowledged && m.take_heart_report(p))
            {
                return Ok(None);
            }
        } else if !self
            .monsters
            .iter()
            .flat_map(|m| &m.objects.instances)
            .any(|o| {
                o.peer_id == Some(p.attacker) && o.has_native_contact() && !o.native_controls()
            })
        {
            return Ok(None);
        }
        let apply = |actor: &mut PlayerCharacter| -> Result<bool> {
            let r = &mut actor.runtime;
            let maximum = r.attributes.integer("[hp max]")?;
            if p.hp < 0 || p.hp > maximum || !f32::from_bits(p.contact_x_bits).is_finite() {
                return Ok(false);
            }
            if !IsMyControlObject(r) {
                r.assign_hp(p.hp, true);
                r.damage
                    .labels
                    .received_damage(r.resources.now_ms, p, maximum);
            }
            r.record_damage_report(*p)?;
            r.damage.reports.pop();
            Ok(true)
        };
        if actor.runtime.network_identity == Some(p.target) {
            return apply(actor).map(Some);
        }
        if let Some(a) = self
            .apcs
            .iter_mut()
            .find(|a| a.identity() == p.target && !a.acknowledged)
        {
            return apply(&mut a.player).map(Some);
        }
        let local = self.local_actor();
        if let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.target && !m.acknowledged)
        {
            if p.hp < 0 || p.hp > m.max_hp() {
                return Ok(Some(false));
            }
            if m.master() != Some(local) {
                m.receive(
                    map,
                    ObjectMessage::Hp(dnf_protocol::peer::HpPacket {
                        identity: p.target,
                        requested: p.hp,
                        decrease: p.applied,
                    }),
                )?;
            }
            return Ok(Some(true));
        }
        Ok(None)
    }

    /// 先保存活动接口，再合并所有实际在场 MOB/OBJ；新的派生物在构造时取得同一份 Arc。
    fn build_native_targets(
        &mut self,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
    ) -> Result<ActorInventory> {
        self.refresh_target_order();
        let mut targets = Vec::with_capacity(1 + others.len() + self.apcs.len() + self.monsters.len());
        let mut camouflaged=Vec::new();
        for p in std::iter::once(player).chain(others.iter().copied()) {
            let Some([_, id]) = p.runtime.network_identity else {
                continue;
            };
            let seat = self
                .roster
                .members
                .iter()
                .position(|a| *a == Some(id))
                .unwrap_or(0) as u8;
            if let Some(t) = character(p, Kind::Character(seat), p.runtime.combat_team()) {
                if p.effects.camouflaged {camouflaged.push(t.candidate.key);}
                targets.push(t);
            }
        }
        for a in &self.apcs {
            if !a.acknowledged
                && !a.unsummoning()
                && let Some(mut t) = character(&a.player, Kind::Apc, a.team)
            {
                t.candidate = a.candidate()?;
                if a.player.effects.camouflaged {camouflaged.push(t.candidate.key);}
                targets.push(t);
            }
        }
        for m in &self.monsters {
            if !m.acknowledged {
                if m.camouflaged(){camouflaged.push(Key::Monster(m.identity()));}
                targets.push(NativeTarget {
                    candidate: m.instance_candidate(),
                    state: i32::from(m.state_packet().state),
                    height: m.hit_height(),
                    sleeping: m
                        .statuses
                        .as_ref()
                        .is_some_and(|s| s.has(ActiveStatus::Sleep)),
                    grabbable: m.eligible_for_grab(),
                });
            }
        }
        // +308基础资格来自实际当前帧；APC技能也须在无Client前置时得到同一按Key快照。
        // 5D4820 受体被球带动时需要逐像素核验。仅在有活动抓取时构造此表。
        let mut feet=Vec::new();
        let actors=std::iter::once(player).chain(others.iter().copied()).chain(self.apcs.iter().map(|a|&a.player));
        if actors.clone().any(|p|p.objects.needs_hold_feet()) {
            for p in actors {
                if p.runtime.on_field() && let Some(id)=p.runtime.network_identity {feet.push((id,p.runtime.collision_footprint(),p.runtime.floating_height));}
            }
            feet.extend(self.monsters.iter().filter(|m|!m.acknowledged).map(|m|(m.identity(),m.footprint(),m.data.floating_height)));
        }
        let holds:Arc<[crate::passive_object::HoldTarget]>=std::iter::once(player).chain(others.iter().copied())
            .filter_map(|p|crate::passive_object::HoldTarget::character(&p.runtime))
            .chain(self.apcs.iter().filter(|a|!a.acknowledged && !a.unsummoning())
                .filter_map(|a|crate::passive_object::HoldTarget::character(&a.player.runtime)))
            .chain(self.monsters.iter().filter_map(Monster::hold_target)).collect();
        self.sort_native_targets(&mut targets);
        let targets: Arc<[NativeTarget]> = targets.into();
        let mut inventory = targets.iter().map(|t| t.candidate).collect::<Vec<_>>();
        inventory.extend(
            self.monsters
                .iter()
                .flat_map(|m| m.objects.inactive_candidates(Some(m.identity())).chain(
                    m.objects.instances.iter().filter(|o| !o.dead)
                        .map(move |o| o.candidate_in(m.identity())))),
        );
        for p in std::iter::once(player)
            .chain(others.iter().copied())
            .chain(self.apcs.iter().map(|a| &a.player))
        {
            inventory.extend(p.objects.instances.iter().filter(|o| !o.dead).map(|o| {
                match p.runtime.network_identity {
                    Some(id) => o.candidate_in(id),
                    None => o.candidate(),
                }
            }));
        }
        let mut seen = inventory
            .iter()
            .map(|c| c.key)
            .collect::<std::collections::HashSet<_>>();
        // 房间注销过的身份不能从上帧 ACT 快照补回。同一场景仍可能有外部登记的怪物和无主机关。
        seen.extend(self.monsters.iter().filter(|m| m.acknowledged).map(|m| Key::Monster(m.identity())));
        inventory.extend(
            player
                .objects
                .action_scene()
                .iter()
                .filter(|c| match c.key {
                    Key::Monster(id) => !self.summons.retired.contains(&id) && seen.insert(c.key),
                    Key::Passive(None, _) | Key::Summon(_) => seen.insert(c.key),
                    Key::Passive(Some(_), _) | Key::Character(_) => false,
                })
                .copied(),
        );
        let inventory: Arc<[Candidate]> = inventory.into();
        // 同帧仅筛一次。没有 OBJ 时，活动表直接复用包含所有参与者的库存。
        let actors = if inventory.iter().any(|c| matches!(c.key, Key::Passive(..))) {
            inventory.iter().copied().filter(|c| !matches!(c.key, Key::Passive(..))).collect()
        } else {
            inventory.clone()
        };
        let plants=self.monsters.iter().any(|m|m.objects.instances.iter().any(|o|o.plant_device()))
            .then(||self.plant_targets(std::iter::once(player).chain(others.iter().copied())));
        for m in &mut self.monsters {
            if let Some(targets)=&plants {
                m.objects.plant_targets=targets.clone();
                for o in &mut m.objects.instances {o.set_plant_basis(self.summon_basis);}
            }
            m.objects.hold_targets=holds.clone();
            m.objects.install_native_targets(targets.clone());
            if m.acknowledged {
                m.objects.share_retired_source(m.instance_candidate(), actors.clone());
            } else {
                m.objects.share_monster_source(Key::Monster(m.identity()), actors.clone());
            }
            m.vapor.scene = inventory.clone();
            m.overgrowth.scene = inventory.clone();
            m.vapor.basis = self.summon_basis;
        }
        // 4AAF80 读取所属APC的当前目标，游戏层创建也使用同一完整库存，不依赖客户端装备绘制入口。
        let camouflaged:Option<Arc<[Key]>>=(!camouflaged.is_empty()).then(||camouflaged.into());
        let reference_hp = self.scene_reference_hp(player)?;
        for a in &mut self.apcs {
            a.player.objects.reference_hp = Some(reference_hp);
            a.player.objects.camouflaged_targets=camouflaged.clone();
            a.player.objects.bind_hold_feet(&feet);
            a.player.objects.hold_targets=holds.clone();
            a.player.objects.install_native_targets(targets.clone());
            a.player.check_grab_target(&inventory);
            a.player.objects.install_native_scene(a.identity(),inventory.clone());
        }
        Ok(ActorInventory{feet,reference_hp,targets,holds,scene:inventory,camouflaged})
    }

    /// A4ADD0 地下城与塔共享 DGN 基准等级对应的第零张怪物表 HP，决斗等场景查活动角色 +244。
    pub(crate) fn scene_reference_hp(&self, local: &PlayerCharacter) -> Result<i32> {
        Ok(match local.skill_environment.modifier.mode {
            3 | 10 if self.gauge_reference_hp > 0 => self.gauge_reference_hp,
            4 | 6 | 7 | 9 => local.runtime.attributes.integer("[hp max]")?,
            // A4AFB0 未登记场景或未进入地下城时的原默认值。
            _ => 100,
        })
    }

    /// Game正式更新同样给本机角色安装完整活动库存，不能依赖Client装备前置来完成技能选敌。
    pub(super) fn install_native_targets(&mut self,player:&mut PlayerCharacter,others:&[&PlayerCharacter])->Result<()> {
        for a in &mut self.apcs {player.objects.share_shower_shake(&mut a.player.objects);}
        self.build_native_targets(player,others)?.install(player);Ok(())
    }

    /// 6A89F0 房内每个来源均能发起 +424，只有实际控制该受体的一席抽样和发送 0E。
    pub fn resolve_player_status_attempts(&mut self,players:&mut [&mut PlayerCharacter],
        map:&CNRDMap,now:i32)->Result<()> {
        let requests=players.iter_mut().flat_map(|p|p.objects.take_status_attempts()).collect::<Vec<_>>();
        if !requests.is_empty() && let Some(local)=players.first_mut() {
            self.dispatch_native_commands(requests,local,map,now)?;
        }
        Ok(())
    }

    /// Client输入和远端回放之前一次构建全部成员的库存，沿用世界登记顺序及同一Arc。
    pub fn install_player_native_targets(&mut self,players:&mut [&mut PlayerCharacter])->Result<()> {
        let Some((player,others))=players.split_first_mut() else{return Ok(())};
        for a in &mut self.apcs {player.objects.share_shower_shake(&mut a.player.objects);}
        for other in others.iter_mut() {player.objects.share_shower_shake(&mut other.objects);}
        let refs=others.iter().map(|p|&**p).collect::<Vec<_>>();
        let inventory=self.build_native_targets(player,&refs)?;
        for player in players {inventory.install(player);}
        Ok(())
    }
}
