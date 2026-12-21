//! 4FAB70 直接召唤分支。地图行、席位域对象、直接来源和 +4C8 控制角色分别登记。
use super::*;
use crate::passive_object::PassiveObject;
use dnf_protocol::peer::MAP_OBJECT_NETWORK;
use crate::{
    character::movement::MovementAxisParameters,
    physics::{BASE_GRAVITY, MotionAxis, control::PhysicsControlState},
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{ObjectMessage, SummonMonster, SummonPacket, passive_network},
};
use std::collections::BTreeSet;

/// 50E1B0 与 50E418 的 MOB 强制退场。与角色同号的拾取动作没有关系。
pub(super) const EXIT_STATE: u8 = 0x0d;

#[derive(Default)]
pub(super) struct Registry {
    pub(super) created: Vec<PeerMessage>,
    pub(super) removed: Vec<PeerMessage>,
    pub(super) retired: BTreeSet<[u16; 2]>,
    pending: BTreeMap<[u16; 2], u16>,
    pub(super) shots: BTreeSet<[u16; 2]>,
    pub(super) impacts:BTreeMap<[u16;2],super::vehicle::Impact>,
}

pub(super) struct Summon {
    pub(super) row: SummonMonster,
    pub(super) source: Option<[u16; 2]>,
    team: u16,
    inherited: i16,
    born: i32,
    pub(super) launch: Option<[MotionAxis; 3]>,
    pub(super) exiting: bool,
}

/// 51E7F0 召唤和投掷在创建角色的同一对象空间取号，FFFF 保留为请求自动分配的哨兵。
pub(super) fn allocate(player: &mut PlayerCharacter, used: &BTreeSet<u16>) -> Result<u16> {
    let damage = &mut player.runtime.damage;
    let start = next_time_random(None, &mut damage.random.borrow_mut(), &mut damage.clock)
        % u32::from(u16::MAX);
    (0..u32::from(u16::MAX))
        .map(|n| ((start + n) % u32::from(u16::MAX)) as u16)
        .find(|id| {
            !used.contains(id)
                && !player.objects.summon_ids.contains(id)
                && !player.objects.reserved_summons.contains(id)
                && !player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.local_identity()[1] == *id)
        })
        .context("summon id space exhausted")
}

impl Monster {
    /// 原 51CC50 以双标识查找。保留地图行既有受击历史键，席位域必须区分不同玩家。
    pub(super) fn hit_key(&self) -> u32 {
        let [domain, uid] = self.identity();
        if self.is_map_monster() {
            uid.into()
        } else {
            (u32::from(domain) << 16) | u32::from(uid)
        }
    }
    /// 只有地图生成记录能匹配频道 38、开门、掉落和领主检查。
    pub fn is_map_monster(&self) -> bool {
        self.summon.is_none()
    }
    /// 友方召唤物仍需推进 AI，地图装饰物继续仅播放动画。
    pub(super) fn active(&self) -> bool {
        self.hostile || self.summon.is_some()
    }
    /// 4954EE → +1CC → 43E3E0 写普通敌方队伍 100。席位域召唤物继续使用通知中的队伍。
    pub fn team(&self) -> u16 {
        self.summon.as_ref().map_or(if self.hostile { 100 } else { 0 }, |s| s.team)
    }
    /// +37C 返回直接来源，不能从控制席位反推。
    pub fn source(&self) -> Option<[u16; 2]> {
        self.summon.as_ref()?.source
    }
    /// 500AE0 保存有符号继承值，不能把它当作倒计时。
    pub fn inherited(&self) -> Option<i16> {
        self.summon.as_ref().map(|s| s.inherited)
    }

    /// 50E0CE 和 50E1B8 的主动退场由控制端执行。出招、受击期间保留原状态门。
    pub(super) fn check_lifetime(&mut self, now: i32) -> Result<()> {
        let Some(s) = &self.summon else { return Ok(()) };
        let Some(p) = s.row.parameters else {
            return Ok(());
        };
        let expired = p.lifetime != 0
            && now.wrapping_sub(s.born) >= p.lifetime
            && matches!(self.state_packet().state, 0..=3 | 9);
        if self.hp > 0 && (expired || (s.source.is_none() && p.on_source_lost == 2)) {
            if let Some(s) = &mut self.summon {
                s.exiting = true;
                s.launch = None;
            }
            self.hp = 0;
            self.switch(State::Down, now)?;
        }
        Ok(())
    }
}

impl Battle {
    /// 6BE180 → 4FAC94 和 945597 使用同一 MOB 工厂。阵已经发布 16，不能二次发包或重取号。
    pub fn install_equipment_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        room: &Room,
        catalog: &dnf_pvf::equipment::Catalog,
        rules: &crate::character::equipment::EquipmentRules,
        summons: &mut crate::character::equipment_effects::summon::Summons,
        actors: &[crate::character::equipment_effects::AuraActor],
        local: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        for a in &mut self.apcs {
            if let Some((p, _)) = a.summoned {
                if a.acknowledged { continue; }
                let present = self.roster.members.contains(&Some(p.source[1]))
                    && (local.runtime.network_identity != Some(p.source) || !local.runtime.hp.dead);
                let control = a.player.runtime.controlling;
                if control && !a.unsummoning() && a.summon_finished(present, now)
                    && a.begin_unsummon(now)? {
                    let [network_id, object_id] = a.identity();
                    a.outgoing.push(ObjectMessage::State(dnf_protocol::peer::SetStatePacket {
                        network_id, object_id, state: Apc::UNSUMMON_STATE, arguments: vec![],
                    }).message()?);
                }
                if a.update_unsummon(now)? || (control && a.death_finished(now)?) {
                    a.acknowledged = true;
                    self.summons.retired.insert(a.identity());
                    self.summons.removed.push(ObjectMessage::Destroy(a.identity()).message()?);
                }
            }
        }
        summons.0.retain(|s| !s.in_battle || match s.kind {
            dnf_pvf::summon::Kind::Monster => self.monsters.iter().any(|m|
                Some(m.identity()) == s.network && !m.acknowledged && m.hp > 0),
            dnf_pvf::summon::Kind::Apc => self.apcs.iter().any(|a|
                Some(a.identity()) == s.network && !a.acknowledged),
        });
        for s in &mut summons.0 {
            // AEBD44、AF1874 由角色直接召唤时也经同一工厂。地图和 OBJ 来源不能冒用控制席。
            if !s.equipment && (self.roster.groups.is_none() || s.map_source || s.summoner() != s.owner) {
                continue;
            }
            let Some(packet) = s.battle_creation()? else { continue };
            let [domain, sender] = packet.source;
            if domain != 0x111 || self.roster.group(sender) != Some(packet.team) {
                if !s.equipment {
                    continue;
                }
                s.dead = true;
                continue;
            }
            match packet.actor {
                dnf_protocol::peer::SummonActor::Monster(_) => {
                    if !self.create_summons(pvf, map, sender, packet.monster_packet()?, now, None)? {
                        s.dead = true;
                        continue;
                    }
                }
                dnf_protocol::peer::SummonActor::Apc => {
                    if self.has_object(packet.identity) || self.summons.retired.contains(&packet.identity)
                        || self.roster.members.contains(&Some(packet.identity[1])) {
                        s.dead = true;
                        continue;
                    }
                    let mut a = Apc::from_summon(pvf, catalog, rules, room, &s.document.path, packet, now)?;
                    if self.roster.groups.is_some() {
                        a.player.enter_pvp(pvf)?;
                        a.player.runtime.pvp_group = Some(a.team);
                        a.player.skill_environment.modifier.mode = 4;
                        a.player.runtime.resources.statuses.mode = 4;
                    }
                    // 945336..9453AB 在两端按新角色的 +B8 检查地面，失败才回到直接来源。
                    let r = &mut a.player.runtime;
                    let mut foot = r.collision_footprint();
                    foot.team = i32::from(a.team);
                    if let Some([x, y]) = map.character_spawn_position(foot, r.floating_height)
                        .or_else(|| actors.iter().find(|p| p.identity == packet.source)
                            .map(|p| [p.position[0], p.position[1]]))
                    {
                        r.physics.axes[0].position = x as f32;
                        r.physics.axes[1].position = y as f32;
                    }
                    s.position = r.position();
                    a.control(sender, self.local_actor());
                    self.apcs.push(a);
                }
            }
            if sender == self.local_actor() {
                local.objects.summon_ids.insert(packet.identity[1]);
            }
            s.in_battle = true;
        }
        summons.0.retain(|s| !s.equipment || !s.dead);
        Ok(())
    }

    /// 最后一名 APC 的淡出先移除本体再发送 17。对象表已空时仍须交付本帧的创建和回收。
    pub fn has_summon_work(&self) -> bool {
        !self.monsters.is_empty()
            || !self.apcs.is_empty()
            || !self.summons.created.is_empty()
            || !self.summons.removed.is_empty()
    }

    /// 单人房不收集战斗广播，仍要把角色域的退场交给频道注销。
    pub fn drain_solo_removals(&mut self, out: &mut Vec<PeerMessage>) {
        out.extend(self.summons.removed.drain(..).filter(|p| p.destroyed_apc().is_some()));
    }

    /// 退场后同步移除客户端对应的角色外观，保留房间内已用编号。
    pub fn retired_equipment_apc(&self, index: usize) -> bool {
        self.apcs[index].summoned.is_some() && self.apcs[index].acknowledged
    }

    /// 7AE9D0 从直接来源逐层回到角色。每个来源在创建时必须已经存在，查找仍设深度上界。
    pub fn attack_owner(&self, mut id: [u16; 2]) -> Option<u16> {
        for _ in 0..=self.monsters.len() {
            if id[0] == 0x111 {
                // 501654 经 +2BC 取得 APC 本人，不能把控制席位当成击杀人。
                return (self.roster.members.contains(&Some(id[1]))
                    || self.apcs.iter().any(|a| a.identity() == id && !a.acknowledged))
                    .then_some(id[1]);
            }
            id = self
                .monsters
                .iter()
                .find(|m| m.identity() == id)?
                .source()?;
        }
        None
    }

    /// 51E7F0 在创建者的席位域内从随机起点查找可用号。整个批次通过检查后才对外可见。
    pub fn summon(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        packet: SummonPacket,
        now: i32,
    ) -> Result<Vec<[u16; 2]>> {
        self.summon_from(pvf, map, player, packet, now, None)
    }

    /// 6297A0、62F670 的 +94C 列表在对象移除后减员，死亡动作未完成时仍占名额。
    fn source_count(&self, source: [u16; 2]) -> usize {
        self.monsters.iter().filter(|m| !m.acknowledged && m.source() == Some(source)).count()
    }

    /// 机关与角色共用 51E7F0 的席位编号，16 的来源仍记录 MAP 实例。
    pub fn update_map_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        world: &mut ObjectWorld,
        now: i32,
    ) -> Result<bool> {
        let mut created = false;
        for o in &mut world.instances {
            if o.is_bound_seal()
                && o.seal_update(self.source_count(o.local_identity()), now)?
                && !self.hell_waves.is_empty()
                && self.monsters.iter().all(|m| !m.hostile || m.acknowledged)
                && self.apcs.iter().all(|a| !a.hostile() || a.acknowledged)
                && let Some((_, (mut monsters, mut apcs))) = self.hell_waves.pop_first()
            {
                for m in &mut monsters {
                    m.set_master(Some(self.roster.host), now);
                }
                for a in &mut apcs {
                    a.control(self.roster.host, self.roster.local);
                }
                self.score.spawn(monsters.len() + apcs.len());
                self.monsters.extend(monsters);
                self.apcs.extend(apcs);
                created = true;
            }
            while let Some(packet) =
                o.next_map_summon(map, now, self.summon_basis, |id| self.source_count(id))?
            {
                self.summon_from(pvf, map, player, packet, now, Some(o))?;
                created = true;
            }
        }
        Ok(created)
    }

    /// 普通召唤和 MAP 召唤只在直接来源不同，分配、生成和发送共用一次事务。
    fn summon_from(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        mut packet: SummonPacket,
        now: i32,
        source: Option<&mut PassiveObject>,
    ) -> Result<Vec<[u16; 2]>> {
        let local = self.local_actor();
        ensure!(
            player.runtime.network_identity == Some([0x111, local]),
            "wrong summon actor"
        );
        let seat = self
            .roster
            .members
            .iter()
            .position(|a| *a == Some(local))
            .context("missing summon seat")?;
        let network = passive_network(seat as u8);
        let mut used: BTreeSet<_> = player
            .objects
            .instances
            .iter()
            .map(|o| o.local_identity()[1])
            .collect();
        used.extend(
            self.summons
                .retired
                .iter()
                .filter(|id| id[0] == network)
                .map(|id| id[1]),
        );
        used.extend(
            self.monsters
                .iter()
                .map(Monster::identity)
                .filter(|id| id[0] == network)
                .map(|id| id[1]),
        );
        used.extend(&player.objects.summon_ids);
        used.extend(&player.objects.reserved_summons);
        for m in &mut packet.monsters {
            if m.identity[1] == u16::MAX {
                let uid = allocate(player, &used)?;
                m.identity = [network, uid];
            }
            ensure!(
                m.identity[0] == network && used.insert(m.identity[1]),
                "duplicate summon identity"
            );
        }
        let msg = packet.message()?;
        let ids: Vec<_> = packet.monsters.iter().map(|m| m.identity).collect();
        ensure!(
            self.create_summons(pvf, map, local, packet, now, source)?,
            "invalid summon request"
        );
        player.objects.summon_ids.extend(ids.iter().map(|id| id[1]));
        if self.roster.members.iter().flatten().count() > 1 {
            self.summons.created.push(msg);
        }
        Ok(ids)
    }

    /// 945597 远端与本地共用工厂。15 和 16 不能覆盖对方已登记的实例。
    pub fn receive_summon(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &PlayerCharacter,
        packet: SummonPacket,
        now: i32,
    ) -> Result<bool> {
        let Some([0x111, sender]) = player.runtime.network_identity else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || packet.monsters.iter().any(|m| {
                player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.peer_id == Some(m.identity))
            })
        {
            return Ok(false);
        }
        self.create_summons(pvf, map, sender, packet, now, None)
    }

    /// 945597 的特殊来源还需查当房机关表，不能以房主身份冒充已退场的 MAP 行。
    pub fn receive_map_summon(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &PlayerCharacter,
        world: &mut ObjectWorld,
        packet: SummonPacket,
        now: i32,
    ) -> Result<bool> {
        let Some([0x111, sender]) = player.runtime.network_identity else { return Ok(false); };
        if sender == self.local_actor() || packet.source[0] != MAP_OBJECT_NETWORK
            || packet.monsters.iter().any(|m| player.objects.instances.iter().any(|o| o.peer_id == Some(m.identity)))
        {
            return Ok(false);
        }
        let source = world.instances.iter_mut().find(|o| o.peer_id == Some(packet.source));
        self.create_summons(pvf, map, sender, packet, now, source)
    }

    /// 945796 → 7C22C0、501590、500AE0、51F090。普通召唤没有频道预留的 211 地图行。
    fn create_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        sender: u16,
        p: SummonPacket,
        now: i32,
        mut source: Option<&mut PassiveObject>,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        if p.channel || p.monsters.is_empty() {
            return Ok(false);
        }
        if p.source[0] == MAP_OBJECT_NETWORK {
            let Some(o) = source.as_deref() else {
                return Ok(false);
            };
            if sender != self.host_actor()
                || self.source_count(p.source) >= o.map_summon_limit()
                || !o.accepts_map_summon(&p, self.summon_basis)?
            {
                return Ok(false);
            }
        } else if p.source == [0x111, sender] {
            if self.roster.group(sender) != Some(p.team) {
                return Ok(false);
            }
        } else if let Some(a)=self.apcs.iter().find(|a|a.identity()==p.source){
            if !a.permits_summon(sender,&p){return Ok(false);}
        } else if !self.monsters.iter().any(|m| {
            m.identity() == p.source
                && m.master() == Some(sender)
                && m.hp > 0
                && m.team() == p.team
                && m.active()
        }) {
            return Ok(false);
        }
        let mut seen = BTreeSet::new();
        for m in &p.monsters {
            let [x, y, _] = m.position.map(i32::from);
            if m.identity[0] != passive_network(seat as u8)
                || m.identity[1] == u16::MAX
                || m.direction > 1
                || !(0..map.columns() as i32 * 16).contains(&x)
                || !(0..map.rows() as i32 * 12).contains(&y)
                || !seen.insert(m.identity)
                || self.summons.retired.contains(&m.identity)
                || self.has_object(m.identity)
            {
                return Ok(false);
            }
        }
        // 4FC542…4FC5A0 对 211 优先取召唤怪物倍率第二列；否则继承所属角色的 +AF8。
        let owner_rate = self.apcs.iter().find(|a| a.identity() == p.source).map(|a| {
            let profile = &a.ai.scripts.character.profile;
            profile.summon_rates.first().map_or(a.player.runtime.attack_damage_rate, |row| row[1])
        });
        let paths = Doc::paths(pvf)?;
        let rates = if p.inherited != 0 {
            Some(
                dnf_pvf::parameter::EtcParameterDocument::parse(
                    &pvf.read("etc/etcparameter.etc")?,
                )?
                .summoned_monster_status_up_rate()?,
            )
        } else {
            None
        };
        let mut cache = BTreeMap::new();
        let mut batch = Vec::new();
        for row in p.monsters {
            let info = MapMonster {
                monster_index: row.index,
                monster_level: row.level.max(1),
                monster_unique_id: row.identity[1],
                prefix: 0,
                list_index: 0,
                monster_type: 0,
                is_box_monster: 0,
                box_index: 0,
            };
            let level = row.parameters.map_or(0, |v| v.skill_level);
            let key = (info.monster_index, info.monster_level, level);
            if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(key) {
                let mut template = Template::load(
                    pvf,
                    &paths,
                    &info,
                    &self.tables,
                    &self.monster_resources,
                    Origin::Summon(Growth {
                        inherited: p.inherited,
                        rates,
                        level,
                    }, self.ai_difficulty),
                )?;
                if let Some(rate) = owner_rate {
                    template.attacker.final_damage_multiplier = rate;
                }
                slot.insert(Arc::new(template));
            }
            let mut m = Monster::spawn(
                cache[&key].clone(),
                info,
                row.position.map(i32::from),
                p.team != self.roster.group(self.roster.local).unwrap_or(0),
                now,
            )?;
            m.right = row.direction != 0;
            m.apply_summon_height();
            m.summon = Some(Summon {
                launch: launch(&row, m.data.floating_height)?,
                exiting: false,
                row,
                source: Some(p.source),
                team: p.team,
                inherited: p.inherited,
                born: now,
            });
            batch.push(m);
        }
        for mut m in batch {
            if let Some(o) = source.as_deref_mut() {
                o.register_map_summon(
                    &mut m.passage,
                    &m.summon.as_ref().context("missing summon row")?.row,
                    now,
                )?;
            }
            if let Some(actor) = self.summons.pending.remove(&m.identity())
                && self.roster.members.contains(&Some(actor))
            {
                m.set_master(Some(actor), now);
            }
            self.monsters.push(m);
        }
        Ok(true)
    }

    /// 房主的 06 与其他创建者的 16 可能跨连接乱序，未创建前不允许任何HP或动作写入。
    pub(super) fn defer_summon_master(&mut self, id: [u16; 2], actor: u16) {
        if self
            .roster
            .members
            .iter()
            .enumerate()
            .any(|(i, a)| a.is_some() && id[0] == passive_network(i as u8))
            && !self.summons.retired.contains(&id)
            && !self.monsters.iter().any(|m| m.identity() == id)
        {
            self.summons.pending.insert(id, actor);
        }
    }

    /// 505D99 直接来源被移除时继承上级。角色消失或死亡时清除引用，绝不改写仍在线的控制角色。
    fn detach(&mut self, id: [u16; 2], parent: Option<[u16; 2]>) {
        for m in &mut self.monsters {
            if let Some(s) = &mut m.summon
                && s.source == Some(id)
            {
                s.source = parent;
                if parent.is_none() && s.row.parameters.is_some_and(|p| p.on_source_lost == 1) {
                    s.team = 0x65;
                    m.hostile = true;
                }
            }
        }
    }

    /// 离线角色无法继续承担归属，已离开的席位不再参与迟到的分配。
    pub(super) fn drop_missing_sources(&mut self) {
        let members = self.roster.members;
        self.summons
            .pending
            .retain(|_, a| members.contains(&Some(*a)));
        let lost: BTreeSet<_> = self
            .monsters
            .iter()
            .filter_map(Monster::source)
            .filter(|id| id[0] == 0x111 && !members.contains(&Some(id[1])) && !self.apcs.iter().any(|a|a.identity()==*id&&!a.acknowledged))
            .collect();
        for id in lost {
            self.detach(id, None);
        }
    }

    /// 原 50E0AC 的来源死亡检查及 9459A1 对象注销。注销时释放模板与投掷物。
    pub(super) fn retire_summons(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
    ) {
        self.summons.shots.retain(|id| {
            let alive = self.apcs.iter().any(|a|!a.acknowledged && a.player.objects.instances
                .iter().any(|o| !o.dead && o.peer_id==Some(*id))) || self.monsters.iter().any(|m| {
                m.objects
                    .instances
                    .iter()
                    .any(|o| !o.dead && o.peer_id == Some(*id))
            });
            if !alive {
                player.objects.summon_ids.remove(&id[1]);
            }
            alive
        });
        if !self.monsters.iter().any(|m| m.summon.is_some()) {
            return;
        }
        let lost:Vec<_>=self.apcs.iter().filter(|a|a.acknowledged||a.player.runtime.hp.dead).map(Apc::identity).collect();
        for id in lost{self.detach(id,None);}
        for actor in std::iter::once(&*player).chain(others.iter().copied()) {
            if actor.runtime.hp.dead
                && let Some(id) = actor.runtime.network_identity
            {
                self.detach(id, None);
            }
        }
        let gone: Vec<_> = self
            .monsters
            .iter()
            .filter(|m| m.acknowledged && m.death_ready())
            .map(Monster::identity)
            .collect();
        for id in gone {
            let Some(i) = self.monsters.iter().position(|m| m.identity() == id) else {
                continue;
            };
            self.detach(id, self.monsters[i].source());
            if !self.monsters[i].is_map_monster() && !self.monsters[i].objects.instances.iter().any(|o| !o.dead) {
                self.monsters.remove(i);
                // 与接收端的注销记录同步保留本机号，换房后才允许 15 复用，避免迟到的 17 误删。
                self.summons.retired.insert(id);
            }
        }
    }

    /// 50B970 未置 +2CF8 的对象由 50BE20 发送 17，不生成频道击杀或等待通知 38。
    pub(super) fn finish_summons(&mut self) -> Result<()> {
        for m in &mut self.monsters {
            if !m.is_map_monster()
                && m.hp == 0
                && m.death_ready()
                && !m.acknowledged
                && m.master() == Some(self.roster.local)
            {
                if self.roster.members.iter().flatten().count() > 1 {
                    self.summons
                        .removed
                        .push(ObjectMessage::State(m.state_packet()).message()?);
                    if let Some(hp) = m.hp_change() {
                        self.summons.removed.push(hp.message());
                    }
                    self.summons
                        .removed
                        .push(ObjectMessage::Destroy(m.identity()).message()?);
                }
                m.acknowledged = true;
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 房间对象查找同时覆盖 MOB 和它实际发出的投掷物。席位只提供命名空间，不表示对象种类。
    pub fn has_object(&self, id: [u16; 2]) -> bool {
        self.apcs.iter().any(|a|a.owns(id)) || self.monsters.iter().any(|m| {
            m.identity() == id || m.objects.instances.iter().any(|o| o.peer_id == Some(id))
        })
    }
    /// 93B820 和 944CEE 的直线投掷只接受当前 MOB 已声明的 OBJ 和 PTL。
    pub(super) fn receive_throw(
        &mut self,
        sender: u16,
        p: dnf_protocol::peer::PassiveObjectPacket,
        map: &CNRDMap,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        let [x, y, _] = p.motion.position;
        if sender == self.roster.local
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || !(0..map.columns() as i32 * 16).contains(&x)
            || !(0..map.rows() as i32 * 12).contains(&y)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            !m.is_map_monster() && m.identity() == p.owner && m.hp > 0 && m.master() == Some(sender)
        }) else {
            return Ok(false);
        };
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        // 该次攻击每个槽最多收到一次，不能用第一颗投掷物的标记屏蔽后续不同的运动包。
        let attack = m.attack_values();
        let mut selected = None;
        for (t, used) in m.data.skills[i].throws.iter().zip(&mut m.thrown) {
            if !*used && t.object.packet(p.owner, p.identity, p.motion.position, p.motion.right)? == p {
                selected = Some((t, used));
                break;
            }
        }
        let Some((t, used)) = selected else { return Ok(false) };
        let now = m.last.unwrap_or(m.animation.frame_start_ms);
        let o = t.object.fire(
            &mut m.objects,
            now,
            p.motion.position,
            p.motion.right,
            t.life,
            [0; 2],
        )?;
        o.inherit_monster(&attack);
        o.peer_id = Some(p.identity);
        *used = true;
        Ok(true)
    }
}

impl Monster {
    /// 原图怪物的本地投掷保持原路径，召唤者一侧只让实际控制者发射一次并分配公共实例号。
    pub(super) fn throw_at(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        i: usize,
        now: i32,
        frame: usize,
    ) -> Result<()> {
        let owner = self.identity();
        let native = self.data.native.is_some();
        let summon = !self.is_map_monster() || native;
        if summon && !party.controller {
            return Ok(());
        }
        // 83832C 只比较当前帧，跨过第六帧不会补发。
        let eye = self.info.monster_index == 211 && self.data.skills[i].index == 2;
        if eye && frame != 6 {
            return Ok(());
        }
        // 8336A0 只在帧号等于 1 的首次回调抽取一次。833A50 低于 30 时追加两个角度。
        if zealot::believer(self.info.monster_index) && matches!(self.data.skills[i].index, 1 | 2) {
            if frame != 1 || self.thrown.first() == Some(&true) {
                return Ok(());
            }
            if matches!(self.info.monster_index, 50009 | 56414)
                && player.runtime.damage.random_value() % 100 >= 30
            {
                self.thrown.iter_mut().skip(1).for_each(|used| *used = true);
            }
        }
        if !self.data.skills[i].throws.iter().zip(&self.thrown)
            .any(|(t, used)| !used && frame > t.after_frame) {
            return Ok(());
        }
        let origin = self.position();
        let attack = self.attack_values();
        for (t, used) in self.data.skills[i].throws.iter().zip(&mut self.thrown) {
            if *used || frame <= t.after_frame {
                continue;
            }
            let [x, y, z] = t.offset;
            let x = if eye && self.right { 40 } else { x };
            let p = [
                origin[0] + if self.right { x } else { -x },
                origin[1] + y,
                origin[2] + z,
            ];
            let o = t.object.fire(
                &mut self.objects,
                now,
                p,
                self.right,
                t.life,
                [i32::from(t.yaw), 0],
            )?;
            if let Some(level)=self.data.attack_motion.eye_level.filter(|_|eye) {
                o.level=level;
            }
            o.inherit_monster(&attack);
            if summon {
                let uid = allocate(player, &BTreeSet::new())?;
                let id = [passive_network(party.seat), uid];

                o.peer_id = Some(id);
                player.objects.summon_ids.insert(uid);
                self.objects.published.insert(id);
                party.summons.shots.insert(id);
                if !party.others.is_empty() {
                    let message = if native {
                        let packet = dnf_protocol::peer::PassiveObjectPacket {
                            owner,
                            identity: id,
                            secondary: [u16::MAX, 0],
                            index: t.object.definition.index.try_into()?,
                            parameter: 0,
                            data: vec![],
                            motion: t.object.movement(p, self.right, t.yaw)?,
                        };
                        PeerMessage {
                            kind: 2,
                            opcode: dnf_protocol::peer::CREATE_PASSIVE_OBJECT,
                            body: packet.encode_particle()?,
                        }
                    } else {
                        ObjectMessage::Create(t.object.packet(owner, id, p, self.right)?)
                            .message()?
                    };
                    party.summons.created.push(message);
                }
            }
            *used = true;
        }
        Ok(())
    }
}

/// 9458F0、500BB0 和 500C50。缓存的三轴只有首个控制者推进，换主使用收到的运动基准。
fn launch(row: &SummonMonster, floating_height: i32) -> Result<Option<[MotionAxis; 3]>> {
    // 9458E8 查 +210 的浮空类型。地面怪物即使出生 Z 非零，也应消费跳跃参数。
    let requested = floating_height <= 0 && row.action == 1 && row.data.len() == 8;
    if floating_height > 0 || (row.position[2] <= 0 && !requested) {
        return Ok(None);
    }
    let mut physics = PhysicsControlState {
        axes: row.position.map(|v| MotionAxis {
            position: f32::from(v),
            velocity: 0.,
            acceleration: 0,
            acceleration_remaining_ms: 0,
        }),
        owner_attached: true,
        locally_controlled: true,
        synchronization_needed: 0,
    };
    physics.set_acceleration(2, BASE_GRAVITY)?;
    if requested {
        let read = |n: usize| i32::from(i16::from_le_bytes([row.data[n], row.data[n + 1]]));
        for axis in 0..2 {
            let direction = match row.data[6 + axis] {
                0 => MovementDirection::Left,
                1 => MovementDirection::Right,
                2 => MovementDirection::Up,
                3 => MovementDirection::Down,
                4 => MovementDirection::Stopped,
                _ => anyhow::bail!("invalid summon direction"),
            };
            let speed = read(axis * 2);
            let motion = MovementAxisParameters {
                straight_speed: speed,
                diagonal_speed: speed,
                acceleration: 0,
            }
            .resolve(direction, false, 1000);
            physics.set_velocity(axis, motion.velocity)?;
        }
        physics.set_vertical_distance_velocity(read(4))?;
    }
    Ok(Some(physics.axes))
}

impl Monster {
    /// 520B50 按公共轴积分并复用地图通行检查。落地后恢复通常的怪物决策，不在换主时重复起跳。
    pub(super) fn advance_launch(&mut self, map: &CNRDMap, dt: i32) -> Result<bool> {
        let Some(mut axes) = self.summon.as_ref().and_then(|s| s.launch) else {
            return Ok(false);
        };
        axes[2].advance(dt, None)?;
        self.position[2] = axes[2].position.max(0.);
        for (i, a) in axes[..2].iter_mut().enumerate() {
            let mut footprint = CollisionFootprint {
                position: self.position(),
                width: self.data.width[0],
                depth: self.data.width[1],
                team: self.team().into(),
                bounded_by_map: true,
            };
            a.advance(
                dt,
                Some(&mut |v| {
                    footprint.position[i] = v;
                    map.can_place_instance(&footprint, self.data.floating_height, &[], &self.passage)
                }),
            )?;
            self.position[i] = a.position;
        }
        let flying = axes[2].position > 0. || axes[2].velocity > 0.;
        self.summon.as_mut().unwrap().launch = flying.then_some(axes);
        Ok(flying)
    }
}

pub(super) struct Growth {
    pub(super) inherited: i16,
    pub(super) rates: Option<[f32; 4]>,
    pub(super) level: u8,
}

impl Growth {
    /// 502F70 按真实字段顺序应用两个倍率表。4C42F0 每次单独截断，不能合并成一次乘法。
    pub(super) fn apply(
        &self,
        doc: &Doc,
        values: &mut dnf_pvf::monster::BaseParameter,
    ) -> Result<()> {
        let mut scale = |index: usize, amount: i32, rate: f32| {
            let factor = (100.0 + amount as f32 * rate) / 100.0;
            values[index] =
                crate::numeric::truncate_i32(f64::from(values[index]) * f64::from(factor));
        };
        if let Some(rates) = self.rates {
            for (i, rate) in [7, 9, 5, 6].into_iter().zip(rates) {
                scale(i, self.inherited.into(), rate);
            }
        }
        if self.level > 0
            && let Some(rates) = doc.summon_skill_status_up_rate()?
        {
            for (i, rate) in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10].into_iter().zip(rates) {
                scale(i, i32::from(self.level) - 1, rate);
            }
        }
        Ok(())
    }
}
