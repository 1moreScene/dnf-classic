//! 49561E 与 42CA64 用 211 和房间 UID 索引怪物。控制角色身份单独写在运动包里。
use super::*;
use crate::character::state::CharacterState;
use dnf_protocol::{nudp::PeerMessage, peer::*};

#[derive(Default)]
pub(super) struct Replica {
    motion: Option<(MotionPacket, i32)>,
    hp: Option<i32>,
    /// 对等 HP 先于频道 38 抵达时，保留能继续战斗的上一次生命。
    pending_death: Option<i32>,
    /// 分配前已由本机确认的扣血必须先于同一条可靠连接中的 06 抵达。
    pub(super) outgoing_hp: Option<HpPacket>,
    /// 换主后的首份状态是动作基准，相同攻击不能再次触发已消费的投掷帧。
    pub(super) resuming: bool,
}

impl Replica {
    /// 交接时清除运动与生命发送基准，保留尚未收到 38 的致死状态。
    pub(super) fn reset(&mut self) {
        self.motion = None;
        self.hp = None;
    }
}

impl Monster {
    /// 原 51F090 登记的身份与 51CC50 查找键。
    pub fn identity(&self) -> [u16; 2] {
        self.summon
            .as_ref()
            .map_or([MONSTER as u16, self.info.monster_unique_id], |s| {
                s.row.identity
            })
    }

    /// 7AC4A0 先压入技能行号，再提交普通攻击状态。站立和步行共用状态零。
    pub(super) fn state_packet(&self) -> SetStatePacket {
        let (state, arguments) = match self.state {
            State::Attack(i) => (CharacterState::NormalAttack, vec![i as i32]),
            State::Knockback(_) => (CharacterState::Knockback, self.reaction.arguments.clone()),
            State::Damage => (CharacterState::Damage, self.reaction.arguments.clone()),
            State::Sitting => (CharacterState::SittingMotion, vec![]),
            State::Down => (
                CharacterState::Dead,
                self.death.iter().map(|d| d.action).collect(),
            ),
            State::Waiting | State::Moving => (CharacterState::Standing, vec![]),
        };
        let [network_id, object_id] = self.identity();
        SetStatePacket {
            network_id,
            object_id,
            state: if self.summon.as_ref().is_some_and(|s| s.exiting) {
                summon::EXIT_STATE
            } else {
                state.native_code() as u8
            },
            arguments,
        }
    }

    /// 普通帧与交接前最后一次扣血共用 0C 的绝对值和差值。
    pub(super) fn hp_change(&self) -> Option<HpPacket> {
        (self.sync.hp != Some(self.hp)).then(|| HpPacket {
            identity: self.identity(),
            requested: self.hp,
            decrease: self.sync.hp.unwrap_or(self.data.hp) - self.hp,
        })
    }

    /// 运动、动作和生命分别沿用角色的 04、05、0C 正文。重新连通后先发原值。
    fn collect(
        &mut self,
        owner: [u16; 2],
        room: [u8; 2],
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let last = self.sync.motion;
        let mut velocity = [0.; 3];
        if self.state == State::Moving {
            velocity[..2].copy_from_slice(&self.walking_velocity);
        }
        let axes = self
            .reaction
            .axes
            .or_else(|| self.summon.as_ref().and_then(|s| s.launch));
        let motion = MotionPacket {
            object: self.identity(),
            owner,
            room,
            position: self.position,
            velocity: axes.map_or(velocity, |a| a.map(|v| v.velocity)),
            acceleration: axes.map_or([0; 3], |a| a.map(|v| v.acceleration)),
            remaining: axes.map_or([0; 3], |a| a.map(|v| v.acceleration_remaining_ms)),
            direction: self.right as u8,
        };
        // 先安装受击状态，再以 04 校正控制端实际抽出的速度和当前位置，交接时同样适用。
        let send_state = self.state_changed || last.is_none();
        if send_state && self.reaction.axes.is_some() {
            out.push(ObjectMessage::State(self.state_packet()).message()?);
        }
        motion.collect(&mut self.sync.motion, now, out);
        if send_state && self.reaction.axes.is_none() {
            out.push(ObjectMessage::State(self.state_packet()).message()?);
        }
        self.state_changed = false;
        if let Some(change) = self.hp_change() {
            out.push(change.message());
            self.sync.hp = Some(self.hp);
        }
        Ok(())
    }
    /// 切换远端动画不推进决策，生命达到零时等待频道确认后开门。
    fn receive(&mut self, map: &CNRDMap, message: ObjectMessage) -> Result<bool> {
        let now = self.last.unwrap_or(self.animation.frame_start_ms);
        match message {
            ObjectMessage::Motion(p) => {
                let [x, y, z] = p.position;
                ensure!(
                    (0.0..(map.columns() * 16) as f32).contains(&x)
                        && (0.0..(map.rows() * 12) as f32).contains(&y)
                        && (z == self.position[2]
                            || ((self.state == State::Damage
                                || self.summon.as_ref().is_some_and(|s| s.launch.is_some()))
                                && z >= 0.)),
                    "monster outside room"
                );
                if let Some(s) = &mut self.summon
                    && z == 0.
                    && p.velocity[2] <= 0.
                {
                    s.launch = None;
                }
                if let Some(axes) = self
                    .reaction
                    .axes
                    .as_mut()
                    .or_else(|| self.summon.as_mut().and_then(|s| s.launch.as_mut()))
                {
                    for (i, a) in axes.iter_mut().enumerate() {
                        a.position = p.position[i];
                        a.velocity = p.velocity[i];
                        a.acceleration = p.acceleration[i];
                        a.acceleration_remaining_ms = p.remaining[i];
                    }
                    self.reaction.runtime.max_height =
                        self.reaction.runtime.max_height.max(z as i32);
                }
                self.position = p.position;
                self.right = p.direction != 0;
                self.walking_velocity.copy_from_slice(&p.velocity[..2]);
                self.sync.motion = Some((p, now));
                if matches!(self.state, State::Waiting | State::Moving) {
                    self.switch(self.walk_state(), now)?;
                }
            }
            ObjectMessage::State(p) => {
                let next = if p.state == summon::EXIT_STATE && !self.is_map_monster() {
                    if let Some(s) = &mut self.summon {
                        s.exiting = true;
                    }
                    self.death = None;
                    State::Down
                } else {
                    match CharacterState::from_native(p.state.into()) {
                        CharacterState::Standing => self.walk_state(),
                        CharacterState::NormalAttack => {
                            let i = usize::try_from(
                                *p.arguments.first().context("missing monster attack")?,
                            )?;
                            ensure!(i < self.data.skills.len(), "unknown monster attack");
                            State::Attack(i)
                        }
                        CharacterState::Knockback => {
                            let Some(i @ 0..=1) = p.arguments.get(2).copied() else {
                                return Ok(false);
                            };
                            State::Knockback(i as usize)
                        }
                        CharacterState::Damage => State::Damage,
                        CharacterState::SittingMotion if self.data.sitting.is_some() => {
                            State::Sitting
                        }
                        CharacterState::Dead => State::Down,
                        _ => return Ok(false),
                    }
                };
                let resuming = std::mem::take(&mut self.sync.resuming);
                if self.hp > 0 {
                    if matches!(next, State::Knockback(_) | State::Damage) {
                        if !resuming || next != self.state || self.reaction.arguments != p.arguments
                        {
                            self.enter_reaction(next, p.arguments, now)?;
                        }
                        return Ok(true);
                    } else if !resuming || next != self.state {
                        self.switch(next, now)?;
                    }
                }
                if next == State::Down
                    && let Some(d) = &mut self.death
                    && let [action @ 0..=5] = p.arguments.as_slice()
                {
                    d.action = *action;
                    if *action == 0 {
                        d.finished = true;
                    }
                }
            }
            ObjectMessage::Hp(p) => {
                ensure!(
                    (0..=self.data.hp).contains(&p.requested),
                    "monster HP outside template"
                );
                if p.requested == 0 {
                    if self.is_map_monster() && self.hp > 0 {
                        self.sync.pending_death = Some(self.hp);
                    }
                    self.switch(State::Down, now)?;
                } else {
                    self.sync.pending_death = None;
                    if self.state == State::Down {
                        self.switch(State::Waiting, now)?;
                    }
                }
                self.hp = p.requested;
            }
            ObjectMessage::Destroy(_) if !self.is_map_monster() => {
                // 17 可以直接注销活体，也可能紧跟 05 和 0C 到达。后一种情况保留死亡特效时钟。
                let killed = self.hp == 0;
                self.confirm_death()?;
                if !killed {
                    self.death = None;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 当前项目的控制权交接策略。频道尚未接受击杀时不能虚构击杀者，也不能留下无法攻击的目标。
    pub(super) fn take_control(&mut self, now: i32) -> Result<()> {
        if self.acknowledged || self.killer.is_some() {
            return Ok(());
        }
        if let Some(hp) = self.sync.pending_death.take() {
            self.hp = hp;
        }
        if self.hp > 0 && self.state == State::Down {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }
    /// 站立状态按同步后的平面速度选取走路或待机动画。
    fn walk_state(&self) -> State {
        if self
            .sync
            .motion
            .is_some_and(|(p, _)| p.velocity[..2] != [0.; 2])
        {
            State::Moving
        } else {
            State::Waiting
        }
    }
}

impl Battle {
    /// 只接收当前队员的个人增量。怪物控制者可代报本队其他成员的对应计分项。
    pub fn receive_score(&mut self, sender: u16, delta: ScorePacket) -> bool {
        let members = &self.roster.members;
        sender != self.roster.local
            && members.contains(&Some(sender))
            && members.contains(&Some(delta.actor))
            && (sender == delta.actor
                || (delta.category == 3
                    && self.monsters.iter().any(|m| m.master() == Some(sender))))
            && self.score.receive(delta)
    }

    /// 换队长或恢复路由时撤销上一控制者的运动基准。
    pub fn reset_peer(&mut self) {
        let host = self.is_host();
        for m in &mut self.monsters {
            m.sync.reset();
            m.sync.resuming = m.last.is_some();
            m.control.changed = host && m.master().is_some();
        }
    }

    /// 攻击者广播实际接触框，只有怪物当前控制者对怪物发出位置、动作和 HP。
    pub fn collect_peer(
        &mut self,
        owner: [u16; 2],
        room: [u8; 2],
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        out.append(&mut self.summons.created);
        self.publish_masters(out)?;
        for hit in self.hits.drain(..) {
            out.push(ObjectMessage::Hit(hit).message()?);
        }
        for m in &mut self.monsters {
            m.objects.publish_removals(out)?;
        }
        out.append(&mut self.summons.removed);
        for m in &mut self.monsters {
            if m.master() == Some(owner[1]) && m.active() && !m.acknowledged {
                m.collect(owner, room, now, out)?;
            }
        }
        Ok(())
    }

    /// 51CC50 只返回本房间相同身份的上一条运动，房间与控制者由公共解码器核对。
    pub fn motion(&self, id: [u16; 2]) -> Option<MotionPacket> {
        self.monsters
            .iter()
            .find(|m| m.identity() == id)?
            .sync
            .motion
            .map(|v| v.0)
    }

    /// 角色和怪物共用对象分派与解码。未生成、已删除或友方对象不可被战斗报文修改。
    pub fn receive_object(
        &mut self,
        sender: u16,
        message: ObjectMessage,
        map: &CNRDMap,
    ) -> Result<bool> {
        if let ObjectMessage::Create(p) = message {
            return self.receive_throw(sender, p, map);
        }
        if let ObjectMessage::Destroy(id) = message
            && sender != self.roster.local
            && let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender))
            && id[0] == passive_network(seat as u8)
            && let Some(o) = self
                .monsters
                .iter_mut()
                .flat_map(|m| &mut m.objects.instances)
                .find(|o| !o.dead && o.peer_id == Some(id))
        {
            o.destroy()?;
            return Ok(true);
        }
        if let ObjectMessage::SetMaster { object, actor } = message {
            return Ok(self.receive_master(sender, object, actor));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == message.identity()
                && m.master() == Some(sender)
                && sender != self.roster.local
                && m.active()
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        m.receive(map, message)
    }

    /// 944433 按来源身份恢复本体或已同步的独立对象。伤害属性取自对应技能，不能从队友接收扣血值。
    pub fn receive_hit(&mut self, player: &mut PlayerCharacter, packet: HitPacket) -> Result<bool> {
        if self.has_object(packet.attacker) {
            let Some([0x111, sender]) = player.runtime.network_identity else {
                return Ok(false);
            };
            if sender == self.roster.local {
                return Ok(false);
            }
            let received =
                self.monster_hit(player, sender, &packet, player.runtime.resources.now_ms)?;
            self.received_hits += usize::from(received);
            return Ok(received);
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == packet.target && m.hostile && !m.acknowledged && m.hp > 0)
        else {
            return Ok(false);
        };
        let received = m.receive_attack(
            player,
            &packet,
            m.master() == Some(self.roster.local),
            &self.rules,
            &mut self.effects,
            None,
        )?;
        self.received_hits += usize::from(received);
        self.received_object_hits +=
            usize::from(received && Some(packet.attacker) != player.runtime.network_identity);
        Ok(received)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dnf_protocol::dungeon::{MapCreateInfo, StartMap};

    /// 从洛兰实际地图生成一只怪物和固定席位，测试走正式的对象注册和帧更新。
    fn fixture() -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let maps = MapCatalog::load(&pvf)?;
        let map_index = 3;
        let entry = &maps.maps[&map_index];
        let m = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: entry.map.dungeon.placement(0).unwrap().index.try_into()?,
            monster_level: 1,
            monster_type: 0,
            is_box_monster: 0,
            box_index: 0,
        };
        let room = Room {
            monster_difficulty: MonsterDifficulty::new(
                &dnf_pvf::town::dungeon::DungeonScript {
                    basis_level: Some(1),
                    ..Default::default()
                },
                0,
            )?,
            map_index,
            gates: vec![],
            start_area: None,
            collision: CNRDMap::load(&pvf, &entry.path, &entry.map)?,
            start: StartMap {
                position: [0; 2],
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    monsters: vec![m],
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        };
        let battle = Battle::load(&pvf, &maps, &room, false, 0)?;
        let group = dnf_protocol::party::Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(11), Some(22), None, None],
            leader: 0,
        };
        Ok((pvf, room, battle, group))
    }

    /// 本人与远端玩家走同一角色装载路径，按 111 和角色号参与候选查找。
    fn actor(pvf: &Archive, id: u16, pos: [i32; 3]) -> Result<PlayerCharacter> {
        let mut player = PlayerCharacter::load_job(pvf, 0, pos.map(|v| v as f32), 0, 0, 1, 0)?;
        player.runtime.network_identity = Some([0x111, id]);
        Ok(player)
    }

    /// 让两端通过真实 NUDPCore 可靠队列聚合并逐包解码。重复投递数据报不能生成第二组事件。
    fn transfer(sender: u8, packets: Vec<PeerMessage>) -> Result<Vec<PeerMessage>> {
        use dnf_protocol::nudp::{FLUSH_MS, NUDPCore};
        let target = 1 - sender;
        let mut from = NUDPCore::new(sender)?;
        let mut to = NUDPCore::new(target)?;
        from.register(target)?;
        to.register(sender)?;
        let mut datagrams = Vec::new();
        for p in &packets {
            datagrams.extend(from.send(target, &p.encode(), true, 0)?);
        }
        datagrams.extend(from.update(FLUSH_MS + 1)?.into_iter().map(|(_, d)| d));
        for data in datagrams {
            for _ in 0..2 {
                let ack = to.receive(sender, &data)?;
                from.receive(target, &ack)?;
            }
        }
        assert_eq!(from.pending(), 0);
        let received = to
            .drain()
            .map(|(_, p)| PeerMessage::decode(&p))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(packets, received);
        Ok(received)
    }

    /// 用 4FAC94 原指令写出的 16 运行完整包头、CRC、变长正文解码和编码。
    fn native_summon() -> Result<SummonPacket> {
        let raw: Vec<u8> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/summon.json"
        )))?;
        let message = PeerMessage::decode(&raw)?;
        assert_eq!((message.kind, message.opcode), (2, SUMMON_MONSTER));
        let mut packet = SummonPacket::decode_body(&message.body)?;
        assert_eq!(packet.message()?.encode(), raw);
        for len in 0..message.body.len() {
            assert!(SummonPacket::decode_body(&message.body[..len]).is_err());
        }
        assert_eq!(packet.monsters[0].parameters.unwrap().lifetime, 2000);
        assert_eq!(packet.monsters[0].data, [100, 0, 50, 0, 120, 0, 1, 4]);
        let mut extra = message.body.clone();
        extra.push(0);
        assert!(SummonPacket::decode_body(&extra).is_err());
        let original = packet.clone();
        packet.monsters[0].parameters = None;
        packet.monsters.push(original.monsters[0].clone());
        assert_eq!(SummonPacket::decode_body(&packet.message()?.body)?, packet);
        Ok(original)
    }

    /// 901 使用真实召唤技能属性表。以 502F70 原指令的十项输出核对基础资料和最终模板。
    #[test]
    fn summon_sandor_attributes() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        let expected: [i32; 10] = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/summon-attributes.json"
        )))?;
        let mut player = actor(&pvf, 11, [500, 180, 0])?;
        battle.install_control(11, Some(group), 0);
        let mut packet = native_summon()?;
        packet.inherited = 100;
        let row = &mut packet.monsters[0];
        row.index = 901;
        row.level = 19;
        row.parameters.as_mut().unwrap().skill_level = 6;
        let (_, doc) = Doc::load(&pvf, &Doc::paths(&pvf)?, row.index)?;
        let mut values = battle.tables.row(doc.ability_table()?, row.level.into())?;
        let rates =
            dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
                .summoned_monster_status_up_rate()?;
        summon::Growth {
            inherited: 100,
            rates: Some(rates),
            level: 6,
        }
        .apply(&doc, &mut values)?;
        health::apply_abilities(&doc, &mut values, false)?;
        assert_eq!(values[1..], expected);
        let mut base = row.clone();
        base.identity[1] = u16::MAX;
        base.parameters.as_mut().unwrap().skill_level = 1;
        packet.monsters.push(base);
        battle.summon(&pvf, &room.collision, &mut player, packet, 0)?;
        let m = &battle.monsters[1];
        assert_eq!(m.hp, expected[4]);
        assert_eq!(
            m.data.attacker.weapon_attack,
            [expected[6] as f32, expected[8] as f32]
        );
        assert_ne!(m.hp, battle.monsters[2].hp);
        Ok(())
    }

    /// 原八字节出场动作在空中换主时继续使用 04 的当前速度，而非重新应用最初高度。
    #[test]
    fn summon_launch_transfer() -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let mut local = actor(&pvf, 11, [500, 180, 0])?;
        let mut remote = actor(&pvf, 22, [170, 180, 0])?;
        let map = &room.collision;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let packet = native_summon()?;
        let id = host.summon(&pvf, map, &mut local, packet.clone(), 0)?[0];
        assert!(peer.receive_summon(&pvf, map, &local, packet, 0)?);
        for b in [&mut host, &mut peer] {
            b.monsters[0].confirm_death()?;
        }
        assert!(peer.receive_master(11, id, 11));
        for now in [0, 200, 500] {
            host.update(&mut local, map, now, &[&remote])?;
            peer.update(&mut remote, map, now, &[&local])?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in out.into_iter().filter(|p| p.opcode == MOTION) {
                let motion =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                assert!(peer.receive_object(11, motion, map)?);
            }
        }
        let z = peer.monsters[1].position()[2];
        assert!(z > 0 && peer.motion(id).unwrap().velocity[2] < 0.);
        assert!(peer.receive_master(11, id, 22));
        peer.update(&mut remote, map, 600, &[&local])?;
        assert!(peer.monsters[1].position()[2] < z);
        peer.update(&mut remote, map, 1000, &[&local])?;
        assert_eq!(peer.monsters[1].position()[2], 0);
        assert_eq!(peer.attack_owner(id), Some(11));
        Ok(())
    }

    /// 用真实 MOB 比较到期前后状态。与地图怪物同号时不能触发 42、等待 38 或影响门。
    #[test]
    fn summon_lifetime() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [500, 180, 0])?;
        let other = actor(&pvf, 22, [500, 180, 0])?;
        let map = &room.collision;
        let packet = native_summon()?;
        let mut invalid = packet.clone();
        invalid.monsters.push(invalid.monsters[0].clone());
        assert!(battle.summon(&pvf, map, &mut player, invalid, 0).is_err());
        assert_eq!(battle.monsters.len(), 1);
        let id = battle.summon(&pvf, map, &mut player, packet.clone(), 0)?[0];
        assert_eq!(id, [0xf000, 10000]);
        assert_eq!(battle.monsters[1].position(), [500, 180, 0]);
        assert_eq!(battle.monsters[1].source(), Some([0x111, 11]));
        assert_eq!(battle.monsters[1].inherited(), Some(0));
        assert!(!battle.receive_summon(&pvf, map, &other, packet.clone(), 0)?);
        battle.monsters[0].confirm_death()?;
        assert!(battle.open());
        assert!(battle.update(&mut player, map, 1999, &[&other])?.is_empty());
        assert_eq!(battle.monsters[1].master(), Some(11));
        assert!(battle.monsters[1].hp > 0);
        let mut out = Vec::new();
        battle.collect_peer([0x111, 11], [0; 2], 1999, &mut out)?;
        assert_eq!(out[0], packet.message()?);
        assert_eq!(out[1].opcode, SET_MASTER);
        out.clear();
        assert!(battle.update(&mut player, map, 2000, &[&other])?.is_empty());
        battle.collect_peer([0x111, 11], [0; 2], 2000, &mut out)?;
        assert_eq!(
            out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [SET_STATE, SET_HP, DESTROY_OBJECT]
        );
        assert_eq!(SetStatePacket::decode_body(&out[0].body)?.state, 13);
        assert_eq!(HpPacket::decode_body(&out[1].body)?.requested, 0);
        assert!(battle.monsters[1].acknowledged);
        assert_eq!(out[2], ObjectMessage::Destroy(id).message()?);
        for now in [2016, 2032] {
            assert!(battle.update(&mut player, map, now, &[&other])?.is_empty());
        }
        assert_eq!(battle.monsters.len(), 1);
        assert!(player.objects.summon_ids.contains(&id[1]));
        assert!(battle.summon(&pvf, map, &mut player, packet, 2048).is_err());
        assert!(battle.open());
        Ok(())
    }

    /// 16 在 06 后到。两层来源、断开与换主分别检查，父实例先移除时子实例继承根角色。
    #[test]
    fn summon_sources() -> Result<()> {
        let (pvf, room, mut battle, mut group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let owner = actor(&pvf, 11, [500, 180, 0])?;
        let mut local = actor(&pvf, 22, [500, 180, 0])?;
        let map = &room.collision;
        let mut packet = native_summon()?;
        let parent = packet.monsters[0].identity;
        assert!(!battle.receive_master(11, parent, 22));
        assert!(battle.receive_summon(&pvf, map, &owner, packet.clone(), 0)?);
        assert_eq!(battle.monsters[1].master(), Some(22));
        assert!(!battle.receive_summon(&pvf, map, &owner, packet.clone(), 0)?);
        packet.source = parent;
        packet.monsters[0].identity = [u16::MAX; 2];
        packet.monsters[0].parameters.as_mut().unwrap().lifetime = 0;
        let mut convert = packet.monsters[0].clone();
        convert.parameters.as_mut().unwrap().on_source_lost = 1;
        packet.monsters.push(convert);
        let ids = battle.summon(&pvf, map, &mut local, packet, 10)?;
        assert_ne!(ids[0], ids[1]);
        assert_eq!(ids[0][0], 0xf001);
        assert_eq!(battle.attack_owner(ids[0]), Some(11));
        battle.monsters[0].confirm_death()?;
        assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        assert!(!battle.receive_object(11, ObjectMessage::Destroy([0x211, 10000]), map)?);
        assert!(battle.receive_master(11, parent, 11));
        assert!(battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        battle.retire_summons(&mut local, &[&owner]);
        assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        assert!(!battle.receive_summon(&pvf, map, &owner, native_summon()?, 10)?);
        assert_eq!(battle.monsters[1].identity(), ids[0]);
        assert_eq!(battle.monsters[1].source(), Some([0x111, 11]));
        assert_eq!(battle.attack_owner(ids[0]), Some(11));
        assert!(battle.receive_master(11, ids[0], 22));
        group.members[0] = None;
        group.leader = 1;
        battle.retain_control(Some(group));
        assert_eq!(battle.monsters[1].master(), Some(22));
        assert_eq!(battle.attack_owner(ids[0]), None);
        assert_eq!(battle.monsters[2].team(), 0x65);
        assert!(battle.update(&mut local, map, 20, &[])?.is_empty());
        assert_eq!(battle.monsters[1].hp, 0);
        assert!(battle.monsters[2].hp > 0 && battle.open());
        Ok(())
    }

    /// 角色 11 召唤，22 控制，11 控制地图目标。使用 MOB 自身 ANI、ATK 和 AI 产生 13。
    #[test]
    fn summon_party_kill() -> Result<()> {
        summon_kill(1, 540)
    }

    /// 投石哥布林从 PTL 创建 OBJ 30001。命中来源必须是 15 的实例，归属仍为原召唤角色。
    #[test]
    fn summon_projectile_kill() -> Result<()> {
        summon_kill(2, 660)
    }

    /// 近身与投掷使用同一双端驱动、NUDP、受击判定与地图死亡队列。
    fn summon_kill(index: u16, target_x: i32) -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let mut owner = actor(&pvf, 11, [180, 180, 0])?;
        let mut controller = actor(&pvf, 22, [500, 180, 0])?;
        let map = &room.collision;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut packet = native_summon()?;
        packet.monsters[0].parameters.as_mut().unwrap().lifetime = 0;
        packet.monsters[0].index = index;
        packet.monsters[0].action = 0;
        let id = host.summon(&pvf, map, &mut owner, packet.clone(), 0)?[0];

        for b in [&mut host, &mut peer] {
            b.monsters[0].position = [target_x as f32, 180., 0.];
            b.monsters[0].hp = 1;
        }
        host.distribute(&owner, &[&controller], 0);
        assert_eq!(host.monsters[1].master(), Some(22));
        let mut outgoing = vec![];
        host.collect_peer([0x111, 11], [0; 2], 0, &mut outgoing)?;
        for msg in transfer(0, outgoing)? {
            if msg.opcode == SUMMON_MONSTER {
                assert!(peer.receive_summon(
                    &pvf,
                    map,
                    &owner,
                    SummonPacket::decode_body(&msg.body)?,
                    0
                )?);
            } else {
                let obj = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    .unwrap();
                assert!(peer.receive_object(11, obj, map)?);
            }
        }
        assert_eq!(peer.monsters[1].master(), Some(22));
        let mut hit = None;
        let mut shot = None;
        for now in (0..10000).step_by(16) {
            // 实际收包读取发送角色执行器的当前帧时钟，隔离测试也要推进该时钟。
            controller.runtime.resources.now_ms = now;
            assert!(
                peer.update(&mut controller, map, now, &[&owner])?
                    .is_empty()
            );
            let mut out = Vec::new();
            peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
            for msg in transfer(1, out)? {
                let obj = ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                    .unwrap();
                if let ObjectMessage::Hit(h) = obj {
                    assert_eq!(h.attacker, shot.unwrap_or(id));
                    assert_eq!(h.target, [0x211, 10000]);
                    assert!(!host.receive_hit(&mut owner, h.clone())?);
                    assert!(host.receive_hit(&mut controller, h.clone())?);
                    assert!(!host.receive_hit(&mut controller, h.clone())?);
                    hit = Some(now);
                } else {
                    if let ObjectMessage::Create(p) = &obj {
                        assert_eq!((p.index, p.owner), (30001, id));
                        shot = Some(p.identity);
                    }
                    if !matches!(obj, ObjectMessage::Destroy(_)) {
                        assert!(host.receive_object(22, obj, map)?);
                    } else {
                        host.receive_object(22, obj, map)?;
                    }
                }
            }
            if hit.is_some() {
                break;
            }
        }
        assert_eq!(shot.is_some(), index == 2);
        let now = hit.context("MOB AI produced no contact")?;
        assert_eq!(peer.monsters[0].hp, 1);
        assert_eq!(host.monsters[0].hp, 0);
        assert_eq!(host.monsters[0].master(), Some(11));
        // 50E979 到期前不能报告。原 50F605 生成的时长上限为 250 毫秒。
        assert!(
            host.update(&mut owner, map, now, &[&controller])?
                .is_empty()
        );
        let now = now + 250;
        let deaths = host.update(&mut owner, map, now, &[&controller])?;
        assert_eq!(deaths.len(), 1);
        assert_eq!((deaths[0].0.monster_unique_id, deaths[0].1), (10000, 11));
        assert!(
            host.update(&mut owner, map, now + 16, &[&controller])?
                .is_empty()
        );
        assert!(!host.open());
        host.monsters[0].confirm_death()?;
        assert!(host.open());
        Ok(())
    }

    /// 双领主只有最后一击启动终幕。收到 127 后只清除本人控制的地图敌人，保留装饰和真实召唤物。
    #[test]
    fn last_boss_sweep() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        let mut local = actor(&pvf, 11, [500, 180, 0])?;
        let mut info = battle.monsters[0].info.clone();
        for (uid, kind, hostile) in [
            (10001, 3, true),
            (10002, 3, true),
            (10003, 0, false),
            (10004, 0, true),
        ] {
            info.monster_unique_id = uid;
            info.monster_type = kind;
            let m = Monster::spawn(
                battle.monsters[0].data.clone(),
                info.clone(),
                [500, 180, 0],
                hostile,
                0,
            )?;
            battle.monsters.push(m);
        }
        battle.install_control(11, Some(group), 0);
        let summon = battle.summon(&pvf, &room.collision, &mut local, native_summon()?, 0)?[0];
        battle.monsters[4].set_master(Some(22), 0);
        battle.monsters[1].confirm_death()?;
        battle.boss_checked(10001, false)?;
        assert!(battle.final_strike(0).is_none());
        assert!(battle.monsters[0].hp > 0);
        battle.monsters[2].last = Some(5);
        battle.monsters[2].contact = Some([504, 180, 38]);
        battle.monsters[2].confirm_death()?;
        assert_eq!(battle.final_strike(5), Some([504, 180, 38]));
        assert!(battle.boss_checked(10000, true).is_err());
        battle.boss_checked(10002, true)?;
        assert_eq!(battle.monsters[0].killer, Some(u16::MAX));
        assert_eq!(battle.monsters[0].hp, 0);
        assert!(!battle.open());
        for m in &battle.monsters[3..] {
            assert!(m.hp > 0);
        }
        assert_eq!(battle.monsters[5].identity(), summon);
        let deaths = battle.update(&mut local, &room.collision, 300, &[])?;
        assert_eq!(deaths.len(), 1);
        assert_eq!(deaths[0].1, u16::MAX);
        battle.boss_checked(10002, true)?;
        assert!(
            battle
                .update(&mut local, &room.collision, 320, &[])?
                .is_empty()
        );
        Ok(())
    }

    /// 控制者可代报队友分数，空席、离队者和本机回送都不能再累计。
    #[test]
    fn review_score_seats() -> Result<()> {
        let (_, _, mut battle, mut group) = fixture()?;
        group.members[3] = Some(33);
        battle.install_control(22, Some(group), 0);
        let points = |actor| ScorePacket {
            actor,
            category: 3,
            amount: 1,
        };
        assert!(battle.receive_score(11, points(22)));
        assert!(battle.receive_score(11, points(33)));
        assert!(!battle.receive_score(11, points(44)));
        assert!(!battle.receive_score(33, points(22)));
        assert!(!battle.receive_score(22, points(22)));
        group.members[3] = None;
        battle.retain_control(Some(group));
        assert!(!battle.receive_score(11, points(33)));
        assert!(!battle.receive_score(33, points(33)));
        Ok(())
    }

    /// 非房主及已退出的控制者不能改写对象。已委派的怪物在换房主时保留归属。
    #[test]
    fn master_authority() -> Result<()> {
        let (_, room, mut battle, mut group) = fixture()?;
        group.members[2] = Some(33);
        battle.install_control(22, Some(group), 0);
        let map = &room.collision;
        let id = battle.monsters[0].identity();
        let assign = |actor| ObjectMessage::SetMaster { object: id, actor };
        assert!(!battle.receive_object(33, assign(33), map)?);
        assert!(!battle.receive_object(11, assign(44), map)?);
        assert!(!battle.receive_master(11, [id[0], id[1] + 1], 33));
        assert!(!battle.receive_master(11, [0x111, id[1]], 33));
        let full = battle.monsters[0].hp;
        let hp = |requested| {
            ObjectMessage::Hp(HpPacket {
                identity: id,
                requested,
                decrease: full - requested,
            })
        };
        assert!(battle.receive_object(11, hp(full - 1), map)?);
        battle.monsters[0].last = Some(32);
        battle.monsters[0].switch(State::Attack(0), 32)?;
        battle.monsters[0].consumed = true;
        assert!(battle.receive_object(11, assign(33), map)?);
        let resume = battle.monsters[0].state_packet();
        assert!(battle.receive_object(33, ObjectMessage::State(resume), map)?);
        assert!(battle.monsters[0].consumed);
        let repeat = battle.monsters[0].state_packet();
        assert!(battle.receive_object(33, ObjectMessage::State(repeat), map)?);
        assert!(!battle.monsters[0].consumed);
        assert!(!battle.receive_object(11, assign(33), map)?);
        assert!(!battle.receive_object(11, hp(0), map)?);
        let mut down = battle.monsters[0].state_packet();
        down.state = CharacterState::Dead.native_code() as u8;
        assert!(!battle.receive_object(11, ObjectMessage::State(down), map)?);
        assert_eq!(battle.monsters[0].hp, full - 1);
        assert_ne!(battle.monsters[0].state, State::Down);
        assert!(battle.receive_object(33, hp(full - 2), map)?);
        group.members[0] = None;
        group.leader = 1;
        assert!(battle.retain_control(Some(group)));
        assert_eq!(battle.monsters[0].master(), Some(33));
        assert!(!battle.receive_object(11, assign(22), map)?);
        assert!(battle.receive_object(33, hp(full - 3), map)?);
        group.members[2] = None;
        assert!(!battle.retain_control(Some(group)));
        assert_eq!(battle.monsters[0].master(), None);
        assert!(!battle.receive_object(33, hp(0), map)?);
        Ok(())
    }

    /// 13 产生击杀后同一批消息紧跟 06。保留致死时已确定的击杀者，只报告一次。
    #[test]
    fn death_at_transfer() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 22, [180, 60, 0])?;
        let id = battle.monsters[0].identity();
        assert!(battle.receive_master(11, id, 22));
        battle.monsters[0].hp = 0;
        battle.monsters[0].killer = Some(11);
        battle.monsters[0].switch(State::Down, 16)?;
        assert!(battle.receive_master(11, id, 11));
        assert!(
            battle
                .update(&mut local, &room.collision, 32, &[])?
                .is_empty()
        );
        let deaths = battle.update(&mut local, &room.collision, 266, &[])?;
        assert_eq!(deaths.len(), 1);
        assert_eq!((deaths[0].0.monster_unique_id, deaths[0].1), (id[1], 11));
        assert!(
            battle
                .update(&mut local, &room.collision, 282, &[])?
                .is_empty()
        );
        assert!(!battle.open());
        battle.monsters[0].confirm_death()?;
        assert!(!battle.receive_master(11, id, 22));
        assert!(battle.open());
        Ok(())
    }

    /// 原状态门、两秒检查周期、变更通知顺序与新控制者完整基准。
    #[test]
    fn master_timing() -> Result<()> {
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let p = battle.monsters[0].position();
        let local = actor(&pvf, 11, [p[0] + 100, p[1], 0])?;
        let remote = actor(&pvf, 22, p)?;
        let mut out = vec![];
        battle.distribute(&local, &[&remote], 1999);
        assert_eq!(battle.monsters[0].master(), Some(11));
        battle.monsters[0].state = State::Attack(0);
        battle.distribute(&local, &[&remote], 2000);
        assert_eq!(battle.monsters[0].master(), Some(11));
        battle.monsters[0].state = State::Waiting;
        // 模拟本帧选人前来自 13 的非致死扣血，不能被换主清空基准吞掉。
        battle.monsters[0].sync.hp = Some(battle.monsters[0].hp);
        battle.monsters[0].hp -= 1;
        battle.distribute(&local, &[&remote], 2000);
        assert_eq!(battle.monsters[0].master(), Some(22));
        battle.collect_peer([0x111, 11], [0; 2], 2000, &mut out)?;
        assert_eq!(
            out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [SET_HP, SET_MASTER]
        );
        let last = HpPacket::decode_body(&out[0].body)?;
        assert_eq!((last.requested, last.decrease), (battle.monsters[0].hp, 1));
        out.clear();
        battle.distribute(&local, &[], 3999);
        assert_eq!(battle.monsters[0].master(), Some(22));
        battle.distribute(&local, &[], 4000);
        battle.collect_peer([0x111, 11], [0; 2], 4000, &mut out)?;
        assert_eq!(
            out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [SET_MASTER, MOTION, SET_STATE, SET_HP]
        );
        out.clear();
        battle.distribute(&local, &[], 6000);
        battle.publish_masters(&mut out)?;
        assert!(out.is_empty());
        battle.distribute(&local, &[&remote], 6001);
        assert_eq!(battle.monsters[0].master(), Some(11));
        Ok(())
    }

    /// 状态 0 以移动倍率推进直行和斜行，状态 8 按攻击倍率播放，切换受击不能继承攻击速率。
    #[test]
    fn goblin_action_rates() -> Result<()> {
        let (_, room, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        let start = m.position();
        let [x, y, _] = start;
        assert!(m.follow(&room.collision, [x + 50, y, 0], 100)?);
        assert!((m.walking_velocity[0] - 42.9).abs() < 0.001);
        assert_eq!(m.position()[0], x + 4);
        assert!(m.follow(&room.collision, [x + 50, y + 20, 0], 100)?);
        assert!((m.walking_velocity[0] - 35.7).abs() < 0.001);
        assert!((m.walking_velocity[1] - 28.5).abs() < 0.001);
        m.switch(State::Attack(0), 200)?;
        assert_eq!(m.animation.speed_percent, 40.);
        m.switch(State::Knockback(0), 210)?;
        assert_eq!(m.animation.speed_percent, 100.);
        Ok(())
    }

    /// 洛兰 1 级哥布林使用真实恢复值。暂停结束才开始计时，连击切换主体并从本次命中重新计时。
    #[test]
    fn goblin_hit_recovery() -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        host.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        let attack = AttackInfo {
            hit_scale: 1.,
            hit_integer: 90,
            hit_attack_type: 0,
            ..Default::default()
        };
        let m = &mut host.monsters[0];
        m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
        let State::Knockback(i) = m.state else {
            panic!("missing knockback")
        };
        assert_eq!(m.reaction.runtime.knockback_duration_ms, 375);
        let pos = m.position();
        for now in [89, 90, 106] {
            host.update(&mut player, &room.collision, now, &[])?;
            let m = &host.monsters[0];
            assert_eq!(m.position() == pos, now <= 90);
            assert_eq!(m.state, State::Knockback(i));
        }
        let m = &mut host.monsters[0];
        m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 106)?;
        assert_eq!(m.state, State::Knockback(1 - i));
        for now in [196, 465, 570, 571] {
            host.update(&mut player, &room.collision, now, &[])?;
            let m = &host.monsters[0];
            assert_eq!(
                m.state,
                if now < 571 {
                    State::Knockback(1 - i)
                } else {
                    State::Waiting
                }
            );
            assert_eq!(m.reaction.axes.is_some(), now < 571);
            assert!(!host.open());
        }
        Ok(())
    }

    /// 原控制者在硬直中掉线，继任者沿 04 的实时位置、速度和剩余时间继续，不能重新开始 375 毫秒。
    #[test]
    fn goblin_takeover_during_hit() -> Result<()> {
        let (pvf, room, mut peer, group) = fixture()?;
        peer.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 22, [180, 60, 0])?;
        let map = &room.collision;
        let m = &mut peer.monsters[0];
        let id = m.identity();
        let pos = m.position;
        let mut motion = MotionPacket {
            object: id,
            owner: [0x111, 11],
            room: [0; 2],
            position: pos,
            velocity: [400., 0., 0.],
            acceleration: [-2666, 0, 0],
            remaining: [150, 0, 0],
            direction: 0,
        };
        let hit = || {
            ObjectMessage::State(SetStatePacket {
                network_id: id[0],
                object_id: id[1],
                state: 3,
                arguments: vec![0, 100, 0, 0, 0],
            })
        };
        assert!(peer.receive_object(11, hit(), map)?);
        assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
        peer.update(&mut local, map, 100, &[])?;
        motion.position[0] += 26.;
        motion.velocity[0] = 133.4;
        motion.remaining[0] = 50;
        assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
        peer.reset_peer();
        assert!(peer.receive_object(11, hit(), map)?);
        assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
        assert!(peer.retain_control(None));
        peer.update(&mut local, map, 150, &[])?;
        let m = &peer.monsters[0];
        assert_eq!(m.master(), Some(22));
        assert!(m.position[0] > motion.position[0]);
        assert_eq!(m.reaction.axes.unwrap()[0].velocity, 0.);
        peer.update(&mut local, map, 374, &[])?;
        assert_eq!(peer.monsters[0].state, State::Knockback(0));
        peer.update(&mut local, map, 375, &[])?;
        assert_eq!(peer.monsters[0].state, State::Waiting);
        Ok(())
    }

    /// 双端从真实洛兰地图加载。经过可靠报文的重复投递，站立受击、浮空、着地、起身都由原控制端推进。
    #[test]
    fn goblin_reaction_sync() -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 11, [180, 60, 0])?;
        let mut remote = actor(&pvf, 22, [170, 60, 0])?;
        let map = &room.collision;
        let mut airborne = false;
        let mut states = vec![];
        for now in (0..=4000).step_by(16) {
            if now == 0 || now == 400 {
                let attack = AttackInfo {
                    damage_reaction: if now == 0 { 1 } else { 2 },
                    hit_scale: 1.,
                    hit_attack_type: 0,
                    hit_integer: 0,
                    lift_up: 400,
                    ..Default::default()
                };
                host.monsters[0].apply_damage(
                    1,
                    Some(22),
                    &attack,
                    MovementDirection::Left,
                    0,
                    now,
                )?;
            }
            host.update(&mut local, map, now, &[&remote])?;
            peer.update(&mut remote, map, now, &[&local])?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                    continue;
                }
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                if let ObjectMessage::State(p) = &packet {
                    states.push(p.state);
                    if p.state == 3 || p.state == 4 {
                        assert_eq!(p.arguments.len(), 5);
                    }
                }
                assert!(peer.receive_object(11, packet, map)?);
            }
            let (a, b) = (&host.monsters[0], &peer.monsters[0]);
            assert_eq!(a.state, b.state, "{now}");
            assert_eq!(a.reaction.arguments, b.reaction.arguments);
            assert_eq!(a.hp, b.hp);
            airborne |= b.position()[2] > 0;
            if now > 400 && matches!(a.state, State::Waiting | State::Moving) {
                assert_eq!(b.position()[2], 0);
                break;
            }
        }
        assert!(airborne);
        assert!(states.starts_with(&[3, 0, 4]), "{states:?}");
        assert!(states.ends_with(&[1, 0]), "{states:?}");
        Ok(())
    }

    /// 05、0C 沿同一死亡时钟驱动一次尸块。频道 38 无论早晚到达都不能重新显示主体或再次发射。
    #[test]
    fn death_effect_once() -> Result<()> {
        for hp_first in [true, false] {
            let (pvf, room, mut battle, group) = fixture()?;
            battle.install_control(22, Some(group), 0);
            let map = &room.collision;
            let mut player = actor(&pvf, 22, [180, 60, 0])?;
            let identity = battle.monsters[0].identity();
            let hp = ObjectMessage::Hp(HpPacket {
                identity,
                requested: 0,
                decrease: battle.monsters[0].hp,
            });
            let state = ObjectMessage::State(SetStatePacket {
                network_id: identity[0],
                object_id: identity[1],
                state: CharacterState::Dead.native_code() as u8,
                arguments: vec![4],
            });
            let messages = if hp_first { [hp, state] } else { [state, hp] };
            for message in messages {
                assert!(battle.receive_object(11, message, map)?);
            }
            if hp_first {
                battle.monsters[0].confirm_death()?;
            }
            assert!(battle.monsters[0].visible());
            assert!(battle.update(&mut player, map, 250, &[])?.is_empty());
            assert_eq!(battle.death_effects.len(), 1);
            assert_eq!(battle.death_effects[0].action, 4);
            assert!(!battle.monsters[0].visible());
            assert_eq!(battle.open(), hp_first);
            battle.monsters[0].confirm_death()?;
            assert!(battle.open());
            assert!(battle.update(&mut player, map, 500, &[])?.is_empty());
            assert!(battle.death_effects.is_empty());
            assert!(!battle.monsters[0].visible());
        }
        Ok(())
    }

    /// 召唤物的零 HP 和 17 同一帧抵达，保留死亡时钟至首次到期。直接注销的活体立即清理。
    #[test]
    fn summon_death_and_destroy() -> Result<()> {
        for killed in [true, false] {
            let (pvf, room, mut battle, group) = fixture()?;
            let map = &room.collision;
            battle.install_control(22, Some(group), 0);
            let owner = actor(&pvf, 11, [500, 180, 0])?;
            let mut player = actor(&pvf, 22, [180, 60, 0])?;
            let packet = native_summon()?;
            let identity = packet.monsters[0].identity;
            assert!(battle.receive_summon(&pvf, map, &owner, packet, 0)?);
            assert!(battle.receive_master(11, identity, 11));
            let has_effect = battle.monsters[1].data.die_effect.is_some();
            if killed {
                let hp = ObjectMessage::Hp(HpPacket {
                    identity,
                    requested: 0,
                    decrease: battle.monsters[1].hp,
                });
                assert!(battle.receive_object(11, hp, map)?);
            }
            assert!(battle.receive_object(11, ObjectMessage::Destroy(identity), map)?);
            assert!(!battle.receive_object(11, ObjectMessage::Destroy(identity), map)?);
            for now in [32, 250, 500] {
                assert!(battle.update(&mut player, map, now, &[&owner])?.is_empty());
                assert_eq!(
                    battle.death_effects.len(),
                    usize::from(killed && has_effect && now == 250)
                );
                assert_eq!(battle.monsters.len(), 1 + usize::from(killed && now < 500));
            }
        }
        Ok(())
    }

    /// 频道与对等包分两条连接抵达。用洛兰的实际怪物验证两次零 HP、路由重建、换主和迟到的 38。
    #[test]
    fn take_over_during_death() -> Result<()> {
        let (pvf, room, mut battle, mut group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let identity = battle.monsters[0].identity();
        let remaining = battle.monsters[0].hp / 2;
        assert!(remaining > 0);
        let lethal = || {
            ObjectMessage::Hp(HpPacket {
                identity,
                requested: 0,
                decrease: remaining,
            })
        };
        assert!(battle.receive_object(
            11,
            ObjectMessage::Hp(HpPacket {
                identity,
                requested: remaining,
                decrease: remaining
            }),
            &room.collision
        )?);
        for _ in 0..2 {
            assert!(battle.receive_object(11, lethal(), &room.collision)?);
        }
        battle.reset_peer();
        assert_eq!(battle.monsters[0].hp, 0);
        assert!(!battle.open());
        let mut player = actor(&pvf, 22, [180, 60, 0])?;
        group.members[0] = None;
        group.leader = 1;
        assert!(battle.retain_control(Some(group)));
        assert_eq!(battle.monsters[0].master(), None);
        assert!(
            battle
                .update(&mut player, &room.collision, 32, &[])?
                .is_empty()
        );
        assert_eq!(battle.monsters[0].master(), Some(22));
        assert_eq!(battle.monsters[0].hp, remaining);
        assert_ne!(battle.monsters[0].state, State::Down);
        assert!(!battle.receive_object(11, lethal(), &room.collision)?);
        battle.monsters[0].confirm_death()?;
        battle.reset_peer();
        battle.monsters[0].take_control(64)?;
        assert_eq!(battle.monsters[0].hp, 0);
        assert!(battle.open());
        Ok(())
    }
}
