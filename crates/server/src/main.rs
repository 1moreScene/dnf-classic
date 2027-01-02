//! 纯 Rust 角色服务：账号认证、列表、角色创建、删除、选择与返回，MySQL 原子持久化。
use anyhow::{Context, Result, bail, ensure};
use dnf_protocol::{self as wire, Character, Frame, Reader};
use crate::db::{Connection, OptionalExtension, params};
#[macro_use]
mod server_log;
mod db;
mod room;
mod world;
mod metrics;
mod account;
mod admission;
mod avatar;
mod cargo;
mod cash_shop;
mod channel;
mod chat_gm;
mod console;
mod creature;
mod daily_items;
mod dev_seed;
mod dungeon;
mod experience;
mod fatigue_potion;
mod enchant;
mod item_attr;
mod booster;
mod megaphone;
mod item_grant;
mod options;
mod party;
mod network;
mod peer_network;
use wire::party as group;
mod player_store;
mod convert;
mod mail;
mod auction;
mod exchange;
mod private_store;
mod npc;
mod production;
mod repair;
mod resources;
use resources::Resources;
mod learning;
mod tutorial;
mod guild;
mod guild_chat;
mod whisper;
mod blacklist;
mod friends;
mod mentor;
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
mod disguise;
use std::{
    collections::BTreeSet,
    env,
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
    reward_rules: dungeon::RewardRules,
    busy: BTreeSet<u16>,
    guild_updates: BTreeSet<i64>,
    exchanges: exchange::PlayerTrades,
    private_stores: private_store::Registry,
    disjoint_shops:std::collections::BTreeMap<u16,disjoint::Shop>,
    creature_growth: Arc<dnf_pvf::equipment::CreatureGrowth>,
    creature_names: Arc<dnf_pvf::names::CreatureNameRules>,
    welcome_body: Arc<[u8]>,
    quest_letters: Arc<std::collections::BTreeMap<String, String>>,
    stackable_text: Arc<std::collections::BTreeMap<String, String>>,
    quests: Arc<std::collections::BTreeMap<u16, dnf_pvf::quest::Quest>>,
    tutorial_rewards: Arc<std::collections::BTreeMap<u8, Vec<[u32; 2]>>>,
    world: Arc<world::World>,
    guild_rates: Arc<guild::ExperienceRates>,
    guild_rules: Arc<dnf_pvf::guild::GuildRules>,
    mentor_rules: Arc<mentor::MentorRules>,
    power_rules: Arc<dnf_pvf::power::PowerRules>,
    cash_shop: Arc<dnf_pvf::cash_shop::CashShopRules>,
    channels: channel::Channels,
    pvp: Arc<dnf_pvf::pvp::Rules>,
    dev_seed: Option<Arc<dev_seed::DevSeed>>,
    progression: Arc<experience::Progression>,
    character_documents: std::collections::BTreeMap<u8, Arc<dnf_pvf::character::Document>>,
    favor: Arc<dnf_pvf::npc::favor::NpcFavorCatalog>,
    npc_recipes: Arc<std::collections::BTreeSet<u32>>,
    archive: Arc<dnf_pvf::Archive>,
    entry_consumables: Arc<BTreeSet<u32>>,
    daily_item_rules: Arc<[daily_items::Rule]>,
    require_party_size: bool,
    equipment: Arc<dnf_pvf::equipment::Catalog>,
    equipment_rules: Arc<dnf_game::character::equipment::EquipmentRules>,
    equipment_types: Arc<std::collections::BTreeMap<u32, bool>>,
    auction_catalog: Arc<dnf_pvf::auction::Catalog>,
    stackables: Arc<BTreeSet<u32>>,
    maps: Option<Arc<dnf_game::dungeon::MapCatalog>>,
    database: Connection,
    leases: world::Leases,
    names: Arc<dnf_pvf::names::NameRules>,
    town: town_presence::TownPresence,
    parties: party::PartyRegistry,
}
#[derive(Clone)]
struct Stored {
    costume: Option<disguise::Costume>,
    id: i64,
    character: Character,
}
struct Session {
    loaded_mail: std::collections::BTreeSet<u32>,
    town_announced: bool,
    guild_registration: Option<(i64,String)>,
    mentor_clock: mentor::Clock,
    channel: u8,
    area_dirty: bool,
    premium_version: u64,
    pending_returns: bool,
    retry_returns: bool,
    next_premium_sync: i64,
    premium_deadlines: std::collections::BTreeMap<u8, i64>,
    next_expiry: i64,
    daily_items: daily_items::Refresh,
    creature_clock: creature::Clock,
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
    network: Option<network::Config>,
    pvf_check: wire::tls::PvfCheck,
    favor_begin: u8,
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    gm_listener: Option<std::net::IpAddr>,
    lanes: std::collections::BTreeMap<u8,world::Lane>,
    world: Arc<world::World>,
    lobby: Mutex<channel::Channels>,
    pool: mysql::Pool,
    peers: std::collections::BTreeMap<u8, peer_network::PeerServices>,
    limits: admission::Limits,
    channel_tls: Arc<rustls::ServerConfig>,
}

impl Store {
    /// 换街道、进入副本和离线共用同一清理顺序，先撤销双方报价，再归还未售物品。
    fn end_player_commerce(&mut self, actor: u16) -> Result<()> {
        self.exchanges.cancel(actor, &self.parties);
        self.close_private_store(actor)
    }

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
            "INSERT INTO character_area(character_id,town,area,x,y,direction) VALUES(?1,?2,?3,?4,?5,?6) ON DUPLICATE KEY UPDATE town=VALUES(town),area=VALUES(area),x=VALUES(x),y=VALUES(y),direction=VALUES(direction)",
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
    /// 开发和正式服务端都只读取指向已安装 MySQL 库的配置。
    fn open(path: &PathBuf, resources: &Resources) -> Result<Self> {
        ensure!(path.extension().is_some_and(|ext| ext=="json"), "服务端需要 MySQL JSON 配置");
        let welcome_body = resources::welcome_body()?.into();
        let (archive, equipment, stackables) = Self::load_pvf(resources, false)?;
        let pvp = dnf_pvf::pvp::Rules::load(&archive)?;
        let names = dnf_pvf::names::NameRules::parse(
            &archive.read("etc/invalidname.etc")?,
            &archive.read("etc/slangname.etc")?,
        )?;
        // 启动时仍检查新角色入口，登录时按所选角色单独解析。
        dnf_game::town::login_entry(&archive, INITIAL_TOWN, 0)?;
        let db = Connection::mysql(path)?;
        mentor::check_schema(&db).context("请先应用 crates/server/mentor_upgrade.sql")?;
        // 首次入城必须下发好友表。旧库缺表时在监听前提示升级，避免已选角才断开。
        db.prepare("SELECT character_id,friend_id FROM character_friends LIMIT 1")?
            .exists([]).context("请先应用 crates/server/blacklist_upgrade.sql")?;
        private_store::recover(&db)?;
        let start=std::time::Instant::now();
        let mut reward_rules=dungeon::RewardRules::load(&archive)?;
        reward_rules.prepare_candidates(&archive)?;
        let maps=Some(Arc::new(dnf_game::dungeon::MapCatalog::load(&archive)?));
        metrics::sample("rules",start);
        let world=Arc::new(world::World::default());
        let etc_strings = dnf_pvf::channel::strings(&resources.channel_text()?)?;
        let creature_names = dnf_pvf::names::CreatureNameRules::load(&archive, &etc_strings)?;
        Ok(Self {
            busy: Default::default(),
            guild_updates:Default::default(),
            reward_rules,
            creature_growth: Arc::new(dnf_pvf::equipment::CreatureGrowth::load(&archive)?),
            creature_names: Arc::new(creature_names),
            auction_catalog: Arc::new(dnf_pvf::auction::Catalog::load(&archive)?),
            welcome_body,
            quest_letters: Arc::new(dnf_pvf::channel::strings(&resources.quest_text()?)?),
            stackable_text: Arc::new(dnf_pvf::channel::strings(&resources.stackable_text()?)?),
            quests: Arc::new(dnf_pvf::quest::Quest::catalog(&archive)?),
            tutorial_rewards: Arc::new(dnf_pvf::town::tutorial::tutorial_rewards(&archive)?),
            leases:world.leases.clone(),world,
            exchanges: Default::default(),
            private_stores: Default::default(),
            disjoint_shops:Default::default(),
            guild_rates: Arc::new(guild::ExperienceRates::load(&archive)?),
            guild_rules: Arc::new(dnf_pvf::guild::GuildRules::load(&archive)?),
            mentor_rules: Arc::new(mentor::MentorRules::load(&archive)?),
            power_rules: Arc::new(dnf_pvf::power::PowerRules::load(&archive)?),
            cash_shop: Arc::new(dnf_pvf::cash_shop::CashShopRules::load(&archive)?),
            channels: channel::Channels::load(&archive, &etc_strings)?,
            pvp: Arc::new(pvp),
            dev_seed: None,
            progression: Arc::new(experience::Progression::load(&archive)?),
            character_documents: Default::default(),
            favor: Arc::new(dnf_pvf::npc::favor::NpcFavorCatalog::load(&archive)?),
            npc_recipes: Arc::new(dnf_pvf::recipe::CompoundRecipe::npc_recipes(&archive)?),
            daily_item_rules: daily_items::load(&equipment, &archive)?,
            entry_consumables: Arc::new(dnf_pvf::town::dungeon::DungeonScript::entry_consumables(&archive)?),
            require_party_size: dungeon::require_party_size(path)?,
            equipment_rules: Arc::new(dnf_game::character::equipment::EquipmentRules::load(&archive)?),
            archive: Arc::new(archive),
            equipment_types: Arc::new(
                equipment
                    .0
                    .iter()
                    .map(|(&id, e)| (id, e.avatar.is_some()))
                    .collect(),
            ),
            equipment: Arc::new(equipment),
            stackables: Arc::new(stackables),
            database: db,
            maps,
            names: Arc::new(names),
            town: Default::default(),
            parties: Default::default(),
        })
    }
    /// 按账号和槽位读取角色，不向客户端暴露数据库主键。
    fn list(&self, account: i64) -> Result<Vec<Stored>> {
        let mut query=self.database.prepare("SELECT character_id,slot_index,name,job,grow_type,level,pvp_grade FROM characters WHERE account_id=?1 ORDER BY slot_index")?;
        let mut rows = query
            .query_map([account], |r| {
                Ok(Stored {
                    costume: None,
                    id: r.get(0)?,
                    character: Character {
                        slot: r.get(1)?,
                        name: r.get(2)?,
                        job: r.get(3)?,
                        growth: r.get(4)?,
                        level: r.get(5)?,
                        pvp_grade: r.get(6)?,
                        appearance: wire::default_appearance(r.get(3)?)?,
                    },
                })
            })?
            .collect::<crate::db::Result<Vec<_>>>()?;
        for stored in &mut rows {
            self.roster_equipment(stored)?;
        }
        Ok(rows)
    }
    /// 在同一写事务中检查全服重名和名册容量，然后提交新角色。
    fn create(&mut self, account: i64, job: u8, name: &str) -> Result<Vec<u8>> {
        // Citris60-Server 的 CharacterStore.Records.cs 在建角时一次性写入 InitialCharacterWinPoints。
        const INITIAL_CHARACTER_WIN_POINTS: u32 = 10_000;
        if !dnf_pvf::job::playable(job) || wire::name_bytes(name).is_err() || self.names.check(name).is_err() {
            return Ok(vec![0, 2]);
        }
        self.load_character_document(job)?;
        let tx = self
            .database
            .unchecked_transaction()?;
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
            .collect::<crate::db::Result<_>>()?;
        let slot = (0..wire::MAX_CHARACTERS as i64).find(|slot| !used.contains(slot));
        let Some(slot) = slot else {
            return Ok(vec![0, 2]);
        };
        if tx.insert_if_absent(
            "INSERT INTO characters(account_id,slot_index,name,job) VALUES(?1,?2,?3,?4)",
            params![account, slot, name, job],
        )? == 0 {return Ok(vec![0,18]);}
        let id = tx.last_insert_id();
        Self::insert_progress(&tx, id, &self.character_documents[&job], INITIAL_CHARACTER_WIN_POINTS)?;
        if let Some(seed) = &self.dev_seed {
            seed.grant(&tx, id, job)?;
        }
        tx.commit()?;
        Ok(vec![1])
    }
}

struct StreetEntry {
    private: bool,
    scope: Option<i64>,
    record: Option<wire::pvp::PvpRecord>,
}

impl Session {
    /// 新连接持有独立的选角和计时状态，隔离测试复用同一份会话初始化。
    fn new(actor_id: u16, ticket: wire::tls::Ticket) -> Self {
        Self {
            town_announced: false,
            loaded_mail: Default::default(),
            guild_registration: Default::default(),
            mentor_clock: Default::default(),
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
            area_dirty:false,
            premium_version:0,
            pending_returns:false,
            retry_returns:false,
            next_premium_sync: 0,
            premium_deadlines: Default::default(),
            next_expiry: 0,
            daily_items: Default::default(),
            creature_clock: Default::default(),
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
        }
    }

    /// 房间内仍可能保留原街道坐标，交易需另行核对角色所在房间。
    fn commerce_owner(&self, store: &Store) -> Option<i64> {
        self.item_owner(store)
            .filter(|_| store.parties.pvp_room(self.actor_id).is_none())
    }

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
        )?.query_map([id], |r| r.get::<_, u16>(0))?.collect::<crate::db::Result<Vec<_>>>()?;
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
        // TownAndTutorialHandlers 的 firstTownEntry 也覆盖教学回房，此时已恢复 area。
        let first_frame = (!self.town_announced).then_some(frames.len());
        let entry = self.prepare_area(store, &state, frames)?;
        self.publish_area(store, state, frames, entry)?;
        if let Some(index) = first_frame {
            self.mentor_online(store)?;
            frames.insert(index, self.initial_friends(store)?);
        }
        Ok(())
    }

    /// 普通选角入场和过门仅占用本人席位。持久化成功后再替换原街道视野。
    fn enter_street<'a>(
        &mut self,
        shared: &'a Shared,
        store: std::sync::MutexGuard<'a, Store>,
        state: wire::town::AreaState,
        frames: &mut Vec<Frame>,
    ) -> Result<std::sync::MutexGuard<'a, Store>> {
        // 上线后才入会的角色也要保留本次登录时刻，过门仍沿用原登记。
        let login = !self.town_announced;
        let first_frame = frames.len();
        let worker = store.detached();
        let (mut store, _, entry) = self.outside(
            shared,
            store,
            &[self.actor_id],
            worker,
            "street",
            |s, db| s.prepare_area(db, &state, frames),
        )?;
        self.publish_area(&mut store, state, frames, entry)?;
        if login {
            let worker = store.detached();
            (store, _, ()) = self.outside(shared, store, &[self.actor_id], worker, "guild",
                |session, db| {
                    session.mentor_online(db)?;
                    frames.insert(first_frame, session.initial_friends(db)?);
                    session.guild_presence(db, true)
                })?;
        }
        Ok(store)
    }

    /// 首次选角的锁定物品、邮件和决斗记录随本人的位置一起准备，期间不操作在线名册。
    fn prepare_area(
        &mut self,
        store: &Store,
        state: &wire::town::AreaState,
        frames: &mut Vec<Frame>,
    ) -> Result<StreetEntry> {
        let private = dnf_pvf::town::Town::load(&store.archive, state.town)?
            .area(state.area)?
            .is_gate();
        if self.area.is_none() {
            self.sync_item_locks(store, frames, false)?;
        }
        if !self.town_announced {
            frames.push(auction::notice());
            self.town_announced = true;
        }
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
            state,
        )?;
        self.area_dirty = false;
        // 首次确认赛利亚房间时随入场快照发送一次。换区、回房和副本返回已有 area。
        if self.area.is_none() && private {
            let count = mail::pending(
                &store.database,
                self.selected.as_ref().context("missing recipient")?.id,
            )?;
            if count > 0 {
                frames.push(mail::notice(count));
            }
            frames.push(town_presence::notification(
                wire::chat::CHAT,
                store.welcome_body.to_vec(),
            ));
        }
        let record = if self.area.is_none() {
            let row = self.selected.as_ref().context("未选角")?;
            Some(party::PartyRegistry::read_record(
                row,
                &store.database,
                &store.pvp,
            )?)
        } else {
            None
        };
        Ok(StreetEntry {
            private,
            scope,
            record,
        })
    }

    /// 视野与名册同时更新，广播只入队，不在这里读写数据库和网络。
    fn publish_area(
        &mut self,
        store: &mut Store,
        state: wire::town::AreaState,
        frames: &mut Vec<Frame>,
        StreetEntry {
            private,
            scope,
            record,
        }: StreetEntry,
    ) -> Result<()> {
        store.end_player_commerce(self.actor_id)?;
        store.parties.sync_progress(self);
        let identity = self
            .town_identity
            .as_ref()
            .context("missing town identity")?;
        store.close_shop(self.actor_id);
        let out = self.outbox.get_or_insert_default();
        let before_area = frames.len();
        store
            .town
            .enter(&store.parties, self.channel, &state, identity, private, scope, frames, out)?;
        store.parties.enter(self, &state, private, scope)?;
        store.world.register(self)?;
        if let Some(record) = record {
            let played = store.parties.install_record(self.actor_id, record)?;
            if store.channels.pvp(self.channel) {
                store.parties.pvp_identities(self.actor_id, frames)?;
                frames.push(store.parties.pvp_list(self.channel)?);
                frames.push(store.parties.pvp_record(self.actor_id));
            } else {
                // 普通频道首次区域确认前装入战场目录，后续增量按当前频道分发。
                let maps = store.maps.as_deref().context("缺少地图目录")?;
                frames.insert(before_area, store.parties.war_list(self.channel, &store.archive, maps)?);
                if played {
                    frames.insert(before_area, store.parties.pvp_record(self.actor_id));
                }
            }
        }
        self.agit_origin =
            dnf_game::town::agit_origin(self.area.as_ref(), self.agit_origin, state.town);
        if self.area.is_none() {
            store.power_announcements(self.channel, frames)?;
        }
        if !private {
            store.send_shops(self.channel, &state, frames)?;
        }
        self.area = Some(state);
        if !private {
            // 在区域名册完成前交付本街的个人商店，空表清除上一街道的显示。
            let end = frames.iter().rposition(|f| f.kind == 0 && f.opcode == wire::town::AREA_USERS)
                .context("缺少城镇区域名册")?;
            frames.insert(end, self.private_stores_in_area(store)?);
        }
        Ok(())
    }
    /// 同区位置只保留最后一份。首次入城、换区直接保存，离场和断线补写尚未落库的坐标。
    fn flush_area(&mut self, store: &Store) -> Result<()> {
        if self.area_dirty
            && let (Some(row), Some(area)) = (&self.selected, &self.area)
        {
            store.save_area(row.id, area)?;
            self.area_dirty = false;
        }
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
    /// 同一账号的建角、删角、选角和列表在独立连接上顺序完成，生成完整回复后归还连接。
    fn character_command(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        selected_frames: &mut Vec<Frame>,
    ) -> Result<(Option<Vec<u8>>, Option<Vec<Stored>>)> {
        let mut reader = Reader::new(&frame.body);
        let mut reply = None;
        let mut send_roster = false;
        match frame.opcode {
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
                    let name = reader.gbk_string(29)?;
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
                    Some(reader.gbk_string(29)?)
                } else {
                    None
                };
                reader.padding()?;
                let candidate = self.candidate(store, index)?;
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
                                .unchecked_transaction()?;
                            // 词条 693 要求先退出公会。按 Handle_DELETE_CHARACTER 返回存储拒绝，保留连接。
                            if tx
                                .prepare("SELECT 1 FROM guild_members WHERE character_id=?1")?
                                .exists([row.id])?
                                || auction::pending(&tx, row.id)?
                            {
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
                        let entry =
                            dnf_game::town::login_entry(&store.archive, town, self.actor_id)?;
                        let phase = self
                            .stamina_transfer
                            .take()
                            .map_or(stamina::Phase::Login, |t| {
                                t.phase(row.id, store.channels.pvp(self.channel))
                            });
                        let (mut notifications, cera, next_expiry, status) =
                            store.player_frames(&mut row, self.actor_id, phase)?;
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
                            .collect::<crate::db::Result<Vec<_>>>()?;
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
                        // 先记版本再读期限，查询期间的跨频道续约仍会触发下一次复查。
                        self.premium_version = store.database.premium_version();
                        self.premium_deadlines = premium::deadlines(&store.database, row.id)?;
                        self.pending_returns = premium::has_returns(&store.database, row.id)?;
                        self.retry_returns = false;
                        self.next_premium_sync = 0;
                        let now = avatar::now()?;
                        for (&kind, &end) in &self.premium_deadlines {
                            data.premiums
                                .insert(kind, (end - now).clamp(0, i64::from(i32::MAX)) as u32);
                        }
                        self.loading_data = Some(data);
                        timed_items::restore(&store.database, row.id, &mut notifications)?;
                        *selected_frames = notifications;
                        {
                            let tx = store.database.unchecked_transaction()?;
                            quest::refresh_daily(store, &tx, row.id)?;
                            tx.commit()?;
                        }
                        let (body, mapped, tutorial) = self.selection_body(
                            store,
                            row.id,
                            town,
                            cera,
                            &status.fatigue,
                            status.expires,
                        )?;
                        // 未登记的完成位不能自行分配，补发与交付时相同的可接列表。
                        if !mapped {
                            selected_frames.push(quest::available(
                                store,
                                &store.database,
                                row.id,
                                row.character.level,
                            )?);
                        }
                        if tutorial {
                            selected_frames.push(town_presence::notification(
                                wire::dungeon::TUTORIAL_NOTIFICATION,
                                b"0000000".to_vec(),
                            ));
                        }
                        self.pending_entry = Some(entry);
                        self.guild_registration = Default::default();
                        self.loaded_mail.clear();
                        ensure!(store.leases.insert(row.id), "角色租约冲突");
                        self.town_announced = false;
                        self.selected = Some(row);
                        self.daily_items = Default::default();
                        self.creature_clock = Default::default();
                        self.mentor_clock = Default::default();
                        selected_frames.extend(self.refresh_daily_items(store, now)?);
                        reply = Some(body);
                    }
                } else {
                    reply = Some(vec![0, 21]);
                }
            }
            _ => unreachable!(),
        }
        mail::deliver_notices(store);
        let roster = send_roster
            .then(|| store.list(self.account.context("unauthenticated")?))
            .transpose()?;
        Ok((reply, roster))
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
        let mut store = shared.actor_store(self.channel,self.actor_id)?;
        store.parties.sync_progress(self);
        let mut reply_opcode = frame.opcode;
        let mut reply = None;
        let mut roster = None;
        let mut before_reply = store.before_exchange(self.actor_id, &frame);
        let mut selected_frames = Vec::new();

        // 城镇药剂的 47 只允许紧接的一次 32 领回结果，不能跨换格或切换角色。
        if frame.opcode != wire::inventory::INCREASE_STATUS {
            self.pending_derived_status = None;
        }
        match frame.opcode {
            // 快速加入 101 共用命令号，类型 1 是战场，类型 0 仍由决斗场处理。
            op if matches!(op, 93..=95) || op == 101 && frame.body.first() == Some(&1) => {
                let code = match wire::warroom::Command::parse(&frame) {
                    Ok(cmd) if self.area.is_some() && self.dungeon.is_none()
                        && self.selecting_dungeon.is_none() => {
                        let outside = store.parties.war_room(self.actor_id).is_none();
                        let code = store.war_command(self.actor_id, cmd, std::time::Instant::now())?;
                        if outside && store.parties.war_room(self.actor_id).is_some() {
                            store.end_player_commerce(self.actor_id)?;
                        }
                        code
                    }
                    _ => 19,
                };
                reply = Some(if code == 0 { vec![1] } else { vec![0, code] });
            }
            wire::dungeon::DIE_MONSTER | wire::dungeon::USE_COIN | wire::dungeon::GET_ITEM
                if store.parties.war_room(self.actor_id).is_some() => {
                reply = store.war_play(self.actor_id, &frame, std::time::Instant::now())?;
                store.parties.sync_progress(self);
            }
            // 战场由 88 和 90 驱动。迟到的迷宫加载、领主与结果上报不能触发普通副本流程。
            wire::dungeon::FINISH_LOADING | wire::dungeon::BOSS_CHECK | wire::dungeon::SET_PLAY_RESULT
                if store.parties.war_room(self.actor_id).is_some() => {}
            wire::town::START_GAME | wire::town::SET_USER_AREA | wire::dungeon::SELECT_DUNGEON
                if store.parties.war_room(self.actor_id).is_some() || store.parties.is_assault_ghost(self.actor_id) => {
                reply = Some(vec![0, 19]);
            }
            op if wire::pvp::Command::handles(op) => {
                reply=Some(match wire::pvp::Command::parse(&frame){
                    Ok(wire::pvp::Command::Channels) if self.area.is_some() =>
                        wire::pvp::PvpChannels::default().body()?,
                    // 49 的配套统计尚未请求，不能让客户端主动提交的 61 改写胜负和段位。
                    Ok(wire::pvp::Command::Rank(_)) => vec![0, 19],
                    Ok(command) if store.channels.pvp(self.channel) && self.area.is_some()
                        && !store.parties.is_assault_ghost(self.actor_id)
                        && self.dungeon.is_none() && self.selecting_dungeon.is_none() =>
                    {
                        let body;
                        let outside = store.parties.pvp_room(self.actor_id).is_none();
                        (store,body)=self.duel_command(shared,store,command)?;
                        if outside && store.parties.pvp_room(self.actor_id).is_some() {
                            store.end_player_commerce(self.actor_id)?;
                        }
                        body
                    },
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
            wire::mentor::REQUEST_MEMBER_ENTER | wire::mentor::REQUEST_MEMBER_ENTER_REPLY
            | wire::mentor::MEMBER_SECEDE | wire::mentor::CALL_MEMBER_LIST => {
                if self.selected.is_some() {
                    let worker = store.detached();
                    (store, _, ()) = self.outside(shared, store, &[self.actor_id], worker, "mentor",
                        |s, db| s.mentor_command(db, &frame, &mut selected_frames))?;
                }
            }
            wire::friends::ADD_FRIEND | wire::friends::REMOVE_FRIEND
            | wire::blacklist::REGISTER_TO_BLACKLIST | wire::blacklist::DELETE_TO_BLACKLIST | wire::blacklist::REQUEST_BLACKLIST => {
                // 城镇首帧和社区窗口都能触发查询，账号行锁的等待不能占用整个频道。
                let result = if self.selected.is_some() {
                    let worker = store.detached();
                    let result;
                    (store, _, result) = self.outside(shared, store, &[self.actor_id], worker, "account",
                        |s, db| Ok(s.social(db, &frame, &mut before_reply)))?;
                    result
                } else {
                    self.social(&store, &frame, &mut before_reply)
                };
                reply = Some(result.unwrap_or_else(|error| {
                    server_error!("好友或黑名单操作失败：{error:#}");
                    vec![0, if matches!(frame.opcode, wire::friends::ADD_FRIEND | wire::friends::REMOVE_FRIEND) {21} else {19}]
                }));
            }
            wire::chat::CHAT_COMMAND if matches!(frame.body.first(), Some(1 | 7 | 33)) => {
                // Handle_CHAT 在解散公会和管理指令之前分流私聊。字段损坏也绝不落到公开频道。
                if self.selected.is_some() && self.outbox.is_some()
                    && let Ok(message) = wire::chat::Whisper::parse(&frame.body)
                    && store.parties.permit_social_chat(self.actor_id, &message.text)
                {
                    let worker = store.detached();
                    (store, _, ()) = self.outside(shared, store, &[self.actor_id], worker, "whisper",
                        |session, db| session.private_chat(db, &message, &mut selected_frames))?;
                }
            }
            wire::chat::CHAT_COMMAND if matches!(frame.body.first(), Some(13..=15)) => {
                if let Err(error) = self.megaphone(&mut store, &frame.body, &mut selected_frames) {
                    server_error!("拒绝喇叭：{error:#}");
                    reply = Some(vec![0, 8]);
                }
            }
            wire::chat::CREATURE_SEND_MESSAGE => {
                // 887DE0、887F40 只允许当前出战的波比喊话。玩家身份和收件范围取频道会话。
                if let Some(row) = &self.selected
                    && self.outbox.is_some()
                    && let Ok(command) = wire::chat::ChatCommand::parse_creature(&frame.body, self.actor_id)
                    && store.creature(&store.database, row.id)?.is_some_and(|pet| pet.kind == 20 && pet.fed)
                    && !store.creature_names.slang.contains(&command.text)
                {
                    let Store { parties, town, .. } = &mut *store;
                    parties.chat(self.actor_id, town, self.dungeon.is_some(), command, wire::chat::CREATURE_MESSAGE);
                }
            }
            wire::chat::CHAT_COMMAND => {
                // 普通发言回送通知 12，跨频道公会、师徒发言用携带姓名的通知 65。
                if self.selected.is_some() && self.outbox.is_some()
                    && let Ok(command) = wire::chat::ChatCommand::parse(&frame.body)
                {
                    if wire::chat::is_command(&command.text) {
                        #[cfg(all(debug_assertions, not(feature = "packaged")))]
                        let local = chat_gm::permitted(shared.gm_listener, stream.sock.tcp.peer_addr()?.ip());
                        #[cfg(not(all(debug_assertions, not(feature = "packaged"))))]
                        let local = false;
                        if let Some(action) = wire::chat::gm::parse(&command.text)
                            && (local || self.gm_enabled(&store)?)
                            && let Err(error) = self.chat_gm(&mut store, action, &mut selected_frames)
                        {
                            server_error!("GM 指令未执行：{error:#}");
                        }
                    } else if command.channel == wire::chat::Channel::Mentor && !command.disband_guild() {
                        if store.parties.permit_social_chat(self.actor_id, &command.text) {
                            let worker = store.detached();
                            (store, _, ()) = self.outside(shared, store, &[self.actor_id], worker, "mentor_chat",
                                |s, db| s.mentor_chat(db, &command))?;
                        }
                    } else if command.disband_guild() || command.channel == wire::chat::Channel::Guild {
                        if store.parties.permit_social_chat(self.actor_id, &command.text) {
                            (store, ()) = self.guild_event(shared, store, &frame, &mut before_reply,
                                |s, worker| s.guild_chat(worker, &command, &mut selected_frames))?;
                        }
                    } else {
                        let Store { parties, town, .. } = &mut *store;
                        parties.chat(self.actor_id, town, self.dungeon.is_some(), command, wire::chat::CHAT);
                    }
                }
            }
            _ if wire::exchange::is_command(&frame) => {
                reply = Some(self.exchange(&mut store, &frame)?);
            }
            wire::private_store::BUY_PRIVATE_STORE_ITEM..=wire::private_store::COMPLETE_PRIVATE_STORE => {
                reply = self.private_store(&mut store, &frame)?;
            }
            wire::auction::AUCTION_ASK_AVERAGE_PRICE..=wire::auction::AUCTION_MY_BIDDING_INFO => {
                // 无物品编号搜索的成功和失败均由命令 196 接收。
                let result = self.auction(&mut store, &frame, &mut before_reply)?;
                reply_opcode = result.opcode;
                reply = Some(result.body);
            }
            wire::guild::power::CHANGE_HP => {
                // 41FFF0 的 159 应答跳到公共出口。客户端只消费 148 通知。
                if self.item_owner(&store).is_some() {
                    store.report_assault_hp(self.actor_id, &frame.body)?;
                }
            }
            wire::guild::power::REVIVAL_ASSAULT_PLAYER => {
                let id = self.item_owner(&store);
                reply = Some(store.revival_assault(self.actor_id, id, &frame.body)?.body());
            }
            wire::guild::power::COMPLETE_LOAD_ASSAULT | wire::guild::power::DIE_ASSAULT_PLAYER
            | wire::guild::power::LOAD_COMPLETE_AFTER_ASSAULT => {
                let ok=store.assault_command(self.actor_id,&frame)?;
                if frame.opcode==wire::guild::power::DIE_ASSAULT_PLAYER {
                    reply=Some(if ok {vec![1]}else{vec![0,19]});
                }
            }
            group::REQ_PEER if frame.body.get(2)==Some(&5) => {
                let code=if let Ok(target)=reader.u16() && reader.u8()?==5 && reader.u32().is_ok_and(|v|v==0)
                    && reader.padding().is_ok() && self.item_owner(&store).is_some() {
                    store.request_assault(self.actor_id,target)?
                } else {19};
                reply=Some(if code==0 {vec![1]}else{vec![0,code,5]});
            }
            group::REQ_PEER
            | group::RES_PEER
            | group::SET_PARTY_INFO
            | group::LEAVE_PARTY
            | group::WALKOUT_PARTY
            | group::CHANGE_HOST => {
                let code = match group::Command::parse(&frame) {
                    Ok(group::Command::Invite(target, _) | group::Command::Accept(target))
                        if !store.power_party_allowed(self.actor_id, target) => 19,
                    Ok(group::Command::AcceptWar(_)) if !store.can_enter_war(self.actor_id) => 19,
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
                if let Some(info) = store.parties.inspection(&store, self.actor_id, target)? {
                    selected_frames.push(info);
                }
            }
            wire::GET_USERINFO | wire::CREATE | wire::DELETE | wire::SELECT => {
                let account=self.account.context("unauthenticated character command")?;
                let mut worker=store.detached();
                drop(store);
                let lock=shared.world.accounts.key(account);
                let begin=std::time::Instant::now();
                {
                    let _account=lock.lock().map_err(|_|anyhow::anyhow!("account poisoned"))?;
                    (reply,roster)=self.character_command(&mut worker,&frame,&mut selected_frames)?;
                }
                metrics::sample("character",begin);
                drop(worker);
                store=shared.actor_store(self.channel,self.actor_id)?;
            }
            wire::quest::ACCEPT_QUEST..=wire::quest::FINISH_QUEST => {
                reply = Some(self.quest(&mut store,&frame,&mut selected_frames)?);
            }
            wire::inventory::INCREASE_STATUS if wire::inventory::main_slot(&frame.body).ok()
                .and_then(|slot| self.loading_data.as_ref()?.inventory.item(0, slot))
                .is_some_and(|item| store.guild_rules.book_experience(item.id).is_some()) => {
                (store, reply) = self.guild_event(shared, store, &frame, &mut before_reply,
                    |s, worker| s.guild_experience_book(worker, &frame.body, &mut selected_frames).map(Some))?;
            }
            wire::inventory::INCREASE_STATUS => {
                reply = Some(match self.fatigue_potion(&mut store, &frame, &mut selected_frames)? {
                    Some(result) => result,
                    None => self.increase_status(&mut store, &frame.body, &mut selected_frames)?,
                });
            }
            wire::booster::USE_BOOSTER_ITEM | wire::booster::LOTTERY => {
                reply = Some(self.use_booster(&mut store, &frame.body, &mut selected_frames,
                    frame.opcode == wire::booster::LOTTERY)?);
            }
            wire::town::DISGUISE_REQUEST => {
                if self.item_owner(&store).is_some()
                    && store.parties.pvp_room(self.actor_id).is_none()
                    && let Ok(target) = wire::town::Disguise::request(&frame.body)
                {
                    self.set_disguise(&mut store, target, &mut selected_frames)?;
                }
            }
            wire::town::DISGUISE_CANCEL => {
                if reader.padding().is_ok() && self.dungeon.is_none() {
                    self.set_disguise(&mut store, wire::town::Disguise::None, &mut selected_frames)?;
                }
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
            wire::creature::RENAME_CREATURE | wire::creature::HATCH_CREATURE => {
                reply = Some(self.creature_command(&mut store, &frame, &mut selected_frames)?);
            }
            wire::inventory::USE_STACKABLE if frame.body.get(2) == Some(&7) => {
                reply = Some(self.creature_command(&mut store, &frame, &mut selected_frames)?);
            }
            wire::inventory::USE_STACKABLE if self.dungeon.is_some() || store.parties.run(self.actor_id).is_some()
                || store.parties.war_room(self.actor_id).is_some() => {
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
                reply = Some(match wire::mail::Request::parse(frame.opcode, &frame.body) {
                    Ok(wire::mail::Request::Send(d)) if d.guild_id != 0 => {
                        // 公会邮件与入会、变更职级及解散按同一公会顺序提交。扣款在命令应答前通知。
                        let mut updates = vec![];
                        let result;
                        (store, result) = self.guild_event(shared, store, &frame, &mut before_reply,
                            |s, worker| s.mail(worker, wire::mail::Request::Send(d), &mut updates))?;
                        before_reply.extend(updates);
                        result
                    }
                    Ok(request) => self.mail(&mut store, request, &mut before_reply)?,
                    Err(_) => vec![0, 17],
                });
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
            wire::commerce::BUY_ITEM if matches!(wire::commerce::Trade::parse(frame.opcode, &frame.body),
                Ok(wire::commerce::Trade::Buy { id, .. }) if store.guild_rules.book_experience(id).is_some()) => {
                (store, reply) = self.guild_event(shared, store, &frame, &mut before_reply,
                    |s, worker| s.commerce(worker, &frame, &mut selected_frames).map(Some))?;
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
            wire::guild::power::JOIN_POWER_WAR | wire::guild::power::POWER_WAR_INFO => {
                reply = Some(self.power_transfer(&mut store, &frame, &mut selected_frames)?);
            }
            wire::guild::power::SERVER_MESSAGE_CHECK | wire::guild::power::SERVER_MESSAGE_SEND => {
                reply = Some(self.power_statue_message(&mut store, &frame)?);
            }
            wire::guild::CREATE_GUILD_AGIT | wire::guild::DELETE_GUILD_AGIT | wire::guild::UPGRADE_GUILD_AGIT
            | wire::guild::DONATE_POWER_WAR_POINT
            | wire::guild::storage::GUILD_STORAGE
            | wire::guild::storage::GUILD_CARGO_PUSH_ITEM..=wire::guild::storage::GUILD_CARGO_MOVE_ITEM => {
                // 异步公会工作线程不持有频道交易表，先在角色席位仍受频道锁保护时校验。
                // A7164C、A718CB 与 4A414D 共用 4401F0 的特殊频道判定。
                let base = matches!(frame.opcode, wire::guild::CREATE_GUILD_AGIT
                    | wire::guild::DELETE_GUILD_AGIT | wire::guild::UPGRADE_GUILD_AGIT
                    | wire::guild::DONATE_POWER_WAR_POINT);
                if self.commerce_owner(&store).is_none() || store.exchanges.active(self.actor_id)
                    || store.private_stores.contains(self.actor_id) || store.disjoint_shops.contains_key(&self.actor_id)
                    || matches!(store.channels.script.channel(SERVER_GROUP,self.channel)?.kind, 7..=10) {
                    let code = if !base { 19 } else if self.item_owner(&store).is_none() { 100 } else { 1 };
                    reply = Some(vec![0, code]);
                } else if base {
                    (store,reply)=self.guild_event(shared,store,&frame,&mut before_reply,|s,worker|s.guild_service(worker,&frame,&mut selected_frames).map(Some))?;
                } else {
                    (store,reply)=self.guild_event(shared,store,&frame,&mut before_reply,|s,worker|s.guild_storage(worker,&frame,&mut selected_frames).map(Some))?;
                }
            }
            wire::guild::JOIN_POWER | wire::guild::SECEDE_POWER => {
                (store,reply)=self.guild_event(shared,store,&frame,&mut before_reply,|s,worker|s.guild_service(worker,&frame,&mut selected_frames).map(Some))?;
            }
            wire::guild::CALL_GUILD_INVITE..=wire::guild::GUILD_MASTER_DELEGATE
            | wire::guild::SET_SUB_GUILD_MASTER | wire::guild::WRITE_GUILD_MEMBER_MEMO
            | wire::guild::CALL_GUILD_MEMBERS | wire::guild::CALL_GUILD_ALL_MEMBERS => {
                (store,reply)=self.guild_event(shared,store,&frame,&mut before_reply,|s,worker|s.guild_social(worker,&frame,&mut selected_frames))?;
            }
            wire::guild::OPEN_GUILD_CREATE_WINDOW | wire::guild::CHECK_GUILD_NAME_DOUBLE
            | wire::guild::CALL_GUILD_CREATE_RIGHT
            | wire::guild::CALL_GUILD_LEVEL_UP => {
                (store,reply)=self.guild_event(shared,store,&frame,&mut before_reply,|s,worker|s.guild_command(worker,&frame,&mut selected_frames))?;
            }
            wire::town::CHANGE_TUTORIAL_FLAG => {
                reply = self.change_tutorial_flag(&mut store, &frame.body)?;
            }
            wire::skill::LETHE_RESET_SKILL => {
                reply = Some(self.reset_by_lethe(&mut store, &frame.body, &mut before_reply)?);
            }
            wire::skill::BUY_SKILL if frame.body.first().copied().is_some_and(wire::skill::is_guild_skill) => {
                (store,reply)=self.guild_event(shared,store,&frame,&mut before_reply,|s,worker|s.guild_command(worker,&frame,&mut selected_frames))?;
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
                // 教学关会登记首个在线成员。普通选图只在原席位上计算地图、入场扣费和加载快照。
                let result;
                if request == wire::dungeon::TUTORIAL {
                    result = self.select_dungeon(&mut store, request, &mut selected_frames)?;
                } else {
                    (store, result) = self.room_event(shared, store, |session, room| {
                        session.select_dungeon(room, request, &mut selected_frames)
                    })?;
                }
                // 入场成功后在频道名册上统一退出街道和商店。拒绝时保留视野和申请。
                if matches!(result, wire::dungeon::SelectDungeonReply::Accepted) {
                    if let Some(party) = store.parties.find(self.actor_id) {
                        for actor in party.members.into_iter().flatten() {
                            store.end_player_commerce(actor)?;
                            store.close_shop(actor);
                        }
                    } else {
                        store.end_player_commerce(self.actor_id)?;
                        store.close_shop(self.actor_id);
                        let Store { parties, town, .. } = &mut *store;
                        parties.leave_town(self.actor_id, town, false);
                        town.leave(self.actor_id, None);
                    }
                }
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
            | wire::dungeon::DEATHTOWER_STAGE_COMMAND
            | wire::dungeon::MOVE_MAP
            | wire::dungeon::USE_COIN
            | wire::dungeon::DIE_CHARACTER
            | wire::dungeon::DIE_MONSTER
            | wire::dungeon::BOSS_CHECK
            | wire::dungeon::SET_PLAY_RESULT
            | wire::dungeon::GET_ITEM => {
                if matches!(frame.opcode,wire::dungeon::DIE_MONSTER | wire::dungeon::MOVE_MAP | wire::dungeon::GET_ITEM | wire::dungeon::SET_PLAY_RESULT | wire::dungeon::SELECT_CARD | wire::dungeon::CARD_SELECT_RIGHT_STATE) {
                    (store,reply)=self.room_event(shared,store,|s,room|s.play(room,&frame,&mut selected_frames))?;
                } else {
                    reply = self.play(&mut store, &frame, &mut selected_frames)?;
                }
            }
            wire::skill::USE_SKILL => {
                // 4EF0DC 只有客户端发送证据。项目按单向报告校验，不重复扣料、扣蓝或广播。
                let report = wire::skill::UseSkill::parse(&frame.body)?;
                if i32::from(report.skill) == dnf_game::jobs::fighter::DOUBLE_THROW {
                    self.record_double_throw(&mut store)?;
                }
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
                use dnf_game::town::{Destination, WorldMapGate, destination, gate_at};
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
                    if source.town == 7 || state.town == 7 {
                        allowed = store.power_area_allowed(row.id, self.actor_id, source, &state, allowed)?;
                    }
                    if target == Some(Destination::GuildAgit) && self.dungeon.is_none() {
                        let stage = store.member_agit(row.id)?.map(|(_, stage)| stage);
                        allowed = dnf_game::town::agit_destination(
                            &store.archive, source, stage, self.agit_origin,
                        )?.as_ref() == Some(&state);
                    }
                    // 删除通知 204 后成员可能远离出口。仅允许返回该会话的原地图首个通路。
                    if !allowed && source.town == 8 && self.dungeon.is_none() {
                        let forced = match store.member_agit(row.id)? {
                            Some((_, stage)) => dnf_game::town::upgraded_agit_destination(
                                &store.archive, source, stage,
                            )?,
                            None => dnf_game::town::deleted_agit_exit(
                                &store.archive, source, self.agit_origin,
                            )?,
                        };
                        allowed = forced.as_ref() == Some(&state);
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
                    // B20E82 仅对实际目标为势力战地下城入口的换区检查，离开时不拦截。
                    if allowed && [state.town, state.area] == store.power_rules.dungeon_area
                        && let Some(code) = store.power_gate_error(self.channel, row.id)?
                    {
                        reply = Some(vec![0, code]);
                    } else if self.selecting_dungeon.is_none()
                        && store.parties.run(self.actor_id).is_none()
                        && allowed
                    {
                        reply = Some(vec![0, 0]);
                        store=self.enter_street(shared,store,state,&mut selected_frames)?;
                    } else {
                        reply = Some(vec![0, 1]);
                    }
                } else {
                    reader.padding()?;
                    if self.selecting_dungeon.is_none()
                        && store.parties.run(self.actor_id).is_none()
                        && let Some(Destination::WorldMap(id)) = target
                        && let world = dnf_pvf::town::WorldMap::load(&store.archive, id)?
                        && let WorldMapGate::Open { minimum } = store.worldmap_gate(row, &world)?
                    {
                        let selection = store.world_selection(self.actor_id, &world)?;
                        if let Some(p) = store.parties.find(self.actor_id) {
                            let Store {
                                parties,
                                leases,
                                town,
                                ..
                            } = &mut *store;
                            let code = parties.begin(self.actor_id, p, id, minimum, leases, town, selection)?;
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
                    || store.parties.war_room(self.actor_id).is_some()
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
                    store.restore_assault_ghost(self.actor_id, row.id)?;
                    selected_frames.push(store.parties.street_state(self.actor_id));
                    store=self.enter_street(shared,store,state,&mut selected_frames)?;
                } else {
                    // 4B743E 仍允许上报首次坐标，但状态 5 下不能改变已确认的位置。
                    if store.parties.is_assault_ghost(self.actor_id) { return Ok(()); }
                    // 4B3265 由任一非停止方向解除 NPC，客户端的 E1 先到时这里已是原角色。
                    if matches!(row.public_disguise(), wire::town::Disguise::Npc(_))
                        && (direction != 5 || self.area.as_ref().is_some_and(|old| old.position != position))
                    {
                        self.set_disguise(&mut store, wire::town::Disguise::None, &mut selected_frames)?;
                    }
                    self.area_dirty=true;
                    store.move_shop_owner(self.actor_id,state.position);
                    store.town.move_user(&state, speed)?;
                    store.parties.moved(&state);
                    self.area = Some(state);
                }
            }
            wire::RETURN => {
                ensure!(self.account.is_some(), "unauthenticated return");
                reader.padding()?;
                store.end_player_commerce(self.actor_id)?;
                store.parties.sync_progress(self);
                store=self.depart(shared,store,true)?;
                self.next_status = 0;
                if let Some(row) = &self.selected {
                    let Store { parties, town, .. } = &mut *store;
                    // 组队清理失败会进入断线收尾，必须保留角色号，供该路径释放跨频道选角租约。
                    parties.disconnect(self.actor_id, town)?;
                    store.close_shop(self.actor_id);
                    store.town.leave(self.actor_id, None);
                    store.world.leave(row.id);
                    self.selected = None;
                }
                self.next_expiry = 0;
                self.outbox = None;
                self.guild_registration = Default::default();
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
        self.sync_new_creatures(&mut store, &mut before_reply, &selected_frames)?;
        // 仅在写事务完成后消费收件人队列，移动和保活不查询邮箱。
        mail::deliver_notices(&store);
        // 所有回复在同一份数据快照上生成，慢连接的写等待不能占住其它会话的数据库锁。
        drop(store);
        for notification in before_reply {
            wire::write_server(stream, &notification)?;
        }
        if let Some(body) = reply {
            wire::write_server(
                stream,
                &Frame {
                    kind: 1,
                    opcode: reply_opcode,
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
    let Ok(peer) = socket.peer_addr() else { return };
    let (mut stream, ticket) = match tls::channel(socket, shared.channel_tls.clone(), &shared.pvf_check) {
        Ok(channel) => channel,
        Err(error) => {
            // 握手错误不写入对端发送的任意内容。
            let reason = if error.is::<wire::tls::PvfMismatch>() {
                "Script.pvf 版本不一致"
            } else {
                "TLS 或 PVF 握手未完成"
            };
            server_log::write("WARN", format_args!("拒绝连接 {peer} {reason}"));
            return;
        }
    };
    let actor_id = match shared.world.acquire()
    {
        Ok(id) => id,
        Err(error) => {
            server_error!("角色连接未建立：{error:#}");
            return;
        }
    };
    let mut session = Session::new(actor_id, ticket);
    let result = (|| -> Result<()> {
        let info = session.initial_info(&shared, shared.public_endpoint(&stream)?)?;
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
                    if let Some(at) = outbox.due_war() {
                        let mut store = shared.actor_store(session.channel, session.actor_id)
                            .map_err(std::io::Error::other)?;
                        store.tick_war(session.actor_id, at, std::time::Instant::now())
                            .map_err(std::io::Error::other)?;
                        store.parties.sync_progress(&mut session);
                    }
                    if let Some(at)=outbox.due_pvp(){
                        let mut store=shared.actor_store(session.channel, session.actor_id).map_err(|_|std::io::Error::other("store poisoned"))?;
                        store.parties.tick_pvp(session.actor_id,at);
                    }
                    if let Some(deadline) = outbox.due_boss_clear() {
                        session
                            .tick_boss_clear(&shared, deadline)
                            .map_err(std::io::Error::other)?;
                    }
                    if let Some(until) = outbox.due_revival_timeout() {
                        session.tick_revival_timeout(&shared, until).map_err(std::io::Error::other)?;
                    }
                    session.tick_mentor(&shared, &outbox).map_err(std::io::Error::other)?;
                    session.tick_friends(&shared, &outbox).map_err(std::io::Error::other)?;
                    session.tick_guild(&shared).map_err(std::io::Error::other)?;
                    session.tick_disguise(&shared).map_err(std::io::Error::other)?;
                    session
                        .tick_status(&shared)
                        .map_err(std::io::Error::other)?;
                    session.tick_creatures(&shared,false).map_err(std::io::Error::other)?;
                    session.check_expiry(&shared).map_err(std::io::Error::other)?;
                    session.tick_daily_items(&shared).map_err(std::io::Error::other)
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
                    let mut store = shared.actor_store(session.channel,actor_id)?;
                    if matches!(packet.opcode, wire::peer::CREATE_APC | wire::peer::DESTROY_OBJECT) {
                        session.register_summoned_apc(&mut store, &packet)?;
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
            let creature_boundary = matches!(frame.opcode, wire::avatar::MOVE_ITEMSPACE
                | wire::creature::HATCH_CREATURE | wire::dungeon::SELECT_DUNGEON | wire::RETURN)
                || (frame.opcode == wire::inventory::USE_STACKABLE && frame.body.get(2) == Some(&7));
            if public {
                session.tick_creatures(&shared, creature_boundary)?;
            }
            session.dispatch(&mut stream, &shared, frame)?;
            if creature_boundary && session.outbox.is_some() {
                session.tick_creatures(&shared, true)?;
            }
            if public != session.outbox.is_some() {
                if let Some(queue)=&session.outbox{
                    queue.set_waker(&stream.sock.notifications()?);
                }else{
                    stream.sock.stop_notifications()?;
                }
                let interval = if public {
                    tls::CHANNEL_IDLE
                } else {
                    Duration::from_millis(20)
                };
                stream.sock.tcp.set_read_timeout(Some(interval))?;
            }
            // 升级、转职、GM 和控制台在提交点安装成长快照，这里只刷新到期的 NPC 心情。
            if session.area.is_some() && let Some(row)=&session.selected
                && row.character.level >= shared.favor_begin
                && (avatar::now()? >= session.next_mood
                    || session.loading_data.as_ref().is_some_and(|d|d.npc_favor.is_empty())) {
                let mut store=shared.actor_store(session.channel,actor_id)?;
                if store.parties.run(actor_id).is_none(){
                    let mut updates=Vec::new();
                    session.mood_updates(&store,&mut updates)?;
                    session.install_updates(&mut store,&updates)?;
                    drop(store);
                    for update in updates {wire::write_server(&mut stream,&update)?;}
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
    if let Ok(mut store) = shared.claim(session.channel,actor_id) {
        if let Err(e)=store.parties.apply_patches(actor_id){server_error!("离线前角色通知同步失败 {e:#}");}
        if let Err(error) = store.end_player_commerce(actor_id) {
            store.forget_private_store(actor_id);
            server_error!("离线交易清理失败 {error:#}");
        }
        store.parties.sync_progress(&mut session);
        let mut store=match session.depart(&shared,store,false){
            Ok(store)=>store,
            Err(error)=>{
                server_error!("离线写回失败 {error:#}");
                shared.lane(session.channel).store.lock().unwrap_or_else(|e|e.into_inner())
            }
        };
        let Store { parties, town, .. } = &mut *store;
        if let Err(error) = parties.disconnect(session.actor_id, town) {
            server_error!("组队清理失败：{error:#}");
        }
        store.close_shop(session.actor_id);
        store.town.leave(session.actor_id, None);
        store.channels.connected.lock().unwrap().remove(&session.actor_id);
        if let Some(row) = session.selected {
            store.world.leave(row.id);
        }
        shared.world.release(session.actor_id);
    }
    if let Err(error) = result {
        server_error!("角色会话结束 {peer} 频道 {}：{error:#}", session.channel);
    } else if session.account.is_some() {
        server_info!("频道连接关闭 {peer} 频道 {}", session.channel);
    }
}

/// 启动频道，开发与发布均从 MySQL 配置连接已安装的项目库。
fn run() -> Result<()> {
    let mut listen = None;
    let mut network = None;
    let mut check_network = false;
    let mut console = false;
    let mut verify = false;
    let mut dev_seed_items = false;
    let mut database = if cfg!(feature = "packaged") {
        #[cfg(all(target_os = "macos", feature = "packaged"))]
        let path = wire::macos_data_dir().context("missing HOME")?.join("runtime/mysql/server.json");
        #[cfg(not(all(target_os = "macos", feature = "packaged")))]
        let path =
        env::current_exe()?
            .with_file_name("runtime")
            .join("mysql/server.json");
        path
    } else {
        PathBuf::from("runtime/mysql/server.json")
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
            "--check-network" => check_network = true,
            "--listen" | "--network" | "--database" | "--pvf" => {
                let value = args.get(at + 1).context("missing option value")?;
                if args[at] == "--listen" {
                    ensure!(listen.replace(value.clone()).is_none(), "--listen 重复");
                } else if args[at] == "--network" {
                    ensure!(network.is_none(), "--network 重复");
                    network = Some(network::Config::load(value.as_ref())?);
                } else if args[at] == "--database" {
                    database = value.into();
                } else {
                    resources = Resources::Files(value.into());
                }
                at += 1;
            }
            "--help" => {
                println!(
                    "dnf-server [--listen {} | --network <network.json>] [--check-network] [--database runtime/mysql/server.json] [--pvf <Script.pvf>] [--verify-pvf] [--print-default-listen] [--console] [--dev-seed-items]\n{}\n--network 配置本机监听、公网 IPv4 和频道端口映射。--check-network 仅检查并输出映射。\n--dev-seed-items 仅供开发阶段，创建角色时发放装扮和徽章，默认关闭。\n{}",
                    wire::DEFAULT_SERVER,
                    if cfg!(all(target_os = "macos", feature = "packaged")) {
                        "默认读取内嵌资源，数据库配置位于 ~/Library/Application Support/dnf-classic/runtime/mysql/server.json。"
                    } else if cfg!(feature = "packaged") {
                        "默认读取内嵌资源，从程序所在目录读取 runtime/mysql/server.json。"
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
    ensure!(listen.is_none() || network.is_none(), "--listen 与 --network 不能同时使用");
    if check_network {
        ensure!(!verify, "--check-network 与 --verify-pvf 需分别执行");
        let summary = network.context("--check-network 需要 --network")?.summary();
        server_info!("网络配置检查通过 {summary}");
        println!("{summary}");
        return Ok(());
    }
    let address = match &network {
        Some(config) => config.listen.to_string(),
        None => listen.unwrap_or_else(|| wire::DEFAULT_SERVER.to_owned()),
    };
    if verify {
        let (archive, equipment, _) = Store::load_pvf(&resources, true)?;
        server_info!("Script.pvf 全量检查通过，条目数 {}", archive.entries().len());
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
    metrics::start();
    if let Some(config) = &network {
        server_info!("频道端口映射 {}", config.summary());
    }
    let mut store = Store::open(&database, &resources)?;
    // 与角色创建的职业范围相同，避免独立选角连接各自重读 CHR。
    for job in 0..dnf_pvf::job::JOBS.len() {
        store.load_character_document(job.try_into()?)?;
    }
    if dev_seed_items {
        store.dev_seed = Some(Arc::new(dev_seed::DevSeed::load(&store.equipment)?));
        server_error!("仅供开发阶段：已启用 --dev-seed-items，新建角色将获得装扮和徽章。");
    }
    let pvf_check = wire::tls::PvfCheck::new(store.archive.raw_bytes());
    let listener = TcpListener::bind(wire::channel_endpoint(&address).as_ref()).with_context(|| {
        format!("无法监听 {address}，请检查是否已有服务实例，或使用 --listen 指定独立地址")
    })?;
    let host = listener.local_addr()?.ip();
    let advertised = network.as_ref().map(|n| std::net::IpAddr::V4(*n.endpoint().ip()));
    let local = host.is_loopback() && advertised.is_none_or(|ip| ip.is_loopback());
    let (channel_tls, relay_tls) = tls::configs(local)?;
    let auction_worker = store.detached();
    let shared = Arc::new(Shared {
        pvf_check,
        #[cfg(all(debug_assertions, not(feature = "packaged")))]
        gm_listener: chat_gm::listener(host, advertised, env::var("DNF_DEV_LOCAL_GM").ok().as_deref()),
        channel_tls,
        limits: Default::default(),
        world:store.world.clone(),
        lobby:Mutex::new(store.channels.clone()),
        favor_begin: store.favor.settings.begin,
        pool: store.database.pool(),
        lanes:Shared::lanes(store),
        peers: channel::OPEN
            .into_iter()
            .map(|id| {
                Ok((
                    id,
                    peer_network::PeerServices::start(
                        host,
                        network.as_ref().map(|config| config.channel(id)).transpose()?,
                        relay_tls.clone(),
                    ).with_context(|| format!("启动频道 {id} 失败"))?,
                ))
            })
            .collect::<Result<_>>()?,
        network,
    });
    auction::start(auction_worker)?;
    party::power_war::start(&shared)?;
    server_info!("监听就绪 {}，已启用 TLS 和 Script.pvf 校验", listener.local_addr()?);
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
            server_error!("创建频道线程失败：{error}");
        }
    }
    Ok(())
}

/// 将启动失败转为明确退出码，不隐式更换端口或数据库。
fn main() {
    // 查询命令无需写权限，部署单元指定日志目录时也记录两项预检结果。
    let query = env::args().skip(1).any(|arg| matches!(arg.as_str(), "--help" | "--print-default-listen" | "--check-network" | "--verify-pvf"));
    let init = if !query || env::var_os("DNF_SERVER_LOG_DIR").is_some() {
        server_log::init()
    } else {
        Ok(())
    };
    if let Err(error) = init.and_then(|_| run()) {
        server_error!("{error:#}");
        std::process::exit(1);
    }
}
