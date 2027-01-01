//! 地下城每次挑战一份世界记录。角色资料仍由所在连接持有，切图只更换当前房间。
use super::rewards::{ClearBonuses, ClearEvents, RewardRules, grant_item};
use super::*;
use crate::town_presence::notification;
use dnf_game::dungeon::EntryPhase;
use dnf_protocol::{Reader, dungeon::*};
use std::{collections::BTreeMap, time::Instant};

mod discard;
mod dummy;
mod tower;
mod tower_settlement;
pub(crate) use tower_settlement::cleanup as clear_tower_items;
mod fighter_brawler;
mod hell;
pub(super) mod event_monsters;
pub(super) mod room_random;
#[cfg(all(debug_assertions, not(feature = "packaged")))]
mod gm;
mod revival;
pub(crate) use revival::consume as consume_revival_coin;
#[cfg(test)]
#[path = "play/play_test.rs"]
mod tests;
#[cfg(test)]
#[path = "play/loot_test.rs"]
mod loot_tests;
#[derive(Clone, Default)]
pub(crate) struct Combat {
    tower_stage: u8,
    tower_result: tower_settlement::TowerSettlement,
    event_monster_plan_known: bool,
    event_monster_plan: BTreeMap<[u8; 2], dnf_game::dungeon::event_monsters::EventMonsterRow>,
    event_monster_drops: BTreeMap<u16, [i32; 2]>,
    hell: Option<hell::Plan>,
    /// DungeonWorldState.questRoom 在本次挑战建房时确定，所有席位共用，折返复用已加载房间。
    pub(super) quest_room: Option<dnf_game::dungeon::QuestRoomOverride>,
    next_uid: Option<u16>,
    next_drop: u16,
    /// PartyDungeonRun.LastLootSlot 在房间之间保持，只在物品分配提交后推进。
    last_loot_slot: usize,
    alive: BTreeMap<u16, MapMonster>,
    /// DungeonWorldState.RemoveNonBlockingActor。只保留本房已实现的可受击友方 MOB，和必杀表分开。
    nonblocking: std::collections::BTreeSet<u16>,
    /// 86A638 在 CNColdHeart 保护失败后取消本次挑战的复活币资格。
    cold_heart_destroyed: bool,
    /// 同房已结算的来源仍能在注销时触发其他对象的死亡。只记录实际收到并结算的行。
    retired: Vec<MapMonster>,
    /// DungeonWorldState 按房间保留当前仍未击杀的条件怪物，不能在相邻房间接收其死亡。
    dormant: BTreeMap<[u8; 2], BTreeMap<u16, MapMonster>>,
    bosses: BTreeMap<u16, bool>,
    /// 同一次挑战的所有席位共用后续目标。假领主只参加死亡结算，不登记入 127。
    dummy_route: std::collections::VecDeque<[u8; 2]>,
    dummy_bosses: std::collections::BTreeSet<u16>,
    /// 命令 42 的被动物件只有模板号。按迷宫格及模板限制次数，折返不恢复已消耗的行。
    destroyed_objects: BTreeMap<([u8; 2], u16), usize>,
    boss_clear: Option<Instant>,
    /// 只按本次房间的地图 UID 记录委派。未委派的对象属于当前房主。
    masters: BTreeMap<u16, u16>,
    /// 50B9CF 的击杀角色可为装备召唤的 APC。随召唤者过门，绝不作为 06、42 或 127 的提交资格。
    summoned_apcs: BTreeMap<u16, u16>,
    /// AF1874 产生的一次性 MAP 行与本房的角色编号。17 注销角色后行号仍不能重用。
    action_apcs: BTreeMap<u16, (u16, bool)>,
    /// DungeonWorldState 在换房时保留地图 APC 的运行编号和模板。
    pub(crate) map_apcs: BTreeMap<u16, u16>,
    companions: std::collections::BTreeSet<u16>,
    creature_exp: bool,
    /// 18h 使用成功后本房间允许一次对应的 2Eh，不能凭任意创建包取得击杀归属。
    item_apcs: BTreeMap<u16, Vec<dnf_pvf::equipment::ItemSummon>>,
    transferred: BTreeMap<u16, discard::Instance>,
    ground: BTreeMap<u16, ([u8; 2], GroundItem)>,
    kills: [u32; 4],
    hunted: BTreeMap<u16, u32>,
    hunts: BTreeMap<[u8; 2], Vec<i32>>,
    pub(crate) started: Option<Instant>,
    clear: Option<(u32, usize)>,
    clear_events: Option<ClearEvents>,
    /// SettlementHandler 在本次挑战结算成功后保存通知 34 的最后两个分数字节之和。
    pub(crate) quest_score: Option<u16>,
    elapsed: u32,
    revivals: u32,
    coins_by_actor: BTreeMap<u16, u32>,
    revival_deadline: Option<Instant>,
    /// 神圣祝福药水按使用者登记，换房保留，挑战结束随战斗实例释放。
    holy_blessings: BTreeMap<u16, Instant>,
    pub(crate) dead: std::collections::BTreeSet<u16>,
    /// 每次挑战按使用者独立保存。换房、换格或其他成员使用同组道具不重置。
    recovery: BTreeMap<u16, (Instant, dnf_game::character::item_cool_time::StackableCoolTimes)>,
    /// 4EF0DC 的角色技能报告只用于校验 6E2E2F 的同物品第二次使用。
    double_throw: BTreeMap<u16, fighter_brawler::DoubleThrow>,
    /// 进入当前房间时的角色身份。最后一击和角色离线可能由不同连接交错抵达。
    pub(crate) room_members: Option<[Option<u16>; 4]>,
    cards: BTreeMap<u16, super::rewards::ClearCards>,
    selection: CardSelection,
    return_at:BTreeMap<u16,Instant>,
    marks: u8,
    pub(super) rules: Option<RewardRules>,
}

/// 72、73 各收齐一次。以角色号等待，空席及离场者不参与本次放行。
#[derive(Clone)]
enum CardSelection {
    Score(std::collections::BTreeSet<u16>),
    Deal(BTreeMap<u16, u16>),
    Choosing(Instant),
}

impl Default for CardSelection {
    /// 每次挑战独立等待评分结束。
    fn default() -> Self {
        Self::Score(Default::default())
    }
}

impl Combat {
    /// 命令 32 的补币和 47 的道具使用都要求本人存活且没有开始回城等待。
    pub(crate) fn can_use_item(&self, actor: u16) -> bool {
        !self.dead.contains(&actor) && !self.return_at.contains_key(&actor)
    }

    /// 419F8A 开始发牌，419FB4 启动四秒选择。最后一个应答和离队共用此检查。
    pub(crate) fn release_selection(&mut self, seats: [Option<u16>; 4]) -> Option<Frame> {
        let (opcode, body) = match &self.selection {
            CardSelection::Score(done) if seats.iter().flatten().all(|a| done.contains(a)) => {
                self.selection = CardSelection::Deal(Default::default());
                (SCORE_SCROLL_STATE, vec![1])
            }
            CardSelection::Deal(rights) => {
                let mut body = vec![1];
                for seat in seats {
                    let value = match seat {
                        Some(actor) => *rights.get(&actor)?,
                        None => u16::MAX,
                    };
                    body.extend(value.to_le_bytes());
                }
                self.selection = CardSelection::Choosing(Instant::now() + std::time::Duration::from_secs(4));
                (CARD_SELECT_RIGHT_STATE, body)
            }
            _ => return None,
        };
        Some(Frame { kind: 1, opcode, body })
    }

    /// 全队共享同一次 73 应答产生的截止时间。
    pub(crate) fn selection_deadline(&self) -> Option<Instant> {
        match self.selection {
            CardSelection::Choosing(at) => Some(at),
            _ => None,
        }
    }

    /// 只有本次挑战已经生成通知 31 才是通关。
    pub(crate) fn cleared(&self) -> bool {
        self.clear.is_some()
    }

    /// AA3680 的提前结束条件覆盖全队可选行，队长单独选完不能带走仍在选牌的队员。
    pub(crate) fn finished_cards(&self, seats: [Option<u16>; 4]) -> bool {
        self.tower_result.finished() || self.cleared()
            && self.selection_deadline().is_some_and(|at| {
                Instant::now() >= at || seats.iter().flatten().all(|a| self.return_at.contains_key(a))
            })
    }

    /// 505D99 只撤销已离开角色的控制权，保留其他席位的委派，包括已死但待 127 的领主。
    pub(crate) fn release_master(&mut self, actor: u16) {
        self.masters.retain(|_, owner| *owner != actor);
        self.item_apcs.remove(&actor);
        self.holy_blessings.remove(&actor);
        self.summoned_apcs.retain(|_, owner| *owner != actor);
    }

    /// 频道按当前地图的 ACT 核验房主提交的 2E。保留原来源行，禁止旧号覆盖房间中的角色。
    fn register_action_apc(
        &mut self, pvf: &dnf_pvf::Archive, map: &dnf_pvf::town::Map,
        gates: usize, actor: u16, host: u16, packet: &dnf_protocol::peer::SummonActorPacket,
    ) -> Result<bool> {
        let row = packet.source[1];
        let uid = packet.identity[1];
        let seats = self.room_members.unwrap_or([Some(host), None, None, None]);
        if actor != host || self.clear.is_some() || !seats.contains(&Some(actor))
            || seats.contains(&Some(uid)) || self.map_apcs.contains_key(&uid)
            || self.summoned_apcs.contains_key(&uid) || self.action_apcs.contains_key(&row)
            || self.action_apcs.values().any(|&(id, _)| id == uid)
            || !dnf_game::passive_object::ObjectDefinition::declares_map_apc(pvf, map, gates, packet)?
        {
            return Ok(false);
        }
        self.action_apcs.insert(row, (uid, true));
        Ok(true)
    }

    /// 地图行由 495634 的初始房主控制，已确认的 06 委派优先。
    fn controls(&self, uid: u16, actor: u16, host: u16) -> bool {
        self.masters.get(&uid).copied().unwrap_or(host) == actor
    }

    /// 50B9C2、4D25BF 由受体控制席发 42。参考服 processMonsterDeath 按存活对象结算，
    /// 击杀者不决定报告权。先排除旧房、重复和越权报告，再检查贡献和无归属分支。
    fn can_report_death(
        &self,
        pvf: &dnf_pvf::Archive,
        room: &dnf_game::dungeon::Room,
        cmd: &DieMonster,
        actor: u16,
        host: u16,
        seats: [Option<u16>; 4],
    ) -> Result<bool> {
        let members = self.room_members.unwrap_or(seats);
        if !members.contains(&Some(actor)) || !self.controls(cmd.uid, actor, host)
            || !(self.alive.contains_key(&cmd.uid) || self.nonblocking.contains(&cmd.uid))
        {
            return Ok(false);
        }
        if cmd.killer != u16::MAX {
            return Ok(members.contains(&Some(cmd.killer))
                || self.companions.contains(&cmd.killer)
                // 50B9CF 的击杀者在致死时确定，42 要等死亡动作结束。17 可先到，
                // 50BB30 又只统计仍在场的贡献者。本房已登记的 MAP 行保留击杀归属至换房。
                || self.action_apcs.values().any(|&(uid, _)| uid == cmd.killer)
                || self.summoned_apcs.contains_key(&cmd.killer));
        }
        // 50BB85 仅统计活动对象。场地机关和它创建的被动对象都不会占一行贡献。
        // 42 没有机关编号。坐标是死亡时的位置，不能用它要求受体仍与最初的攻击框相交。
        // 本服对无贡献报告检查房间边界，旧版全零占位仍须有已知脚本或清场依据。
        if cmd.contributions.is_empty() {
            if cmd.position != [0; 2] && room.collision.contains_position(cmd.position.map(i32::from)) {
                return Ok(true);
            }
        } else if cmd.contributions.len() <= 0xfe
            && cmd.contributions.iter().any(|&(net, id, damage, count)| {
                net == 0x211 && id != cmd.uid && (damage as i32) > 0 && count > 0
                    && matches!(&room.start.info, MapInfo::Create(data) | MapInfo::Recreate(data)
                        if data.monsters.iter().any(|m| !m.is_apc() && m.monster_unique_id == id))
            })
        {
            return Ok(true);
        }
        Ok(self.boss_clear.is_some() && !self.bosses.contains_key(&cmd.uid)
            || self.scripted_death(pvf, cmd.uid)?)
    }

    /// 核查 7DFC10 逃跑、848E6C 原生自毁和 ACT 声明。AE5B70 允许来源的 42 先于受体到达。
    fn scripted_death(&self, pvf: &dnf_pvf::Archive, uid: u16) -> Result<bool> {
        use dnf_game::dungeon::battle::{captain_defeated, declared_destruction, declared_removal_destruction};
        let Some(target) = self.alive.get(&uid) else { return Ok(false) };
        Ok(captain_defeated(target, &self.retired, self.alive.values())
            || declared_destruction(pvf, &self.alive.values().cloned().collect::<Vec<_>>(), target)?
            || declared_removal_destruction(pvf, &self.retired, target)?)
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

    /// ApplyDungeonChampions 取完整 DGN 首组尺寸，按难度分别截断权重和阈值。阈值可以超过 100。
    fn champion_threshold(entry: &DungeonEntry) -> i64 {
        let script = entry.script();
        let Some(counts) = script.champion else { return 0 };
        let Some(maze) = script.mazes.first() else { return 0 };
        let [width, height] = maze.size;
        let difficulty = usize::from(entry.difficulty());
        let Some(&scale) = [100_i64, 150, 250, 500].get(difficulty) else { return 0 };
        if !(1..=256).contains(&width) || !(1..=256).contains(&height)
            || counts.iter().any(|&count| count < 0) {
            return 0;
        }
        let weighted = i64::from(counts[difficulty]) * scale / 100;
        weighted * 100 / (i64::from(width) * i64::from(height))
    }

    /// PromoteNormalMonsters 在 MAP 中按摆放行抽取，DGN 按人数展开后的实例再独立选一只。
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
        let threshold = Self::champion_threshold(entry);
        if threshold > 0 && rng.random_range(0..100i64) < threshold {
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
        let (mut monsters, mut uid) =
            maps.monster_rows(entry, map, members, self.next_uid.unwrap_or(10000), targets)?;
        maps.append_random_apcs(map, &mut monsters, &mut uid, rand::random)?;
        if entry.tower_floor().is_none() {
            Self::promote(entry, &maps.maps[&map].map.dungeon, &mut monsters);
        }
        self.next_uid = Some(uid);
        self.masters.clear();
        self.item_apcs.clear();
        self.boss_clear = None;
        self.creature_exp = !entry.is_tutorial() && entry.script().uses_fatigue();
        self.companions.extend(
            monsters
                .iter()
                .filter(|m| {
                    m.is_apc()
                        && maps.maps[&map]
                            .map
                            .dungeon
                            .ai_characters
                            .get(usize::from(m.list_index))
                            .is_some_and(|r| r.team == "[character]")
                })
                .map(|m| m.monster_unique_id),
        );
        self.map_apcs.extend(
            monsters
                .iter()
                .filter(|m| m.is_apc())
                .map(|m| (m.monster_unique_id, m.monster_index)),
        );
        self.retired.clear();
        let dungeon = &maps.maps[&map].map.dungeon;
        self.nonblocking = monsters.iter()
            .filter(|m| !m.is_apc() && !dungeon.hostile(m.list_index)
                && dnf_game::dungeon::battle::nonblocking_monster(m.monster_index))
            .map(|m| m.monster_unique_id)
            .collect();
        self.alive = monsters
            .iter()
            .filter(|m| maps.maps[&map].map.dungeon.hostile_row(m.list_index,m.is_apc()))
            .map(|m| (m.monster_unique_id, m.clone()))
            .collect();
        // DungeonLoader.ParseMapEntities 与 DungeonAndTowerPackets 分开保存结算类型和通知 29 类型。
        self.dummy_bosses.clear();
        if maps.maps[&map].map.kind.as_deref() == Some("[dummy]") {
            for m in self.alive.values_mut().filter(|m| m.monster_type == 3) {
                self.dummy_bosses.insert(m.monster_unique_id);
                m.monster_type = 1;
            }
        }
        self.bosses = self
            .alive
            .values()
            .filter(|m| dnf_game::combat::is_boss(m.monster_type))
            .map(|m| (m.monster_unique_id, false))
            .collect();
        Ok(monsters)
    }

    /// 首房和新房都在普通怪物展开后分配活动，再追加建筑掉落与待触发怪物。
    pub(super) fn prepare_room(
        &mut self,
        pvf: &dnf_pvf::Archive,
        entry: &DungeonEntry,
        maps: &MapCatalog,
        map_index: u16,
        members: usize,
        pos: [u8; 2],
        db: &crate::db::Connection,
        seed: u32,
    ) -> Result<MapCreateInfo> {
        let mut data = MapCreateInfo {
            map_index,
            monsters: self.spawn(entry, maps, map_index, members, pos)?,
            items: vec![],
            hell_enabled: 0,
        };
        self.room_event_monsters(pvf, entry, db, seed, pos, &mut data)?;
        let rows = &maps.maps[&map_index].map.dungeon;
        if !rows.special_passive_objects.is_empty() {
            if self.rules.is_none() {
                self.rules = Some(RewardRules::load(pvf)?)
            }
            self.rules.as_mut().unwrap().buildings(
                pvf,
                entry,
                rows,
                &mut data,
                self.next_uid.as_mut().context("missing monster UID")?,
                &mut self.next_drop,
                &mut rand::rng(),
            )?;
            for item in &data.items {
                self.ground
                    .insert(item.item_unique_id, (pos, item.ground()));
            }
            for m in data.monsters.iter().filter(|m| m.is_box_monster != 0) {
                self.alive.insert(m.monster_unique_id, m.clone());
            }
        }
        self.append_waves(&mut data, pos, entry)?;
        Ok(data)
    }

    /// 参考服 conditionalMonsters 不把未触发的隐藏怪计入必杀列表。
    pub(crate) fn has_required_monsters(&self) -> bool {
        self.alive.values().any(|m| self.required(m))
    }

    /// 门校验通过后只剩条件怪物。交换两个房间的存活表，已经击杀的 UID 不再恢复。
    fn switch_cleared_room(&mut self, from:[u8;2], to:[u8;2]) {
        debug_assert!(!self.has_required_monsters());
        self.nonblocking.clear();
        self.retired.clear();
        let restored = self.dormant.remove(&to).unwrap_or_default();
        let left = std::mem::replace(&mut self.alive, restored);
        if !left.is_empty() {
            self.dormant.insert(from, left);
        }
        self.masters.clear();
        self.item_apcs.clear();
    }

    /// 在已锁定迷宫上验证相邻门、角色位置及领主入场条件。折返只发公共头。
    fn travel(
        &mut self,
        entry: &mut DungeonEntry,
        pvf: &dnf_pvf::Archive,
        maps: &MapCatalog,
        cmd: MoveMap,
        seats: [Option<u16>; 4],
        db: &crate::db::Connection,
        commit: impl FnOnce() -> Result<()>,
        frames: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        if self.has_required_monsters() {
            return Ok(Some(vec![0, 0x14]));
        }
        if self.clear.is_some() || !self.bosses.is_empty() {
            return Ok(Some(vec![0, 0x13]));
        }
        let room = entry.room().context("missing room")?;
        let pos = cmd.position;
        // 54F701 由队长发起，48FF99 写队长自己的坐标。多数队员可在另一处门口。
        let party_move = seats.iter().flatten().count() > 1;
        if !room.gates.iter().any(|g| {
            g.destination == Some(pos.map(i32::from))
                && (party_move || g.contains(cmd.actor_position.map(|v| v as i32)))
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
        // 仅在合法过门时暂存战斗状态。建图或扣费失败时，原房间的 UID、地面物品及计时保持不变。
        let mut next = self.clone();
        let reload = layout.reload_boss(pos);
        if reload {
            next.discard_room(entry.loaded_room(pos).context("missing previous boss room")?);
        }
        next.switch_cleared_room(room.start.position, pos);
        let (map_random_seed, info) = if !reload && let Some(previous) = entry.loaded_room(pos) {
            // DungeonWorldState.RoomSeed 在回访时仍取已发送的值，不再计划或追加活动怪。
            (previous.start.map_random_seed, MapInfo::Reuse)
        } else {
            let map_index = if pos != layout.info.boss_position
                && let Some(room) = self.quest_room.filter(|r| r.position == pos) {
                room.map
            } else {
                *layout
                    .rooms
                    .iter()
                    .find(|r| r.position == pos)
                    .and_then(|r| r.maps.choose(&mut rng))
                    .context("missing MAP candidate")?
            };
            let seed = room_random::fresh_seed();
            let data = next.prepare_room(
                pvf, entry, maps, map_index, seats.iter().flatten().count(), pos, db, seed,
            )?;
            if reload {
                next.creature_exp = false;
                (seed, MapInfo::Recreate(data))
            } else {
                (seed, MapInfo::Create(data))
            }
        };
        let reveal = if pos == layout.info.boss_position && layout.dummy_remaining() != 0 {
            let uid = *next.dummy_bosses.first().context("missing dummy boss")?;
            Some((uid, next.dummy_route.pop_front().context("missing dummy route")?))
        } else {
            None
        };
        // 地图 APC 使用频道分配的唯一编号，召唤 APC 过门时避开这些编号。
        // 550997 仅转交带随行标记且有存活角色来源的 APC。地图行在此处结束。
        next.action_apcs.clear();
        next.summoned_apcs.retain(|_, owner| !next.dead.contains(owner));
        let ids = dnf_game::dungeon::battle::Battle::apc_room_ids(
            seats,
            next.map_apcs.keys().copied(),
            &next.summoned_apcs,
        )?;
        next.summoned_apcs = ids.into_iter().map(|(old, new)| (new, next.summoned_apcs[&old])).collect();
        let frame = Notification::StartMap(StartMap {
            position: pos,
            map_random_seed,
            dungeon_flags: next.grade(),
            info,
        })
        .frame()?;
        entry.notify_with_map_commit(pvf, maps, &frame, commit)?;
        if let Some((uid, target)) = reveal {
            entry.reveal_boss(uid, target)?;
        }
        next.stop_clock();
        *self = next;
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
    /// CombatHandler.processPassiveObjectDestruction 按当前 MAP 校验模板，独立于怪物存活表。
    fn destroyed_object(
        &mut self, entry: &mut DungeonEntry, maps: &MapCatalog, index: u16,
    ) -> Result<bool> {
        if self.cleared() || entry.destruction_clear() != Some(false) {
            return Ok(false);
        }
        let room = entry.room().context("missing destruction room")?;
        let map = &maps.maps.get(&room.map_index).context("missing destruction MAP")?.map;
        let count = map.passive_objects.iter().filter(|r| r[0] == i32::from(index)).count()
            + map.dungeon.special_passive_objects.iter().filter(|r| r.index == i32::from(index)).count();
        let key = (room.start.position, index);
        let consumed = self.destroyed_objects.get(&key).copied().unwrap_or(0);
        if consumed >= count || !entry.record_destruction(index) {
            return Ok(false);
        }
        self.destroyed_objects.insert(key, consumed + 1);
        Ok(true)
    }

    /// 参考服 finishBossRoom 在有破坏目标时改由目标达成通关。两条路径共用一次计时与通知 31。
    fn finish(&mut self, entry: &DungeonEntry, frames: &mut Vec<Frame>, members: usize) {
        if entry.tower_floor().is_some(){return;}
        if self.clear.is_none() && entry.destruction_clear().unwrap_or_else(|| {
            !self.has_required_monsters()
            && !self.bosses.is_empty()
            && self.bosses.values().all(|v| *v)
            && entry.layout().map(|l| l.info.boss_position)
                == entry.room().map(|r| r.start.position)
        }) {
            self.boss_clear = None;
            self.revival_deadline = None;
            self.stop_clock();
            self.clear = Some((self.elapsed, members));
            frames.push(notification(DUNGEON_CLEAR, vec![]));
        }
    }

    /// pickupPartyItem 保留四个席位的原顺序。金币含死亡成员，物品只分给存活且可完整入包者。
    fn distribute(
        &mut self,
        uid: u16,
        position: [u8; 2],
        actor: u16,
        store: &crate::db::Connection,
        world: &crate::world::World,
        seats: [Option<(u16, i64)>; 4],
        updates: &mut Vec<(u16, Frame)>,
        party: Option<(&dnf_pvf::equipment::Catalog, [u8; 4])>,
        requested: bool,
    ) -> Result<Result<Frame, u8>> {
        let Some((_, item)) = self.ground.get(&uid).filter(|(p, _)| *p == position) else {
            return Ok(Err(0x15));
        };
        let rules = self.rules.as_ref().context("missing reward rules")?;
        if self.dead.contains(&actor) || !seats.iter().flatten().any(|s| s.0 == actor) {
            return Ok(Err(0x15));
        }
        let tx = store.unchecked_transaction()?;
        let mut ordinal = self.last_loot_slot;
        let mut staged = Vec::new();
        let mut b = uid.to_le_bytes().to_vec();
        b.extend(actor.to_le_bytes());
        if item.is_gold() {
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
                world.record_mentor_contribution(&tx, id, share, 0)?;
                staged.push((recipient, update));
                b.push(1);
                b.extend(share.to_le_bytes());
                b.push(0);
            }
        } else {
            let instance = self.transferred.get(&uid);
            let rule = instance.map(|i| &i.routing).or_else(|| rules.routing.get(&item.index))
                .context("missing loot rules")?;
            let grant = |db: &crate::db::Connection, id, write| match instance {
                Some(row) => row.grant(db, id, write),
                None => super::rewards::plan_instance(
                    db,
                    id,
                    rules,
                    item.index,
                    item.additional,
                    item.enhance,
                    item.value, write,
                ),
            };
            let roll = party.is_some() && rule.roll(requested);
            let mut eligible = [false; 4];
            let mut preferred = [false; 4];
            for (i, seat) in seats.iter().enumerate() {
                let Some((member, id)) = *seat else { continue };
                if self.dead.contains(&member) || (!roll && member != actor) {
                    continue;
                }
                if roll {
                    // 同一事务只读检查各席位的完整容量，最终只写胜者。
                    eligible[i] = grant(&tx, id, false)?.is_some();
                    if let Some((catalog, jobs)) = party {
                        preferred[i] = catalog
                            .0
                            .get(&item.index)
                            .is_some_and(|e| e.slot == 9 && e.allows_job(jobs[i]));
                    }
                } else {
                    eligible[i] = true;
                }
            }
            let Some((winner, dice, next)) =
                roll_winner(eligible, preferred, roll, ordinal, &mut rand::rng())
            else {
                return Ok(Err(4));
            };
            let (recipient, id) = seats[winner].context("empty loot seat")?;
            let Some((slot, update)) = grant(&tx, id, true)?
            else {
                return Ok(Err(4));
            };
            ordinal = next;
            staged.push((recipient, update));
            b.extend(dice);
            b.extend(recipient.to_le_bytes());
            b.extend(slot.to_le_bytes());
            b.push(rule.space);
        }
        b.extend([0; 4]);
        tx.commit()?;
        self.last_loot_slot = ordinal;
        updates.extend(staged);
        self.ground.remove(&uid);
        self.transferred.remove(&uid);
        Ok(Ok(notification(ITEM_PICKED, b)))
    }
}

/// PartyLootRules.RollPartyWinner 在合资格成员中轮转顺位，同点时后掷者减一。
fn roll_winner(
    eligible: [bool; 4],
    preferred: [bool; 4],
    roll: bool,
    previous: usize,
    rng: &mut impl Rng,
) -> Option<(usize, [u8; 4], usize)> {
    let count = eligible.iter().filter(|&&ok| ok).count();
    if count == 0 {
        return None;
    }
    let next = (previous + 1) % count;
    let mut dice = [0; 4];
    let mut winner = None;
    let mut best = 0;
    for (ordinal, i) in (0..4).filter(|&i| eligible[i]).enumerate() {
        if !roll {
            return Some((i, dice, next));
        }
        let min = 1 + 40 * u8::from(ordinal == next) + 30 * u8::from(preferred[i]);
        let value = rng.random_range(min..=99);
        dice[i] = value - u8::from(value == best);
        if dice[i] > best {
            best = dice[i];
            winner = Some(i);
        }
    }
    Some((winner?, dice, next))
}

/// 网络命令和已在频道确认的逾期死亡互斥，客户端正文无法指定内部来源。
enum PlayEvent<'a> {
    Command(&'a Frame),
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    BossClear(u16),
    Batch(u16, &'a crate::db::Transaction<'a>),
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    GmBoss(u16),
}

impl Session {
    /// 48915B 的副本主背包使用。服务器按真实槽选模板，成功提交后才登记冷却并发布余量。
    pub(crate) fn use_stackable(
        &mut self,
        store: &mut Store,
        body: &[u8],
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        use dnf_protocol::inventory::{Material, UseStackable, UPDATE_ITEM_LIST};
        let denied = vec![0, 19, 0];
        let actor = self.actor_id;
        let (Some(row), Some(data), Ok(req)) = (
            &self.selected, &mut self.loading_data, UseStackable::parse(body)
        ) else { return Ok(denied) };
        let war = store.parties.war_room(actor).is_some();
        let (tower, combat) = if war {
            let Some(combat) = store.parties.war_combat(actor) else { return Ok(denied) };
            (None, combat)
        } else {
            let Some((entry, combat)) = (if let Some(party) = store.parties.find(actor) {
                store.parties.battle(party)
            } else {
                self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
            }) else { return Ok(denied) };
            if entry.phase() != EntryPhase::Ready { return Ok(denied) }
            (entry.script().tower_consumables_only(), combat)
        };
        let mask = data.inventory_value()? ^ req.check;
        if !combat.can_use_item(actor)
            || !store.leases.contains(&row.id)
            || !valid_inventory_mask(self.loading_mask, mask, war)
        {
            return Ok(denied);
        }
        let Some(item) = data.inventory.item(0, req.slot) else { return Ok(denied) };
        let id = item.id;
        let Some(stk) = store.equipment.1.stackables.get(&id) else { return Ok(denied) };
        let unix = crate::avatar::now()?;
        if item.additional == 0
            // 47D840 只允许普通地下城模块 3 消耗召唤 APC 的物品，战场模块为 6。
            || war && stk.consumable.as_ref().and_then(|c| c.summon).is_some_and(|s| s.apc)
            || !stk.usable_in_room(id,row.character.level.into(),unix,tower)
            || !dnf_game::inventory::destination(&store.equipment, &store.archive, id)?.accepts(0, req.slot)
        {
            return Ok(denied);
        }
        let accepted_at = Instant::now();
        let repeat = combat.double_throw.get(&actor)
            .is_some_and(|cast| cast.permits(stk.projectile.as_deref(), accepted_at));
        let (origin, times) = combat.recovery.entry(actor)
            .or_insert_with(|| (accepted_at, Default::default()));
        let now = accepted_at.duration_since(*origin).as_millis() as i32;
        if !times.accepts_use(id, stk.cool_time, now, repeat) {
            return Ok(denied);
        }
        let Some(costs) = dnf_game::inventory::use_costs(&data.inventory, req.slot, stk) else {return Ok(denied)};
        // 实例期限可能来自获得时刻，不能只检查模板的绝对截止日期。
        use crate::db::OptionalExtension;
        let Some((acquired, expires)) = store.database.query_row(
            "SELECT acquired_at,expires_at FROM character_items WHERE character_id=?1 AND space=0 AND slot=?2 AND item_id=?3 AND additional=?4",
            crate::db::params![row.id,req.slot,id,item.additional],
            |r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?))).optional()? else {return Ok(denied)};
        let end=crate::avatar::stack_expiry(stk.period_days,acquired,expires)?;
        if end>0 && end<=unix {
            return Ok(denied);
        }
        let update = Frame {
            kind: 0,
            opcode: UPDATE_ITEM_LIST,
            body: Material::remaining(&costs, &data.inventory)?.body(false)?,
        };
        let mut inventory = data.inventory.clone();
        if !costs.is_empty() { inventory.apply(&update.body, false)?; }
        let tx = store.database.transaction()?;
        let balance = if let Some(amount) = stk.cera_voucher {
            let Some(account) = self.account else { return Ok(denied) };
            if crate::item_attr::locked(&tx, row.id, 0, req.slot)?
                || !stk.usable_jobs.get(row.character.job as usize).copied().unwrap_or(false) {
                return Ok(denied);
            }
            let Some(frame) = crate::cash_shop::credit_voucher(&tx, account, row.id, amount)? else {
                return Ok(denied);
            };
            Some(frame)
        } else {
            None
        };
        if !crate::timed_items::activate(&tx,row.id,id,stk,unix)?
            || !super::consume_stacks(&tx, row.id, data, &costs)? {
            return Ok(denied);
        }
        tx.commit()?;
        self.loading_mask = Some(mask);
        data.inventory = inventory;
        times.confirm_use(id, stk.cool_time, now, repeat);
        if let Some(ms) = stk.consumable.as_ref().and_then(|c| c.holy_blessing_ms) {
            // 扣除事务已提交。只对使用者保留一次自动复活，18h 不授予频道资格。
            let until = accepted_at + std::time::Duration::from_millis(ms as u64);
            combat.schedule_holy_blessing(actor, until, self.outbox.as_ref());
        }
        if let Some(summon) = stk.consumable.as_ref().and_then(|v|v.summon).filter(|v|v.apc) {
            combat.item_apcs.entry(actor).or_default().push(summon);
        }
        store.parties.slots_changed(actor, data);
        if !costs.is_empty() { updates.push(update); }
        if let Some(frame) = balance {
            data.receive(frame.opcode, &frame.body)?;
            updates.push(frame);
        }
        Ok(req.success())
    }

    /// 94524C..945324 建立的角色可经 501600 写入 +22D8。按原 2E 的来源区分角色与 MAP。
    pub(crate) fn register_summoned_apc(
        &mut self,
        store: &mut Store,
        packet: &dnf_protocol::nudp::PeerMessage,
    ) -> Result<bool> {
        use dnf_game::character::{equipment_effects::{EffectSource, timed_effects}, equipment_sets};
        use dnf_protocol::peer::{APC_NETWORK, CREATE_APC, SummonActorPacket, SummonOptions};
        use dnf_pvf::equipment::EquipmentEffect;
        let actor = self.actor_id;
        // 消费同一个 17h，装备召唤按本人注销，MAP 召唤按当前房主注销。
        if (packet.kind, packet.opcode) == (2, dnf_protocol::peer::DESTROY_OBJECT) {
            let Some(uid) = packet.destroyed_apc() else { return Ok(false) };
            let party = store.parties.find(actor);
            let host = party.map_or(actor, |p| p.host());
            let state = if let Some(p) = party {
                store.parties.battle(p).map(|(_, state)| state)
            } else {
                self.dungeon.as_mut().map(|i| &mut i.combat)
            };
            let Some(state) = state else { return Ok(false) };
            if let Some((_, active)) = state.action_apcs.values_mut().find(|v| v.0 == uid) {
                return Ok(actor == host && std::mem::take(active));
            }
            if state.summoned_apcs.get(&uid) != Some(&actor) { return Ok(false); }
            state.summoned_apcs.remove(&uid);
            return Ok(true);
        }
        if (packet.kind, packet.opcode) != (2, CREATE_APC) {
            return Ok(false);
        }
        let Ok(apc) = SummonActorPacket::decode(packet.opcode, &packet.body) else {
            return Ok(false);
        };
        if apc.source[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK {
            let party = store.parties.find(actor);
            let host = party.map_or(actor, |p| p.host());
            let Some((entry, state)) = (if let Some(p) = party {
                store.parties.battle(p)
            } else {
                self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
            }) else { return Ok(false) };
            if entry.phase() != EntryPhase::Ready { return Ok(false); }
            let Some(room) = entry.room() else { return Ok(false) };
            let maps = store.maps.as_ref().context("missing map catalog")?;
            return state.register_action_apc(&store.archive, &maps.maps[&room.map_index].map, room.gates.len(), actor, host, &apc);
        }
        if apc.source != [APC_NETWORK, actor] || apc.team != 0
            || apc.options != SummonOptions::equipment(apc.options.duration)
        {
            return Ok(false);
        }
        let (row, data) = store.parties.participant(actor)?;
        let level = i32::from(row.character.level);
        let Some(details) = data.local_details() else { return Ok(false) };
        let worn = &details.equipment;
        let sets = equipment_sets::collect(&store.equipment, worn)?;
        let sources = EffectSource::collect(&store.equipment, worn, &sets)?;
        let declared = sources.iter().flat_map(|s| &s.conditions).any(|condition| {
            timed_effects(&condition.effects).any(|(effect, duration)| {
                let EquipmentEffect::SummonApc(index, lv, _) = effect else { return false };
                *index == u32::from(apc.index)
                    && i32::from(apc.level) == if *lv == -1 { level } else { *lv }
                    && duration == apc.options.duration
            })
        });
        let party = store.parties.find(actor);
        let Some((entry, state)) = (if let Some(p) = party {
            store.parties.battle(p)
        } else {
            self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
        }) else { return Ok(false) };
        let Some(room) = entry.room() else { return Ok(false) };
        let uid = apc.identity[1];
        let seats = state.room_members.unwrap_or([Some(actor), None, None, None]);
        if entry.phase() != EntryPhase::Ready || state.clear.is_some()
            || !seats.contains(&Some(actor)) || seats.contains(&Some(uid))
            || state.summoned_apcs.contains_key(&uid)
            || state.action_apcs.values().any(|&(id, _)| id == uid)
            || matches!(&room.start.info, MapInfo::Create(data) | MapInfo::Recreate(data)
                if data.monsters.iter().any(|m| m.is_apc() && m.monster_unique_id == uid))
        {
            return Ok(false);
        }
        if let Some(permits) = state.item_apcs.get_mut(&actor)
            && let Some(i) = permits.iter().position(|s| {
                let [low,high] = s.levels(level);
                s.index==u32::from(apc.index) && (low..=high).contains(&i32::from(apc.level))
                    && s.duration==apc.options.duration
            }) {
            permits.remove(i);
        } else if !declared {return Ok(false)}
        state.summoned_apcs.insert(uid, actor);
        Ok(true)
    }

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
        if domain != 0x211 && domain != 0x111 {
            // 7A7E60 的席位域只允许对等控制，绝不写入地图 UID 的 42/127 授权表。
            return Ok(uid != u16::MAX
                && seats
                    .iter()
                    .enumerate()
                    .any(|(i, a)| a.is_some() && domain == passive_network(i as u8)));
        }
        let tracked = state.alive.get(&uid).is_some_and(|m|m.is_apc()==(domain==0x111))
            || domain == 0x211 && state.nonblocking.contains(&uid);
        if !tracked || state.bosses.get(&uid) == Some(&true) {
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
        // RevivalHandler 的 43 没有命令应答，加载中或已离场时只丢弃迟到的报告。
        if frame.opcode == DIE_CHARACTER && !self.room_ready(store) {
            return Ok(None);
        }
        self.play_event(store, PlayEvent::Command(frame), out)
    }

    /// ServerSession.MainLoop 在无输入时也处理免费牌超时，随后由队长发起六十秒自动回城。
    pub(crate) fn tick_settlement(
        &mut self,
        shared: &crate::Shared,
        deadline: Instant,
    ) -> Result<()> {
        let mut store = shared.actor_store(self.channel,self.actor_id)?;
        store.parties.sync_progress(self);
        let actor = self.actor_id;
        let party = store.parties.find(actor);
        let state = if let Some(p) = party {
            let Some((_, combat)) = store.parties.battle(p) else {
                return Ok(());
            };
            combat
        } else if let Some(run) = self.dungeon.as_mut() {
            &mut run.combat
        } else {
            return Ok(());
        };
        if state.tower_result.deadline.is_some() {
            return self.tick_tower(&mut store,deadline);
        }
        // ServerSession.MainLoop 的团灭回城独立于翻牌，复活、换局或通关会使旧期限失效。
        if state.revival_deadline == Some(deadline) && !state.cleared() && Instant::now() >= deadline {
            if let Some(p) = party {
                store.return_defeated_party(p)?;
                store.parties.sync_progress(self);
                return Ok(());
            }
            return self.giveup_game(&mut store);
        }
        if let Some(&at) = state.return_at.get(&actor) {
            if at == deadline {
                self.eplp_command(&mut store, 1, 2)?;
            }
            return Ok(());
        }
        if state.selection_deadline() != Some(deadline) {
            return Ok(());
        }
        let next = deadline + std::time::Duration::from_secs(60);
        state.return_at.insert(actor, next);
        let seat = party.and_then(|p| p.seat(actor)).unwrap_or(0);
        let auto = (0..4).map(|i| (seat + i) % 4).find(|&card| {
            !state
                .cards
                .values()
                .any(|p| p.selected[0].is_some_and(|(_, c)| c == card))
        });
        let outbox = self.outbox.clone().context("missing settlement outbox")?;
        outbox.schedule_settlement(next);
        if state.cards[&actor].selected[0].is_none()
            && let Some(card) = auto
        {
            let mut frames = Vec::new();
            let request = Frame {
                kind: 1,
                opcode: SELECT_CARD,
                body: vec![0, card],
            };
            if let Some(body) = self.play(&mut store, &request, &mut frames)? {
                outbox.queue(&Frame {
                    kind: 1,
                    opcode: SELECT_CARD,
                    body,
                });
            }
            for frame in frames {
                outbox.queue(&frame);
            }
            crate::mail::deliver_notices(&store);
        }
        Ok(())
    }

    /// CombatHandler.tickBossClear 在当前房间确认全部领主后等一秒，补发尚未正常上报的死亡。
    pub(crate) fn tick_boss_clear(
        &mut self,
        shared: &crate::Shared,
        deadline: Instant,
    ) -> Result<()> {
        let mut store = shared.actor_store(self.channel,self.actor_id)?;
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
        let targets: Vec<_> = state.alive.values().filter(|m|m.is_box_monster==0).map(|m|m.monster_unique_id).collect();
        if targets.is_empty(){state.boss_clear=None;return Ok(())}
        let mut out=Vec::new();
        let (_guard,())=self.room_event(shared,store,|session,room|{
            // 战斗对象与成长包先在本队快照中推进，数据库失败时还原地面掉落、死亡集合及加载值。
            let saved=session.clear_state(room)?.clone();
            let previous=(session.selected.clone(),session.loading_data.clone(),session.town_identity.clone());
            let db=room.database.for_room();
            let result=(||->Result<()>{
                let tx=db.unchecked_transaction()?;
                session.clear_state(room)?.boss_clear=None;
                for uid in targets {
                    session.play_event(room, PlayEvent::Batch(uid,&tx), &mut out)?;
                }
                tx.commit()?;
                Ok(())
            })();
            if result.is_err(){
                *session.clear_state(room)?=saved;
                (session.selected,session.loading_data,session.town_identity)=previous;
            }
            result
        })?;
        if let Some(q) = &self.outbox {
            for f in out {
                ensure!(q.queue(&f), "boss clear queue full");
            }
        }
        Ok(())
    }

    /// 清场前后只访问当前租约实际持有的挑战。
    fn clear_state<'a>(&'a mut self,store:&'a mut Store)->Result<&'a mut Combat>{
        if let Some(p)=store.parties.find(self.actor_id){
            Ok(store.parties.battle(p).context("missing party battle")?.1)
        }else{
            Ok(&mut self.dungeon.as_mut().context("missing solo battle")?.combat)
        }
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
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            PlayEvent::BossClear(_) => (DIE_MONSTER, &[][..]),
            PlayEvent::Batch(..) => (DIE_MONSTER, &[][..]),
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            PlayEvent::GmBoss(_) => (BOSS_CHECK, &[][..]),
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
        let mut jobs = [0;4];
        for (seat, id) in seats.iter().enumerate() {
            let Some(id) = id else { continue };
            let (member, _) = store.parties.participant(*id)?;
            levels[seat] = Some(member.character.level);
            jobs[seat]=member.character.job;
            recipients[seat] = Some((*id, member.id));
        }
        let mut frames = vec![];
        let mut updates = vec![];
        let mut pickups = vec![];
        let mut pickup_expiry = None;
        let mut grants = Vec::new();
        let mut quest_score = None;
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
            DEATHTOWER_STAGE_COMMAND => {
                let request = match DeathTowerStage::parse(body) {
                    Ok(DeathTowerStage::Start) => 1,
                    Ok(DeathTowerStage::Clear(_)) => 2,
                    Err(_) => return Ok(Some(vec![0, 19])),
                };
                let alive = seats.iter().flatten().any(|id| !state.dead.contains(id));
                let ok = entry.tower_floor().is_some() && alive && state.advance_tower_stage(request);
                if ok && let Some(at)=state.tower_deadline(entry,seats,Instant::now()){
                    store.parties.schedule_dungeon_settlement(seats,at);
                }
                return Ok(Some(if ok { vec![1] } else { vec![0, 19] }));
            }
            MOVE_MAP => {
                // 54F1ED 只统计活人，54F6AB 仍按实际队长提交。团灭时无人能选门。
                if !is_host || seats.iter().flatten().all(|id| state.dead.contains(id)) {
                    return Ok(Some(vec![0, 0x13]));
                }
                let fatigue = entry.script().uses_fatigue();
                let commit = || -> Result<()> {
                    if fatigue {
                        ensure!(
                            crate::stamina::charge(&store.database, &store.guild_rules, &store.world, &recipients, false)?.is_none(),
                            "换房疲劳扣除失败"
                        );
                    }
                    Ok(())
                };
                if entry.tower_floor().is_some() {
                    if MoveMap::parse(body).is_err() || state.tower_stage != 2 || !state.alive.is_empty() || entry.next_tower_map().is_none() {
                        return Ok(Some(vec![0, 19]));
                    }
                    frames.push(state.tower_map(entry, pvf, maps, members)?);
                } else {
                    let cmd = MoveMap::parse(body)?;
                    reply = state.travel(entry, pvf, maps, cmd, seats, &store.database, commit, &mut frames)?;
                }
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
                if reader.take(4).is_err() || reader.padding().is_err() {
                    return Ok(None);
                }
                if state.clear.is_none() && state.dead.insert(actor) {
                    if let Some((_, times)) = state.recovery.get_mut(&actor) {
                        times.cancel_repeat();
                    }
                    if let Some(at) = state.resolve_death(entry, seats, actor, Instant::now(), &mut frames) {
                        store.parties.schedule_dungeon_settlement(seats, at);
                    }
                }
            }
            USE_COIN => {
                let Ok(target) = reader.u16() else { return Ok(None) };
                if reader.padding().is_err() {
                    return Ok(None);
                }
                if !state.allowed(entry, actor) {
                    return Ok(Some(vec![0, 22]));
                }
                if !seats.contains(&Some(target)) || !state.revivable(target, Instant::now()) {
                    return Ok(Some(vec![0, 19]));
                }
                let account = self.account.context("missing revival account")?;
                let Some(balance) = revival::consume(&store.database, account, row.id)? else {
                    return Ok(Some(vec![0, 19]));
                };
                state.revive(actor, target);
                let mut notice = target.to_le_bytes().to_vec();
                notice.push(1);
                frames.push(notification(CHANGE_CHARAC_LIVE, notice));
                let [lo, hi] = target.to_le_bytes();
                reply = Some(vec![1, lo, hi]);
                updates.push(balance);
            }
            DIE_MONSTER if let Some(cmd) = DestroyPassiveObject::parse(body)? => {
                if is_host && state.destroyed_object(entry, maps, cmd.index)? {
                    state.finish(entry, &mut frames, members);
                }
            }
            DIE_MONSTER => 'report: {
                // 50B9C2 由控制者确认死亡。清场时 51D46B 触发的是无攻击者死亡。
                let uid = match event {
                    #[cfg(all(debug_assertions, not(feature = "packaged")))]
                    PlayEvent::BossClear(uid)=>uid,
                    PlayEvent::Batch(uid,_)=>uid,
                    _=>{
                    let cmd = DieMonster::parse(body)?;
                    if !state.can_report_death(pvf, room, &cmd, actor, host, seats)? {
                        return Ok(None);
                    }
                    cmd.uid
                    }
                };
                // CombatHandler.processMonsterDeath 只发无掉落、无勋章的 38，不进入奖励与清场路径。
                if state.nonblocking.remove(&uid) {
                    // 86A4F0 → 86A638 要求确实是保护目标，不能按非阻塞标记一概禁用复活。
                    if let MapInfo::Create(data) | MapInfo::Recreate(data) = &room.start.info {
                        state.cold_heart_destroyed |= data.monsters.iter().any(|m| {
                            m.monster_unique_id == uid && !m.is_apc()
                                && dnf_game::dungeon::battle::cold_heart(m.monster_index)
                        });
                    }
                    state.masters.remove(&uid);
                    let died = MonsterDied {uid, drops: Vec::new(), marks: u8::MAX, boss: None};
                    frames.push(notification(MONSTER_DIED, died.body()?));
                    break 'report;
                }
                let Some(monster) = state.alive.get(&uid) else {
                    return Ok(None);
                };
                // UID 在 29 中已经公开，未开门或尚有前一波存活时不允许提前结算。
                if monster.prefix != 0 && (!state.required(monster)
                    || state.alive.values().any(|m| m.prefix != 0 && m.prefix < monster.prefix))
                {
                    return Ok(None);
                }
                let hell=state.hell.as_ref().filter(|_|monster.prefix!=0);
                let placement = if let Some(plan)=hell {
                    let last=state.alive.values().all(|m|m.monster_unique_id==uid||m.prefix!=monster.prefix);
                    [1,if last{i32::from(plan.drops)}else{0}]
                }else if let Some(counts) = state.event_monster_drops.get(&uid) {*counts}
                else if monster.is_box_monster!=0 {[1,1]}else{maps.maps[&room.map_index]
                    .map
                    .dungeon
                    .drop_counts(monster.list_index,monster.is_apc())
                    .context("missing drop placement")?};
                let kind = usize::from(monster.role());
                let grow = state.creature_exp
                    && state.alive.values().all(|m| m.monster_unique_id == uid || !state.required(m));
                let rules = state.rules.as_mut().unwrap();
                let (drops, tower_points) = if entry.tower_floor().is_some() {
                    rules.tower_drops(pvf, monster, entry, members, &mut state.next_drop, &mut rand::rng())?
                } else { (rules.room_drops(
                    pvf,
                    monster,
                    entry,
                    placement,
                    members,
                    &mut state.next_drop,
                    room.start.dungeon_flags,
                )?, 0) };
                for (member, level) in recipients.into_iter().zip(levels) {
                    let (Some((id,character_id)), Some(level)) = (member, level) else {
                        continue;
                    };
                    if state.dead.contains(&id) {
                        if tower_points > 0 {
                            grants.push(Grant { actor: id, tower_points, ..Default::default() });
                        }
                        continue;
                    }
                    let exp = rules.experience(
                        entry,
                        level,
                        members,
                        monster.monster_level,
                        Some(monster),
                        hell.map_or(1, |p| u32::from(p.experience)),
                    )?;
                    if grow || tower_points > 0 || exp > 0 || crate::quest::has_active(match event {PlayEvent::Batch(_,tx)=>tx,_=>&store.database}, character_id)? {
                        grants.push(Grant {
                            actor: id,
                            grow,
                            tower_points,
                            quest:Some(dnf_pvf::quest::QuestEvent::Killed{
                                dungeon:entry.dungeon_index().context("missing dungeon index")?,
                                difficulty:entry.difficulty(),enemy:u32::from(monster.monster_index),
                                enemy_type:if monster.is_apc(){2}else{1},
                            }),
                            exp,
                            bonus_base: exp,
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
                    boss: if state.dummy_bosses.contains(&uid) {
                        Some(entry.layout().context("missing dummy route")?.info.boss_position)
                    } else {
                        None
                    },
                };
                frames.push(notification(MONSTER_DIED, died.body()?));
                // CombatHandler 在精英死亡后同步全队印记。抽取未增加时也会发出。
                if kind == 1 {
                    frames.push(notification(CITRIS_NOTIFICATION_50, vec![marks]));
                }
                death = Some((died, marks));
            }
            BOSS_CHECK => 'check: {
                let uid = match event {
                    #[cfg(all(debug_assertions, not(feature = "packaged")))]
                    PlayEvent::GmBoss(uid) => uid,
                    _ => {
                        let sender = reader.u16()?;
                        let uid = reader.u16()?;
                        let skill = reader.u32()?;
                        reader.padding()?;
                        if state.dummy_bosses.contains(&uid) {
                            // PartyRun.sendDungeonPacket 与正常 127 使用相同的队伍保序队列。
                            frames.push(notification(BOSS_CHECK, vec![0, 21]));
                            break 'check;
                        }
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
                        uid
                    }
                };
                state.bosses.insert(uid, true);
                let last = state.bosses.values().all(|v| *v);
                let mut body = vec![1, u8::from(last)];
                body.extend(uid.to_le_bytes());
                frames.push(notification(BOSS_CHECK, body));
                state.finish(entry, &mut frames, members);
                if last
                    && state.clear.is_none()
                    && (entry.script().normal_entry() || entry.script().power_entry())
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
                let (request, requested) = GetItem::parse_choice(body)?;
                if state.dead.contains(&actor) {
                    return Ok(Some(vec![0, 0x15]));
                }
                pickup_expiry = state.transferred.get(&request.uid)
                    .map(|instance| instance.expires).filter(|&end| end > 0);
                reply = Some(
                    match state.distribute(
                        request.uid,
                        pos,
                        actor,
                        &store.database,
                        &store.world,
                        recipients,
                        &mut pickups,
                        party.map(|_| (store.equipment.as_ref(), jobs)),
                        requested,
                    )? {
                        Ok(picked) => {
                            frames.push(picked);
                            vec![1]
                        }
                        Err(code) => vec![0, code],
                    },
                );
            }
            SET_PLAY_RESULT if entry.tower_floor().is_some() => return Ok(None),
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
                quest_score = Some(u16::from(score));
                let index = entry
                    .layout()
                    .context("missing clear layout")?
                    .info
                    .dungeon_index;
                let script = &store.channels.script;
                let channel = script.channel(crate::SERVER_GROUP, self.channel)?;
                let percent = script.clear_rate(channel, index);
                let now = crate::avatar::now()?;
                let events = match state.clear_events {
                    Some(locked) => locked,
                    None if count > 1 => return Ok(None),
                    None => ClearEvents::read(&store.database, [Some(jobs[0]), None, None, None], now)?,
                };
                let bonuses = ClearBonuses::for_members(
                    &store.database,
                    &store.equipment,
                    recipients,
                    rules,
                    events,
                    now,
                )?;
                let mut free: [Vec<(u32, u32)>; 4] = Default::default();
                let mut settlements = Vec::new();
                for (seat, (id, level)) in seats.into_iter().zip(levels).enumerate() {
                    let (Some(id), Some(level)) = (id, level) else {
                        continue;
                    };
                    let mut prize =
                        rules.settle(entry, level, count, score, elapsed, state.kills)?;
                    prize.apply_bonuses(percent, bonuses[seat])?;
                    let rolled=rules.clear_cards(pvf,entry,&prize,&mut rand::rng())?;
                    free[seat].clone_from(&rolled.rows[0]);
                    cards.insert(id,rolled);
                    let eligible=entry.script().risk_dungeon.unwrap_or_default()!=0
                        || super::rewards::penalty(level,entry.script().basis_level.context("missing level")?.try_into()?)>=1.;
                    settlements.push((id, level, prize, eligible));
                }
                for (id, level, mut prize, eligible) in settlements {
                    prize.reward.free.clone_from(&free);
                    let (exp, bonus_base) = prize.experience_award(level)?;
                    grants.push(Grant {
                        actor: id,
                        tower_points: 0,
                        bonus_base,
                        exp,
                        bonus: 0,
                        grow: false,
                        clear: Some((index, prize.unlocked)),
                        quest: Some(dnf_pvf::quest::QuestEvent::Cleared(
                            dnf_pvf::quest::ClearResult {
                                dungeon: index,
                                difficulty: entry.difficulty(),
                                members: count.try_into()?,
                                elapsed_ms: elapsed.into(),
                                revivals: Some(state.revivals),
                                hits: None,
                                technique: None,
                                style: None,
                                rank: None,
                            },
                        )),
                        guild_eligible: eligible,
                        result: Some(prize.result),
                        reward: Some(prize.reward),
                    });
                }
            }
            SCORE_SCROLL_STATE | CARD_SELECT_RIGHT_STATE if state.cards.contains_key(&actor) => {
                reader.padding()?;
                match (opcode, &mut state.selection) {
                    (SCORE_SCROLL_STATE, CardSelection::Score(done)) => {
                        done.insert(actor);
                    }
                    (CARD_SELECT_RIGHT_STATE, CardSelection::Deal(rights)) => {
                        let right = store.database.query_row(
                            "SELECT used_fatigue < max_fatigue FROM characters WHERE character_id=?1",
                            [row.id], |r| r.get::<_, u16>(0),
                        )?;
                        rights.insert(actor, right);
                    }
                    _ => return Ok(None),
                }
                if let Some(p) = party {
                    store.parties.release_selection(p);
                    return Ok(None);
                }
                let response = state.release_selection(seats);
                if let Some(at) = state.selection_deadline() {
                    self.outbox.as_ref().context("missing settlement outbox")?.schedule_settlement(at);
                }
                return Ok(response.map(|frame| frame.body));
            }
            SELECT_CARD => {
                let kind = usize::from(reader.u8()?);
                let card = reader.u8()?;
                reader.padding()?;
                let Some(prize) = state.cards.get(&actor) else {
                    return Ok(None);
                };
                let Some(deadline) = state.selection_deadline() else {
                    return Ok(None);
                };
                if kind > 1 || card >= 4 {
                    return Ok(None);
                }
                if (kind == 0 || Instant::now() < deadline)
                    && prize.selected[kind].is_none()
                    && !state
                        .cards
                        .values()
                        .any(|p| p.selected[kind].is_some_and(|(_, c)| c == card))
                    && let Some(frames) =
                        prize.claim(&store.database, &store.world, row.id, state.rules.as_ref().unwrap(), kind)?
                {
                    updates.extend(frames);
                    state.cards.get_mut(&actor).unwrap().selected[kind] =
                        Some((party.and_then(|p| p.seat(actor)).unwrap_or(0), card));
                    if state.cards[&actor].finished() {
                        let next =
                            Instant::now().min(deadline) + std::time::Duration::from_secs(60);
                        state.return_at.insert(actor, next);
                        self.outbox
                            .as_ref()
                            .context("missing settlement outbox")?
                            .schedule_settlement(next);
                    }
                    changed_card = true;
                }
                // BuildCardSelection 按牌号写两排归属，只在付费牌入账后附加该席奖励。
                let mut body = vec![1];
                for i in 0..4 {
                    let mut paid = None;
                    for k in 0..2 {
                        let owner = state.cards.values().find_map(|p| {
                            let (seat, c) = p.selected[k]?;
                            if c != i {
                                return None;
                            }
                            if k == 1 {
                                paid = Some(&p.rows[1]);
                            }
                            Some(seat)
                        });
                        body.push(owner.unwrap_or(255));
                    }
                    let items = paid.map_or(&[][..], Vec::as_slice);
                    body.push(items.len().try_into()?);
                    for &(id, value) in items {
                        body.extend(id.to_le_bytes());
                        body.extend(value.to_le_bytes());
                    }
                }
                reply = Some(body);
            }
            SCORE_SCROLL_STATE | CARD_SELECT_RIGHT_STATE => return Ok(None),
            _ => unreachable!(),
        }
        let mut paid = if let PlayEvent::Batch(_,tx)=event{
            store.stage_grants(tx,grants)?
        }else{
            store.commit_grants(grants)?
        };
        // 39 对全房公开，14 仅发各自余额；在其他席位能发起过门前更新全部加载校验。
        for (recipient, update) in pickups {
            if let Some(end) = pickup_expiry {
                if party.is_some() {
                    store.parties.schedule_pickup_expiry(recipient, end);
                } else if self.next_expiry == 0 || end < self.next_expiry {
                    self.next_expiry = end;
                }
            }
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
                state.retired.push(monster.clone());
                state.dummy_bosses.remove(&died.uid);
                if monster.prefix != 0
                    && let Some(plan) = &mut state.hell
                {
                    plan.cleared = state.alive.values().all(|m| m.prefix == 0);
                }
                if !state.has_required_monsters() {
                    state.creature_exp = false;
                }
                state.map_apcs.remove(&died.uid);
                for item in died.drops {
                    state.ground.insert(item.uid, (pos, item));
                }
                state.marks = marks;
                state.kills[usize::from(monster.role())] += 1;
                if !monster.is_apc(){*state.hunted.entry(monster.monster_index).or_default() += 1;}
                state.finish(entry, &mut frames, members);
            }
            if !cards.is_empty() {
                state.quest_score = quest_score;
            }
            state.cards.append(&mut cards);
        }
        // 两种领主通知顺序、破坏目标与超时补杀都经过 finish。组队活动按通关时的职业锁定。
        if let Some(p) = party && frames.iter().any(|f| f.opcode == DUNGEON_CLEAR)
            && let Some((_, state)) = store.parties.battle(p)
        {
            let active = std::array::from_fn(|seat| seats[seat].map(|_| jobs[seat]));
            state.clear_events = Some(ClearEvents::read(&store.database, active, crate::avatar::now()?)?);
        }
        // 只对本次新产生的通关通知累计一次。
        if let Some(p)=party && members>=2 && frames.iter().any(|f|f.opcode==DUNGEON_CLEAR)
            && let Some((entry,state))=store.parties.battle(p)
            && state.hell.is_none() && entry.script().uses_fatigue() {
            let rules=dnf_pvf::town::hellparty::HellParty::load(&store.archive)?;
            let highest=levels.into_iter().flatten().max().context("missing party levels")?;
            let difference=entry.script().basis_level.context("missing basis")?.abs_diff(i32::from(highest));
            let ancient=dnf_game::global::stage::IsAncientDungeon(entry.script());
            let difficulty=entry.difficulty();
            let value=store.parties.hell_progress.entry(p.id).or_insert_with(||rules.initial());
            *value=rules.grown(*value,members,difficulty,difference,ancient);
            frames.push(notification(HELL_PARTY_VALUE,rules.percent(*value).to_le_bytes().to_vec()));
        }
        if let Some(p) = party {
            for f in &frames {
                store.parties.broadcast(p, f);
            }
            if matches!(opcode, SELECT_CARD | USE_COIN)
                && let Some(body) = reply.take()
            {
                let response = Frame {
                    kind: 1,
                    opcode,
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
            if opcode == USE_COIN
                && let Some(body) = reply.take()
            {
                out.push(Frame {
                    kind: 1,
                    opcode,
                    body,
                });
            }
        }
        let mut guild_updates = std::collections::BTreeMap::new();
        for (id, stored, data, private) in paid {
            // syncGuild 的被动推送只在公会经验首次达到当前等级升级门槛时触发。
            if private.iter().any(|frame| frame.opcode == dnf_protocol::guild::GUILD_INFO)
                && data.guild.as_ref().is_some_and(|g| store.guild_rules.upgrade_ready(g.level, g.experience))
                && let Some((guild, _)) = crate::guild::membership(&store.database, stored.id)?
            {
                guild_updates.insert(guild, stored.id);
            }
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
        // 先装入本次各席位快照，再发布事务结束时的公会进度，避免后写者覆盖。
        // 只在房间归还给频道后同步本队以外的在线公会成员。
        store.guild_updates.extend(guild_updates.into_values());
        self.install_updates(store, &updates)?;
        if party.is_none() || !matches!(opcode, SELECT_CARD | USE_COIN) {
            out.extend(updates);
        }
        Ok(reply)
    }
}

/// 本轮击杀或通关对应的个人增量，计算期间不能把结果广播给其他席位。
#[derive(Default)]
struct Grant {
    tower_points: u32,
    grow: bool,
    quest:Option<dnf_pvf::quest::QuestEvent>,
    bonus_base: u32,
    guild_eligible: bool,
    actor: u16,
    exp: u32,
    bonus: u32,
    clear: Option<(u16, u8)>,
    result: Option<Vec<u8>>,
    reward: Option<ClearReward>,
}

type Paid = (u16, crate::Stored, PlayerData, Vec<Frame>);

impl Store {
    /// 先验证所有租约、成长包和下次加载校验，再一次性提交。任何成员失败都不会产生部分入账。
    fn commit_grants(&self, grants: Vec<Grant>) -> Result<Vec<Paid>> {
        if grants.is_empty() { return Ok(vec![]); }
        let tx = self.database.unchecked_transaction()?;
        let paid=self.stage_grants(&tx,grants)?;
        tx.commit()?;
        Ok(paid)
    }

    /// 普通击杀和清场共用逐怪结算，后续怪物按上一次已暂存的等级与任务进度计算。
    fn stage_grants(&self,tx:&crate::db::Transaction<'_>,grants:Vec<Grant>)->Result<Vec<Paid>>{
        let mut paid=Vec::new();
        // 同一公会的多个席位可能一起入账。先累计完本队的贡献，再给有增量的本人发最终值。
        let mut guild_changed = std::collections::BTreeSet::new();
        for grant in grants.iter().filter(|g| g.clear.is_some()) {
            let (row, _) = self.parties.participant(grant.actor)?;
            if crate::guild::settle(tx, &self.guild_rules, row.id, grant.guild_eligible)? {
                guild_changed.insert(row.id);
            }
        }
        for grant in grants {
            let id = grant.actor;
            let (row, data) = self.parties.participant(id)?;
            let (mut row, mut data) = (row.clone(), data.clone());
            let bonus = self.guild_rates.bonus(&tx, row.id, row.character.job, grant.bonus_base)?;
            let exp = grant.exp.checked_add(bonus).context("guild skill experience overflow")?;
            let mut packets=Vec::new();
            if grant.tower_points > 0 {
                let progress = data.progress.as_ref().context("missing tower progress")?;
                let points = progress.win_points.checked_add(grant.tower_points).context("win points overflow")?;
                ensure!(tx.execute("UPDATE character_progress SET win_points=?1 WHERE character_id=?2 AND win_points=?3",
                    crate::db::params![points, row.id, progress.win_points])? == 1, "stale win points");
                // 936050 读取主背包第二槽，进度通知 37 不会更新背包，过层前还需 14。
                packets.push(crate::cash_shop::currency(2,points)?);
                let update = dnf_protocol::inventory::Progress::new(progress.level, progress.experience, progress.skill_points, points);
                packets.push(notification(dnf_protocol::inventory::PROGRESS, update.body()));
            }
            if let Some(event)=grant.quest{
                self.advance_quests(&tx,&row,event,&mut packets)?;
            }
            let mut reward = grant.reward;
            if exp > 0 || grant.clear.is_some() {
                // AwardExperience 只按公会技能之前的基础经验取整。击杀写 37，通关写 35。
                let mentor = if exp > 0 {
                    self.mentor_bonus(tx, row.id, grant.bonus_base, grant.clear.is_some())?
                } else {
                    0
                };
                let exp = exp.checked_add(mentor).context("mentor experience overflow")?;
                let details = if let Some(prize) = &mut reward {
                    prize.mentor = mentor;
                    [0; 2]
                } else {
                    [grant.bonus, mentor]
                };
                packets.extend(self.stage_experience(tx, &mut row, id, exp, details, grant.clear)?.1);
            }
            if grant.grow && self.grow_creature(&tx, row.id, &mut packets)? {
                packets.extend(self.worn_frames(&tx, &row, id)?);
                packets.push(crate::quest::available(
                    self,
                    &tx,
                    row.id,
                    row.character.level,
                )?);
            }
            if grant.clear.is_some() && guild_changed.contains(&row.id) {
                packets.extend(crate::guild::notice(tx, row.id)?);
            }
            for frame in &packets {
                data.receive(frame.opcode, &frame.body)?;
            }
            LoadingValues::from_player(&data)?;
            if let Some(body) = grant.result {
                packets.insert(0, notification(PLAY_RESULT, body));
            }
            if let Some(prize) = reward {
                packets.push(notification(CLEAR_REWARD, prize.body()?));
            }
            paid.push((id, row, data, packets));
        }
        Ok(paid)
    }
}

#[cfg(test)]
include!("play_test.rs");
