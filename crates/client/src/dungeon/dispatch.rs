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
        self.combat.application.received.push(match &value {
            Delivery::Applied(op) => *op,
            Delivery::Damage(_) => dnf_protocol::peer::HP_DAMAGE,
            Delivery::Creation(_) => dnf_protocol::peer::CREATE_PASSIVE_OBJECT,
            Delivery::Removal(_) => dnf_protocol::peer::DESTROY_OBJECT,
            _ => HIT,
        });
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
        self.combat.application.display.push((report, position));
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
pub(super) mod absolute;

#[cfg(test)]
mod tests {
    use super::*;
    use dnf_game::character::{StateRequest, casting::Casting, state::CharacterState};
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HP_DAMAGE, SET_STATE, USE_SKILL,
    };

    /// 在原技能建立的母弹和子物件上派发本机包，混入创建、动作、销毁和用技回送。
    fn mixed(stop: bool, silver: bool, two_targets: bool) -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        let count = if two_targets { 2 } else { 1 };
        let (mut room, mut active) = at_spitfire_test::setup_targets(&mut assets, 98, true, count)?;
        let battle = &mut room.combat.battle;
        let m = battle.monsters.first_mut().context("missing target")?;
        let target = m.identity();
        assert_eq!(m.master(), Some(active.actor_id));
        m.hp = 1000000;
        let p = &mut active.player;
        let owner = p.runtime.network_identity.unwrap();
        if silver {
            p.install_skills(&assets.pvf, &[[30, 1], [57, 5], [98, 1], [99, 1]])?;
            p.runtime.skill_input.entries[0] = Some(30);
            let mut keys = BindingInputContext::default();
            for t in (0..=1500).step_by(10) {
                keys.primary
                    .set_key(p.skill_environment.bindings.shortcuts[0], t == 10);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut keys, &mut p.runtime, true);
                p.update(t, &held, None)?;
                p.apply_local_notifications()?;
            }
            assert!(p.runtime.common_skills.active(30));
        }
        let skill = &p.runtime.skills.skills[&98];
        let prep = Casting::arguments(
            98,
            skill.casting_time(&mut p.skill_environment),
            skill.static_data(0, Some(&mut p.skill_environment)),
            1,
        );
        for arguments in [prep.to_vec(), vec![1]] {
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        let mut landed = None;
        let start = p.runtime.resources.now_ms;
        for now in (start..=start + 5000).step_by(20) {
            let p = &mut active.player;
            p.runtime.resources.now_ms = now;
            p.objects.advance(now, [0; 3], true)?;
            let mut created = Vec::new();
            p.objects.publish_creations(0, &mut created)?;
            if landed.is_some_and(|t| now < t) {
                continue;
            }
            if silver && landed.is_some() {
                // 银弹只固定测试输入，弹体、物件 15h 和接触参数来自正式的装填及普攻。
                for (state, arguments) in [
                    (CharacterState::Standing, vec![]),
                    (CharacterState::NormalAttack, vec![0, 0]),
                ] {
                    p.receive_state(&StateRequest {
                        state,
                        arguments,
                        priority: 1,
                        sent: true,
                    })?;
                }
                for t in (now + 5..now + 900).step_by(5) {
                    p.update(t, &Default::default(), None)?;
                    p.apply_local_notifications()?;
                    p.objects.publish_creations(0, &mut created)?;
                    if p.objects.instances.iter().any(|o| o.silver_bullet()) {
                        break;
                    }
                }
                assert!(p.objects.instances.iter().any(|o| o.silver_bullet()));
            }
            let index = if landed.is_none() { 22278 } else { 22280 };
            let Some(o) = p.objects.instances.iter().find(|o| {
                if silver && landed.is_some() {
                    o.silver_bullet()
                } else {
                    o.definition.index == index && !o.attack_boxes().is_empty()
                }
            }) else {
                continue;
            };
            let source = o.id;
            let entry_identity = o
                .local_identity()
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            let packet = HitPacket {
                attacker: o.local_identity(),
                target,
                contact_x_bits: 480f32.to_bits(),
                contact_remaining: [60, 20, 1, 1, 1],
                stuck: false,
                random_seed: 128,
            };
            let entry = SubmittedContact::capture(o, owner, packet);
            let stopped = stop && landed.is_some();
            let o = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.id == source)
                .unwrap();
            o.piercing_power = stopped.then_some(0);
            let bolt = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.triggered_contact())
                .unwrap();
            bolt.attack.as_mut().unwrap().stuck = -1000.;
            let id = bolt.local_identity();
            let app = &mut room.combat.application;
            app.received.clear();
            app.display.clear();
            if two_targets && landed.is_some() {
                // 原 51CC50 仍能查到已申请 17h 的弹。第二个目标未附着雷击。
                let other = &mut room.combat.battle.monsters[1];
                other.hp = 1000000;
                let other_id = other.identity();
                let mut packet = entry.packet.clone();
                packet.target = other_id;
                let o = p.objects.instances.iter().find(|o| o.id == source).unwrap();
                app.local.post(Delivery::Contact(entry));
                app.local.post(Delivery::Contact(SubmittedContact::capture(
                    o, owner, packet,
                )));
                room.dispatch_local(&mut active, &assets.pvf)?;
                let app = &mut room.combat.application;
                assert_eq!(
                    std::mem::take(&mut app.received),
                    [HIT, HIT, DESTROY_OBJECT, HP_DAMAGE]
                );
                assert_eq!(app.local.pending(), 2);
                let second_hp = room.combat.battle.monsters[1].hp;
                assert!(second_hp < 1000000);
                active.player.objects.advance(now + 1, [0; 3], true)?;
                room.dispatch_local(&mut active, &assets.pvf)?;
                let app = &room.combat.application;
                assert_eq!(app.received, [HIT, HP_DAMAGE, HP_DAMAGE]);
                assert_eq!(app.display[1].0.target, other_id);
                assert_eq!(app.display[1].0.hp, second_hp);
                assert_eq!(app.display[2].0.attacker, id);
                assert_eq!(app.local.pending(), 0);
                return Ok(());
            }
            if silver && landed.is_some() {
                app.local.post(Delivery::Contact(entry));
                for (expected, left) in [
                    (vec![HIT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT], 3),
                    (vec![HP_DAMAGE, HIT, HIT, HP_DAMAGE, DESTROY_OBJECT], 1),
                    (vec![HP_DAMAGE], 0),
                ] {
                    room.dispatch_local(&mut active, &assets.pvf)?;
                    let app = &mut room.combat.application;
                    assert_eq!(std::mem::take(&mut app.received), expected);
                    assert_eq!(app.local.pending(), left);
                }
                let app = &room.combat.application;
                assert_eq!(app.display.len(), 3);
                assert_eq!(app.display[1].0.attacker, id);
                assert_eq!(app.display[2].0.hp, room.combat.battle.monsters[0].hp);
                return Ok(());
            }
            app.local.post(Delivery::Applied(SET_STATE));
            app.local.post(Delivery::Applied(CREATE_PASSIVE_OBJECT));
            app.local.post(Delivery::Contact(entry));
            app.local.post(Delivery::Applied(DESTROY_OBJECT));
            app.local.post(Delivery::Applied(USE_SKILL));
            let before = room.combat.battle.monsters[0].hp;
            room.dispatch_local(&mut active, &assets.pvf)?;
            let app = &mut room.combat.application;
            let mut expected = vec![
                SET_STATE,
                CREATE_PASSIVE_OBJECT,
                HIT,
                DESTROY_OBJECT,
                USE_SKILL,
            ];
            if stopped {
                expected.push(DESTROY_OBJECT);
            }
            expected.push(HP_DAMAGE);
            if landed.is_some() && !stopped {
                expected.push(HIT);
            }
            assert_eq!(app.received, expected);
            assert_eq!(app.display.len(), 1);
            let hp = room.combat.battle.monsters[0].hp;
            assert!(hp < before);
            if landed.is_none() {
                landed = Some(now + 200);
                continue;
            }
            assert_eq!(app.local.pending(), 1);
            assert_eq!(hp == app.display[0].0.hp, stopped);
            app.received.clear();
            if stopped {
                // 此刻 17h 已回送，51DE10 尚未摘除。下一次场景更新才回收，不能重复发布 17h。
                let p = &mut active.player;
                assert!(p.objects.instances.iter().any(|o| o.id == source
                    && !o.dead
                    && !o.attack_enabled
                    && !o.damage_box_enabled
                    && o.attack_boxes().is_empty()
                    && o.damage_boxes().is_empty()));
                p.objects.advance(now + 1, [0; 3], true)?;
                assert!(!p.objects.instances.iter().any(|o| o.id == source));
                let mut messages = Vec::new();
                p.objects.publish_removals(&mut messages)?;
                assert!(
                    !messages
                        .iter()
                        .any(|m| m.opcode == DESTROY_OBJECT && m.body == entry_identity)
                );
            }
            room.dispatch_local(&mut active, &assets.pvf)?;
            let app = &room.combat.application;
            assert_eq!(
                app.received,
                if stopped {
                    vec![HIT, HP_DAMAGE]
                } else {
                    vec![HP_DAMAGE]
                }
            );
            assert_eq!(app.display[1].0.attacker, id);
            let after = room.combat.battle.monsters[0].hp;
            assert_eq!(app.display[1].0.hp, after);
            assert_eq!(after < hp, stopped);
            assert_eq!(app.local.pending(), 0);
            return Ok(());
        }
        anyhow::bail!("no secondary hit")
    }

    /// 桌面和移动共用的客户端收件，首轮按初始长度加二，末尾的伤害只在下一轮显示一次。
    #[test]
    fn at_spitfire_emp_mixed_dispatch() -> Result<()> {
        std::thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn(|| {
                mixed(false, false, false)?;
                mixed(true, false, false)?;
                mixed(true, true, false)?;
                mixed(true, false, true)
            })?
            .join()
            .unwrap()
    }
}
