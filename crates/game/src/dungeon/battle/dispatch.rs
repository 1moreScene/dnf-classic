//! 4FAF50 先提交接触，944433 在本机和远端完成同一组命中回调。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::combat::direct::DirectRequest;
use dnf_protocol::nudp::PeerMessage;

/// 4FA3A0 在攻击者 +268 提交的创建。只转移单次接触资料，临时实例仍由原物件表持有。
pub struct SubmittedCreation {
    instance: u32,
    owner: [u16; 2],
    target: [u16; 2],
    contact: crate::collision::CollisionBox,
    flags: [bool; 2],
}

/// 物件的本机实例号只在本房间、本角色下有意义，不会序列化进 13h。
pub struct SubmittedContact {
    pub packet: HitPacket,
    pub(super) instance: u32,
    pub(super) owner: [u16; 2],
}

impl SubmittedContact {
    /// +268 产生的 17h 要先于本次 13h 的 14h 和受体附加通知。
    pub fn take_removal(
        &self,
        player: &mut PlayerCharacter,
    ) -> Option<crate::passive_object::SubmittedRemoval> {
        if player.runtime.network_identity != Some(self.owner) {
            return None;
        }
        player.objects.take_hit_removal(self.instance)
    }
    /// 本机 13h 关联物件实例和原角色，网络仍然只传完整的原 13h 正文。
    pub fn capture(
        source: &crate::passive_object::PassiveObject,
        owner: [u16; 2],
        packet: HitPacket,
    ) -> Self {
        Self {
            instance: source.id,
            owner,
            packet,
        }
    }
}

impl Battle {
    /// 接入应用收件循环的调用者先登记出口。只做几何计算的独立战斗入口仍可同步消费。
    pub fn begin_application_dispatch(&mut self) {
        self.summons.local_contacts.get_or_insert_with(Vec::new);
    }

    /// 按原碰撞顺序移交本机 13h。即使没有远端席位也必须派发。
    pub fn take_submitted_contacts(&mut self) -> Vec<SubmittedContact> {
        self.summons
            .local_contacts
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// 接收本机主动攻击，重新查找双标识。物件可能已在前一份命中中停止贯穿或注销。
    pub fn receive_submitted_contact(
        &mut self,
        player: &mut PlayerCharacter,
        hit: &SubmittedContact,
        others: &[&PlayerCharacter],
        now: i32,
        replies: &mut Vec<PeerMessage>,
    ) -> Result<Option<SubmittedCreation>> {
        let p = &hit.packet;
        if !IsMyControlObject(&player.runtime) || player.runtime.network_identity != Some(hit.owner)
        {
            return Ok(None);
        }
        let Some(i) = player.objects.instances.iter().position(|o| {
            // 51CC50 只查身份。+49C 控制新碰撞，不得取消同一弹体已排队的后续命中。
            o.id == hit.instance && !o.dead && o.local_identity() == p.attacker
        }) else {
            return Ok(None);
        };
        let Some(j) = self
            .monsters
            .iter()
            .position(|m| m.identity() == p.target && m.active() && !m.acknowledged && m.hp > 0)
        else {
            player.objects.instances[i].release_single_contact()?;
            return Ok(None);
        };
        let (before, rest) = self.monsters.split_at_mut(j);
        let (target, after) = rest.split_first_mut().unwrap();
        let mut children = vec![];
        let mut party = PartyFrame {
            map_targets: &self.map_targets,
            controller: target.master() == Some(self.roster.local),
            others,
            before,
            after,
            seat: self
                .roster
                .members
                .iter()
                .position(|m| *m == Some(self.roster.local))
                .context("missing battle seat")? as u8,
            winds: &mut self.winds,
            summons: &mut self.summons,
            monster_hit: None,
            player_object_count: player.objects.instances.len(),
            projectile_count: 0,
            target_hit: &mut self.target_hit,
            equipment_hits: &mut self.equipment_hits,
            hits: &mut children,
            score: &mut self.score,
        };
        let first = party.summons.contact_creations.len();
        player.objects.instances[i].begin_hit_dispatch();
        let accepted = target.apply_submitted_contact(
            player,
            &self.rules,
            now,
            &mut self.effects,
            &mut party,
            Some(i),
            p.clone(),
            false,
        );
        player.objects.instances[i].release_single_contact()?;
        player.objects.instances[i].end_hit_dispatch();
        let (_, child) = accepted?;
        replies.extend(party.summons.contact_creations.drain(first..));
        let Some(index) = child else { return Ok(None) };
        let o = &mut player.objects.instances[index];
        let Some((contact, flags)) =
            o.take_native_contact_for(crate::action::Key::Monster(p.target))
        else {
            return Ok(None);
        };
        o.hold_single_contact();
        Ok(Some(SubmittedCreation {
            instance: o.id,
            owner: hit.owner,
            target: p.target,
            contact,
            flags: flags.map(|v| v != 0),
        }))
    }

    /// 94500B → 6BE9D0 在 15h 回送时按原受体和创建参数提交 13h，不在父回调内直接扣血。
    pub fn receive_contact_creation(
        &self,
        owner: &mut PlayerCharacter,
        child: SubmittedCreation,
        now: i32,
    ) -> Result<Option<SubmittedContact>> {
        if !IsMyControlObject(&owner.runtime) || owner.runtime.network_identity != Some(child.owner)
        {
            return Ok(None);
        }
        let Some(i) = owner
            .objects
            .instances
            .iter()
            .position(|o| o.id == child.instance && !o.dead)
        else {
            return Ok(None);
        };
        let Some(packet) =
            self.prepare_object_contact(owner, i, child.target, child.contact, child.flags, now)?
        else {
            owner.objects.instances[i].release_single_contact()?;
            return Ok(None);
        };
        Ok(Some(SubmittedContact::capture(
            &owner.objects.instances[i],
            child.owner,
            packet,
        )))
    }

    /// 从实际受体收集触发的直击；不遍历所有攻击物件和所有目标的笛卡尔积。
    pub fn take_target_requests(&mut self, target: [u16; 2]) -> Vec<DirectRequest> {
        if let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == target) {
            return m
                .statuses
                .as_mut()
                .map(|s| s.take_direct_requests())
                .unwrap_or_default();
        }
        if let Some(a) = self.apcs.iter_mut().find(|a| a.identity() == target) {
            return a.player.runtime.resources.statuses.take_direct_requests();
        }
        Vec::new()
    }

    /// 来源可由远端席位持有。发起方必须控制受体，STUCK 和随机种子只在提交 13h 时取一次。
    pub fn prepare_monster_direct(
        &self,
        owner: &mut PlayerCharacter,
        request: &DirectRequest,
        now: i32,
    ) -> Result<Option<HitPacket>> {
        if !self
            .monsters
            .iter()
            .any(|m| m.identity() == request.target() && m.master() == Some(self.roster.local))
        {
            return Ok(None);
        }
        let Some(i) = owner
            .objects
            .instances
            .iter()
            .position(|o| request.matches(o))
        else {
            return Ok(None);
        };
        self.prepare_object_contact(
            owner,
            i,
            request.target(),
            request.contact(),
            request.flags(),
            now,
        )
    }

    /// 4FAF50 共享受击资格、STUCK 和提交种子；发起权限由物件控制者或受体控制者先核对。
    fn prepare_object_contact(
        &self,
        owner: &mut PlayerCharacter,
        i: usize,
        target: [u16; 2],
        contact: crate::collision::CollisionBox,
        [check_target, check_stuck]: [bool; 2],
        now: i32,
    ) -> Result<Option<HitPacket>> {
        let Some(id) = owner.runtime.network_identity else {
            return Ok(None);
        };
        let Some(m) = self
            .monsters
            .iter()
            .find(|m| m.identity() == target && m.active() && m.hp > 0 && !m.acknowledged)
        else {
            return Ok(None);
        };
        let o = &owner.objects.instances[i];
        if owner.runtime.hp.dead
            || check_target && m.damage_protected()
            || o.excludes_target(m.identity())
            || !m.enemy_of_character(owner, owner.runtime.combat_team())
        {
            return Ok(None);
        }
        let attacker = o.local_identity();
        let packet = if check_stuck {
            crate::global::network::SendHitObjectPacketByAttackInfo(
                &mut owner.runtime.damage, attacker, m.identity(), contact,
                o.attack.as_ref().context("missing direct attack")?,
                |info| m.stuck_chance(info, o.direction(m.position()[0]), o.history.objects.len(),
                    id, false, owner.runtime.attributes.stuck_on_attack, now),
            )
        } else {
            crate::global::network::SendHitObjectPacketWithNoStuck(owner, attacker, m.identity(), contact)
        };
        Ok(Some(packet))
    }

    /// 944433 不重新抽取命中，不把观察席或旧房间的资格交给新控制者。
    pub fn receive_monster_direct(
        &mut self,
        owner: &mut PlayerCharacter,
        request: &DirectRequest,
        packet: &HitPacket,
        now: i32,
    ) -> Result<bool> {
        if request.target() != packet.target
            || !request.is_next()
            || crate::combat::hit_dispatch::quantize_hit_contact(request.contact())
                != (packet.contact_x_bits, packet.contact_remaining)
        {
            return Ok(false);
        }
        let Some(i) = owner
            .objects
            .instances
            .iter()
            .position(|o| request.matches(o) && o.local_identity() == packet.attacker)
        else {
            return Ok(false);
        };
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == packet.target
                && m.master() == Some(self.roster.local)
                && m.active()
                && !m.acknowledged
                && m.hp > 0
        }) else {
            return Ok(false);
        };
        let local = IsMyControlObject(&owner.runtime);
        let before = m.hp;
        let events = local.then_some(hit::LocalHit {
            score: &mut self.score,
            equipment: &mut self.equipment_hits,
            now,
        });
        let accepted = m.receive_attack_from(
            owner,
            packet,
            true,
            &self.rules,
            &mut self.effects,
            events,
            Some(i),
        )?;
        if accepted && local && !packet.stuck {
            self.target_hit = Some((packet.target, before));
        }
        Ok(accepted)
    }
}
