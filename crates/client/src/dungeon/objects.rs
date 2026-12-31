//! ACT 跨对象行为在房间对象集合完成本次推进后统一递交。HP、MP 和异常只由接收方控制端结算。
use dnf_game::global::motion::IsMovablePosCollisionObject;
use dnf_game::global::object::{GetDirection, GetState, GetYPos, IsMyControlObject};
use dnf_game::global::status::IsSetActiveStatus;
use super::*;
use dnf_game::world::PassiveObjectCollision;
/// 房间成员的动态 OBJ 会随动作更换宽度和通行类型，不能只读 MAP 的静态声明。
pub(super) fn blockers<'a>(
    members: impl Iterator<Item = &'a ActiveCharacter>,
) -> Vec<PassiveObjectCollision> {
    members
        .flat_map(|a| a.player.objects.instances.iter())
        .filter_map(PassiveObjectCollision::from_instance)
        .collect()
}
use dnf_game::{
    action::{Command, Key},
    character::{
        active_status::ActiveStatusSource, equipment_effects::summon::SummonRequest,
        movement::MovementDirection,
    },
};
impl DungeonScene {
    /// 先移出命令，避免按队员遍历顺序重复处理新产生的行为。
    pub(super) fn apply_object_actions(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        now: i32,
    ) -> Result<()> {
        let mut commands = vec![];
        if let Some(traps) = &mut self.world.traps {
            self.combat.battle.resolve_map_last_actions(pvf,&self.world.collision_map,&mut traps.world,&mut local.player,now)?;
            commands.append(&mut traps.world.directed);
        }
        // 被动对象的命中行为由角色本身执行，沿用同一套禁技时钟、音效和动画。
        for m in &mut self.combat.battle.monsters {
            commands.extend(m.objects.directed.extract_if(.., |(source,target,cmd)|
                matches!(source.key, Key::Passive(..)) && matches!(target.key,Key::Character(_))
                    && matches!(cmd,Command::LimitControl(_))));
        }
        let mut vines = vec![];
        for a in std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active)) {
            commands.append(&mut a.player.objects.directed);
            a.player.objects.collect_vine_bindings(&mut vines);
        }
        for binding in vines {
            if let Some(m) = self.combat.battle.monsters.iter_mut().find(|m| m.identity() == binding.target) {
                m.apply_vine(binding, &local.player.runtime.resources.statuses, now)?;
                continue;
            }
            if let Some(a) = self.combat.battle.apcs.iter_mut().find(|a| a.identity() == binding.target) {
                binding.apply(&mut a.player.runtime)?;
                continue;
            }
            for a in
                std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active))
            {
                binding.apply(&mut a.player.runtime)?;
            }
        }
        let control=local.player.runtime.network_identity.map(|id|self.combat.battle.monster_control(id)).unwrap_or_default();
        let mut control = control;
        if let Some((x, right)) = control.ground_x {
            let r = &mut local.player.runtime;
            r.resources.facing = if right { MovementDirection::Right } else { MovementDirection::Left };
            control.position = Some([x, GetYPos(r), 0]);
        }
        let objects = if control.position.is_some() || commands
            .iter()
            .any(|(_, _, c)| matches!(c, Command::ForcedPosition(_)))
        {
            blockers(std::iter::once(&*local).chain(self.others.iter().map(|m| &m.active)))
        } else {
            vec![]
        };
        let mut stand = false;
        let mut down = control.down;
        let mut forced = control.position;
        for (origin, target, cmd) in commands {
            let Key::Passive(source, _) = origin.key else {
                continue;
            };
            // 4A9980 取房主管理无父对象的召唤，不把房主当作属性来源。
            let (owner, map_network) = if let Some(id) = source {
                (id,None)
            } else {
                let host=self.combat.battle.host_actor();
                let (actor,seat)=if host==local.actor_id {
                    (&*local,self.local_seat.unwrap_or_default())
                } else if let Some(m)=self.others.iter().find(|m|m.active.actor_id==host) {
                    (&m.active,m.seat)
                } else {
                    continue;
                };
                (actor.player.runtime.network_identity.context("missing MAP controller")?,
                    Some(dnf_protocol::peer::passive_network(seat)))
            };
            if let Command::SpawnSummon(s) = cmd {
                // 33 和 2E 不保证同批送达。固定 MAP 来源由房主抽取 APC，接收端仅按 2E 登记一次。
                if source.is_none() && s.kind == dnf_pvf::summon::Kind::Apc
                    && target.network == origin.network && local.player.runtime.network_identity != Some(owner)
                {
                    continue;
                }
                let request = SummonRequest {
                    owner,
                    target: s.position,
                    right: s.right,
                    kind: s.kind,
                    index: s.index,
                    level: s.level,
                    limit: 0,
                    duration: s.duration,
                };
                let created = self.summons.create_at(pvf, request, now, s.team, s.circle);
                match created {
                    Err(e) => eprintln!("ACT {:?} {}: {e:#}", s.kind, s.index),
                    Ok(true) => {
                        let remote = local.player.runtime.network_identity != Some(owner);
                        let binding = if let (Some(source), Some(controller)) =
                            (target.network, origin.network)
                        {
                            let stats = std::iter::once(&*local)
                                .chain(self.others.iter().map(|m| &m.active))
                                .find(|a| a.player.runtime.network_identity == Some(source))
                                .map(|a| a.player.runtime.attributes.primary_stats())
                                .transpose()?
                                .unwrap_or_default();
                            let apc_on_active = s.kind == dnf_pvf::summon::Kind::Apc
                                && !matches!(target.key, Key::Passive(..));
                            Some((
                                source,
                                map_network.unwrap_or(controller[0]),
                                dnf_protocol::peer::SummonOptions::action(
                                    s.duration,
                                    apc_on_active,
                                ),
                                stats,
                            ))
                        } else {
                            None
                        };
                        let summon = self
                            .summons
                            .0
                            .last_mut()
                            .context("missing created summon")?;
                        // 4AA360 的直接父对象仍是 MAP 行。子 OBJ 只借控制席的网络域，
                        // 同一子 OBJ 可以在多个动画帧各自执行一次召唤。
                        summon.map_source = source.is_none()
                            || (origin.key == target.key
                                && matches!(origin.master, Some(Key::Passive(None, _))));
                        if let Some((source, net, options, stats)) = binding {
                            summon.bind_summon(
                                net,
                                remote,
                                source,
                                options,
                                [stats[0], stats[1]],
                                s.jump,
                            )?;
                            if remote {
                                continue;
                            }
                        }
                        if let Some(jump) = s.jump
                            && let Err(e) = summon.jump_out(pvf, jump, now)
                        {
                            self.summons.0.pop();
                            eprintln!("ACT JUMP OUT {}: {e:#}", s.index);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if matches!(target.key, Key::Passive(None, _)) {
                if let Some(traps) = &mut self.world.traps {
                    traps.world.apply_to_object(target.key, cmd, now)?;
                }
                continue;
            }
            let map = self.world.collision_map();
            match target.key {
                Key::Passive(Some(id), _) => {
                    if let Some(a) = std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                        .find(|a| a.player.runtime.network_identity == Some(id))
                    {
                        a.player.objects.apply_to_object(target.key, cmd, now)?;
                    }
                }
                Key::Monster(id) => self.combat.battle.passive_monster_action(origin, id, cmd, map, now)?,
                Key::Summon(id) => {
                    let Some(i) = self.summons.0.iter().position(|s| s.id == id) else {
                        continue;
                    };
                    let s = &mut self.summons.0[i];
                    match cmd {
                        Command::Destroy => {
                            self.summons.0.remove(i);
                        }
                        Command::Appendage(effect) => {
                            s.appendages.Append(origin, effect, now);
                            s.appendages.advance_visuals(pvf, now)?;
                        }
                        Command::DamageBox(Some(on)) => s.damage_box_enabled = on,
                        Command::ZAcceleration(dnf_game::action::Number::Fixed(value)) => {
                            s.set_z_acceleration(value)
                        }
                        Command::AttackAction(number, end) => {
                            if let Err(e) = s.request_attack(pvf, number, end, now) {
                                eprintln!("ACT ATTACK {}: {e:#}", s.index);
                            }
                        }
                        Command::Message(msg) => {
                            if let Some(command) = msg.from_passive()
                                && let Some(id) = s.network
                                && s.kind == dnf_pvf::summon::Kind::Monster
                            {
                                if local.player.runtime.network_identity != Some(owner) {
                                    s.expect_command(owner, command);
                                    continue;
                                }
                                self.outgoing.push(
                                    dnf_protocol::peer::SummonCommandPacket {
                                        target: id,
                                        controller: s.owner[1],
                                        command,
                                    }
                                    .message(),
                                );
                            }
                            if let Err(e) = s.receive_message(pvf, msg, now) {
                                eprintln!("ACT SEND MESSAGE {}: {e:#}", s.index);
                            }
                        }
                        Command::Camouflage(on, duration) => {
                            s.buffs.set_camouflage(on, duration, now)
                        }
                        Command::ColorChange(change) => {
                            dnf_game::action::ColorEffect::apply(&mut s.color, change, now)
                        }
                        Command::ForcedPosition(pos) => {
                            let foot = dnf_game::world::CollisionFootprint {
                                position: pos,
                                ..s.footprint()
                            };
                            if IsMovablePosCollisionObject(
                                map,
                                &foot,
                                s.document.floating_height.unwrap_or_default(),
                                &objects,
                            ) {
                                s.position = pos;
                            } else {
                                s.position[2] = pos[2];
                            }
                        }
                        Command::Direction(d) => s.right = d.unwrap_or(!s.right),
                        Command::MoveTo(pos)
                            if pos[2] >= 0 && map.in_virtual_movable_area(pos[0], pos[1]) =>
                        {
                            s.position = pos
                        }
                        _ => {}
                    }
                }
                // APC 以角色双标识进入 WHICH，但不在队员表中。属性附加记录与普通角色共用。
                Key::Character(id) if target.kind == dnf_game::action::Kind::Apc => {
                    if let Some(a) = self.combat.battle.apcs.iter_mut().find(|a|
                        a.identity() == id && !a.acknowledged && !a.player.runtime.hp.dead)
                    {
                        let r = &mut a.player.runtime;
                        match cmd {
                            Command::Appendage(effect @ (dnf_game::action::Appendage::Change { .. }
                                | dnf_game::action::Appendage::Delete { .. })) => {
                                r.appendages.Append(origin, effect, now);
                            }
                            Command::ActiveStatus(slot)
                                if source.is_none() && IsMyControlObject(r) =>
                            {
                                IsSetActiveStatus(
                                    r,
                                    &slot,
                                    ActiveStatusSource {
                                        identity: origin.network,
                                        level: origin.level,
                                        ..Default::default()
                                    },
                                )?;
                            }
                            _ => {}
                        }
                    }
                }
                // AED173 与 943C57 都调用 +410(value, 0, 1)。两端直接赋值，不能再回发 0C。
                Key::Character(id) if matches!(cmd, Command::SetHp(_)) => {
                    if let Command::SetHp(dnf_game::action::Number::Fixed(value)) = cmd
                        && let Some(a) = std::iter::once(&mut *local)
                            .chain(self.others.iter_mut().map(|m| &mut m.active))
                            .find(|a| a.player.runtime.network_identity == Some(id))
                    {
                        a.player.runtime.assign_hp(value, true);
                    }
                }
                Key::Character(id)
                    if matches!(
                        cmd,
                        Command::Appendage(_)
                            | Command::DamageBox(_)
                            | Command::Camouflage(..)
                            | Command::ColorChange(_)
                            | Command::LimitControl(_)
                            | Command::ZAcceleration(_)
                            | Command::HoldDownAnimation
                    ) =>
                {
                    if let Some(a) = std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                        .find(|a| {
                            a.player.runtime.network_identity == Some(id)
                                && !a.player.runtime.hp.dead
                        })
                    {
                        let r = &mut a.player.runtime;
                        match cmd {
                            Command::Appendage(effect) => {
                                if r.attach_object_appendage(pvf, origin, effect, now)? {
                                    stand = true;
                                    down = None;
                                }
                            }
                            Command::DamageBox(Some(on)) => r.damage_box_enabled = on,
                            Command::Camouflage(on, duration) => {
                                a.effects.buffs.set_camouflage(on, duration, now)
                            }
                            Command::ColorChange(change) => dnf_game::action::ColorEffect::apply(
                                &mut a.player.effects.action_color,
                                change,
                                now,
                            ),
                            Command::LimitControl(ms) => a.player.limit_control(pvf, ms, now)?,
                            Command::ZAcceleration(dnf_game::action::Number::Fixed(value)) => {
                                r.physics.axes[2].acceleration = value
                            }
                            Command::HoldDownAnimation
                                if GetState(&r.action)
                                    == dnf_game::character::state::CharacterState::Down =>
                            {
                                if let Some(source) = std::iter::once(&mut *local)
                                    .chain(self.others.iter_mut().map(|m| &mut m.active))
                                    .flat_map(|a| &mut a.player.objects.instances)
                                    .find(|o| o.candidate().key == origin.key)
                                {
                                    source.hold_down_animation(target.key);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Key::Character(id) if local.player.runtime.network_identity == Some(id) => {
                    if matches!(
                        cmd,
                        Command::SetAction(dnf_game::action::ActionTarget::Stand)
                    ) {
                        stand = true;
                        down = None;
                        continue;
                    }
                    if let Command::DamageState(args) = cmd {
                        stand = false;
                        down = Some(args);
                        continue;
                    }
                    if let Command::ForcedPosition(pos) = cmd {
                        forced = Some(pos);
                        continue;
                    }
                    let Some(parent) = std::iter::once(&*local)
                        .chain(self.others.iter().map(|m| &m.active))
                        .find(|a| a.player.runtime.network_identity == Some(owner))
                    else {
                        continue;
                    };
                    // 创造者与控制角色可以不同。地图子对象按出生时保存的来源处理异常状态。
                    let map_level = if source.is_none() {
                        Some(origin.level)
                    } else if matches!(cmd, Command::ActiveStatus(_)) {
                        parent.player.objects.instances.iter()
                            .find(|o| o.candidate().key == origin.key)
                            .and_then(|o| o.map_source_level)
                    } else {
                        None
                    };
                    let source = if let Some(level) = map_level {
                        ActiveStatusSource { identity: origin.network, level, ..Default::default() }
                    } else {
                        let mut status = ActiveStatusSource::character(&parent.player.runtime)?;
                        status.parent = Some(owner);
                        status.identity = origin.network;
                        status
                    };
                    let player = &mut local.player;
                    let r = &mut player.runtime;
                    match cmd {
                        Command::Restore(n, pct) => {
                            let max = r.attributes.integer("[hp max]")?;
                            r.request_hp(restored(r.hp.value, max, n, pct), false)?;
                        }
                        Command::RestoreMp(n, pct) => {
                            let env = &mut player.skill_environment;
                            env.dead = r.hp.dead;
                            player.usage.mp.sendSetMpPacket(
                                restored(player.usage.mp.value, env.maximum_mp, n, pct),
                                false,
                                env,
                            )?;
                        }
                        Command::ActiveStatus(slot) => {
                            IsSetActiveStatus(r, &slot, source)?;
                        }
                        Command::Direction(d) => {
                            r.resources.facing = if d
                                .unwrap_or(GetDirection(&r.resources) != MovementDirection::Right)
                            {
                                MovementDirection::Right
                            } else {
                                MovementDirection::Left
                            };
                        }
                        Command::MoveTo(pos) => {
                            r.teleport(map, pos);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        // 5C5650 在两端推进附加对象。远端只跟随状态九的位置，收到状态四即交还 04 的实际受击速度。
        for i in 0..self.others.len() {
            let (before, rest) = self.others.split_at_mut(i);
            let (target, after) = rest.split_first_mut().unwrap();
            let actor = &mut target.active.player.runtime;
            if GetState(&actor.action) == dnf_game::character::state::CharacterState::Down {
                let position = actor.network_identity.and_then(|id| std::iter::once(&local.player)
                    .chain(before.iter().chain(after.iter()).map(|m| &m.active.player))
                    .chain(self.combat.battle.apcs.iter().map(|a| &a.player))
                    .find_map(|a| a.body_hold(id).flatten()).or_else(||self.combat.battle.monster_hold(id)));
                actor.follow_suspension(position);
            } else {
                actor.follow_suspension(None);
            }
        }
        let wave=local.player.runtime.network_identity.and_then(|id|self.others.iter()
            .map(|m|&m.active.player).chain(self.combat.battle.apcs.iter().map(|a|&a.player))
            .find_map(|a|a.body_hold(id))
            .or_else(||self.combat.battle.monster_hold(id).map(Some)));
        if wave.flatten().is_some() {
            forced = None;
        }
        let held = control.held || wave.is_some() || local.player.runtime.network_identity.is_some_and(|id| {
            std::iter::once(&*local)
                .chain(self.others.iter().map(|m| &m.active))
                .flat_map(|a| a.player.objects.instances.iter())
                .any(|o| o.holds(Key::Character(id)))
                || self.combat.battle.monsters.iter().any(|m| m.biting(id))
        });
        if local.player.runtime.update_body_hold(
            wave.flatten(), self.world.collision_map(), held, stand, down,
        ) {
            let remote = !self.others.is_empty();
            if let Some(value) = local
                .player
                .apply_notifications(remote.then_some(&mut self.outgoing))?
            {
                self.skill_mp = Some(value);
            }
        }
        if control.overturn && control.held {
            dnf_game::character::grab::Grab::overturn(&mut local.player.runtime)?;
        }
        local
            .player
            .runtime
            .apply_forced_position(forced, self.world.collision_map(), &objects)
    }
}
/// AECD85 先做带符号整数乘法，百分比向零截断，最后交给原 HP/MP 请求限幅。
fn restored(current: i32, max: i32, n: i32, pct: bool) -> i32 {
    current.wrapping_add(if pct { max.wrapping_mul(n) / 100 } else { n })
}
