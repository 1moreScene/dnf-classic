//! 组队、决斗共用角色命中回调。决斗普通碰撞由受击端发出，指定直击由各自的动作入口发出。
use dnf_game::global::object::{GetDirection, IsMyControlObject, getJob};
use super::*;
use crate::actor_hit::{attempt_player_hit, checked_object_hit};
use dnf_game::{
    character::active_status::ActiveStatusSource,
    combat::character_hit::{CharacterHitResult, HitCharacter, receive_attack_hit, receive_party_hit, receive_status_hit},
    passive_object::PassiveObject,
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{ActiveStatusPacket, HIT, HitPacket},
};

/// 69B030 只处理已接受的角色命中。贯穿判定可能已将父弹标为死亡，仍按原实例号登记交集。
pub(super) fn projectile_contacts(
    source: &mut dnf_game::jobs::player::PlayerCharacter,
    hits: &[HitPacket],
    controller: Option<u16>,
    local: bool,
    now: i32,
) -> Result<()> {
    for hit in hits {
        if hit.stuck || source.runtime.network_identity == Some(hit.attacker) {
            continue;
        }
        let Some(projectile) = source.objects.instances.iter()
            .find(|o| o.definition.index == 23008 && o.local_identity() == hit.attacker)
            .map(|o| o.id)
        else { continue };
        // 离线 APC 不需要分派控制端，联机镜像只登记由已知控制者创建的子物件。
        if let Some(actor) = controller.or_else(|| local.then_some(hit.target[1])) {
            source.objects.mage_projectile_contact(
                projectile, dnf_game::combat::hit_receive::hit_contact(hit), actor, local, now,
            )?;
        }
    }
    Ok(())
}

/// 目标席分配的爆炸身份和自伤物件处于同一网络域，必须核对另一角色实际持有的实例和归属。
fn contact_explosion(player: &dnf_game::jobs::player::PlayerCharacter, packet: &HitPacket) -> bool {
    player.runtime.network_identity.is_some_and(|owner| {
        owner != packet.target && player.objects.instances.iter().any(|o| {
            !o.dead && o.network_identity() == Some(packet.attacker) && o.created_on_target_of(owner)
        })
    })
}

impl crate::actor_hit::Impacts {
    /// 6BE9D0 的即时攻击已经发送 14，只消费这一次命中产生的数字，避免下一帧再次发送。
    fn apc_status_hit(
        &mut self,
        pvf: &dnf_pvf::Archive,
        rules: &dnf_game::combat::damage::DamageRules,
        origin: Option<&mut dnf_game::jobs::player::PlayerCharacter>,
        target: &mut dnf_game::dungeon::battle::Apc,
        event: crate::actor_hit::StatusHit,
        outgoing: &mut Vec<PeerMessage>,
        world: &MapScene,
        viewer: u16,
        score: &mut dnf_game::dungeon::score::Score,
    ) -> Result<()> {
        let before = target.player.runtime.damage.reports.len();
        let own = origin.as_ref().is_some_and(|p| p.runtime.network_identity == Some([0x111, viewer]));
        if let Some((hit, stuck)) = self.status_hit(pvf, rules, origin, &mut target.player, event, outgoing)?
            && own
        {
            score.attack(viewer, target.player.runtime.resources.now_ms, hit, stuck);
        }
        let r = &mut target.player.runtime;
        let position = r.position();
        while r.damage.reports.len() > before {
            let report = r.damage.reports.pop().context("missing immediate report")?;
            self.numbers.hit(
                report,
                position,
                false,
                Some([0x111, viewer]),
                &mut r.damage,
                world,
                r.resources.now_ms,
            );
        }
        Ok(())
    }
}

impl DungeonScene {
    /// 骑士的指定命中由原控制席创建，所有角色共用即时攻击与 13/14 消费者。
    pub(super) fn native_contacts(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        let pending = local
            .player
            .runtime
            .appendages
            .take_revenge()
            .into_iter()
            .chain(
                self.combat
                    .battle
                    .apcs
                    .iter_mut()
                    .filter(|a| IsMyControlObject(&a.player.runtime))
                    .filter_map(|a| a.player.runtime.appendages.take_revenge()),
            )
            .collect::<Vec<_>>();
        for p in pending {
            self.immediate_attack(local, pvf, p)?;
        }
        let net = dnf_protocol::peer::passive_network(self.local_seat.unwrap_or_default());
        for (mut p, stats) in self.combat.battle.take_native_contacts() {
            p.identity = [net, local.player.objects.allocate_id()?];
            let directed = self.combat.battle.timed_fire_contact(&p);
            if let Some(target) = self
                .combat
                .battle
                .monsters
                .iter()
                .find(|m| m.identity() == p.target)
            {
                let right = !directed || target.right;
                if let Some(hit) = self.combat.battle.native_immediate_monster(
                    pvf,
                    &mut local.player,
                    local.actor_id,
                    p.clone(),
                    None,
                    right,
                )? {
                    self.outgoing.push(p.directed_message(right.into()));
                    self.outgoing
                        .push(dnf_protocol::peer::ObjectMessage::Hit(hit).message()?);
                }
                continue;
            }
            let target = std::iter::once(&mut local.player)
                .chain(self.others.iter_mut().map(|m| &mut m.active.player))
                .chain(self.combat.battle.apcs.iter_mut().map(|a| &mut a.player))
                .find(|t| t.runtime.network_identity == Some(p.target));
            if let Some(target) = target {
                let right = !directed
                    || GetDirection(&target.runtime.resources)
                        == dnf_game::character::movement::MovementDirection::Right;
                self.impacts.status_hit(
                    pvf,
                    &local.rules,
                    None,
                    target,
                    crate::actor_hit::StatusHit::Native(p, stats, None, right),
                    &mut self.outgoing,
                )?;
            }
        }
        Ok(())
    }
    /// 0x15 与 0x13 保留各自身份，目标由本机控制时在同一帧推送 0x14。
    pub(super) fn immediate_attack(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        p: dnf_protocol::peer::StatusObjectPacket,
    ) -> Result<()> {
        let training = self.training();
        let battle = &mut self.combat.battle;
        let Some((object, hit)) = battle.immediate_hit(pvf, &mut local.player, p, None, None)? else {
            return Ok(());
        };
        let remote = !self.others.is_empty();
        if remote && !hit.stuck {
            self.impacts.numbers.remember(&object);
        }
        if remote {
            self.outgoing.push(object.message());
            self.outgoing.push(PeerMessage {
                kind: 2,
                opcode: HIT,
                body: hit.encode_body(),
            });
        }
        let r = &mut local.player.runtime;
        if let Some(m) = battle
            .monsters
            .iter_mut()
            .find(|m| m.identity() == object.target)
        {
            for report in m.take_damage_reports() {
                if training && m.hostile {
                    self.analysis.record(report);
                }
                self.impacts.numbers.hit(
                    report,
                    m.position(),
                    crate::damage_number::Numbers::immediate_source(&object)
                        .is_some_and(|id| Some(id) == r.network_identity),
                    r.network_identity,
                    &mut r.damage,
                    &self.world,
                    r.resources.now_ms,
                );
                if remote {
                    m.publish_damage_report(report, &mut self.outgoing);
                }
            }
        }
        Ok(())
    }

    /// 526D10 和 527C00 从异常槽取即时伤害；灼伤另选周围目标。
    pub(super) fn monster_status_hits(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        use dnf_game::character::active_status::StatusAttack;
        let mut pending = vec![];
        let mut burns = vec![];
        for m in &mut self.combat.battle.monsters {
            if let Some(states) = &mut m.statuses {
                let list = std::mem::take(&mut states.attacks);
                for attack in list {
                    match attack {
                        StatusAttack::Lightning { .. } | StatusAttack::Stone { .. } => {
                            pending.push(attack.packet_for(m.identity(), m.position(), m.hit_height()));
                        }
                        StatusAttack::Burn {
                            damage,
                            filter_team,
                        } => {
                            burns.push((m.identity(), m.position(), m.team(), damage, filter_team))
                        }
                    }
                }
            }
        }
        let network = dnf_protocol::peer::passive_network(self.local_seat.unwrap_or_default());
        let mut notifications = Vec::new();
        // 527C00、526D10 的即时对象由目标控制端创建。灼伤复用怪物和角色的范围筛选。
        for a in &mut self.combat.battle.apcs {
            for attack in std::mem::take(&mut a.player.runtime.resources.statuses.attacks) {
                if !IsMyControlObject(&a.player.runtime) || a.acknowledged {
                    continue;
                }
                if let StatusAttack::Burn {
                    damage,
                    filter_team,
                } = attack
                {
                    burns.push((
                        a.identity(),
                        a.player.runtime.position(),
                        a.team,
                        damage,
                        filter_team,
                    ));
                    continue;
                }
                let packet = attack.packet(&a.player.runtime)?;
                let origin = std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m| &mut m.active.player))
                    .find(|s| s.runtime.network_identity == packet.owner);
                self.impacts.apc_status_hit(
                    pvf,
                    &local.rules,
                    origin,
                    a,
                    crate::actor_hit::StatusHit::Local(packet, network),
                    &mut notifications,
                    &self.world,
                    local.actor_id,
                    &mut self.combat.battle.score,
                )?;
            }
        }
        for (id, pos, team, damage, filter) in burns {
            let attack = StatusAttack::Burn {
                damage,
                filter_team: filter,
            };
            pending.extend(
                self.combat
                    .battle
                    .monsters
                    .iter()
                    .filter(|m| m.burn_target(id, pos, team, filter))
                    .map(|m| attack.packet_for(m.identity(), m.position(), m.hit_height())),
            );
            for target in &mut self.combat.battle.apcs {
                let r = &target.player.runtime;
                if !target.acknowledged
                    && target.identity() != id
                    && (!filter || target.team != team)
                    && r.hit_enabled
                    && !r.hp.dead
                    && r.attributes.integer("[burn resistance]")? < 100
                    && StatusAttack::in_burn_range(pos, r.position())
                {
                    let p = attack.packet(r)?;
                    self.impacts.apc_status_hit(
                        pvf,
                        &local.rules,
                        None,
                        target,
                        crate::actor_hit::StatusHit::Local(p, network),
                        &mut notifications,
                        &self.world,
                        local.actor_id,
                        &mut self.combat.battle.score,
                    )?;
                }
            }
            if filter && team == 0 {
                continue;
            }
            for target in std::iter::once(&mut local.player)
                .chain(self.others.iter_mut().map(|m| &mut m.active.player))
            {
                let r = &target.runtime;
                if !r.hp.dead
                    && r.hit_enabled
                    && r.attributes.integer("[burn resistance]")? < 100
                    && StatusAttack::in_burn_range(pos, r.position())
                {
                    let p = attack.packet(r)?;
                    self.impacts.status_hit(
                        pvf,
                        &local.rules,
                        None,
                        target,
                        crate::actor_hit::StatusHit::Local(p, network),
                        &mut notifications,
                    )?;
                }
            }
        }
        if !self.others.is_empty() {
            self.outgoing.extend(notifications);
        }
        for p in pending {
            self.immediate_attack(local, pvf, p)?;
        }
        Ok(())
    }

    /// 单元测试以显式接触框模拟允许命中友方的攻击。收发双方使用相同输入，不能由网络提供伤害或 ATK。
    #[cfg(test)]
    pub(crate) fn fixture_hit(&mut self, local: &mut ActiveCharacter, send: bool) -> Result<()> {
        use dnf_game::{
            attack::AttackInfo, character::active_status::ActiveStatus, collision::CollisionBox,
        };
        let member = self.others.first_mut().context("missing fixture target")?;
        let (source, target) = if send {
            (local, &mut member.active)
        } else {
            (&mut member.active, local)
        };
        let r = &mut source.player.runtime;
        let mut info = AttackInfo {
            attack_friend: true,
            absolute_damage: 9,
            damage_reaction: 0,
            ..Default::default()
        };
        let slot = ActiveStatus::Slow.parameters(
            &r.resources.statuses.table,
            5,
            target.player.runtime.queue.object_flags,
        );
        info.active_status[0] = slot;
        info.active_status[0].probability = 100.;
        r.resources.motions.attack = info;
        if send {
            let contact = CollisionBox {
                origin: target.player.runtime.position().map(|v| v as f32),
                size: [1.; 3],
            };
            let mut clock = r.damage.clock;
            let p = attempt_player_hit(
                &mut source.player,
                &mut target.player,
                None,
                Some(contact),
                [0, 0],
                crate::actor_hit::HitTiming {
                    last_hit: None,
                    last_stuck: &mut member.last_stuck,
                    clock: &mut clock,
                },
            )?
            .context("test dispatch failed")?;
            let result = receive_party_hit(
                &p,
                &mut source.player,
                &mut target.player,
                &source.rules,
                None,
            )?;
            ensure!(
                result.received && result.report.is_none(),
                "remote calculated HP"
            );
            self.impacts.pending.extend(result.effect);
            self.outgoing.push(PeerMessage {
                kind: 2,
                opcode: HIT,
                body: p.encode_body(),
            });
        }
        Ok(())
    }
    /// 来源和伤害归属分别解析，允许已经回收的投射物保留合法的发射者。
    pub(super) fn status_source(
        &self,
        local: &ActiveCharacter,
        p: &ActiveStatusPacket,
    ) -> Result<ActiveStatusSource> {
        let Some(owner) = p.parent.or(p.source) else {
            return Ok(Default::default());
        };
        if self.pvp.is_some() && p.parent.is_none() {
            let swamp = self.world.traps.as_ref().is_some_and(|t| t.world.instances.iter().any(|o|
                !o.dead && o.local_identity() == owner && matches!(o.definition.index, 1008..=1013)
                    && o.definition.document.int_data[7] == i32::from(p.status)));
            let snow = std::iter::once(local).chain(self.others.iter().map(|m| &m.active))
                .find(|a| a.actor_id == self.combat.battle.host_actor())
                .is_some_and(|a| a.player.objects.instances.iter().any(|o|
                    o.local_identity() == owner && o.definition.index == 48045));
            if swamp || snow {
                return Ok(ActiveStatusSource { identity: Some(owner), ..Default::default() });
            }
        }
        if p.source == Some(owner)
            && p.parent.is_none()
            && let Some(m) = self
                .combat
                .battle
                .monsters
                .iter()
                .find(|m| m.identity() == owner)
        {
            return Ok(m.status_source());
        }
        if let Some(a) = self
            .combat
            .battle
            .apcs
            .iter()
            .find(|a| a.identity() == owner)
        {
            if let Some(source) = p.source
                && source != owner
            {
                let seat = if a.master == Some(local.actor_id) {
                    self.local_seat
                } else {
                    self.others
                        .iter()
                        .find(|m| Some(m.active.actor_id) == a.master)
                        .map(|m| m.seat)
                }
                .context("unknown APC status seat")?;
                ensure!(
                    source[0] == dnf_protocol::peer::passive_network(seat),
                    "APC status source ownership mismatch"
                );
            }
            return Ok(ActiveStatusSource {
                identity: p.source,
                parent: p.parent,
                ..ActiveStatusSource::character(&a.player.runtime)?
            });
        }
        let find = |a: &ActiveCharacter| a.player.runtime.network_identity == Some(owner);
        let active = std::iter::once(local)
            .chain(self.others.iter().map(|m| &m.active))
            .find(|a| find(a))
            .context("unknown status owner")?;
        if let Some(source) = p.source
            && source != owner
        {
            let seat = if local.actor_id == active.actor_id {
                self.local_seat
            } else {
                self.others
                    .iter()
                    .find(|m| m.active.actor_id == active.actor_id)
                    .map(|m| m.seat)
            }
            .context("unknown status seat")?;
            ensure!(
                source[0] == dnf_protocol::peer::passive_network(seat),
                "status source ownership mismatch"
            );
        }
        Ok(ActiveStatusSource {
            identity: p.source,
            parent: p.parent,
            ..ActiveStatusSource::character(&active.player.runtime)?
        })
    }

    /// 目标控制端创建即时物件，其他队员只处理创建及随后的一次命中。
    pub(super) fn status_attacks(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        let network = dnf_protocol::peer::passive_network(self.local_seat.unwrap_or_default());
        let mut events = vec![];
        for attack in std::mem::take(&mut local.player.runtime.resources.statuses.attacks) {
            if let dnf_game::character::active_status::StatusAttack::Burn {
                filter_team, ..
            } = attack
            {
                let r = &local.player.runtime;
                let owner = r.network_identity.context("missing burn source")?;
                let pending = self
                    .combat
                    .battle
                    .monsters
                    .iter()
                    .filter(|m| m.burn_target(owner, r.position(), 0, filter_team))
                    .map(|m| attack.packet_for(m.identity(), m.position(), m.hit_height()))
                    .collect::<Vec<_>>();
                for p in pending {
                    self.immediate_attack(local, pvf, p)?;
                }
                for a in &mut self.combat.battle.apcs {
                    if !a.acknowledged
                        && attack.affects(&local.player.runtime, &a.player.runtime, a.team == 0)?
                    {
                        let packet = attack.packet(&a.player.runtime)?;
                        self.impacts.apc_status_hit(
                            pvf,
                            &local.rules,
                            Some(&mut local.player),
                            a,
                            crate::actor_hit::StatusHit::Local(packet, network),
                            &mut events,
                            &self.world,
                            local.actor_id,
                            &mut self.combat.battle.score,
                        )?;
                    }
                }
            }
            if attack.affects(&local.player.runtime, &local.player.runtime, true)? {
                let packet = attack.packet(&local.player.runtime)?;
                let source = self
                    .others
                    .iter_mut()
                    .find(|m| m.active.player.runtime.network_identity == packet.owner)
                    .map(|m| &mut m.active.player);
                self.impacts.status_hit(
                    pvf,
                    &local.rules,
                    source,
                    &mut local.player,
                    crate::actor_hit::StatusHit::Local(packet, network),
                    &mut events,
                )?;
            } else {
                for m in &mut self.others {
                    if attack.affects(&local.player.runtime, &m.active.player.runtime, true)? {
                        let packet = attack.packet(&m.active.player.runtime)?;
                        self.impacts.status_hit(
                            pvf,
                            &local.rules,
                            Some(&mut local.player),
                            &mut m.active.player,
                            crate::actor_hit::StatusHit::Local(packet, network),
                            &mut events,
                        )?;
                    }
                }
            }
        }
        if !self.others.is_empty() {
            self.outgoing.extend(events);
        }
        Ok(())
    }
    /// 先处理 ACT 明确指定的角色，再对允许攻击队友的 ATK 做普通碰撞。
    pub(super) fn attack_members(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        if self.pvp.is_some() {
            self.attack_field(local, pvf)?;
        } else {
            self.attack_fairies(local, pvf)?;
            self.attack_dungeon_fields(local)?;
            self.finish_device_contacts(local, pvf)?;
        }
        let player = &mut local.player;
        let mut equipment_hits = Vec::new();
        let mut objects = std::mem::take(&mut player.objects.instances);
        let result = (|| -> Result<()> {
            if self.pvp.is_none(){
                self.attack_devices_objects(player,&mut objects,&local.rules)?;
            }
            // 4FAF50 不重做动画框或敌我筛选。仅 ACT 实际选中的角色有这一条指令。
            for object in &mut objects {
                for (id, contact) in object.take_append_hits() {
                    if object.dead || !object.attack_enabled {
                        break;
                    }
                    let Some(_) = object.attack.as_ref() else {
                        break;
                    };
                    let now = player.runtime.resources.now_ms;
                    let (owner, target, last_hit, last_stuck) =
                        if player.runtime.network_identity == Some(id) {
                            (
                                None,
                                &mut *player,
                                &mut self.last_object_hit,
                                &mut self.last_object_stuck,
                            )
                        } else if let Some(m) = self
                            .others
                            .iter_mut()
                            .find(|m| m.active.player.runtime.network_identity == Some(id))
                        {
                            (
                                Some(&mut *player),
                                &mut m.active.player,
                                &mut m.last_hit,
                                &mut m.last_stuck,
                            )
                        } else {
                            continue;
                        };
                    let Some(p) = checked_object_hit(
                        owner.as_deref(),
                        target,
                        object,
                        contact,
                        *last_hit,
                        last_stuck,
                    )?
                    else {
                        continue;
                    };
                    let hit = if let Some(owner) = owner {
                        receive_party_hit(&p, owner, target, &local.rules, Some(object))?
                    } else {
                        receive_status_hit(&p, None, target, &local.rules, object)?
                    };
                    if hit.received {
                        *last_hit = Some(now);
                        self.impacts.pending.extend(hit.effect);
                        if !self.others.is_empty() {
                            self.outgoing.push(PeerMessage {
                                kind: 2,
                                opcode: HIT,
                                body: p.encode_body(),
                            });
                            if let Some(report) = hit.report {
                                self.outgoing.push(report.message());
                            }
                        }
                        // 独立 ACT 物件的命中保留碰撞和报告，不派发角色本体事件 4、0。
                    }
                }
                object.finish_move_collision()?;
            }
            if self.pvp.is_some() {
                return Ok(());
            }
            let mut clock = player.runtime.damage.clock;
            for member in &mut self.others {
                let target = &mut member.active.player;
                // 876C10 分组只改变角色敌我关系，继续走地下城席位及 13h 交付。
                let teams=[i32::from(player.runtime.combat_team()),i32::from(target.runtime.combat_team())];
                let enemy=teams[0]!=teams[1];
                for mut object in std::iter::once(None).chain(objects.iter_mut().map(Some)) {
                    if let Some(o) = object.as_deref() {
                        if o.dead
                            || !o.attack_enabled
                            || !o.can_attack_team(teams[0],teams[1])
                        {
                            continue;
                        }
                    } else if if enemy {
                        !player.runtime.resources.motions.attack.attack_enemy
                    } else {
                        !player.runtime.resources.motions.attack.attack_friend
                    } {
                        continue;
                    }
                    let Some(p) = attempt_player_hit(
                        player,
                        target,
                        object.as_deref_mut(),
                        None,
                        teams,
                        crate::actor_hit::HitTiming {
                            last_hit: member.last_hit,
                            last_stuck: &mut member.last_stuck,
                            clock: &mut clock,
                        },
                    )?
                    else {
                        continue;
                    };
                    let attack = object
                        .as_deref()
                        .and_then(|o| o.attack.as_ref())
                        .or_else(||if enemy {None} else {player.friendly_attack()})
                        .unwrap_or(&player.runtime.resources.motions.attack)
                        .clone();
                    let receive=if enemy {receive_attack_hit} else {receive_party_hit};
                    let hit = receive(&p, player, target, &local.rules, object)?;
                    if hit.received {
                        self.outgoing.push(PeerMessage {
                            kind: 2,
                            opcode: HIT,
                            body: p.encode_body(),
                        });
                        self.impacts.pending.extend(hit.effect);
                        member.last_hit = Some(player.runtime.resources.now_ms);
                        if !p.stuck && player.runtime.network_identity == Some(p.attacker) {
                            equipment_hits.push((
                                p.target,
                                attack,
                                hit.counter_attack,
                                hit.back_attack,
                            ));
                        }
                    }
                }
            }
            Ok(())
        })();
        player.objects.instances = objects;
        result?;
        if self.pvp.is_some() {
            return self.pvp_collisions(local, pvf);
        }
        for (id, attack, counter, back) in equipment_hits {
            let Some(member) = self
                .others
                .iter()
                .find(|m| m.active.player.runtime.network_identity == Some(id))
            else {
                continue;
            };
            let mut ctx = super::equipment::attack_context(&member.active, &attack);
            ctx.record_character(
                getJob(&local.player.skill_environment),
                local.player.runtime.action.current_attack_skill,
            );
            ctx.counter = counter;
            ctx.back_attack = back;
            let now = local.player.runtime.resources.now_ms;
            use dnf_game::character::equipment_effects::EquipmentEvent;
            self.event(
                local,
                pvf,
                EquipmentEvent::EventAttackSuccess,
                ctx.clone(),
                now,
            )?;
            self.event(local, pvf, EquipmentEvent::AttackSuccess, ctx, now)?;
        }
        Ok(())
    }

    /// 决斗场普通碰撞检查受击席位，直击和指定对象按各自的控制端校验。第三方只回放。
    pub(super) fn receive_hit(
        &mut self,
        sender: u16,
        body: &[u8],
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        let packet = HitPacket::decode_body(body)?;
        ensure!(
            f32::from_bits(packet.contact_x_bits).is_finite(),
            "invalid hit coordinate"
        );
        let Some(index) = self.others.iter().position(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        if self.pvp.is_some() {
            if let Some(result) = self.receive_field_hit(local, index, &packet, pvf)? {
                return Ok(result);
            }
        } else if (sender==self.combat.battle.host_actor() ||self.others[index].active.player.objects.instances.iter().any(|o|o.local_identity()==packet.attacker &&o.independent_attack())) && let Some(result)=self.receive_device_hit(local,index,&packet)?{
            return Ok(result);
        }
        // 51D914 的普通 13 按目标席位投递。异常造成的即时对象和对自身的 ACT 仍由下方处理。
        let member = &self.others[index];
        if self.pvp.is_some() && (member.active.player.runtime.network_identity == Some(packet.target)
            || member.active.player.owns_guard(packet.target))
            && (packet.attacker[0] != dnf_protocol::peer::passive_network(member.seat)
                || contact_explosion(&local.player, &packet)
                || self.others.iter().any(|m| contact_explosion(&m.active.player, &packet)))
        {
            return self.pvp_hit_reply(index, local, &packet, pvf);
        }
        let (before, tail) = self.others.split_at_mut(index);
        let (source, after) = tail.split_first_mut().context("missing hit source")?;
        let actor = &mut source.active;
        if source
            .pending_attack
            .as_ref()
            .is_some_and(|p| p.identity == packet.attacker)
        {
            let p = source
                .pending_attack
                .take()
                .context("missing status attack")?;
            ensure!(p.target == packet.target, "mismatched immediate hit");
            if let Some(stats)=self.combat.battle.native_contact_source(sender,&p) {
                if self.combat.battle.monsters.iter().any(|m|m.identity()==p.target) {
                    return Ok(self.combat.battle.native_immediate_monster(pvf,&mut local.player,sender,p,Some(packet),source.pending_native_right)?.is_some());
                }
                let target=std::iter::once(&mut local.player).chain(std::iter::once(&mut actor.player))
                    .chain(before.iter_mut().chain(after.iter_mut()).map(|m|&mut m.active.player))
                    .chain(self.combat.battle.apcs.iter_mut().map(|a|&mut a.player))
                    .find(|t|t.runtime.network_identity==Some(p.target));
                let Some(target)=target else{return Ok(false)};
                let index=p.index;
                self.impacts.status_hit(pvf,&local.rules,None,target,crate::actor_hit::StatusHit::Native(p,stats,Some(packet),source.pending_native_right),&mut self.outgoing)?;
                source.last_status_object=Some(index);
                return Ok(true);
            }
            let rules = &local.rules;
            if let Some(a) = self
                .combat
                .battle
                .apcs
                .iter_mut()
                .find(|a| a.identity() == p.target && !a.acknowledged)
            {
                if !actor.attack_instances.allows(dnf_game::character::equipment_effects::attack::Activation::Element(p.index,p.parameter))
                    && p.index != dnf_game::character::active_status::StatusAttack::BURN
                    && a.master != Some(sender)
                {
                    return Ok(false);
                }
                let origin = std::iter::once(&mut local.player)
                    .chain(std::iter::once(&mut actor.player))
                    .chain(
                        before
                            .iter_mut()
                            .chain(after.iter_mut())
                            .map(|m| &mut m.active.player),
                    )
                    .find(|s| s.runtime.network_identity == p.owner);
                let index = p.index;
                self.impacts.apc_status_hit(
                    pvf,
                    rules,
                    origin,
                    a,
                    crate::actor_hit::StatusHit::Received(p, packet),
                    &mut self.outgoing,
                    &self.world,
                    local.actor_id,
                    &mut self.combat.battle.score,
                )?;
                source.last_status_object = Some(index);
                return Ok(true);
            }
            let (origin, target) = if p.index
                == dnf_game::character::active_status::StatusAttack::BURN
                && (self
                    .combat
                    .battle
                    .monsters
                    .iter()
                    .any(|m| m.master() == Some(sender) && m.permits_burn(&p))
                    || self.combat.battle.permits_apc_burn(sender, &p))
            {
                let target = std::iter::once(&mut local.player)
                    .chain(std::iter::once(&mut actor.player))
                    .chain(
                        before
                            .iter_mut()
                            .chain(after.iter_mut())
                            .map(|m| &mut m.active.player),
                    )
                    .find(|s| s.runtime.network_identity == Some(p.target))
                    .context("missing burn target")?;
                (None, target)
            } else if actor.player.runtime.network_identity == Some(p.target) {
                let origin = std::iter::once(&mut local.player)
                    .chain(
                        before
                            .iter_mut()
                            .chain(after.iter_mut())
                            .map(|m| &mut m.active.player),
                    )
                    .find(|s| s.runtime.network_identity == p.owner);
                (origin, &mut actor.player)
            } else {
                let target = std::iter::once(&mut local.player)
                    .chain(
                        before
                            .iter_mut()
                            .chain(after.iter_mut())
                            .map(|m| &mut m.active.player),
                    )
                    .find(|s| s.runtime.network_identity == Some(p.target))
                    .context("missing burn target")?;
                let burn = dnf_game::character::active_status::StatusAttack::Burn {
                    damage: p.parameter,
                    filter_team: false,
                };
                ensure!(
                    actor.attack_instances.allows(dnf_game::character::equipment_effects::attack::Activation::Element(p.index,p.parameter))
                        // pending_attack 只在 15 已消费相同来源、目标、模板和数值的 2D 后有效。
                        || (p.owner==actor.player.runtime.network_identity &&
                            dnf_game::character::active_status::StatusAttack::equipment(p.index))
                        || (p.index==dnf_game::character::active_status::StatusAttack::BURN
                            && burn.affects(&actor.player.runtime, &target.runtime, true)?),
                    "burn target outside radius"
                );
                (Some(&mut actor.player), target)
            };
            let index = p.index;
            self.impacts.status_hit(
                pvf,
                rules,
                origin,
                target,
                crate::actor_hit::StatusHit::Received(p, packet),
                &mut self.outgoing,
            )?;
            source.last_status_object = Some(index);
            return Ok(true);
        }
        // 银弹由子弹控制席创建。攻击耐久罩的定点 13 只接受已由 15 指定的物件和接触框。
        if let Some(pvp) = &self.pvp
            && actor.player.objects.instances.iter().any(|o| o.matches_temporary_contact(&packet))
            && let Some(owner) = std::iter::once(&mut *local)
                .chain(before.iter_mut().chain(after.iter_mut()).map(|m| &mut m.active))
                .find(|a| a.player.owns_guard(packet.target))
        {
            if packet.stuck || !pvp.info.enemies(sender, owner.actor_id) || !pvp.live(sender)
                || !pvp.hittable(owner.actor_id, owner.player.runtime.resources.now_ms)
                || owner.player.runtime.hp.dead
            {
                return Ok(false);
            }
            return self.combat.battle.receive_map_hit(&mut actor.player, &mut owner.player.objects, &packet);
        }
        // 目标是发起者本人时仍由独立 OBJ 作为攻击源，绝不把两份可变引用指向同一角色。
        if actor.player.runtime.network_identity == Some(packet.target) {
            let player = &mut actor.player;
            let Some(index) = player
                .objects
                .instances
                .iter()
                .position(|o| o.local_identity() == packet.attacker)
            else {
                return Ok(false);
            };
            if !player.runtime.hit_enabled
                || !player.objects.instances[index].accept_append_hit(&packet)
            {
                return Ok(false);
            }
            let mut objects = std::mem::take(&mut player.objects.instances);
            let result =
                receive_status_hit(&packet, None, player, &local.rules, &mut objects[index]);
            player.objects.instances = objects;
            let hit = result?;
            self.impacts.pending.extend(hit.effect);
            return Ok(hit.received);
        }
        let target = if local.player.runtime.network_identity == Some(packet.target) {
            &mut *local
        } else {
            let Some(target) = before
                .iter_mut()
                .chain(after)
                .find(|m| m.active.player.runtime.network_identity == Some(packet.target))
            else {
                return Ok(false);
            };
            &mut target.active
        };
        let enemy=self.pvp.as_ref().map_or_else(
            ||actor.player.runtime.combat_team()!=target.player.runtime.combat_team(),
            |p|p.info.enemies(sender,target.actor_id));
        let attack = actor
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.local_identity() == packet.attacker)
            .and_then(|o| o.attack.as_ref())
            .or_else(||if enemy {None}else{actor.player.friendly_attack()})
            .unwrap_or(&actor.player.runtime.resources.motions.attack);
        let mut ctx = super::equipment::attack_context(actor, attack);
        if actor.player.runtime.network_identity == Some(packet.attacker) {
            ctx.record_character(
                getJob(&actor.player.skill_environment),
                actor.player.runtime.action.current_attack_skill,
            );
        }
        let before_hit = target.player.runtime.hp.value;
        let controlled = IsMyControlObject(&target.player.runtime);
        if self.pvp.as_ref().is_some_and(|p| target.player.runtime.hp.dead || !p.live(sender)
            || !p.hittable(target.actor_id, target.player.runtime.resources.now_ms))
        {
            return Ok(false);
        }
        if enemy && self.pvp.is_none() && (!attack.attack_enemy || !target.player.runtime.damage_box_enabled
            || actor.player.runtime.network_identity==Some(packet.attacker) && !actor.player.runtime.attack_enabled) {
            return Ok(false);
        }
        if enemy && actor.player.runtime.network_identity == Some(packet.attacker)
            && !crate::actor_hit::accept_direct_hit(&mut actor.player, &mut target.player, &packet)? {
            return Ok(false);
        }
        let result = deliver(actor, target, &packet, enemy, self.pvp.is_some())?;
        if controlled && result.received && !packet.stuck && let Some(p) = &mut self.pvp {
            p.last_attacker = if enemy { sender } else { dnf_protocol::pvp::EMPTY };
        }
        ctx.contact=Some([f32::from_bits(packet.contact_x_bits) as i16, packet.contact_remaining[0],packet.contact_remaining[1],packet.contact_remaining[2],packet.contact_remaining[3],packet.contact_remaining[4]]);
        ctx.counter = result.counter_attack;
        ctx.back_attack = result.back_attack;
        self.impacts.pending.extend(result.effect);
        if let Some(report) = result.report {
            ctx.critical = report.critical;
            ctx.damage = report.damage;
            self.outgoing.push(report.message());
        }
        if controlled && result.received && !packet.stuck {
            let r = &local.player.runtime;
            let now = r.resources.now_ms;
            for (event, snapshot) in
                ctx.hit_events(before_hit, r.hp.value, r.attributes.integer("[hp max]")?)
            {
                self.event(local, pvf, event, snapshot, now)?;
            }
        }
        Ok(result.received)
    }
}

/// 以实际物件的 ATK 判断队友过滤。远端消息不能替换攻击属性或为已销毁的物件重新创建碰撞。
fn deliver(
    source: &mut ActiveCharacter,
    target: &mut ActiveCharacter,
    p: &HitPacket,
    enemy: bool,
    duel: bool,
) -> Result<CharacterHitResult> {
    let player = &mut source.player;
    let mut objects = std::mem::take(&mut player.objects.instances);
    let result = (|| {
        let object: Option<&mut PassiveObject> =
            if player.runtime.network_identity == Some(p.attacker) {
                ensure!(
                    enemy || (!duel && player.runtime.attack_enabled
                        && target.player.runtime.damage_box_enabled
                        && player.runtime.resources.motions.attack.attack_friend),
                    "party hit not allowed"
                );
                None
            } else {
                // 944683、9446B5 查两个 51CC50 身份，9446C7、9446CF 在对象已注销时直接返回。
                let Some(object) = objects.iter_mut()
                    .find(|o| o.local_identity() == p.attacker && !o.dead)
                else {
                    return Ok(CharacterHitResult::default());
                };
                ensure!(object.attack_enabled || enemy && object.native_contact_only(), "inactive allied attack object");
                ensure!(
                    if object.gravity_direct() {
                        duel && enemy && target.player.runtime.network_identity==Some(p.target)
                            && object.accept_gravity_contact(p)
                    } else if object.native_contact_only() || object.is_single_contact() {
                        if !enemy || target.player.runtime.network_identity != Some(p.target)
                            || !target.player.runtime.hit_enabled || !object.accept_character_contact(p)
                        {
                            return Ok(CharacterHitResult::default());
                        }
                        true
                    } else {
                        object.accept_append_hit(p) || (!duel && target.player.runtime.damage_box_enabled
                            && object.attack.as_ref().is_some_and(|a| enemy || a.attack_friend))
                    },
                    "party hit not allowed"
                );
                Some(object)
            };
        ensure!(target.player.runtime.hit_enabled, "target not hittable");
        let receive = if enemy { receive_attack_hit } else { receive_party_hit };
        receive(p, player, &mut target.player, &source.rules, object)
    })();
    player.objects.instances = objects;
    result
}
