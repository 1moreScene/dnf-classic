//! 93FD00 → BDF380 → BDF010 → 942550。同一房间的本机回送先于两种网络收件。
//! 控制者已执行的动作、物件登记和销毁仍有独立回送节点，不能再次执行本地动作。
use super::*;
use dnf_game::{combat::direct::DirectRequest, dungeon::battle::SubmittedContact};
use dnf_protocol::{
    nudp::{LocalMessages, PeerMessage},
    peer::{HIT, HitPacket, HpDamagePacket, ObjectMessage},
};

type Report = (HpDamagePacket, [i32; 3]);
type Queue = LocalMessages<Delivery>;

enum Delivery {
    Contact(SubmittedContact),
    Creation(dnf_game::dungeon::battle::SubmittedCreation),
    Removal(dnf_game::passive_object::SubmittedRemoval),
    Direct(DirectRequest, HitPacket),
    Damage(Report),
    /// 临时物件已在持有实例时受击，附加回调仍须按原 13h 所在位置提交。
    Effects(Vec<DirectRequest>),
    /// 本机已写入的状态不再执行远端的重建分支。每条仍占 BDF010 的一个节点。
    Applied(u16),
}

#[derive(Default)]
pub(super) struct Application {
    pub(super) active: bool,
    local: Queue,
    /// 本机收件和网络收件期间提交的远端副本，不能在帧末再次投递给本机。
    replies: Vec<PeerMessage>,
    #[cfg(test)]
    pub(super) display: Vec<Report>,
    #[cfg(test)]
    pub(super) received: Vec<u16>,
}

impl DungeonScene {
    /// 只在有完整收件循环的场景中移交接触，包括没有对端的练习和单人地下城。
    pub(crate) fn begin_application_dispatch(&mut self) {
        self.combat.application.active = true;
        self.combat.battle.begin_application_dispatch();
    }

    /// 将一次性物件和角色在回调中保留的请求移出受体。按原包关联，不能按怪物表顺序抢占余量。
    fn frame_requests(&mut self, local: &mut ActiveCharacter) -> Vec<DirectRequest> {
        let mut requests = local
            .player
            .runtime
            .resources
            .statuses
            .take_direct_requests();
        let battle = &mut self.combat.battle;
        for m in &mut battle.monsters {
            if let Some(statuses) = &mut m.statuses {
                requests.extend(statuses.take_direct_requests());
            }
        }
        for a in &mut battle.apcs {
            requests.extend(a.player.runtime.resources.statuses.take_direct_requests());
        }
        requests
    }

    /// 93FD00 为同一投递分别选择本机和远端。无远端时由判交记录提供未编码的本机 13h。
    pub(crate) fn submit_frame(
        &mut self,
        local: &mut ActiveCharacter,
        packets: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        // 本人出手产生的上限附加在本帧生效。05、1A 必须先于新上限下的 0C、0D 到达队友。
        if local.projection.sync_maximum_bonus(&mut local.player)? {
            packets.extend(local.drain_notifications());
        }
        if !self.combat.application.active {
            return Ok(());
        }
        let mut contacts = self.combat.battle.take_submitted_contacts();
        let mut requests = self.frame_requests(local);
        let seat = self.local_seat.unwrap_or_default();
        let app = &mut self.combat.application;
        for msg in packets.iter().filter(|m| m.addressed_to_local(seat, None)) {
            if msg.opcode == HIT && (!contacts.is_empty() || !requests.is_empty()) {
                let hit = HitPacket::decode_body(&msg.body)?;
                if let Some(i) = contacts.iter().position(|c| c.packet == hit) {
                    app.local.post(Delivery::Contact(contacts.remove(i)));
                    continue;
                }
                let triggered: Vec<_> = requests
                    .extract_if(.., |r| r.cause() == Some(&hit))
                    .collect();
                if !triggered.is_empty() {
                    app.local.post(Delivery::Effects(triggered));
                    continue;
                }
            }
            app.local.post(Delivery::Applied(msg.opcode));
        }
        for contact in contacts {
            app.local.post(Delivery::Contact(contact));
        }
        while let Some(first) = requests.first() {
            let cause = first.cause().cloned();
            let group = requests
                .extract_if(.., |r| r.cause() == cause.as_ref())
                .collect();
            app.local.post(Delivery::Effects(group));
        }
        if self.others.is_empty() {
            app.replies.clear();
        } else if !app.replies.is_empty() {
            packets.splice(..0, app.replies.drain(..));
        }
        Ok(())
    }

    /// 每轮仅截取一次本机初始长度；回调直接追加到正被消费的队尾。
    pub(crate) fn dispatch_local(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        self.begin_application_dispatch();
        let mut q = std::mem::take(&mut self.combat.application.local);
        let start = self.outgoing.len();
        let result = q.dispatch(|value, q| self.deliver_local(local, pvf, value, q));
        self.combat.application.local = q;
        result?;
        // 回送发生在下一次战斗更新前，不能留到 update_with_objects 清空本帧事件以后。
        self.dispatch_equipment_hits(local, pvf, start)
    }

    /// 接收端只对本次已验明的 13h 派发回调。网络阶段不能再次消耗本机余量。
    pub(super) fn after_remote_hit(
        &mut self,
        local: &mut ActiveCharacter,
        p: HitPacket,
        first: usize,
    ) -> Result<()> {
        let mut q = std::mem::take(&mut self.combat.application.local);
        let replies = self.outgoing.split_off(first);
        let result = self.finish_contact(local, &p, replies, &mut q);
        self.combat.application.local = q;
        result
    }

    /// 944433 在收件时重新解析身份和控制权。14h 不重算攻击、HP 或随机数。
    fn deliver_local(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        value: Delivery,
        q: &mut Queue,
    ) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        #[cfg(test)]
        self.combat.application.record_delivery(&value);
        match value {
            Delivery::Applied(_opcode) => (),
            Delivery::Damage((report, _)) => self.display_report(local, report),
            Delivery::Effects(requests) => self.submit_direct(local, requests, q)?,
            Delivery::Removal(removal) => {
                local.player.objects.receive_hit_removal(removal);
            }
            Delivery::Creation(child) => {
                if let Some(hit) =
                    self.combat
                        .battle
                        .receive_contact_creation(&mut local.player, child, now)?
                {
                    if !self.others.is_empty() {
                        self.combat
                            .application
                            .replies
                            .push(ObjectMessage::Hit(hit.packet.clone()).message()?);
                    }
                    q.post(Delivery::Contact(hit));
                }
            }
            Delivery::Contact(submission) => {
                let mut replies = vec![];
                let others = self
                    .others
                    .iter()
                    .map(|m| &m.active.player)
                    .collect::<Vec<_>>();
                let child = self.combat.battle.receive_submitted_contact(
                    &mut local.player,
                    &submission,
                    &others,
                    now,
                    &mut replies,
                )?;
                // 来源 +268 的创建先于贯穿请求，受体 +274 的报告在其后。
                if let Some(child) = child {
                    q.post(Delivery::Creation(child));
                } else {
                    for m in &replies {
                        if m.addressed_to_local(self.local_seat.unwrap_or_default(), None) {
                            q.post(Delivery::Applied(m.opcode));
                        }
                    }
                }
                if !self.others.is_empty() {
                    self.combat.application.replies.append(&mut replies);
                }
                if let Some(removal) = submission.take_removal(&mut local.player) {
                    if !self.others.is_empty()
                        && let Some(m) = removal.message()
                    {
                        self.combat.application.replies.push(m);
                    }
                    q.post(Delivery::Removal(removal));
                }
                self.finish_contact(local, &submission.packet, Vec::new(), q)?;
            }
            Delivery::Direct(request, packet) => {
                let first = self.outgoing.len();
                let battle = &mut self.combat.battle;
                let accepted = if battle
                    .monsters
                    .iter()
                    .any(|m| m.identity() == packet.target)
                {
                    if let Some(owner) = std::iter::once(&mut local.player)
                        .chain(self.others.iter_mut().map(|m| &mut m.active.player))
                        .find(|p| p.objects.instances.iter().any(|o| request.matches(o)))
                    {
                        battle.receive_monster_direct(owner, &request, &packet, now)?
                    } else {
                        false
                    }
                } else {
                    self.receive_actor_direct(local, &request, &packet, pvf)?
                };
                if !accepted {
                    request.cancel();
                }
                let replies = self.outgoing.split_off(first);
                self.finish_contact(local, &packet, replies, q)?;
            }
        }
        Ok(())
    }

    /// 944B77、944BA6 在收 14h 时才抽两次飘字坐标。查不到受体即返回，不能再次写 HP。
    fn display_report(&mut self, local: &mut ActiveCharacter, mut report: HpDamagePacket) {
        let battle = &self.combat.battle;
        let target = report.target;
        let monster = battle.monsters.iter().find(|m| m.identity() == target);
        let position = monster.map(|m| m.position()).or_else(|| {
            std::iter::once(&local.player)
                .chain(self.others.iter().map(|a| &a.active.player))
                .chain(battle.apcs.iter().map(|a| &a.player))
                .find(|p| p.runtime.network_identity == Some(target))
                .map(|p| p.runtime.position())
        });
        let Some(position) = position else { return };
        let own = battle.damage_owner(report.attacker, &local.player);
        if report.additional > 0
            && !own
            && !battle.has_object(report.attacker)
            && !self.others.iter().any(|m| {
                m.active.player.runtime.network_identity == Some(report.attacker)
                    || m.active
                        .player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.local_identity() == report.attacker)
            })
        {
            report.additional = 0;
        }
        if self.training() && monster.is_some_and(|m| m.hostile) {
            self.analysis.record(report);
        }
        let r = &mut local.player.runtime;
        self.impacts.numbers.hit(
            report,
            position,
            own,
            r.network_identity,
            &mut r.damage,
            &self.world,
            r.resources.now_ms,
        );
        #[cfg(test)]
        self.combat.application.record_display((report, position));
    }

    /// 受体 +274 产生的伤害通知先于 +24 的直击，攻击者后继的创建和命中保留原顺序。
    fn finish_contact(
        &mut self,
        local: &mut ActiveCharacter,
        p: &HitPacket,
        mut replies: Vec<PeerMessage>,
        q: &mut Queue,
    ) -> Result<()> {
        for (report, position) in self.take_actor_reports(local, p.target) {
            q.post(Delivery::Damage((report, position)));
            let message = report.message();
            // 即时接触的发送端可能已经写过同一份 14h，只移动这一次投递。
            if let Some(i) = replies.iter().position(|m| *m == message) {
                replies.remove(i);
            }
            if !self.others.is_empty() {
                self.combat.application.replies.push(message);
            }
        }
        let battle = &mut self.combat.battle;
        let app = &mut self.combat.application;
        if let Some(m) = battle
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.target)
        {
            for report in m.take_damage_reports() {
                q.post(Delivery::Damage((report, m.position())));
                if !self.others.is_empty() {
                    m.publish_damage_report(report, &mut app.replies);
                }
            }
        }
        let requests = if local.player.runtime.network_identity == Some(p.target) {
            local
                .player
                .runtime
                .resources
                .statuses
                .take_direct_requests()
        } else {
            battle.take_target_requests(p.target)
        };
        self.submit_direct(local, requests, q)?;
        let seat = self.local_seat.unwrap_or_default();
        let app = &mut self.combat.application;
        for m in replies {
            if m.addressed_to_local(seat, None) {
                q.post(Delivery::Applied(m.opcode));
            }
            if !self.others.is_empty() {
                app.replies.push(m);
            }
        }
        Ok(())
    }

    /// 提交前取 STUCK 和种子，按物件实际持有席找到攻击来源。请求失效时只取消对应接触。
    fn submit_direct(
        &mut self,
        local: &mut ActiveCharacter,
        requests: Vec<DirectRequest>,
        q: &mut Queue,
    ) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        for request in requests {
            let battle = &self.combat.battle;
            let packet = if battle
                .monsters
                .iter()
                .any(|m| m.identity() == request.target())
            {
                if let Some(owner) = std::iter::once(&mut local.player)
                    .chain(self.others.iter_mut().map(|m| &mut m.active.player))
                    .find(|p| p.objects.instances.iter().any(|o| request.matches(o)))
                {
                    battle.prepare_monster_direct(owner, &request, now)?
                } else {
                    None
                }
            } else {
                self.prepare_actor_direct(local, &request)?
            };
            if let Some(packet) = packet {
                if !self.others.is_empty() {
                    self.combat
                        .application
                        .replies
                        .push(ObjectMessage::Hit(packet.clone()).message()?);
                }
                q.post(Delivery::Direct(request, packet));
            } else {
                request.cancel();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "dispatch/absolute_test.rs"]
pub(super) mod absolute;

#[cfg(test)]
#[path = "dispatch_test.rs"]
mod tests;

#[cfg(test)]
include!("dispatch_hooks_test.rs");
