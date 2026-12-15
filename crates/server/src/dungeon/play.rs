//! 地下城每次挑战一份世界记录。角色资料仍由所在连接持有，切图只更换当前房间。
use super::rewards::{RewardRules, grant_item};
use super::*;
use crate::town_presence::notification;
use dnf_game::dungeon::EntryPhase;
use dnf_protocol::{Reader, dungeon::*};
use std::{collections::BTreeMap, time::Instant};

#[cfg(test)]
mod tests;
#[derive(Default)]
pub(crate) struct Combat {
    next_uid: Option<u16>,
    next_drop: u16,
    alive: BTreeMap<u16, MapMonster>,
    bosses: BTreeMap<u16, bool>,
    boss_clear: Option<Instant>,
    /// 只按本次房间的地图 UID 记录委派。未委派的对象属于当前房主。
    masters: BTreeMap<u16, u16>,
    ground: BTreeMap<u16, ([u8; 2], GroundItem)>,
    kills: [u32; 4],
    hunted: BTreeMap<u16, u32>,
    hunts: BTreeMap<[u8; 2], Vec<i32>>,
    pub(crate) started: Option<Instant>,
    clear: Option<(u32, usize)>,
    elapsed: u32,
    dead: std::collections::BTreeSet<u16>,
    /// 进入当前房间时的角色身份。最后一击和角色离线可能由不同连接交错抵达。
    pub(crate) room_members: Option<[Option<u16>; 4]>,
    cards: BTreeMap<u16, u32>,
    claimed: BTreeMap<u16, (u8, u8)>,
    marks: u8,
    rules: Option<RewardRules>,
}

impl Combat {
    /// 505D99 只撤销已离开角色的控制权，保留其他席位的委派，包括已死但待 127 的领主。
    pub(crate) fn release_master(&mut self, actor: u16) {
        self.masters.retain(|_, owner| *owner != actor);
    }

    /// 地图行由 495634 的初始房主控制，已确认的 06 委派优先。
    fn controls(&self, uid: u16, actor: u16, host: u16) -> bool {
        self.masters.get(&uid).copied().unwrap_or(host) == actor
    }

    /// DungeonLoader.BuildBossHuntPlan 在本次挑战中只分配一次，所有候选地图都要有目标行。
    pub(super) fn plan_hunts(
        &mut self,
        entry: &DungeonEntry,
        maps: &MapCatalog,
        start: [u8; 2],
    ) -> Result<()> {
        use dnf_pvf::town::dungeon::BossRoomEntranceCondition::HuntMonster;
        let Some(HuntMonster(rules)) = &entry.script().boss_room_entrance_condition else {
            return Ok(());
        };
        let layout = entry.layout().context("missing dungeon layout")?;
        let eligible = layout
            .rooms
            .iter()
            .filter(|r| {
                r.position != start
                    && r.position != layout.info.boss_position
                    && r.maps.iter().all(|id| {
                        let targets = &maps.maps[id].map.dungeon.monster_condition;
                        rules
                            .iter()
                            .all(|rule| targets.iter().any(|row| row.index == rule[0]))
                    })
            })
            .map(|r| r.position)
            .collect::<Vec<_>>();
        let mut rng = rand::rng();
        for &[id, count, required] in rules {
            ensure!(
                (1..=65535).contains(&id)
                    && (1..=255).contains(&count)
                    && (1..=65535).contains(&required),
                "invalid boss hunt"
            );
            for _ in 0..count {
                let cell = *eligible
                    .choose(&mut rng)
                    .context("missing conditional MAP")?;
                self.hunts.entry(cell).or_default().push(id);
            }
        }
        Ok(())
    }

    /// PromoteNormalMonsters 在 MAP 中按摆放行抽取，DGN 的普通难度使用人数展开后的实例。
    fn promote(
        entry: &DungeonEntry,
        map: &dnf_pvf::town::dungeon_map::DungeonMap,
        monsters: &mut [MapMonster],
    ) {
        use rand::seq::SliceRandom;
        let eligible = |m: &MapMonster| {
            m.monster_type == 0 && !named_monster(m.monster_index) && map.hostile(m.list_index)
        };
        let mut rng = rand::rng();
        if let Some(count) = map.champion.filter(|&n| n > 0) {
            let mut rows = monsters
                .iter()
                .filter(|m| eligible(m) && usize::from(m.list_index) < map.monsters.len())
                .map(|m| m.list_index)
                .collect::<Vec<_>>();
            rows.dedup();
            rows.shuffle(&mut rng);
            rows.truncate(count as usize);
            for m in monsters.iter_mut().filter(|m| rows.contains(&m.list_index)) {
                m.monster_type = 1;
            }
        }
        if let Some([count, ..]) = entry.script().champion
            && count > 0
            && let Some(maze) = entry.script().mazes.first()
        {
            let [width, height] = maze.size;
            let area = i64::from(width) * i64::from(height);
            if area > 0 && rng.random_range(0..100i64) < i64::from(count) * 100 / area {
                let indices = monsters
                    .iter()
                    .enumerate()
                    .filter_map(|(i, m)| eligible(m).then_some(i))
                    .collect::<Vec<_>>();
                if let Some(&i) = indices.choose(&mut rng) {
                    monsters[i].monster_type = 1;
                }
            }
        }
    }

    /// DungeonLoader 先展开复制方式，再按原 MAP 行号向通知 29 写入模板和实例。
    pub(super) fn spawn(
        &mut self,
        entry: &DungeonEntry,
        maps: &MapCatalog,
        map: u16,
        members: usize,
        pos: [u8; 2],
    ) -> Result<Vec<MapMonster>> {
        let targets = self.hunts.get(&pos).map(Vec::as_slice).unwrap_or_default();
        let (mut monsters, uid) =
            maps.monster_rows(entry, map, members, self.next_uid.unwrap_or(10000), targets)?;
        Self::promote(entry, &maps.maps[&map].map.dungeon, &mut monsters);
        self.next_uid = Some(uid);
        self.masters.clear();
        self.boss_clear = None;
        self.alive = monsters
            .iter()
            .filter(|m| maps.maps[&map].map.dungeon.hostile(m.list_index))
            .map(|m| (m.monster_unique_id, m.clone()))
            .collect();
        self.bosses = self
            .alive
            .values()
            .filter(|m| m.monster_type == 3)
            .map(|m| (m.monster_unique_id, false))
            .collect();
        Ok(monsters)
    }

    /// 在已锁定迷宫上验证相邻门、角色位置及领主入场条件。折返只发公共头。
    fn travel(
        &mut self,
        entry: &mut DungeonEntry,
        pvf: &dnf_pvf::Archive,
        maps: &MapCatalog,
        cmd: MoveMap,
        party: usize,
        frames: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        if !self.alive.is_empty() {
            return Ok(Some(vec![0, 0x14]));
        }
        if self.clear.is_some() || !self.bosses.is_empty() {
            return Ok(Some(vec![0, 0x13]));
        }
        let room = entry.room().context("missing room")?;
        let pos = cmd.position;
        if !room.gates.iter().any(|g| {
            g.destination == Some(pos.map(i32::from))
                && g.contains(cmd.actor_position.map(|v| v as i32))
        }) {
            return Ok(Some(vec![0, 0x12]));
        }
        let layout = entry.layout().context("missing layout")?;
        if pos == layout.info.boss_position
            && let Some(condition) = &entry.script().boss_room_entrance_condition
        {
            use dnf_pvf::town::dungeon::BossRoomEntranceCondition;
            let met = match condition {
                BossRoomEntranceCondition::HuntMonster(goals) => {
                    goals.iter().all(|&[id, _, count]| {
                        self.hunted.get(&(id as u16)).copied().unwrap_or_default() >= count as u32
                    })
                }
                BossRoomEntranceCondition::Seeking(goals) => goals.iter().all(|p| {
                    entry.visited(p.map(|v| v as u8)) || room.start.position.map(i32::from) == *p
                }),
            };
            if !met {
                return Ok(Some(vec![0, 7]));
            }
        }
        let mut rng = rand::rng();
        let info = if entry.visited(pos) {
            MapInfo::Reuse
        } else {
            let map_index = *layout
                .rooms
                .iter()
                .find(|r| r.position == pos)
                .and_then(|r| r.maps.choose(&mut rng))
                .context("missing MAP candidate")?;
            MapInfo::Create(MapCreateInfo {
                map_index,
                monsters: self.spawn(entry, maps, map_index, party, pos)?,
                items: vec![],
                hell_enabled: 0,
            })
        };
        let frame = Notification::StartMap(StartMap {
            position: pos,
            map_random_seed: rng.random(),
            dungeon_flags: 0,
            info,
        })
        .frame()?;
        entry.notify(pvf, maps, &frame)?;
        self.stop_clock();
        frames.push(frame);
        Ok(None)
    }
    /// 离开房间时停止本房间的游玩计时，排除各客户端换图加载耗时。
    fn stop_clock(&mut self) {
        if let Some(start) = self.started.take() {
            self.elapsed = self
                .elapsed
                .saturating_add(start.elapsed().as_millis().min(u32::MAX.into()) as u32);
        }
    }
    /// 领主检查与死亡通知允许两种到达顺序，只有所有检查和本房全部击杀满足才发送一次 31。
    fn finish(&mut self, entry: &DungeonEntry, frames: &mut Vec<Frame>, members: usize) {
        if self.clear.is_none()
            && self.alive.is_empty()
            && !self.bosses.is_empty()
            && self.bosses.values().all(|v| *v)
            && entry.layout().map(|l| l.info.boss_position)
                == entry.room().map(|r| r.start.position)
        {
            self.boss_clear = None;
            self.stop_clock();
            self.clear = Some((self.elapsed, members));
            frames.push(notification(DUNGEON_CLEAR, vec![]));
        }
    }
    /// pickupPartyItem 按原席位平分金币，余数归拾取者。普通堆叠物品只更新实际收取者。
    fn pickup(
        &mut self,
        uid: u16,
        position: [u8; 2],
        actor: u16,
        store: &rusqlite::Connection,
        seats: [Option<(u16, i64)>; 4],
        updates: &mut Vec<(u16, Frame)>,
    ) -> Result<Result<Frame, u8>> {
        let Some((_, item)) = self.ground.get(&uid).filter(|(p, _)| *p == position) else {
            return Ok(Err(0x15));
        };
        let rules = self.rules.as_ref().context("missing reward rules")?;
        let &(_, picker) = seats
            .iter()
            .flatten()
            .find(|(a, _)| *a == actor)
            .context("missing picker")?;
        let tx = store.unchecked_transaction()?;
        let mut staged = Vec::new();
        let mut b = uid.to_le_bytes().to_vec();
        b.extend(actor.to_le_bytes());
        if item.index == 0 {
            let count = seats.iter().flatten().count() as u32;
            for seat in seats {
                let Some((recipient, id)) = seat else {
                    b.extend([0; 5]);
                    continue;
                };
                let mut share = item.additional / count;
                if recipient == actor {
                    share += item.additional % count;
                }
                let Some((_, update)) = grant_item(&tx, id, rules, 0, share)? else {
                    return Ok(Err(0x15));
                };
                staged.push((recipient, update));
                b.push(1);
                b.extend(share.to_le_bytes());
                b.push(0);
            }
        } else {
            let Some((slot, update)) = grant_item(&tx, picker, rules, item.index, item.additional)?
            else {
                return Ok(Err(4));
            };
            staged.push((actor, update));
            b.extend([0; 4]);
            b.extend(actor.to_le_bytes());
            b.extend(slot.to_le_bytes());
            b.push(0);
        }
        b.extend([0; 4]);
        tx.commit()?;
        updates.extend(staged);
        self.ground.remove(&uid);
        Ok(Ok(notification(ITEM_PICKED, b)))
    }
}

/// 网络命令和已在频道确认的逾期死亡互斥，客户端正文无法指定内部来源。
enum PlayEvent<'a> {
    Command(&'a Frame),
    BossClear(u16),
}

impl Session {
    /// 项目 TLS 扩展只接受房主本人同步的原 06。与击杀、过图、断开共用同一把房间锁。
    pub(crate) fn register_master(
        &self,
        store: &mut Store,
        packet: &dnf_protocol::nudp::PeerMessage,
    ) -> Result<bool> {
        use dnf_protocol::peer::{ObjectMessage, passive_network};
        let Some(p) = store.parties.find(self.actor_id) else {
            return Ok(false);
        };
        if p.host() != self.actor_id {
            return Ok(false);
        }
        let Some((entry, state)) = store.parties.battle(p) else {
            return Ok(false);
        };
        if entry.phase() != EntryPhase::Ready || state.clear.is_some() {
            return Ok(false);
        }
        let Some(ObjectMessage::SetMaster {
            object: [domain, uid],
            actor,
        }) = ObjectMessage::decode(packet, [0; 2], [0; 2], |_| None)?
        else {
            return Ok(false);
        };
        let Some(seats) = state.room_members else {
            return Ok(false);
        };
        if !p.members.contains(&Some(actor))
            || !seats.contains(&Some(actor))
            || !seats.contains(&Some(self.actor_id))
        {
            return Ok(false);
        }
        if domain != 0x211 {
            // 7A7E60 的席位域只允许对等控制，绝不写入地图 UID 的 42/127 授权表。
            return Ok(uid != u16::MAX
                && seats
                    .iter()
                    .enumerate()
                    .any(|(i, a)| a.is_some() && domain == passive_network(i as u8)));
        }
        if !state.alive.contains_key(&uid) || state.bosses.get(&uid) == Some(&true) {
            return Ok(false);
        }
        state.masters.insert(uid, actor);
        Ok(true)
    }

    /// 从当前连接或队伍取得唯一的地下城实例，只按服务端登记的模板、掉落次数和等级结算。
    pub(crate) fn play(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        out: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        self.play_event(store, PlayEvent::Command(frame), out)
    }

    /// CombatHandler.tickBossClear 在当前房间确认全部领主后等一秒，补发尚未正常上报的死亡。
    pub(crate) fn tick_boss_clear(
        &mut self,
        shared: &crate::Shared,
        deadline: Instant,
    ) -> Result<()> {
        let mut store = shared
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("store poisoned"))?;
        let Some((entry, state)) = (if let Some(p) = store.parties.find(self.actor_id) {
            store.parties.battle(p)
        } else {
            self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
        }) else {
            return Ok(());
        };
        if state.boss_clear != Some(deadline)
            || entry.phase() != EntryPhase::Ready
            || state.clear.is_some()
            || state.bosses.is_empty()
            || !state.bosses.values().all(|v| *v)
            || entry.layout().map(|l| l.info.boss_position)
                != entry.room().map(|r| r.start.position)
        {
            return Ok(());
        }
        state.boss_clear = None;
        let targets: Vec<_> = state.alive.keys().copied().collect();
        let mut out = vec![];
        for uid in targets {
            self.play_event(&mut store, PlayEvent::BossClear(uid), &mut out)?;
        }
        if let Some(q) = &self.outbox {
            for f in out {
                ensure!(q.queue(&f), "boss clear queue full");
            }
        }
        Ok(())
    }

    /// 服务端补死亡与网络击杀只在来源核验处分流，共用掉落、经验、击杀统计和通知顺序。
    fn play_event(
        &mut self,
        store: &mut Store,
        event: PlayEvent<'_>,
        out: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        let (opcode, body) = match event {
            PlayEvent::Command(frame) => (frame.opcode, frame.body.as_slice()),
            PlayEvent::BossClear(_) => (DIE_MONSTER, &[][..]),
        };
        let actor = self.actor_id;
        let Some(row) = self.selected.as_mut() else {
            return Ok(Some(vec![0, 0x13]));
        };
        let party = store.parties.find(actor);
        // SELECT 成功至首次 SET_USER_POSITION 之间还没有在线成员，也没有可用的房间。
        if self.dungeon.is_none()
            && !matches!(
                store.parties.run(actor),
                Some(crate::party::Run::Dungeon { .. })
            )
        {
            return Ok(Some(vec![0, 0x13]));
        }
        let seats = party.map_or([Some(actor), None, None, None], |p| p.members);
        let members = seats.iter().flatten().count();
        let host = party.map_or(actor, |p| p.host());
        let is_host = host == actor;
        let mut levels = [None; 4];
        let mut recipients = [None; 4];
        let mut avatar = false;
        for (seat, id) in seats.iter().enumerate() {
            let Some(id) = id else { continue };
            let (member, _) = store.parties.participant(*id)?;
            levels[seat] = Some(member.character.level);
            recipients[seat] = Some((*id, member.id));
            // SettlementHandler.HasAvatar 查询仍在队内的角色，使用穿戴读取器排除到期装扮。
            if opcode == SET_PLAY_RESULT && is_host && !avatar {
                avatar = store
                    .inventory(&store.database, member, false)?
                    .iter()
                    .any(|(_, item, _)| item.slot <= 8 && item.id != 0);
            }
        }
        let mut frames = vec![];
        let mut updates = vec![];
        let mut pickups = vec![];
        let mut grants = Vec::new();
        let mut death = None;
        let mut cards = BTreeMap::new();
        let mut changed_card = false;
        let mut reply = None;
        let Some((entry, state)) = (if let Some(p) = party {
            store.parties.battle(p)
        } else {
            self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
        }) else {
            return Ok(Some(vec![0, 0x13]));
        };
        if entry.phase() != EntryPhase::Ready {
            return Ok(Some(vec![0, 0x13]));
        }
        let pvf = &store.archive;
        let maps = store.maps.as_ref().context("missing map catalog")?;
        let room = entry.room().context("missing current room")?;
        let pos = room.start.position;
        let mut reader = Reader::new(body);
        if state.rules.is_none() {
            state.rules = Some(RewardRules::load(pvf)?);
        }
        match opcode {
            MOVE_MAP => {
                let cmd = MoveMap::parse(body)?;
                if state.dead.contains(&actor) {
                    return Ok(Some(vec![0, 0x13]));
                }
                reply = state.travel(entry, pvf, maps, cmd, members, &mut frames)?;
                if reply.is_none() {
                    if let Some(p) = party {
                        store.parties.wait_room(p)?;
                    } else if let Some(i) = self.dungeon.as_mut() {
                        i.expected = LoadingValues::from_player(
                            self.loading_data.as_ref().context("missing player data")?,
                        )?;
                    }
                }
            }
            DIE_CHARACTER => {
                reader.take(4)?;
                reader.padding()?;
                if state.clear.is_none() && state.dead.insert(actor) {
                    let mut body = actor.to_le_bytes().to_vec();
                    body.push(0);
                    frames.push(notification(CHANGE_CHARAC_LIVE, body));
                }
            }
            DIE_MONSTER => {
                // 50B9C2 由控制者确认死亡。清场时 51D46B 触发的是无攻击者死亡。
                let uid = if let PlayEvent::BossClear(uid) = event {
                    uid
                } else {
                    let cmd = DieMonster::parse(body)?;
                    let room_members = state.room_members.unwrap_or(seats);
                    if !state.controls(cmd.uid, actor, host)
                        || !room_members.contains(&Some(actor))
                        || !(room_members.contains(&Some(cmd.killer))
                            || cmd.killer == u16::MAX
                                && state.boss_clear.is_some()
                                && !state.bosses.contains_key(&cmd.uid))
                    {
                        return Ok(None);
                    }
                    cmd.uid
                };
                let Some(monster) = state.alive.get(&uid) else {
                    return Ok(None);
                };
                let placement = maps.maps[&room.map_index]
                    .map
                    .dungeon
                    .placement(monster.list_index)
                    .context("missing drop placement")?;
                let kind = usize::from(monster.monster_type);
                let rules = state.rules.as_mut().unwrap();
                let drops = rules.drops(
                    pvf,
                    monster,
                    entry
                        .script()
                        .basis_level
                        .context("missing dungeon level")?,
                    placement,
                    members,
                    &mut state.next_drop,
                )?;
                for (id, level) in seats.into_iter().zip(levels) {
                    let (Some(id), Some(level)) = (id, level) else {
                        continue;
                    };
                    if state.dead.contains(&id) {
                        continue;
                    }
                    let exp = rules.experience(
                        entry,
                        level,
                        members,
                        monster.monster_level,
                        Some(monster),
                        1,
                    )?;
                    if exp > 0 {
                        grants.push(Grant {
                            actor: id,
                            exp,
                            bonus: rules.party_bonus(exp, members)?,
                            ..Default::default()
                        });
                    }
                }
                let mut marks = state.marks;
                if kind == 1 && rand::rng().random_range(0..100) > 0 {
                    marks = marks.saturating_add(1).min(127);
                }
                let died = MonsterDied {
                    uid,
                    drops,
                    marks: if kind > 0 { marks } else { 255 },
                    boss: None,
                };
                frames.push(notification(MONSTER_DIED, died.body()?));
                death = Some((died, marks));
            }
            BOSS_CHECK => {
                let sender = reader.u16()?;
                let uid = reader.u16()?;
                let skill = reader.u32()?;
                reader.padding()?;
                let Some(mask) = self.loading_mask else {
                    return Ok(None);
                };
                let expected = LoadingValues::skill_value(
                    self.loading_data.as_ref().context("missing player data")?,
                    mask as u16,
                )?;
                // 4BB2DF 控制者以自己的角色号和槽表提交，领主可以分配给队员。
                if !state.room_members.unwrap_or(seats).contains(&Some(actor))
                    || !state.controls(uid, actor, host)
                    || sender != actor
                    || skill != expected
                    || state.bosses.get(&uid) != Some(&false)
                {
                    return Ok(None);
                }
                state.bosses.insert(uid, true);
                let last = state.bosses.values().all(|v| *v);
                let mut body = vec![1, u8::from(last)];
                body.extend(uid.to_le_bytes());
                frames.push(notification(BOSS_CHECK, body));
                state.finish(entry, &mut frames, members);
                if last
                    && state.clear.is_none()
                    && entry.script().normal_entry()
                    && entry.layout().is_some_and(|l| l.info.boss_position == pos)
                {
                    let deadline = Instant::now() + std::time::Duration::from_millis(1000);
                    state.boss_clear = Some(deadline);
                    for id in seats.into_iter().flatten() {
                        store.parties.schedule_boss_clear(id, deadline);
                    }
                }
            }
            GET_ITEM => {
                let uid = GetItem::parse(body)?.uid;
                if state.dead.contains(&actor) {
                    return Ok(Some(vec![0, 0x15]));
                }
                reply = Some(
                    match state.pickup(
                        uid,
                        pos,
                        actor,
                        &store.database,
                        recipients,
                        &mut pickups,
                    )? {
                        Ok(picked) => {
                            frames.push(picked);
                            vec![1]
                        }
                        Err(code) => vec![0, code],
                    },
                );
            }
            SET_PLAY_RESULT => {
                let rules = state.rules.as_mut().unwrap();
                let score = PlayResult::score(body)?;
                let Some((elapsed, count)) = state.clear else {
                    return Ok(None);
                };
                // PartyRun 在队长分数确定后代所有尚未提交的成员执行结算。
                if !is_host || !state.cards.is_empty() {
                    return Ok(None);
                }
                let index = entry
                    .layout()
                    .context("missing clear layout")?
                    .info
                    .dungeon_index;
                let script = &store.channels.script;
                let channel = script.channel(crate::SERVER_GROUP, self.channel)?;
                let percent = script.clear_rate(channel, index);
                let mut free: [Vec<(u32, u32)>; 4] = Default::default();
                let mut settlements = Vec::new();
                for (seat, (id, level)) in seats.into_iter().zip(levels).enumerate() {
                    let (Some(id), Some(level)) = (id, level) else {
                        continue;
                    };
                    let mut prize =
                        rules.settle(entry, level, count, score, elapsed, state.kills)?;
                    prize.apply_bonuses(level, percent, avatar, members);
                    cards.insert(id, prize.gold);
                    free[seat].push((0, prize.gold));
                    settlements.push((id, prize));
                }
                for (id, mut prize) in settlements {
                    prize.reward.free.clone_from(&free);
                    grants.push(Grant {
                        actor: id,
                        exp: prize.reward.total()?,
                        bonus: 0,
                        clear: Some(index),
                        result: Some(prize.result),
                        reward: Some(prize.reward.body()?),
                    });
                }
            }
            SELECT_CARD => {
                let kind = reader.u8()?;
                let card = reader.u8()?;
                reader.padding()?;
                let Some(&gold) = state.cards.get(&actor) else {
                    return Ok(None);
                };
                if kind != 0 || card >= 4 {
                    return Ok(None);
                }
                if !state.claimed.contains_key(&actor)
                    && !state.claimed.values().any(|&(_, c)| c == card)
                {
                    let tx = store.database.unchecked_transaction()?;
                    if let Some((_, update)) =
                        grant_item(&tx, row.id, state.rules.as_ref().unwrap(), 0, gold)?
                    {
                        tx.commit()?;
                        updates.push(update);
                        state.claimed.insert(
                            actor,
                            (party.and_then(|p| p.seat(actor)).unwrap_or(0), card),
                        );
                        changed_card = true;
                    }
                }
                let mut body = vec![1];
                for index in 0..4 {
                    let seat = state
                        .claimed
                        .values()
                        .find(|&&(_, c)| c == index)
                        .map_or(255, |&(s, _)| s);
                    body.extend([seat, 255, 0]);
                }
                reply = Some(body);
            }
            _ => unreachable!(),
        }
        let mut paid = store.commit_grants(grants)?;
        // 39 对全房公开，14 仅发各自余额；在其他席位能发起过门前更新全部加载校验。
        for (recipient, update) in pickups {
            let (member, data) = store.parties.participant(recipient)?;
            let mut data = data.clone();
            data.receive(update.opcode, &update.body)?;
            LoadingValues::from_player(&data)?;
            paid.push((recipient, member.clone(), data, vec![update]));
        }
        if death.is_some() || !cards.is_empty() {
            let (entry, state) = if let Some(p) = party {
                store.parties.battle(p).context("missing party battle")?
            } else {
                let instance = self.dungeon.as_mut().context("missing solo battle")?;
                (&mut instance.entry, &mut instance.combat)
            };
            if let Some((died, marks)) = death {
                let monster = state
                    .alive
                    .remove(&died.uid)
                    .context("missing live monster")?;
                for item in died.drops {
                    state.ground.insert(item.uid, (pos, item));
                }
                state.marks = marks;
                state.kills[usize::from(monster.monster_type)] += 1;
                *state.hunted.entry(monster.monster_index).or_default() += 1;
                state.finish(entry, &mut frames, members);
            }
            state.cards.append(&mut cards);
        }
        if let Some(p) = party {
            for f in &frames {
                store.parties.broadcast(p, f);
            }
            if opcode == SELECT_CARD
                && let Some(body) = reply.take()
            {
                let response = Frame {
                    kind: 1,
                    opcode: SELECT_CARD,
                    body,
                };
                // 归属表可能同时更新，命令应答也必须与其他席位的广播共用保序队列。
                if changed_card {
                    store.parties.broadcast(p, &response);
                } else {
                    store.parties.whisper(actor, &response);
                }
                for update in &updates {
                    store.parties.whisper(actor, update);
                }
            }
        } else {
            out.extend(frames);
        }
        for (id, stored, data, private) in paid {
            // CharacterHandlers.sendUpdatedStats 只在城镇下发 USERINFO0。保留它更新返回城镇的快照。
            if party.is_some() {
                store
                    .parties
                    .publish_progress(id, stored, data, &private, &mut store.town);
            } else {
                self.selected = Some(stored);
                self.loading_data = Some(data);
                if let Some(identity) = crate::town_presence::identity(&private) {
                    self.town_identity = Some(identity.clone());
                    store.town.update_identity(id, identity);
                }
                store.parties.refresh(self)?;
                out.extend(
                    private
                        .into_iter()
                        .filter(|frame| !crate::town_presence::is_identity(frame)),
                );
            }
        }
        self.install_updates(store, &updates)?;
        if party.is_none() || opcode != SELECT_CARD {
            out.extend(updates);
        }
        Ok(reply)
    }
}

/// 本轮击杀或通关对应的个人增量，计算期间不能把结果广播给其他席位。
#[derive(Default)]
struct Grant {
    actor: u16,
    exp: u32,
    bonus: u32,
    clear: Option<u16>,
    result: Option<Vec<u8>>,
    reward: Option<Vec<u8>>,
}

type Paid = (u16, crate::Stored, PlayerData, Vec<Frame>);

impl Store {
    /// 先验证所有租约、成长包和下次加载校验，再一次性提交。任何成员失败都不会产生部分入账。
    fn commit_grants(&self, grants: Vec<Grant>) -> Result<Vec<Paid>> {
        let mut paid = Vec::new();
        if grants.is_empty() {
            return Ok(paid);
        }
        let tx = self.database.unchecked_transaction()?;
        for grant in grants {
            let id = grant.actor;
            let (row, data) = self.parties.participant(id)?;
            let (mut row, mut data) = (row.clone(), data.clone());
            let (_, mut packets) =
                self.stage_experience(&tx, &mut row, id, grant.exp, grant.bonus, grant.clear)?;
            for frame in &packets {
                data.receive(frame.opcode, &frame.body)?;
            }
            LoadingValues::from_player(&data)?;
            if let Some(body) = grant.result {
                packets.insert(0, notification(PLAY_RESULT, body));
            }
            if let Some(body) = grant.reward {
                packets.push(notification(CLEAR_REWARD, body));
            }
            paid.push((id, row, data, packets));
        }
        tx.commit()?;
        Ok(paid)
    }
}
