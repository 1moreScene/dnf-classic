//! 纯 Rust 角色服务：账号认证、列表、角色创建、删除、选择与返回，SQLite 原子持久化。
use anyhow::{Context, Result, bail, ensure};
use dnf_protocol::{self as wire, Character, Frame, Reader};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
mod account;
mod admission;
mod avatar;
mod cargo;
mod cash_shop;
mod channel;
#[cfg(all(debug_assertions, not(feature = "packaged")))]
mod chat_gm;
mod console;
mod creature;
mod dev_seed;
mod dungeon;
mod experience;
mod fatigue_potion;
mod enchant;
mod item_attr;
mod booster;
mod item_grant;
mod options;
mod party;
mod peer_network;
use wire::party as group;
mod player_store;
mod convert;
mod mail;
mod npc;
mod production;
mod repair;
mod resources;
use resources::Resources;
mod learning;
mod tutorial;
mod guild;
mod power;
mod disjoint;
mod quest;
mod commerce;
mod upgrade;
mod timed_items;
mod stamina;
mod premium;
mod tls;
mod town_presence;
use std::{
    collections::BTreeSet,
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

/// CHANNELINFO 与本机 USERINFO0 共用当前频道的大区索引。
const SERVER_GROUP: u8 = 0;

/// Citris60 CharacterRecord.Town 与 characters.town_id 的初始值。
const INITIAL_TOWN: u8 = 1;

struct Store {
    disjoint_shops:std::collections::BTreeMap<u16,disjoint::Shop>,
    creature_growth: dnf_pvf::equipment::CreatureGrowth,
    quest_letters: std::collections::BTreeMap<String, String>,
    stackable_text: std::collections::BTreeMap<String, String>,
    quests: std::collections::BTreeMap<u16, dnf_pvf::quest::Quest>,
    tutorial_rewards: std::collections::BTreeMap<u8, Vec<[u32; 2]>>,
    guild_invites: std::collections::BTreeMap<i64,guild::Invitation>,
    guild_rates:guild::ExperienceRates,
    guild_rules: dnf_pvf::guild::GuildRules,
    power_rules: dnf_pvf::power::PowerRules,
    cash_shop: dnf_pvf::cash_shop::CashShopRules,
    channels: channel::Channels,
    pvp: dnf_pvf::pvp::Rules,
    dev_seed: Option<dev_seed::DevSeed>,
    progression: experience::Progression,
    character_documents: std::collections::BTreeMap<u8, dnf_pvf::character::Document>,
    favor: dnf_pvf::npc::favor::NpcFavorCatalog,
    npc_recipes: std::collections::BTreeSet<u32>,
    archive: dnf_pvf::Archive,
    entry_consumables: BTreeSet<u32>,
    equipment: dnf_pvf::equipment::Catalog,
    equipment_rules: dnf_game::character::equipment::EquipmentRules,
    equipment_types: Arc<std::collections::BTreeMap<u32, bool>>,
    stackables: BTreeSet<u32>,
    maps: Option<dnf_game::dungeon::MapCatalog>,
    database: Connection,
    leases: BTreeSet<i64>,
    names: dnf_pvf::names::NameRules,
    town: town_presence::TownPresence,
    parties: party::PartyRegistry,
    actor_ids: BTreeSet<u16>,
    next_actor_id: u16,
}
#[derive(Clone)]
struct Stored {
    id: i64,
    character: Character,
}
struct Session {
    loaded_mail: std::collections::BTreeSet<u32>,
    guild_registration: [Option<(i64,String)>;2],
    channel: u8,
    next_premium_sync: i64,
    premium_deadlines: std::collections::BTreeMap<u8, i64>,
    next_expiry: i64,
    next_lock_sync: i64,
    next_status: i64,
    stamina_transfer: Option<stamina::Transfer>,
    next_mood: i64,
    actor_id: u16,
    account: Option<i64>,
    roster: Vec<Stored>,
    selected: Option<Stored>,
    sequence: u16,
    handshake: bool,
    pending_entry: Option<wire::town::AreaState>,
    area: Option<wire::town::AreaState>,
    agit_origin: Option<[u8; 2]>,
    town_identity: Option<Frame>,
    outbox: Option<town_presence::Outbox>,
    selecting_dungeon: Option<i32>,
    dungeon: Option<dungeon::Instance>,
    loading_mask: Option<u32>,
    pending_derived_status: Option<wire::inventory::IncreaseStatus>,
    loading_data: Option<wire::player::PlayerData>,
    address: Option<wire::peer_network::PeerAddress>,
    peer_lease: Option<peer_network::Lease>,
    ticket: wire::tls::Ticket,
}
struct Shared {
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    gm_listener: std::net::IpAddr,
    store: Mutex<Store>,
    peers: std::collections::BTreeMap<u8, peer_network::PeerServices>,
    limits: admission::Limits,
    channel_tls: Arc<rustls::ServerConfig>,
}

impl Store {
    /// 每次选角读该角色最后保存的城镇。街道和坐标只在本次城镇会话内延续。
    fn character_town(&self, id: i64) -> Result<u8> {
        Ok(self
            .database
            .query_row(
                "SELECT town FROM character_area WHERE character_id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(INITIAL_TOWN))
    }

    /// 位置更新延续会话当前区域，避免过门后的第一步把持久化区域改回初始房间。
    fn save_area(&self, id: i64, state: &wire::town::AreaState) -> Result<()> {
        self.database.execute(
            "INSERT INTO character_area(character_id,town,area,x,y,direction) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(character_id) DO UPDATE SET town=excluded.town,area=excluded.area,x=excluded.x,y=excluded.y,direction=excluded.direction",
            params![id,state.town,state.area,state.position[0],state.position[1],state.direction],
        )?;
        Ok(())
    }
    /// 打开目录时校验目录树，按需读取并校验正文。显式离线检查额外遍历所有条目。
    fn load_pvf(
        resources: &Resources,
        verify_all: bool,
    ) -> Result<(dnf_pvf::Archive, dnf_pvf::equipment::Catalog, BTreeSet<u32>)> {
        let archive = resources.archive()?;
        if verify_all {
            for entry in archive.entries() {
                archive.read_entry(entry)?;
            }
        }
        let equipment = dnf_pvf::equipment::Catalog::load(&archive)?;
        let stackables =
            dnf_pvf::appearance::numbered_paths(&archive.read("stackable/stackable.lst")?)?
                .into_keys()
                .collect();
        Ok((archive, equipment, stackables))
    }
    /// 建立仅属于本项目的数据库，口令使用带随机盐的标准 PBKDF2 格式保存。
    fn open(path: &PathBuf, resources: &Resources) -> Result<Self> {
        let (archive, equipment, stackables) = Self::load_pvf(resources, false)?;
        let pvp = dnf_pvf::pvp::Rules::load(&archive)?;
        let names = dnf_pvf::names::NameRules::parse(
            &archive.read("etc/invalidname.etc")?,
            &archive.read("etc/slangname.etc")?,
        )?;
        // 启动时仍检查新角色入口，登录时按所选角色单独解析。
        dnf_game::town::login_entry(&archive, INITIAL_TOWN, 0)?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS schema_version(version INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS dnf_event_log(event_type INTEGER PRIMARY KEY CHECK(event_type BETWEEN 1 AND 65535 AND event_type<>9),parameter1 INTEGER NOT NULL DEFAULT -1 CHECK(parameter1 BETWEEN -1 AND 65535),parameter2 INTEGER NOT NULL DEFAULT 0 CHECK(parameter2 BETWEEN 0 AND 65535),start_time INTEGER NOT NULL DEFAULT 0 CHECK(start_time>=0),end_time INTEGER NOT NULL DEFAULT 0 CHECK(end_time>=0));
            INSERT INTO schema_version SELECT 2 WHERE NOT EXISTS(SELECT 1 FROM schema_version);
            CREATE TABLE IF NOT EXISTS accounts(account_id INTEGER PRIMARY KEY,account_name TEXT NOT NULL UNIQUE,password TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS game_options(account_id INTEGER PRIMARY KEY REFERENCES accounts(account_id) ON DELETE CASCADE,settings BLOB CHECK(length(settings)=84),keys BLOB CHECK(length(keys)=130));
            CREATE TABLE IF NOT EXISTS characters(character_id INTEGER PRIMARY KEY AUTOINCREMENT,account_id INTEGER NOT NULL REFERENCES accounts(account_id),slot_index INTEGER NOT NULL CHECK(slot_index BETWEEN 0 AND 15),name TEXT NOT NULL UNIQUE,job INTEGER NOT NULL CHECK(job BETWEEN 0 AND 5),level INTEGER NOT NULL DEFAULT 1,grow_type INTEGER NOT NULL DEFAULT 0,pvp_grade INTEGER NOT NULL DEFAULT 0,tutorial_completed INTEGER NOT NULL DEFAULT 0,created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(account_id,slot_index));
            CREATE TABLE IF NOT EXISTS character_completed_quests(character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,quest_id INTEGER NOT NULL,PRIMARY KEY(character_id,quest_id));
            CREATE TABLE IF NOT EXISTS character_area(character_id INTEGER PRIMARY KEY REFERENCES characters(character_id) ON DELETE CASCADE,town INTEGER NOT NULL,area INTEGER NOT NULL,x INTEGER NOT NULL,y INTEGER NOT NULL,direction INTEGER NOT NULL);")?;
        // 旧库的 CHECK(job=0) 需要重建主表；保留子表引用和已删除角色占用过的自增序号。
        db.pragma_update(None, "foreign_keys", false)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS pvp_record(character_id INTEGER PRIMARY KEY REFERENCES characters(character_id) ON DELETE CASCADE,wins INTEGER NOT NULL DEFAULT 0,losses INTEGER NOT NULL DEFAULT 0);")?;
        match tx.query_row("SELECT version FROM schema_version", [], |r| {
            r.get::<_, i64>(0)
        })? {
            1 => {
                let sequence = tx.query_row(
                    "SELECT coalesce(max(seq),0) FROM sqlite_sequence WHERE name='characters'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                tx.execute_batch("CREATE TABLE characters_v2(character_id INTEGER PRIMARY KEY AUTOINCREMENT,account_id INTEGER NOT NULL REFERENCES accounts(account_id),slot_index INTEGER NOT NULL CHECK(slot_index BETWEEN 0 AND 15),name TEXT NOT NULL UNIQUE,job INTEGER NOT NULL CHECK(job BETWEEN 0 AND 5),level INTEGER NOT NULL DEFAULT 1,grow_type INTEGER NOT NULL DEFAULT 0,pvp_grade INTEGER NOT NULL DEFAULT 0,tutorial_completed INTEGER NOT NULL DEFAULT 0,created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(account_id,slot_index));
                    INSERT INTO characters_v2(character_id,account_id,slot_index,name,job,level,grow_type,pvp_grade,tutorial_completed,created_at)
                    SELECT character_id,account_id,slot_index,name,job,level,grow_type,pvp_grade,tutorial_completed,created_at FROM characters;
                    DROP TABLE characters;
                    -- 仅在主表暂缺的这个改名语句保留引用原表名的物品锁触发器。
                    PRAGMA legacy_alter_table=ON;
                    ALTER TABLE characters_v2 RENAME TO characters;
                    PRAGMA legacy_alter_table=OFF;
                    UPDATE schema_version SET version=2;")?;
                tx.execute(
                    "UPDATE sqlite_sequence SET seq=max(seq,?1) WHERE name='characters'",
                    [sequence],
                )?;
                ensure!(
                    !tx.prepare("PRAGMA foreign_key_check")?.exists([])?,
                    "invalid character references"
                );
            }
            2 | 3 => {}
            _ => bail!("unsupported character database schema"),
        }
        // 旧频道始终下发模块 30。只迁移一次，不能在重启时跳过刚创建的角色。
        tx.execute_batch("UPDATE characters SET tutorial_completed=1
                          WHERE (SELECT version FROM schema_version)=2;
                          UPDATE schema_version SET version=3 WHERE version=2;")?;
        // 旧库只有决斗等级，首次升级沿用原先下发的等级下限。以后按实际累计经验读取。
        if !tx.prepare("SELECT 1 FROM pragma_table_info('characters') WHERE name='pvp_exp'")?.exists([])? {
            tx.execute_batch("ALTER TABLE characters ADD COLUMN pvp_exp INTEGER NOT NULL DEFAULT 0
                              CHECK(pvp_exp BETWEEN 0 AND 2147483647)")?;
            for (grade, &lower) in pvp.experience.iter().enumerate().skip(1) {
                tx.execute("UPDATE characters SET pvp_exp=?1 WHERE pvp_grade=?2", params![lower, grade])?;
            }
        }
        tx.commit()?;
        db.pragma_update(None, "foreign_keys", true)?;
        #[cfg(all(debug_assertions, not(feature = "packaged")))]
        db.execute_batch("CREATE TEMP TABLE gm_upgrade(character_id INTEGER,amplify INTEGER,success INTEGER,PRIMARY KEY(character_id,amplify))")?;
        player_store::schema(&db)?;
        guild::schema(&db)?;
        quest::schema(&db)?;
        creature::schema(&db)?;
        stamina::schema(&db)?;
        premium::schema(&db)?;
        mail::schema(&db)?;
        npc::schema(&db)?;
        tutorial::schema(&db)?;
        Ok(Self {
            creature_growth: dnf_pvf::equipment::CreatureGrowth::load(&archive)?,
            quest_letters: dnf_pvf::channel::strings(&resources.quest_text()?)?,
            stackable_text: dnf_pvf::channel::strings(&resources.stackable_text()?)?,
            quests: dnf_pvf::quest::Quest::catalog(&archive)?,
            tutorial_rewards: dnf_pvf::town::tutorial::tutorial_rewards(&archive)?,
            guild_invites:Default::default(),
            disjoint_shops:Default::default(),
            guild_rates:guild::ExperienceRates::load(&archive)?,
            guild_rules: dnf_pvf::guild::GuildRules::load(&archive)?,
            power_rules: dnf_pvf::power::PowerRules::load(&archive)?,
            cash_shop: dnf_pvf::cash_shop::CashShopRules::load(&archive)?,
            channels: channel::Channels::load(&archive, &resources.channel_text()?)?,
            pvp,
            dev_seed: None,
            progression: experience::Progression::load(&archive)?,
            character_documents: Default::default(),
            favor: dnf_pvf::npc::favor::NpcFavorCatalog::load(&archive)?,
            npc_recipes: dnf_pvf::recipe::CompoundRecipe::npc_recipes(&archive)?,
            entry_consumables: dnf_pvf::town::dungeon::DungeonScript::entry_consumables(&archive)?,
            equipment_rules: dnf_game::character::equipment::EquipmentRules::load(&archive)?,
            archive,
            equipment_types: Arc::new(
                equipment
                    .0
                    .iter()
                    .map(|(&id, e)| (id, e.avatar.is_some()))
                    .collect(),
            ),
            equipment,
            stackables,
            database: db,
            maps: None,
            leases: BTreeSet::new(),
            names,
            town: Default::default(),
            parties: Default::default(),
            actor_ids: BTreeSet::new(),
            next_actor_id: 1,
        })
    }
    /// 对照 TownPresence.Acquire 分配连接期 ActorId；保留 10000 起的副本动态对象编号区间。
    fn acquire_actor(&mut self) -> Result<u16> {
        for _ in 1..10000 {
            let id = self.next_actor_id;
            self.next_actor_id = if id == 9999 { 1 } else { id + 1 };
            if self.actor_ids.insert(id) {
                return Ok(id);
            }
        }
        bail!("channel actor identifiers exhausted")
    }
    /// 按账号和槽位读取角色，不向客户端暴露数据库主键。
    fn list(&self, account: i64) -> Result<Vec<Stored>> {
        let mut query=self.database.prepare("SELECT character_id,slot_index,name,job,grow_type,level,pvp_grade FROM characters WHERE account_id=?1 ORDER BY slot_index")?;
        let mut rows = query
            .query_map([account], |r| {
                Ok(Stored {
                    id: r.get(0)?,
                    character: Character {
                        slot: r.get(1)?,
                        name: r.get(2)?,
                        job: r.get(3)?,
                        growth: r.get(4)?,
                        level: r.get(5)?,
                        pvp_grade: r.get(6)?,
                        appearance: wire::default_appearance(r.get(3)?)
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    },
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for stored in &mut rows {
            self.roster_equipment(stored)?;
        }
        Ok(rows)
    }
    /// 在同一写事务中检查全服重名和十六槽容量，然后提交新角色。
    fn create(&mut self, account: i64, job: u8, name: &str) -> Result<Vec<u8>> {
        // Citris60-Server 的 CharacterStore.Records.cs 在建角时一次性写入 InitialCharacterWinPoints。
        const INITIAL_CHARACTER_WIN_POINTS: u32 = 10_000;
        if job > 5 || wire::name_bytes(name).is_err() || self.names.check(name).is_err() {
            return Ok(vec![0, 2]);
        }
        self.load_character_document(job)?;
        let tx = self
            .database
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx
            .query_row("SELECT 1 FROM characters WHERE name=?1", [name], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .is_some()
        {
            return Ok(vec![0, 18]);
        }
        let used: BTreeSet<i64> = tx
            .prepare("SELECT slot_index FROM characters WHERE account_id=?1")?
            .query_map([account], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let slot = (0..16i64).find(|slot| !used.contains(slot));
        let Some(slot) = slot else {
            return Ok(vec![0, 2]);
        };
        tx.execute(
            "INSERT INTO characters(account_id,slot_index,name,job) VALUES(?1,?2,?3,?4)",
            params![account, slot, name, job],
        )?;
        let id = tx.last_insert_rowid();
        Self::insert_progress(&tx, id, &self.character_documents[&job], INITIAL_CHARACTER_WIN_POINTS)?;
        if let Some(seed) = &self.dev_seed {
            seed.grant(&tx, id, job)?;
        }
        tx.commit()?;
        Ok(vec![1])
    }
}

impl Session {
    /// 选角和本机批量交付共用完整选角应答，保留十个在途槽与原表完成位。
    fn selection_body(
        &self,
        store: &Store,
        id: i64,
        town: u8,
        cera: u32,
        fatigue: &wire::town::Fatigue,
        expires: i64,
    ) -> Result<(Vec<u8>, bool, bool)> {
        let mut body = vec![1];
        body.extend((id as u32).to_le_bytes());
        body.extend(cera.to_le_bytes());
        body.extend(self.actor_id.to_le_bytes());
        body.extend(fatigue.used.to_le_bytes());
        body.extend(fatigue.maximum.to_le_bytes());
        body.extend(fatigue.buff.to_le_bytes());
        let seconds = (expires - avatar::now()?).clamp(0, i64::from(i32::MAX)) as u32;
        body.push(u8::from(seconds > 0) + self.premium_deadlines.len() as u8);
        let now = avatar::now()?;
        for (&kind, &end) in &self.premium_deadlines {
            body.push(kind);
            body.extend(((end - now).clamp(0, i64::from(i32::MAX)) as u32).to_le_bytes());
        }
        if seconds > 0 {
            body.push(43);
            body.extend(seconds.to_le_bytes());
        }
        body.extend([0; 4]);
        quest::selection(&store.database, id, &mut body)?;
        let completed = store.database.prepare_cached(
            "SELECT quest_id FROM character_completed_quests WHERE character_id=?1 ORDER BY quest_id"
        )?.query_map([id], |r| r.get::<_, u16>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mapped = dnf_game::town::travel::write_completed(&mut body, &store.archive, &completed)?;
        body.extend([town, 0]);
        let tutorial = tutorial::selection(&store.database, id, &mut body)?;
        body.extend([0; 4]);
        Ok((body, mapped, tutorial))
    }

    /// 选角入场和已核准的过门共用持久化与视野切换，拒绝的请求不会改变任何成员。
    fn enter_area(
        &mut self,
        store: &mut Store,
        state: wire::town::AreaState,
        frames: &mut Vec<Frame>,
    ) -> Result<()> {
        let private = dnf_pvf::town::Town::load(&store.archive, state.town)?
            .area(state.area)?
            .is_gate();
        if self.area.is_none() {
            self.sync_item_locks(store, frames, false)?;
        }
        let identity = self
            .town_identity
            .as_ref()
            .context("missing town identity")?;
        let scope = if state.town == 8 {
            let id = self.selected.as_ref().context("missing guild visitor")?.id;
            Some(store.member_agit(id)?.context("missing guild base")?.0)
        } else {
            None
        };
        store.save_area(
            self.selected
                .as_ref()
                .context("selected character missing")?
                .id,
            &state,
        )?;
        store.close_shop(self.actor_id);
        let out = self.outbox.get_or_insert_default();
        // 首次确认赛利亚房间时随入场快照发送一次。换区、回房和副本返回已有 area，此消息不受项目规范约束。
        if self.area.is_none() && private {
            let count = mail::pending(&store.database, self.selected.as_ref().context("missing recipient")?.id)?;
            if count > 0 {
                frames.push(mail::notice(count));
            }
            frames.push(town_presence::notification(
                wire::chat::CHAT,
                wire::chat::Chat::system_body(
                    "当前处于开发中，如有疑问 & BUG 反馈请加QQ群聊: 970187614，或访问仓库地址: https://github.com/1moreScene/dnf-classic",
                )?,
            ));
        }
        let before_area = frames.len();
        store
            .town
            .enter(self.channel, &state, identity, private, scope, frames, out)?;
        store.parties.enter(self, &state, private, scope)?;
        if self.area.is_none() {
            let played = store.parties.load_record(self.actor_id, &store.database, &store.pvp)?;
            if store.channels.pvp(self.channel) {
                store.parties.pvp_identities(self.actor_id, frames)?;
                frames.push(store.parties.pvp_list(self.channel)?);
                frames.push(store.parties.pvp_record(self.actor_id));
            } else if played {
                // 普通频道也要在首次区域确认前装入本人战绩，确保进城立即按 M 就能看到。
                frames.insert(before_area, store.parties.pvp_record(self.actor_id));
            }
        }
        self.agit_origin = dnf_game::town::agit_origin(self.area.as_ref(), self.agit_origin, state.town);
        if !private{store.send_shops(self.channel,&state,frames)?;}
        self.area = Some(state);
        Ok(())
    }
    /// 从最近成功下发的列表映射序号，并重新检查数据库中的账号、槽位及主键。
    fn candidate(&self, store: &Store, index: u8) -> Result<Option<Stored>> {
        let Some(expected) = self.roster.get(index as usize) else {
            return Ok(None);
        };
        Ok(store
            .list(self.account.context("unauthenticated")?)?
            .into_iter()
            .find(|row| row.id == expected.id && row.character.slot == expected.character.slot))
    }
    /// 发送锁内取得的账号快照，只有写出成功才替换本会话的列表序号映射。
    fn roster(&mut self, stream: &mut tls::Channel, rows: Vec<Stored>) -> Result<()> {
        let values: Vec<_> = rows.iter().map(|row| row.character.clone()).collect();
        wire::write_server(
            stream,
            &Frame {
                kind: 0,
                opcode: wire::USERINFO,
                body: wire::roster_body(&values)?,
            },
        )?;
        self.roster = rows;
        Ok(())
    }
    /// 分派角色命令，失败均保留已有角色记录与租约状态。
    fn dispatch(&mut self, stream: &mut tls::Channel, shared: &Shared, frame: Frame) -> Result<()> {
        if matches!(frame.opcode, wire::LOGIN | wire::account::REGISTER) {
            return self.account_request(stream, shared, frame);
        }
        let mut reader = Reader::new(&frame.body);
        if frame.opcode == wire::channel::CHANGE {
            return self.change_channel(shared, stream, reader);
        }
        let mut store = shared
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("character store poisoned"))?;
        store.parties.sync_progress(self);
        let mut reply = None;
        let mut send_roster = false;
        let mut before_reply = Vec::new();
        let mut selected_frames = Vec::new();
        let changes = store.database.total_changes();
        // 城镇药剂的 47 只允许紧接的一次 32 领回结果，不能跨换格或切换角色。
        if frame.opcode != wire::inventory::INCREASE_STATUS {
            self.pending_derived_status = None;
        }
        match frame.opcode {
            op if wire::pvp::Command::handles(op) => {
                let Store{parties,channels,pvp,database,town,..}=&mut *store;
                reply=Some(match wire::pvp::Command::parse(&frame){
                    Ok(wire::pvp::Command::Channels) if self.area.is_some() =>
                        wire::pvp::PvpChannels::default().body()?,
                    // 49 的配套统计尚未请求，不能让客户端主动提交的 61 改写胜负和段位。
                    Ok(wire::pvp::Command::Rank(_)) => vec![0, 19],
                    Ok(command) if channels.pvp(self.channel) && self.area.is_some()
                        && self.dungeon.is_none() && self.selecting_dungeon.is_none() =>
                        parties.pvp_command(self.actor_id, command, pvp, database,
                            channels.script.channel(SERVER_GROUP, self.channel)?.kind, town)?,
                    _=>vec![0,19],
                });
            }
            wire::town::START_GAME if self.pending_entry.is_none() && store.channels.pvp(self.channel) => {
                reply=Some(vec![0,19]);
            }
            0 => {
                // 正式客户端登录后复用空命令保活，认证前仍只允许一次握手。
                ensure!(
                    !self.handshake || self.account.is_some(),
                    "duplicate channel handshake"
                );
                reader.padding()?;
                self.handshake = true;
            }
            wire::peer_network::SET_IP => {
                ensure!(self.account.is_some(), "unauthenticated peer address");
                let nat = reader.u8()?;
                let inner = <[u8; 4]>::try_from(reader.take(4)?)?;
                let outer = std::net::Ipv4Addr::from(<[u8; 4]>::try_from(reader.take(4)?)?);
                let port = reader.u16()?.swap_bytes();
                let mtu = reader.u32()?;
                reader.string(64)?;
                reader.padding()?;
                ensure!(
                    (1..=4).contains(&nat)
                        && inner[0] != 0
                        && inner[0] < 224
                        && port != 0
                        && (576..=65507).contains(&mtu)
                        && std::net::IpAddr::V4(outer) == stream.sock.tcp.peer_addr()?.ip(),
                    "invalid peer address"
                );
                let address = wire::peer_network::PeerAddress {
                    actor_id: self.actor_id,
                    inner_ip: inner.into(),
                    outer_ip: outer,
                    port,
                    nat,
                    mtu,
                    account: self.account.context("missing peer account")?.try_into()?,
                    stamina: 0,
                };
                store.parties.address(self.actor_id, address.clone())?;
                self.address = Some(address);
                reply = Some(vec![1]);
            }
            wire::inventory::CLAIM_ITEM => {
                reply = Some(vec![self.claim_item(&mut store, reader, &mut before_reply, &mut selected_frames)? as u8]);
            }
            wire::chat::CHAT_COMMAND => {
                // 聊天没有命令应答，收件人（含本人）统一从通知 12 得到实际发言。
                if self.selected.is_some() && self.outbox.is_some()
                    && let Ok(command) = wire::chat::ChatCommand::parse(&frame.body)
                {
                    if wire::chat::is_command(&command.text) {
                        #[cfg(all(debug_assertions, not(feature = "packaged")))]
                        if chat_gm::permitted(shared.gm_listener, stream.sock.tcp.peer_addr()?.ip())
                            && let Some(action) = wire::chat::gm::parse(&command.text)
                            && let Err(error) = self.chat_gm(&mut store, action, &mut selected_frames)
                        {
                            eprintln!("GM 指令未执行：{error:#}");
                        }
                    } else {
                        let Store { parties, town, .. } = &mut *store;
                        parties.chat(self.actor_id, town, self.dungeon.is_some(), command);
                    }
                }
            }
            group::REQ_PEER
            | group::RES_PEER
            | group::SET_PARTY_INFO
            | group::LEAVE_PARTY
            | group::WALKOUT_PARTY
            | group::CHANGE_HOST => {
                let code = match group::Command::parse(&frame) {
                    Ok(cmd) => store.parties.command(self.actor_id, cmd)?,
                    Err(_) => 19,
                };
                reply = Some(if code == 0 {
                    if frame.opcode == group::RES_PEER {
                        let mut body = vec![1];
                        body.extend(&frame.body[..3]);
                        body
                    } else {
                        vec![1]
                    }
                } else if matches!(frame.opcode, group::REQ_PEER | group::RES_PEER) {
                    vec![0, code, frame.body.get(2).copied().unwrap_or_default()]
                } else {
                    vec![0, code]
                });
            }
            wire::options::SAVE_GAME_OPTION_1 | wire::options::SAVE_GAME_OPTION_2 => {
                let account = self.account.context("unauthenticated game option")?;
                store.save_options(account, frame.opcode, reader)?;
                return Ok(());
            }
            wire::GET_USERINFO if self.selected.is_some() => {
                let target = reader.u16()?;
                ensure!(reader.u8()? == 3, "unsupported inspection subtype");
                reader.padding()?;
                if let Some(info) = store.parties.inspection(self.actor_id, target)? {
                    selected_frames.push(info);
                }
            }
            wire::GET_USERINFO => {
                ensure!(
                    self.account.is_some() && self.selected.is_none(),
                    "invalid roster state"
                );
                reader.u16()?;
                ensure!(reader.u8()? == 2, "unsupported userinfo subtype");
                reader.padding()?;
                selected_frames.push(
                    store
                        .options(self.account.context("unauthenticated")?)?
                        .notification(),
                );
                send_roster = true;
            }
            wire::CREATE => {
                ensure!(self.account.is_some(), "unauthenticated create");
                if self.selected.is_some() {
                    reply = Some(vec![0, 19]);
                } else {
                    let job = reader.u8()?;
                    let name = reader.string(29)?;
                    reader.padding()?;
                    let result = store.create(self.account.expect("authenticated"), job, &name)?;
                    send_roster = result[0] == 1;
                    reply = Some(result);
                }
            }
            wire::DELETE | wire::SELECT => {
                ensure!(self.account.is_some(), "unauthenticated character command");
                let index = reader.u8()?;
                let confirmation = if frame.opcode == wire::DELETE {
                    Some(reader.string(29)?)
                } else {
                    None
                };
                reader.padding()?;
                let candidate = self.candidate(&store, index)?;
                if self.selected.is_some() {
                    reply = Some(vec![0, 19]);
                } else if let Some(mut row) = candidate {
                    if store.leases.contains(&row.id) {
                        reply = Some(vec![0, 19]);
                    } else if frame.opcode == wire::DELETE {
                        if confirmation.as_deref() != Some(&row.character.name) {
                            reply = Some(vec![0, 21]);
                        } else {
                            let tx = store
                                .database
                                .transaction_with_behavior(TransactionBehavior::Immediate)?;
                            // 词条 693 要求先退出公会。按 Handle_DELETE_CHARACTER 返回存储拒绝，保留连接。
                            if tx.prepare("SELECT 1 FROM guild_members WHERE character_id=?1")?.exists([row.id])? {
                                reply = Some(vec![0, 2]);
                            } else {
                                ensure!(tx.execute("DELETE FROM characters WHERE character_id=?1 AND account_id=?2 AND name=?3",params![row.id,self.account,row.character.name])?==1,"stale character deletion");
                                tx.commit()?;
                                reply = Some(vec![1]);
                                send_roster = true;
                            }
                        }
                    } else {
                        let town = store.character_town(row.id)?;
                        let entry = dnf_game::town::login_entry(&store.archive, town, self.actor_id)?;
                        let phase=self.stamina_transfer.take().map_or(stamina::Phase::Login,|t|
                            t.phase(row.id,store.channels.pvp(self.channel)));
                        let (mut notifications, cera, next_expiry, status) =
                            store.player_frames(&mut row, self.actor_id,phase)?;
                        let permissions = store
                            .database
                            .prepare_cached(
                                "SELECT dungeon_id,MAX(difficulty) FROM dungeon_permissions
                             JOIN characters USING(character_id) WHERE account_id=?1
                             GROUP BY dungeon_id ORDER BY dungeon_id",
                            )?
                            .query_map([self.account], |r| {
                                Ok((r.get::<_, u16>(0)?, r.get::<_, u8>(1)?))
                            })?
                            .collect::<rusqlite::Result<Vec<_>>>()?;
                        if !permissions.is_empty() {
                            notifications.push(town_presence::notification(
                                wire::dungeon::DUNGEON_PERMISSIONS,
                                wire::dungeon::permissions_body(&permissions)?,
                            ));
                        }
                        self.next_expiry = next_expiry;
                        self.town_identity = town_presence::identity(&notifications).cloned();
                        let mut data = dungeon::snapshot(
                            self.actor_id,
                            &notifications,
                            store.equipment_types.clone(),
                        )?;
                        self.next_status = status.next;
                        data.fatigue = Some(status.fatigue.clone());
                        self.premium_deadlines = premium::deadlines(&store.database, row.id)?;
                        let now = avatar::now()?;
                        for (&kind, &end) in &self.premium_deadlines {
                            data.premiums
                                .insert(kind, (end - now).clamp(0, i64::from(i32::MAX)) as u32);
                        }
                        self.loading_data = Some(data);
                        timed_items::restore(&store.database, row.id, &mut notifications)?;
                        selected_frames = notifications;
                        store.leases.insert(row.id);
                        {
                            let tx=store.database.unchecked_transaction()?;
                            quest::refresh_daily(&store,&tx,row.id)?;
                            tx.commit()?;
                        }
                        let (body, mapped, tutorial) = self.selection_body(
                            &store, row.id, town, cera, &status.fatigue, status.expires,
                        )?;
                        // 未登记的完成位不能自行分配，补发与交付时相同的可接列表。
                        if !mapped {
                            selected_frames.push(quest::available(&store, &store.database, row.id, row.character.level)?);
                        }
                        if tutorial {
                            selected_frames.push(town_presence::notification(
                                wire::dungeon::TUTORIAL_NOTIFICATION, b"0000000".to_vec(),
                            ));
                        }
                        self.pending_entry = Some(entry);
                        self.loaded_mail.clear();
                        self.selected = Some(row);
                        reply = Some(body);
                    }
                } else {
                    reply = Some(vec![0, 21]);
                }
            }
            wire::quest::ACCEPT_QUEST..=wire::quest::FINISH_QUEST => {
                reply = Some(self.quest(&mut store,&frame,&mut selected_frames)?);
            }
            wire::inventory::INCREASE_STATUS => {
                reply = Some(match self.fatigue_potion(&mut store, &frame, &mut selected_frames)? {
                    Some(result) => result,
                    None => self.increase_status(&mut store, &frame.body, &mut selected_frames)?,
                });
            }
            wire::booster::USE_BOOSTER_ITEM => {
                reply = Some(self.use_booster(&mut store, &frame.body, &mut selected_frames)?);
            }
            wire::town::RECOVER_STAMINA => {
                reply = Some(self.buy_stamina(&mut store, &frame.body, &mut selected_frames)?);
            }
            wire::item_attr::MOD_ITEM_ATTR => {
                reply = Some(self.modify_item_attr(&mut store, &frame, &mut selected_frames)?);
            }
            wire::item_attr::REQUEST_ITEM_LOCK..=wire::item_attr::REQUEST_ITEM_UNLOCK_CANCEL => {
                reply = Some(self.change_item_lock(&mut store, &frame, &mut selected_frames)?);
            }
            wire::avatar::ADD_AVATAR_SOCKET => {
                reply = Some(self.avatar(&mut store, &frame, &mut before_reply)?);
            }
            wire::avatar::MOVE_ITEMSPACE | wire::avatar::SORT_ITEM | wire::avatar::USE_AVATAR_EMBLEM => {
                reply = Some(self.avatar(&mut store, &frame, &mut selected_frames)?);
            }
            wire::inventory::USE_STACKABLE if self.dungeon.is_some() || store.parties.run(self.actor_id).is_some() => {
                reply = Some(self.use_stackable(&mut store, &frame.body, &mut selected_frames)?);
            }
            wire::inventory::USE_STACKABLE => {
                reply = Some(match self.fatigue_potion(&mut store, &frame, &mut selected_frames)? {
                    Some(result) => result,
                    None => self.enchant(&mut store, &frame, &mut selected_frames)?,
                });
            }
            wire::enchant::TRY_ENCHANT => {
                reply = Some(self.enchant(&mut store, &frame, &mut selected_frames)?);
            }
            wire::inventory::DROP_ITEM => {
                reply = Some(self.discard(&mut store, &frame, &mut selected_frames)?);
            }
            wire::inventory::DELETE_ITEM if frame.body.get(2..4) == Some(&1u16.to_le_bytes()) => {
                reply = Some(self.discard(&mut store, &frame, &mut selected_frames)?);
            }
            wire::inventory::DELETE_ITEM => {
                reply =
                    Some(self.consume_materials(&mut store, &frame.body, &mut selected_frames)?);
            }
            wire::avatar::DISJOINT_AVATAR => {
                reply = Some(self.disjoint_avatar(&mut store, &frame, &mut before_reply)?);
            }
            wire::mail::SEND_MAIL | wire::mail::MAILBOX_OPEN | wire::mail::MAILBOX_EXTRACT_ITEM | wire::mail::CHANGE_LETTER_STAT => {
                reply = Some(self.mail(&mut store, &frame, &mut before_reply)?);
            }
            wire::npc::USE_VENDING_MACHINE => {
                reply = Some(self.vending(&mut store,&frame,&mut selected_frames)?);
            }
            wire::npc::GIVE_GIFT_TO_NPC => {
                reply = Some(self.give_gift(&mut store, &frame, &mut selected_frames)?);
            }
            wire::production::REPAIR_DISJOINT_MACHINE | wire::production::UPGRADE_DISJOINT_MACHINE
            | wire::production::GIVEUP_EXPERT_JOB => {
                reply = Some(self.manage_expert(&mut store, &frame, &mut selected_frames)?);
            }
            wire::production::COMPOUND | wire::production::DISJOINT_ITEM
            | wire::production::COMPOUND_ITEM_BY_EXPERT_JOB | wire::production::LEARN_EXPERT_RECIPE => {
                reply = Some(self.produce(&mut store, &frame, &mut selected_frames)?);
            }
            wire::cash_shop::BUY_CERASHOP_ITEM | wire::cash_shop::CITRIS_CASH_BUTTON_PROBE => {
                self.cash_command(&mut store,&frame,&mut before_reply)?;
            }
            wire::commerce::BUY_ITEM | wire::commerce::SELL_ITEM => {
                reply = Some(self.commerce(&mut store, &frame, &mut selected_frames)?);
            }
            wire::upgrade::UPGRADE_ITEM
            | wire::upgrade::PURIFY_ITEM
            | wire::upgrade::INVEST_ITEM_AMPLIFY_OPTION => {
                reply = Some(self.upgrade_item(&mut store, &frame, &mut selected_frames)?);
            }
            wire::inventory::REPAIR_EQUIPMENT => {
                reply = Some(self.repair_equipment(&mut store, &frame.body)?);
            }
            wire::inventory::DECREASE_DURABILITY => {
                let slot = reader.u8()?;
                reader.padding()?;
                reply = Some(if self.decrease_durability(&mut store, slot)? {
                    vec![1, slot]
                } else {
                    vec![0, 0x15]
                });
            }
            wire::disjoint::CREATE_DISJOINT_STORE|wire::disjoint::REQUEST_DISJOINT_ITEM
            |wire::disjoint::ENTER_DISJOINT_STORE|wire::disjoint::CLOSE_DISJOINT_STORE=>{
                reply=self.disjoint_shop(&mut store,&frame,&mut selected_frames)?;
            }
            wire::guild::JOIN_POWER | wire::guild::SECEDE_POWER
            | wire::guild::CREATE_GUILD_AGIT | wire::guild::DELETE_GUILD_AGIT => {
                reply=Some(self.guild_service(&mut store,&frame,&mut selected_frames)?);
            }
            wire::guild::CALL_GUILD_INVITE..=wire::guild::GUILD_MASTER_DELEGATE
            | wire::guild::SET_SUB_GUILD_MASTER
            | wire::guild::CALL_GUILD_MEMBERS | wire::guild::CALL_GUILD_ALL_MEMBERS => {
                reply=self.guild_social(&mut store,&frame,&mut selected_frames)?;
            }
            wire::guild::OPEN_GUILD_CREATE_WINDOW | wire::guild::CHECK_GUILD_NAME_DOUBLE
            | wire::guild::CHECK_GUILD_ADDRESS_DOUBLE | wire::guild::CALL_GUILD_CREATE_RIGHT
            | wire::guild::CALL_GUILD_LEVEL_UP => {
                reply=self.guild_command(&mut store,&frame,&mut selected_frames)?;
            }
            wire::town::CHANGE_TUTORIAL_FLAG => {
                reply = self.change_tutorial_flag(&mut store, &frame.body)?;
            }
            wire::skill::LETHE_RESET_SKILL => {
                reply = Some(self.reset_by_lethe(&mut store, &frame.body, &mut before_reply)?);
            }
            wire::skill::BUY_SKILL if matches!(frame.body.first(),Some(200..=211)) => {
                reply=self.guild_command(&mut store,&frame,&mut selected_frames)?;
            }
            wire::skill::BUY_SKILL => {
                reply=Some(self.buy_skill(&mut store,&frame.body)?);
            }
            wire::skill::CHANGE_SKILLSLOT => {
                let slots = [reader.u8()?, reader.u8()?];
                reader.padding()?;
                let moved = self.change_skill_slot(&mut store, slots)?;
                reply = Some(if moved {
                    vec![1, slots[1], slots[0]]
                } else {
                    vec![0, 0x15]
                });
            }
            wire::dungeon::SELECT_DUNGEON => {
                let request = wire::dungeon::SelectDungeon::parse(&frame.body)?;
                let result = self.select_dungeon(&mut store, request, &mut selected_frames)?;
                if matches!(result, wire::dungeon::SelectDungeonReply::MissingHellTickets { .. }) {
                    // 先向每个席位显示全部缺票消息，只有发起命令的连接等待拒绝应答。
                    if let Some(p) = store.parties.find(self.actor_id) {
                        for actor in p.actors().filter(|a| *a != self.actor_id) {
                            for message in &selected_frames {
                                store.parties.whisper(actor, message);
                            }
                        }
                    }
                    before_reply.append(&mut selected_frames);
                }
                if !matches!(result, wire::dungeon::SelectDungeonReply::Accepted) || !self.in_tutorial() {
                    reply = Some(result.body()?);
                }
            }
            wire::dungeon::HELLPARTY_START => {
                // 6C5427 单向报告。错误房间、重复报告均不能创建波次或发放奖励。
                reader.padding()?;
                self.hellparty_start(&mut store);
            }
            wire::dungeon::SCORE_SCROLL_STATE
            | wire::dungeon::CARD_SELECT_RIGHT_STATE
            | wire::dungeon::SELECT_CARD
            | wire::dungeon::MOVE_MAP
            | wire::dungeon::USE_COIN
            | wire::dungeon::DIE_CHARACTER
            | wire::dungeon::DIE_MONSTER
            | wire::dungeon::BOSS_CHECK
            | wire::dungeon::SET_PLAY_RESULT
            | wire::dungeon::GET_ITEM => {
                reply = self.play(&mut store, &frame, &mut selected_frames)?;
            }
            wire::skill::USE_SKILL => {
                // 4EF0DC 只有客户端发送证据。项目按单向报告校验，不重复扣料、扣蓝或广播。
                let _report = wire::skill::UseSkill::parse(&frame.body)?;
            }
            wire::dungeon::FINISH_LOADING => {
                if store.parties.find(self.actor_id).is_some() {
                    store
                        .parties
                        .finish(self.actor_id, &frame.body, &mut self.loading_mask)?;
                } else {
                    let ready = self.finish_loading(&frame.body)?;
                    if self.in_tutorial() {
                        let id = self.selected.as_ref().context("missing character")?.id;
                        selected_frames.push(town_presence::notification(wire::town::FATIGUE,
                            stamina::fatigue(&store.database, id)?.body()));
                    }
                    selected_frames.push(ready);
                }
            }
            wire::dungeon::EPLP_COMMAND => {
                let phase = reader.u8()?;
                let action = reader.u8()?;
                reader.padding()?;
                self.eplp_command(&mut store, phase, action)?;
            }
            wire::dungeon::GIVEUP_GAME => {
                reader.padding()?;
                self.giveup_game(&mut store)?;
            }
            wire::town::CITRIS_COMMAND_142 => {
                // B22660 单人选图返回；本命令无正文，原命令表没有同步应答消费者。
                ensure!(self.area.is_some(), "not in town");
                reader.padding()?;
                if let Some(p) = store.parties.find(self.actor_id) {
                    if p.host() == self.actor_id {
                        let Store { parties, town, .. } = &mut *store;
                        parties.cancel(p, town)?;
                    }
                } else if self.dungeon.is_none() {
                    store.parties.solo(self.actor_id, false);
                    self.selecting_dungeon = None;
                }
            }
            wire::town::START_GAME if self.pending_entry.is_some() => {
                reader.padding()?;
                reply = Some(vec![0, 0x15]);
            }
            wire::town::START_GAME | wire::town::SET_USER_AREA => {
                use dnf_game::town::{Destination, destination, gate_at, minimum_level};
                let source = self.area.as_ref().context("not in town")?;
                let row = self
                    .selected
                    .as_ref()
                    .context("selected character missing")?;
                ensure!(store.leases.contains(&row.id), "missing character lease");
                let town = dnf_pvf::town::Town::load(&store.archive, source.town)?;
                let (_, map) = dnf_pvf::town::Map::load(&store.archive, town.area(source.area)?)?;
                let target = gate_at(&map, source.position.map(i32::from))
                    .map(|i| {
                        destination(&store.archive, source, map.town_movable_area[i], |id| {
                            self.loading_data.as_ref().is_some_and(|p| p.cleared(id))
                        })
                    })
                    .transpose()?;
                if frame.opcode == wire::town::SET_USER_AREA {
                    let state = wire::town::AreaState::read_request(self.actor_id, &mut reader)?;
                    reader.padding()?;
                    // B1E680 的落点没有普通传送门。复核当前 MAP 的 NPC 声明及完成记录。
                    let mut allowed = target == Some(Destination::Area(state.clone()));
                    if target == Some(Destination::GuildAgit) && self.dungeon.is_none() {
                        let stage = store.member_agit(row.id)?.map(|(_, stage)| stage);
                        allowed = dnf_game::town::agit_destination(
                            &store.archive, source, stage, self.agit_origin,
                        )?.as_ref() == Some(&state);
                    }
                    // 删除通知 204 后成员可能远离出口。仅允许返回该会话的原地图首个通路。
                    if !allowed && source.town == 8 && self.dungeon.is_none()
                        && store.member_agit(row.id)?.is_none()
                    {
                        allowed = dnf_game::town::deleted_agit_exit(
                            &store.archive, source, self.agit_origin,
                        )?.as_ref() == Some(&state);
                    }
                    if !allowed && state.town != 8 && self.dungeon.is_none()
                        && dnf_game::town::travel::arrival(self.actor_id, state.town).as_ref() == Some(&state)
                        && store.database.query_row(
                            "SELECT EXISTS(SELECT 1 FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2)",
                            params![row.id, dnf_game::town::travel::REQUIRED_QUEST], |r| r.get::<_, bool>(0))?
                    {
                        for placement in &map.npcs {
                            let npc = dnf_pvf::npc::Npc::load(&store.archive, placement.id.try_into()?)?;
                            if npc.role("[move town]") == Some(i32::from(state.town)) {
                                allowed = true;
                                break;
                            }
                        }
                    }
                    if self.selecting_dungeon.is_none()
                        && store.parties.run(self.actor_id).is_none()
                        && allowed
                    {
                        reply = Some(vec![0, 0]);
                        self.enter_area(&mut store, state, &mut selected_frames)?;
                    } else {
                        reply = Some(vec![0, 1]);
                    }
                } else {
                    reader.padding()?;
                    if self.selecting_dungeon.is_none()
                        && store.parties.run(self.actor_id).is_none()
                        && let Some(Destination::WorldMap(id)) = target
                        && let world = dnf_pvf::town::WorldMap::load(&store.archive, id)?
                        && let Some(min) = minimum_level(&store.archive, &world)?
                        && min <= i32::from(row.character.level)
                    {
                        let selection = store.world_selection(self.actor_id, &world)?;
                        if let Some(p) = store.parties.find(self.actor_id) {
                            let Store {
                                parties,
                                leases,
                                town,
                                ..
                            } = &mut *store;
                            let code = parties.begin(self.actor_id, p, id, min, leases, town, selection)?;
                            reply = Some(if code == 0 { vec![1] } else { vec![0, code] });
                        } else {
                            store.parties.solo(self.actor_id, true);
                            self.selecting_dungeon = Some(id);
                            reply = Some(vec![1]);
                            selected_frames.extend(selection);
                        }
                    } else {
                        reply = Some(vec![0, 1]);
                    }
                }
            }
            wire::town::SET_USER_POSITION => {
                let row = self
                    .selected
                    .as_ref()
                    .context("town position needs selected character")?;
                ensure!(
                    self.account.is_some() && store.leases.contains(&row.id),
                    "missing character lease"
                );
                let position = [reader.u16()?, reader.u16()?];
                let direction = reader.u8()?;
                let speed = reader.u16()?;
                reader.padding()?;
                // 单人选图期间冻结城镇位置，关闭后仍从触发门恢复。
                if self.selecting_dungeon.is_some()
                    || self.dungeon.is_some()
                    || store.parties.run(self.actor_id).is_some()
                {
                    return Ok(());
                }
                if self.pending_entry.is_some() && tutorial::pending(&store.database, row.id)? {
                    return Ok(());
                }
                // 首包只提供坐标和方向，城镇与区域沿用此次选角解析的入口。
                let mut state = self
                    .area
                    .clone()
                    .or_else(|| self.pending_entry.take())
                    .context("missing selected town entry")?;
                state.position = position;
                state.direction = direction;
                if self.area.is_none() {
                    selected_frames.push(town_presence::user_state(self.actor_id));
                    self.enter_area(&mut store, state, &mut selected_frames)?;
                } else {
                    store.save_area(row.id, &state)?;
                    store.move_shop_owner(self.actor_id,state.position);
                    store.town.move_user(&state, speed)?;
                    store.parties.moved(&state);
                    self.area = Some(state);
                }
            }
            wire::RETURN => {
                ensure!(self.account.is_some(), "unauthenticated return");
                reader.padding()?;
                if self.pending_entry.is_some()
                    && let Some(row) = &self.selected
                    && tutorial::pending(&store.database, row.id)?
                {
                    tutorial::complete(&store.database, row.id)?;
                }
                self.finish_stamina(&store, true)?;
                self.next_status = 0;
                if let Some(row) = self.selected.take() {
                    let Store { parties, town, .. } = &mut *store;
                    parties.disconnect(self.actor_id, town)?;
                    store.close_shop(self.actor_id);
                    store.town.leave(self.actor_id, None);
                    store.guild_invites.retain(|k,v| *k!=row.id&&v.source!=row.id);
                    store.leases.remove(&row.id);
                }
                self.next_expiry = 0;
                self.outbox = None;
                self.town_identity = None;
                self.dungeon = None;
                self.loading_data = None;
                self.next_lock_sync = 0;
                self.pending_entry = None;
                self.area = None;
                self.agit_origin = None;
                self.selecting_dungeon = None;
                reply = Some(vec![1, 0]);
            }
            _ => {
                reply = Some(vec![0, 2]);
            }
        }
        // 仅在写事务完成后消费收件人队列，移动和保活不查询邮箱。
        if changes != store.database.total_changes() {
            mail::deliver_notices(&store)?;
        }
        // 所有回复在同一份数据快照上生成，慢连接的写等待不能占住其它会话的数据库锁。
        let roster = send_roster
            .then(|| store.list(self.account.context("unauthenticated")?))
            .transpose()?;
        drop(store);
        for notification in before_reply {
            wire::write_server(stream, &notification)?;
        }
        if let Some(body) = reply {
            wire::write_server(
                stream,
                &Frame {
                    kind: 1,
                    opcode: frame.opcode,
                    body,
                },
            )?;
        }
        if let Some(rows) = roster {
            self.roster(stream, rows)?;
        }
        for notification in selected_frames {
            wire::write_server(stream, &notification)?;
        }
        Ok(())
    }
}

/// 执行独立客户端会话，断开或任何错误都会释放所选角色租约。
fn serve(socket: TcpStream, shared: Arc<Shared>, mut permit: admission::Permit) {
    let Ok((mut stream, ticket)) = tls::channel(socket, shared.channel_tls.clone()) else {
        return;
    };
    let actor_id = match shared
        .store
        .lock()
        .map_err(|_| anyhow::anyhow!("character store poisoned"))
        .and_then(|mut store| store.acquire_actor())
    {
        Ok(id) => id,
        Err(error) => {
            eprintln!("角色连接未建立：{error:#}");
            return;
        }
    };
    let mut session = Session {
        loaded_mail: Default::default(),
        guild_registration: Default::default(),
        channel: channel::OPEN[0],
        ticket,
        actor_id,
        account: None,
        roster: Vec::new(),
        selected: None,
        sequence: 0,
        handshake: false,
        pending_entry: None,
        area: None,
        agit_origin: None,
        next_premium_sync: 0,
        premium_deadlines: Default::default(),
        next_expiry: 0,
        next_lock_sync: 0,
        next_status: 0,
        stamina_transfer: None,
        next_mood: 0,
        town_identity: None,
        outbox: None,
        selecting_dungeon: None,
        dungeon: None,
        loading_mask: None,
        pending_derived_status: None,
        loading_data: None,
        address: None,
        peer_lease: None,
    };
    let result = (|| -> Result<()> {
        let info = session.initial_info(&shared, stream.sock.tcp.local_addr()?)?;
        wire::write_server(
            &mut stream,
            &Frame {
                kind: 0,
                opcode: 1,
                body: info,
            },
        )?;
        wire::write_server(
            &mut stream,
            &Frame {
                kind: 0,
                opcode: 0,
                body: wire::channel::TOKEN.to_vec(),
            },
        )?;
        loop {
            let pending = session.account.is_none();
            let public = session.outbox.is_some();
            let (frame, sequence) = if !pending && let Some(outbox) = session.outbox.clone() {
                let Some(command) = outbox.read_command(&mut stream, |request| {
                    if let Some(request) = request {
                        request.complete(&mut session, &shared);
                    }
                    if let Some(deadline)=outbox.due_settlement(){
                        session.tick_settlement(&shared,deadline).map_err(std::io::Error::other)?;
                    }
                    if let Some(at)=outbox.due_pvp(){
                        let mut store=shared.store.lock().map_err(|_|std::io::Error::other("store poisoned"))?;
                        store.parties.tick_pvp(session.actor_id,at);
                    }
                    if let Some(deadline) = outbox.due_boss_clear() {
                        session
                            .tick_boss_clear(&shared, deadline)
                            .map_err(std::io::Error::other)?;
                    }
                    session
                        .tick_status(&shared)
                        .map_err(std::io::Error::other)?;
                    session.check_expiry(&shared).map_err(std::io::Error::other)
                })? else {
                    return Ok(());
                };
                command
            } else {
                let Some(kind) = tls::next_kind(&mut stream)? else {
                    return Ok(());
                };
                if pending {
                    wire::read_account_command(&mut kind.as_slice().chain(&mut stream))?
                } else if kind[0] == 0 {
                    session.directory(&shared, &mut stream)?;
                    continue;
                } else {
                    wire::read_command(&mut kind.as_slice().chain(&mut stream))?
                }
            };
            if frame.kind == 2 {
                session.check_expiry(&shared)?;
                let packet = wire::nudp::PeerMessage {
                    kind: frame.kind,
                    opcode: frame.opcode,
                    body: frame.body,
                };
                let accepted = {
                    let mut store = shared
                        .store
                        .lock()
                        .map_err(|_| anyhow::anyhow!("character store poisoned"))?;
                    if matches!(packet.opcode, wire::peer::CREATE_APC | wire::peer::DESTROY_OBJECT) {
                        session.register_equipment_apc(&mut store, &packet)?;
                        false
                    } else {
                        session.register_master(&mut store, &packet)?
                    }
                };
                if accepted {
                    stream.write_all(&packet.encode())?;
                }
                continue;
            }
            ensure!(sequence == session.sequence, "unexpected command sequence");
            session.sequence = session.sequence.wrapping_add(1);
            if public {
                session.check_expiry(&shared)?;
            }
            session.dispatch(&mut stream, &shared, frame)?;
            if public != session.outbox.is_some() {
                let interval = if public {
                    tls::CHANNEL_IDLE
                } else {
                    Duration::from_millis(20)
                };
                stream.sock.tcp.set_read_timeout(Some(interval))?;
            }
            // 每次城镇命令（含空闲保活）处理完后核对已提交的成长，网络写出不持有数据库锁。
            if session.area.is_some()
                && let Some(row) = &mut session.selected
            {
                let mut store = shared
                    .store
                    .lock()
                    .map_err(|_| anyhow::anyhow!("character store poisoned"))?;
                if store.parties.run(actor_id).is_some() {
                    continue;
                }
                let mut updates = store.updated_stats(
                    row,
                    actor_id,
                    session
                        .loading_data
                        .as_ref()
                        .and_then(|data| data.skill_info.as_ref()),
                )?;
                session.mood_updates(&store,&mut updates)?;
                session.install_updates(&mut store, &updates)?;
                drop(store);
                for update in updates {
                    wire::write_server(&mut stream, &update)?;
                }
            }
            if pending && session.account.is_some() {
                stream.sock.authenticated()?;
                permit.authenticated();
            }
        }
    })();
    if result.is_ok() {
        stream.conn.send_close_notify();
        let _ = stream.flush();
    }
    drop(session.peer_lease.take());
    if let Ok(mut store) = shared.store.lock() {
        store.parties.sync_progress(&mut session);
        if let Err(error) = session.finish_stamina(&store, false) {
            eprintln!("体力结算失败：{error:#}");
        }
        let Store { parties, town, .. } = &mut *store;
        if let Err(error) = parties.disconnect(session.actor_id, town) {
            eprintln!("组队清理失败：{error:#}");
        }
        store.close_shop(session.actor_id);
        store.town.leave(session.actor_id, None);
        store.actor_ids.remove(&session.actor_id);
        store.channels.connected.remove(&session.actor_id);
        if let Some(row) = session.selected {
            store.guild_invites.retain(|k,v| *k!=row.id&&v.source!=row.id);
            store.leases.remove(&row.id);
        }
    }
    if let Err(error) = result {
        eprintln!("角色会话结束：{error:#}");
    }
}

/// 启动本地开发频道，不预置账号，数据库文件独立于参考客户端。
fn run() -> Result<()> {
    let mut address = wire::DEFAULT_SERVER.to_owned();
    let mut console = false;
    let mut verify = false;
    let mut dev_seed_items = false;
    let mut database = if cfg!(feature = "packaged") {
        #[cfg(all(target_os = "macos", feature = "packaged"))]
        let path = wire::macos_data_dir().context("missing HOME")?.join("runtime/characters.sqlite");
        #[cfg(not(all(target_os = "macos", feature = "packaged")))]
        let path =
        env::current_exe()?
            .with_file_name("runtime")
            .join("characters.sqlite");
        path
    } else {
        PathBuf::from("runtime/characters.sqlite")
    };
    let mut resources = Resources::default_source();
    let args: Vec<_> = env::args().skip(1).collect();
    let mut at = 0;
    while at < args.len() {
        match args[at].as_str() {
            // 调试脚本从构建产物取得共用端点，查询不会初始化数据库或监听端口。
            "--print-default-listen" => {
                println!("{}", wire::DEFAULT_SERVER);
                return Ok(());
            }
            "--console" => console = true,
            "--dev-seed-items" => dev_seed_items = true,
            "--verify-pvf" => verify = true,
            "--listen" | "--database" | "--pvf" => {
                let value = args.get(at + 1).context("missing option value")?;
                if args[at] == "--listen" {
                    address = value.clone();
                } else if args[at] == "--database" {
                    database = value.into();
                } else {
                    resources = Resources::Files(value.into());
                }
                at += 1;
            }
            "--help" => {
                println!(
                    "dnf-server [--listen {}] [--database runtime/characters.sqlite] [--pvf <Script.pvf>] [--verify-pvf] [--print-default-listen] [--console] [--dev-seed-items]\n{}\n--dev-seed-items 仅供开发阶段，创建角色时发放装扮和徽章，默认关闭。\n{}",
                    wire::DEFAULT_SERVER,
                    if cfg!(all(target_os = "macos", feature = "packaged")) {
                        "默认读取内嵌资源，数据库保存在 ~/Library/Application Support/dnf-classic/runtime 下。"
                    } else if cfg!(feature = "packaged") {
                        "默认读取内嵌资源，在程序所在目录的 runtime 下保存数据库。"
                    } else {
                        "默认读取 dnf-client/Script.pvf。"
                    },
                    console::HELP
                );
                return Ok(());
            }
            other => bail!("unknown option {other}"),
        }
        at += 1;
    }
    if verify {
        let (archive, equipment, _) = Store::load_pvf(&resources, true)?;
        println!(
            r#"{{"entries":{},"equipment":{},"avatars":{}}}"#,
            archive.entries().len(),
            equipment.0.len(),
            equipment
                .0
                .values()
                .filter(|item| item.avatar.is_some())
                .count()
        );
        return Ok(());
    }
    let mut store = Store::open(&database, &resources)?;
    if dev_seed_items {
        store.dev_seed = Some(dev_seed::DevSeed::load(&store.equipment)?);
        eprintln!("仅供开发阶段：已启用 --dev-seed-items，新建角色将获得装扮和徽章。");
    }
    let listener = TcpListener::bind(wire::channel_endpoint(&address).as_ref()).with_context(|| {
        format!("无法监听 {address}，请检查是否已有服务实例，或使用 --listen 指定独立地址")
    })?;
    let (channel_tls, relay_tls) = tls::configs(listener.local_addr()?.ip().is_loopback())?;
    let shared = Arc::new(Shared {
        #[cfg(all(debug_assertions, not(feature = "packaged")))]
        gm_listener: listener.local_addr()?.ip(),
        channel_tls,
        limits: Default::default(),
        store: Mutex::new(store),
        peers: channel::OPEN
            .into_iter()
            .map(|id| {
                Ok((
                    id,
                    peer_network::PeerServices::start(
                        listener.local_addr()?.ip(),
                        relay_tls.clone(),
                    )?,
                ))
            })
            .collect::<Result<_>>()?,
    });
    println!("{{\"listening\":\"{}\"}}", listener.local_addr()?);
    std::io::stdout().flush()?;
    if console {
        console::start(shared.clone())?;
    }
    for connection in listener.incoming() {
        let Ok(stream) = connection else { continue };
        let Ok(peer) = stream.peer_addr() else {
            continue;
        };
        let Some(permit) = admission::acquire(&shared.limits, peer.ip()) else {
            continue;
        };
        let shared = shared.clone();
        if let Err(error) = std::thread::Builder::new().spawn(move || serve(stream, shared, permit))
        {
            eprintln!("创建频道线程失败：{error}");
        }
    }
    Ok(())
}

/// 将启动失败转为明确退出码，不隐式更换端口或数据库。
fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}
