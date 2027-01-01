//! 选择角色与创建角色页面；业务只由服务端响应推进，绘制和输入复用公共 Scene。
use dnf_game::jobs::constants::job;
use dnf_game::character::state::CastingStyle;
use crate::global::window::{GetStateCashShop, SetEnableControl};
use dnf_game::global::motion::IsMovablePosCollisionObject;
use dnf_game::global::object::getGrowType;
mod account;
mod opening;
mod channel;
mod config;
mod creature_chat;
mod key_repeat;
mod touch;
mod deletion;
mod party;

/// 已持有角色对象的交易窗口、公会和角色菜单共用 CNUser 的城镇外观裁切。
pub(crate) fn user_face(
    scene: &mut Scene,
    assets: &mut Assets,
    who: &Character,
    key: &str,
    rect: [i32; 4],
) -> Result<()> {
    party::PartyUi::face(scene, assets, who, key, rect, true)
}

mod premium;
mod pvp;
mod warroom;
pub(crate) use warroom::ui::war_text;
mod pvp_practice;
#[cfg(debug_assertions)]
pub(crate) mod pvp_delay;
mod navigation;
mod training;
#[cfg(test)]
mod status_test;
use crate::dungeon::DungeonScene;
use crate::{
    assets::Assets,
    canvas::Canvas,
    edit::EditSkin,
    font::Font,
    layout,
    scene::{EventKind, Scene},
    window::Controller,
};
use anyhow::{Context, Result, ensure};
pub(crate) use config::CNRDConfigFile;
use dnf_game::dungeon::{DungeonEntry, LoadingValues, MapCatalog};
use dnf_protocol::{
    Character, Client, Frame, MAX_CHARACTERS,
    production::{Production, ProductionReply},
    dungeon::{self, SelectDungeon, SelectDungeonReply},
};
use dnf_pvf::ui::{
    Control, Document, Parameters as P,
    parameters::{Button, EditBox, Scroll, SpriteRef},
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

/// 选角页保持原有两行四列，以名册容量计算末页的首行。
const ROSTER_LAST_SCROLL: usize = MAX_CHARACTERS.div_ceil(4).saturating_sub(2);

/// 同一频道的公开身份可能早于换装。场景角色用 USERINFO 1 的穿戴行同时确定外观和属性。
pub(crate) fn equipped_character(
    character: &Character,
    details: &dnf_protocol::player::CharacterDetails,
) -> Result<Character> {
    let mut visual = character.clone();
    visual.slot = details.actor_id;
    visual.appearance = details
        .equipment
        .iter()
        .map(|item| dnf_protocol::Appearance {
            item: item.id,
            slot: item.slot,
            look: item.look,
            enchant: item.enchant,
            attribute: ((item.attribute & 31) << 1) | u8::from(item.enhance_type != 0),
        })
        .collect();
    crate::town::presence::town_appearance(&mut visual)?;
    Ok(visual)
}

/// 进城与在线换装只替换外观，保留选角栏位或已有角色的网络身份。
pub(crate) fn apply_equipment(
    character: &mut Character,
    details: &dnf_protocol::player::CharacterDetails,
) -> Result<bool> {
    let visual = equipped_character(character, details)?;
    if character.appearance == visual.appearance {
        return Ok(false);
    }
    character.appearance = visual.appearance;
    Ok(true)
}

const SELECT_IMAGE: &str = "interface/newselectcharacter.img";
const CREATE_IMAGE: &str = "interface/newcreatecharacter.img";
const YELLOW: [u8; 4] = [255, 227, 171, 255];

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    Login,
    Register,
    Channel,
    Select,
    Create,
    Town,
    Dungeon,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Modal {
    Lethe,
    LetheItem { slot: u16, item: u32 },
    CountdownCoin { goods: u32, price: u32 },
    Lottery {
        window: u16, slot: u16, item: u32, deadline: u64, sent: bool,
        #[serde(skip)]
        preview: Option<crate::game_ui::LotteryPreview>,
    },
    LotteryResult {
        window: u16, source: u32, item: u32, attribute: u8, count: u32, started: u64,
    },
    Name,
    Delete {
        index: usize,
        name: String,
        anchor: [i32; 2],
    },
    Notice {
        message: String,
    },
}
#[derive(Debug)]
enum Request {
    Create(u8, String),
    Delete(u8, String),
    Select(u8),
    EnterTown(dnf_protocol::town::AreaState),
    MoveTown(dnf_protocol::town::PositionUpdate),
    Disguise(dnf_protocol::avatar::Cell, dnf_pvf::equipment::DisguiseItem),
    CancelDisguise,
    Chat(u16, Vec<u8>),
    Wear(u8),
    Lethe,
    BuySkill(u8),
    ChangeTutorialFlag(dnf_protocol::town::ChangeTutorialFlag),
    Vending(dnf_protocol::npc::Vending),
    Convert(dnf_protocol::avatar::Cell),
    Exchange(dnf_protocol::exchange::Command),
    PrivateStore(dnf_protocol::private_store::Command),
    Auction(dnf_protocol::auction::Request),
    Mail(dnf_protocol::mail::Request),
    GiveGift(dnf_protocol::npc::Gift),
    Disjoint(dnf_protocol::disjoint::Command),
    Blacklist(dnf_protocol::blacklist::Request),
    Friends(dnf_protocol::friends::Request),
    Mentor(dnf_protocol::mentor::Request),
    Guild(dnf_protocol::guild::Command),
    PowerWarInfo,
    Quest(dnf_protocol::quest::Request),
    Produce(dnf_protocol::production::Production),
    Trade(dnf_protocol::commerce::Trade),
    Cash(dnf_protocol::cash_shop::Purchase),
    Upgrade(dnf_protocol::upgrade::Request),
    Repair(dnf_game::character::equipment::RepairQuote),
    Discard(dnf_protocol::inventory::Discard),
    Consume(Vec<dnf_protocol::inventory::Material>),
    UseStackable(dnf_protocol::avatar::Cell, Vec<dnf_protocol::inventory::Material>, Option<i32>),
    ClaimItem(dnf_protocol::inventory::ClaimItem),
    Booster(dnf_protocol::avatar::Cell),
    Lottery(dnf_protocol::avatar::Cell),
    IncreaseStatus(dnf_protocol::avatar::Cell, bool),
    GuildExperience(dnf_protocol::avatar::Cell),
    SaveOptions(u16, Vec<u8>),
    ChangeSkillSlot(Vec<[u8; 2]>),
    Avatar(dnf_protocol::avatar::Command),
    Creature(dnf_protocol::creature::Command),
    RecoverStamina,
    ItemAttr(dnf_protocol::item_attr::Request),
    Enchant(dnf_protocol::enchant::Request),
    ChangeArea(dnf_protocol::town::AreaState),
    Party(dnf_protocol::party::Command),
    Inspect(u16),
    StartGame,
    SelectDungeon(SelectDungeon),
    FinishLoading,
    Battle(u16, Vec<u8>),
    CloseWorldMap,
    GiveupGame,
    FinishTutorial,
    Peer(Vec<dnf_protocol::nudp::PeerMessage>),
    Return,
    Directory,
    ChangeChannel(u8),
}
enum Response {
    RegistrationProcessed,
    AccountError(&'static str),
    Ping(Option<Duration>),
    Connected(
        Vec<Character>,
        dnf_protocol::options::GameOptions,
        dnf_protocol::channel::ChannelInfo,
    ),
    Directory(dnf_protocol::channel::Directory),
    Roster(Vec<Character>, Option<&'static str>),
    Selected(Vec<u8>, Option<(dnf_protocol::player::PlayerData, Vec<Frame>)>),
    ChangedArea(dnf_protocol::town::AreaState, Vec<dnf_protocol::Frame>),
    Returned(dnf_protocol::town::AreaState, Vec<Frame>),
    OpenWorldMap(Vec<Frame>),
    Party(Option<i32>, Vec<Frame>),
    StartRoom(SelectDungeon, Option<Frame>, Vec<Frame>),

    Entered(
        dnf_protocol::town::AreaState,
        dnf_protocol::player::PlayerData,
        Vec<Frame>,
    ),
    Notified(Vec<dnf_protocol::Frame>),
    TutorialReward(Vec<[u32; 2]>, Vec<dnf_protocol::Frame>),
    AvatarChanged(
        dnf_protocol::avatar::Command,
        dnf_protocol::avatar::Reply,
        Vec<Frame>,
    ),
    StaminaRecovered(Result<u32, u8>, Vec<Frame>),
    ItemAttr(dnf_protocol::item_attr::Request, Option<u8>, Vec<Frame>),
    Enchanted(dnf_protocol::enchant::Reply, Vec<Frame>),
    Claimed(dnf_protocol::inventory::ClaimResult, Vec<Frame>),
    Booster(Vec<dnf_protocol::booster::PackageReward>, Vec<Frame>),
    Lottery(Option<dnf_protocol::inventory::Item>, Vec<Frame>),
    Worn(u8, bool, Vec<Frame>),
    Lethe(Result<(),u8>,Vec<Frame>),
    SkillBought(u8,Result<dnf_protocol::skill::Learned,u8>,Vec<Frame>),
    VendingResult(Result<[u32;2],u8>,Vec<Frame>),
    Converted(Result<dnf_protocol::avatar::Converted,u8>,Vec<Frame>),
    ExchangeResult(dnf_protocol::exchange::Command, Frame, Vec<Frame>),
    PrivateStoreResult(dnf_protocol::private_store::Command, Frame, Vec<Frame>),
    AuctionResult(dnf_protocol::auction::Request, Result<dnf_protocol::auction::Reply,u8>, Vec<Frame>),
    MailResult(dnf_protocol::mail::Request,Result<u16,u8>,Vec<Frame>),
    GiftResult(dnf_protocol::npc::Gift,Result<dnf_protocol::npc::GiftReply,u8>,Vec<Frame>),
    Disjoint(dnf_protocol::disjoint::Command,Result<Option<(u8,u32,u32)>,u8>,Vec<Frame>),
    Blacklist(dnf_protocol::blacklist::Request, dnf_protocol::blacklist::Reply, Vec<Frame>),
    Friends(dnf_protocol::friends::Request, dnf_protocol::friends::Reply, Vec<Frame>),
    Guild(dnf_protocol::guild::Command, Option<u8>, Vec<Frame>),
    PowerWarInfo(u16, Option<[u8; 4]>, Option<(u32, u32)>, Vec<Frame>),
    Quest(dnf_protocol::quest::Request, dnf_protocol::quest::Reply, Vec<Frame>),
    Produced(Production, Result<ProductionReply, u8>, Vec<Frame>),
    Traded(dnf_protocol::commerce::Trade, Option<u8>, Vec<Frame>),
    Purchased(Vec<dnf_protocol::cash_shop::PurchaseReply>, Vec<Frame>),
    Upgraded(
        dnf_protocol::upgrade::Operation,
        dnf_protocol::upgrade::Reply,
        Vec<Frame>,
    ),
    Repaired(
        dnf_game::character::equipment::RepairQuote,
        Result<u32, u8>,
        Vec<Frame>,
    ),
    Discarded(Vec<Frame>),
    CreatureChanged(Vec<Frame>),
    IncreasedStatus(Vec<Frame>),
    Disguise(Option<u32>, Vec<Frame>),
    Consumed(bool, Vec<Frame>),
    UsedStackable(dnf_protocol::avatar::Cell, bool, Vec<Frame>, Option<i32>),
    SkillSlotChanged(usize, Vec<Frame>),
    PeerReady(bool),
    Peer(dnf_protocol::peer_network::PeerInbox),
    Failed(i32),
    DeleteRejected(Option<i32>),
    PowerGateDenied(u8),
    Disconnected(i32),
}
type EquipmentTypes = std::sync::Arc<std::collections::BTreeMap<u32, bool>>;

struct Network {
    ping: Option<Duration>,
    requests: Sender<Request>,
    responses: Receiver<Response>,
    worker: std::thread::JoinHandle<()>,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub page: Page,
    pub channel: Option<dnf_protocol::channel::ChannelInfo>,
    pub channels: Vec<dnf_protocol::channel::Entry>,
    pub selected_channel: Option<u8>,
    pub modal: Option<Modal>,
    pub characters: Vec<Character>,
    pub selected: Option<usize>,
    pub connected: bool,
    pub pending: bool,
    pub character_session: Option<Vec<u8>>,
    pub scroll: usize,
    pub description_scroll: usize,
    pub creation_job: u8,
    pub close_requested: bool,
}

pub struct CharacterFlow {
    pad: crate::touch_pad::Pad,
    pub state: Snapshot,
    channels: channel::Selection,
    network: Option<Network>,
    equipment_types: EquipmentTypes,
    descriptions: Vec<Vec<String>>,
    delete_confirmation: String,
    dirty: bool,
    error: Option<i32>,
    connection: Option<(dnf_protocol::tls::ChannelTarget, dnf_protocol::tls::PvfCheck)>,
    account: String,
    names: dnf_pvf::names::NameRules,
    town: Option<crate::town::TownScene>,
    party: party::PartyUi,
    pvp: pvp::Lobby,
    war: warroom::Lobby,
    repeat_keys: key_repeat::HeldKeys,
    pvp_channel: Option<u8>,
    pvp_origin: Option<u8>,
    town_assets_mounted: bool,
    waiting_cursor: bool,
    worldmap: Option<crate::worldmap::Selection>,
    eplp_action: Option<u8>,
    retry: Option<SelectDungeon>,
    dungeon: Option<DungeonScene>,
    practice: Option<training::Session>,
    training_load: training::Preparation,
    comic: Option<opening::Comic>,
    maps: Option<MapCatalog>,
    session_elapsed: u64,
    premium_banner: premium::Banner,
    creature_feed_check: Option<(u32, u64)>,
    game_ui: crate::game_ui::GameUi,
    saved_options: dnf_protocol::options::GameOptions,
    active: Option<crate::active_character::ActiveCharacter>,
}

impl Drop for CharacterFlow {
    /// 窗口或离屏回放结束时先断开请求队列，等频道线程发出 TLS 关闭通知再退出进程。
    fn drop(&mut self) {
        if let Some(network) = self.network.take() {
            drop((network.requests, network.responses));
            let _ = network.worker.join();
        }
    }
}

impl Network {
    /// 对等成员资料独立于角色属性快照，入场等待期间收到的拓扑也只投递一次。
    fn update_peers(
        peers: &mut dnf_protocol::peer_network::PeerNetwork,
        frames: &[dnf_protocol::Frame],
    ) {
        for frame in frames {
            if frame.kind == 0 && let Err(error) = peers.notification(frame.opcode, &frame.body) {
                eprintln!("对等成员通知无效：{error:#}");
            }
        }
    }
    /// 在后台线程保持单一认证会话，超时与失败送回主线程，窗口线程不执行网络读写。
    fn start(
        (address, pvf): (dnf_protocol::tls::ChannelTarget, dnf_protocol::tls::PvfCheck),
        account: String,
        password: String,
        register: bool,
        equipment_types: EquipmentTypes,
    ) -> Self {
        // B3D27C 在连接构造时建立一次，物品移动与地下城加载共享。
        let loading_mask = rand::random::<u16>() & 0x7fff;
        let (requests, queue) = mpsc::channel();
        let (sender, responses) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            if register {
                let response = match Client::register(&address, &account, &password, &pvf) {
                    Ok(()) => Response::RegistrationProcessed,
                    Err(error) => account::failure(error),
                };
                let _ = sender.send(response);
                return;
            }
            let connected = Client::connect(&address, &account, &password, &pvf);
            drop(password);
            let mut client = match connected {
                Ok((mut client, roster)) => {
                    client.player_data.inventory.equipment_types = Some(equipment_types);
                    if sender.send(Response::Ping(client.channel_rtt())).is_err()
                        || sender
                            .send(Response::Connected(
                                roster,
                                client.options,
                                client.channel.clone(),
                            ))
                            .is_err()
                    {
                        return;
                    }
                    client
                }
                Err(error) => {
                    let _ = sender.send(account::failure(error));
                    return;
                }
            };
            let connect_peers = |client: &Client| -> Result<_> {
                dnf_protocol::peer_network::PeerNetwork::connect(
                    client
                        .peer_config
                        .clone()
                        .context("peer service configuration missing")?,
                    client.local_ipv4()?,
                )
            };
            let mut peers = match connect_peers(&client) {
                Ok(peers) => peers,
                Err(error) => {
                    eprintln!("对等会话初始化失败：{error:#}");
                    let _ = sender.send(Response::Disconnected(147));
                    return;
                }
            };
            let origin = Instant::now();
            let mut last_ping = client.channel_rtt();
            let mut connected = None;
            let mut heartbeat = Instant::now();
            loop {
                match client.poll_notifications() {
                    Ok(frames) if !frames.is_empty() => {
                        Self::update_peers(&mut peers, &frames);
                        if sender.send(Response::Notified(frames)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        eprintln!("频道通知接收失败：{error:#}");
                        let _ = sender.send(Response::Disconnected(147));
                        break;
                    }
                }
                // 频道心跳不阻塞对等通信。同步命令等待期间收到的心跳也会更新同一份样本。
                if let Err(error) = client.poll_heartbeat() {
                    eprintln!("频道心跳发送失败：{error:#}");
                    let _ = sender.send(Response::Disconnected(147));
                    break;
                }
                let measured = client.channel_rtt();
                if last_ping != measured {
                    last_ping = measured;
                    if sender.send(Response::Ping(measured)).is_err() {
                        break;
                    }
                }
                let now_ms = origin.elapsed().as_millis() as u32;
                for confirmed in client.take_confirmed_peers() {
                    if let Err(error) = peers.broadcast(&confirmed, now_ms) {
                        eprintln!("控制权同步失败：{error:#}");
                    }
                }
                #[cfg(debug_assertions)]
                if let Some(ms) = pvp_delay::current() {
                    peers.set_pvp_delay(ms);
                }
                match peers.poll_inbox(now_ms) {
                    Ok(packets) if !packets.is_empty() => {
                        if sender.send(Response::Peer(packets)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => eprintln!("对等接收失败：{error:#}"),
                }
                let ready = peers.party_ready();
                let check = (peers.party_members(), ready);
                if connected != Some(check) {
                    connected = Some(check);
                    if sender.send(Response::PeerReady(ready)).is_err() {
                        break;
                    }
                }
                if let Some(body) = peers.registration()
                    && let Err(error) = client.register_peer_address(&body)
                {
                    eprintln!("对等地址登记失败：{error:#}");
                    let _ = sender.send(Response::Disconnected(147));
                    break;
                }
                // 持续移动时对等队列可能一直非空。NUDP 不经过频道，频道保活不能等待队列超时。
                if heartbeat.elapsed() >= Duration::from_secs(20) {
                    if let Err(error) = client.send(0, &[]) {
                        let _ = sender.send(Response::Disconnected(147));
                        eprintln!("角色连接已断开：{error:#}");
                        break;
                    }
                    heartbeat = Instant::now();
                }
                let interval = client.channel_poll_interval(Duration::from_millis(20));
                let request = match queue.recv_timeout(interval) {
                    Ok(request) => request,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let result = match request {
                    Request::GuildExperience(cell) => client.increase_guild_experience(cell).map(|()| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::IncreasedStatus(frames)
                    }),
                    Request::IncreaseStatus(cell, town_potion) => if town_potion && cell.id == dnf_game::inventory::UPGRADE_POTION {
                        client.use_upgrade_potion(cell, loading_mask)
                    } else {
                        client.increase_status(cell, town_potion.then_some(loading_mask))
                    }.map(|()| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::IncreasedStatus(frames)
                    }),
                    Request::Lottery(cell) => client.lottery(cell).map(|item| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Lottery(item, frames)
                    }),
                    Request::Booster(cell) => client.use_booster_item(cell).map(|rewards| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Booster(rewards, frames)
                    }),
                    Request::ClaimItem(request) => client.claim_item(request).map(|reply| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Claimed(reply, frames)
                    }),
                    Request::RecoverStamina => client.recover_stamina().map(|result| {
                        Response::StaminaRecovered(result, client.take_notifications())
                    }),
                    Request::ItemAttr(request) => client.item_attr(request).map(|error| {
                        Response::ItemAttr(request, error, client.take_notifications())
                    }),
                    Request::Enchant(request) => client.enchant(request, loading_mask).map(|reply| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Enchanted(reply, frames)
                    }),
                    Request::Creature(command) => {
                        client.creature_command(&command, loading_mask).map(|_| {
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Response::CreatureChanged(frames)
                        })
                    }
                    Request::Avatar(command) => {
                        client.avatar_command(&command, loading_mask).map(|reply| {
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Response::AvatarChanged(command, reply, frames)
                        })
                    }
                    Request::UseStackable(cell, costs, thrown) => client.use_stackable(cell.slot, cell.id, &costs, loading_mask).map(|ok| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::UsedStackable(cell, ok, frames, thrown)
                    }),
                    Request::Discard(req) => client.discard(&req, loading_mask).map(|_| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Discarded(frames)
                    }),
                    Request::Consume(rows) => {
                        client.consume_materials(&rows, loading_mask).map(|ok| {
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Response::Consumed(ok, frames)
                        })
                    }
                    Request::Lethe=>client.reset_by_lethe().map(|result| {
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Response::Lethe(result,frames)
                    }),
                    Request::BuySkill(id)=>client.buy_skill(id).map(|result| {
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Response::SkillBought(id,result,frames)
                    }),
                    Request::ChangeTutorialFlag(flag) => client.change_tutorial_flag(flag).map(|rows| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::TutorialReward(rows, frames)
                    }),
                    Request::Vending(request) => client.vending(request).map(|result| {
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Response::VendingResult(result,frames)
                    }),
                    Request::Convert(cell) => client.disjoint_avatar(cell).map(|result| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Converted(result, frames)
                    }),
                    Request::Exchange(cmd) => client.exchange(cmd, loading_mask).map(|reply| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::ExchangeResult(cmd, reply, frames)
                    }),
                    Request::PrivateStore(cmd) => client.private_store(&cmd).map(|reply| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::PrivateStoreResult(cmd, reply, frames)
                    }),
                    Request::Auction(request) => client.auction(&request).map(|reply| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::AuctionResult(request, reply, frames)
                    }),
                    Request::Mail(request) => client.mail(&request).map(|result| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::MailResult(request, result, frames)
                    }),
                    Request::GiveGift(request) => client.give_gift(request).map(|result| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::GiftResult(request,result, frames)
                    }),
                    Request::Disjoint(cmd)=>client.disjoint_shop(&cmd).map(|result|{
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Response::Disjoint(cmd,result,frames)
                    }),
                    Request::Blacklist(request)=>client.blacklist(&request).map(|reply|{
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Response::Blacklist(request,reply,frames)
                    }),
                    Request::Friends(request) => client.friends(&request).map(|reply| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Friends(request, reply, frames)
                    }),
                    Request::PowerWarInfo => client.refresh_power_war().map(|_| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        let data = &client.player_data;
                        Response::PowerWarInfo(data.power_war.personal_points, data.power_war.schedule,
                            data.guild.as_ref().map(|g| (data.guild_id, g.points)), frames)
                    }),
                    Request::Guild(cmd)=>client.manage_guild(&cmd).map(|error|{
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Response::Guild(cmd,error,frames)
                    }),
                    Request::Quest(request) => (|| -> Result<Response> {
                        let reply=client.quest(request)?;
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Ok(Response::Quest(request,reply,frames))
                    })(),
                    Request::Produce(request) => client.produce(request).map(|result| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Produced(request, result, frames)
                    }),
                    Request::Trade(request) => client.trade(request).map(|result| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Traded(request, result, frames)
                    }),
                    Request::Cash(request) => client.buy_cash_items(&request).map(|result| {
                        let frames=client.take_notifications();
                        Self::update_peers(&mut peers,&frames);
                        Response::Purchased(result,frames)
                    }),
                    Request::Upgrade(request) => client.upgrade_item(request).map(|result| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Upgraded(request.operation, result, frames)
                    }),
                    Request::Repair(quote) => client
                        .repair_equipment(quote.target, &quote.changes)
                        .map(|reply| Response::Repaired(quote, reply, client.take_notifications())),
                    Request::Wear(slot) => client.decrease_durability(slot).map(|ok| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Worn(slot, ok, frames)
                    }),
                    Request::ChangeSkillSlot(moves) => {
                        client.change_skill_slots(&moves).map(|moved| {
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Response::SkillSlotChanged(moved, frames)
                        })
                    }
                    Request::Create(job, name) => client
                        .create(job, &name)
                        .map(|roster| Response::Roster(roster, Some("CHARACTER_CREATED"))),
                    Request::Delete(index, name) => client
                        .delete(index, &name)
                        .map(|roster| Response::Roster(roster, Some("CHARACTER_DELETED"))),
                    Request::Select(index) => client.select(index).and_then(|body| {
                        peers.select(client.player_data.actor_id);
                        let tutorial = if dnf_protocol::town::Selection::parse(&body)?.completed_modules.contains(&30) {
                            None
                        } else {
                            client.bootstrap_tutorial()?;
                            let reply = client.select_dungeon(&dungeon::TUTORIAL)?;
                            ensure!(reply.is_none(), "tutorial selection rejected");
                            client.change_tutorial_flag(dnf_protocol::town::ChangeTutorialFlag {
                                module: 30, request_reward: true,
                            })?;
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Some((client.player_data.clone(), frames))
                        };
                        Ok(Response::Selected(body, tutorial))
                    }),
                    Request::FinishTutorial => client.change_tutorial_flag(dnf_protocol::town::ChangeTutorialFlag {
                        module: 31, request_reward: true,
                    }).and_then(|_| client.wait_return()).map(|entry| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Returned(entry, frames)
                    }),
                    Request::EnterTown(expected) => client.enter_town(&expected).and_then(|entry| {
                        if client.player_data.guild.is_some() {
                            client.refresh_power_war()?;
                        }
                        Ok(entry)
                    }).map(|entry| {
                        // AREA_USERS 之前的属性已合并进快照，重新投递旧详情会再次钳制当前 HP。
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Entered(entry, client.player_data.clone(), frames)
                    }),
                    Request::GiveupGame => client.giveup_game().map(|entry| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Returned(entry, frames)
                    }),
                    Request::ChangeArea(entry) => client.change_area(&entry).map(|entry| {
                        // 与地图一起交付确认前的身份、状态和区域表，避免首帧空场或下一次轮询重复安装。
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::ChangedArea(entry, frames)
                    }),
                    Request::Inspect(actor) => {
                        if let Err(error) = client.inspect_character(actor) {
                            eprintln!("查看他人信息请求发送失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::Party(cmd) => {
                        let invite = match cmd {
                            dnf_protocol::party::Command::Invite(..) => Some(438),
                            dnf_protocol::party::Command::InvitePvp(_) => Some(447),
                            _ => None,
                        };
                        client.party_command(cmd).map(|_| {
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Response::Party(invite, frames)
                        })
                    }
                    Request::StartGame => client.start_game().map(|_| {
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::OpenWorldMap(frames)
                    }),
                    Request::SelectDungeon(request) => {
                        client.select_dungeon(&request).map(|reply| {
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Response::StartRoom(request, reply, frames)
                        })
                    }
                    Request::Battle(opcode, mut body) => {
                        // 同一队列里的换位应答已更新连接快照，窗口可能尚未消费该应答。
                        let sent = (|| -> Result<()> {
                            if opcode == dungeon::BOSS_CHECK {
                                body.extend(
                                    LoadingValues::skill_value(&client.player_data, loading_mask)?
                                        .to_le_bytes(),
                                );
                            }
                            client.send(opcode, &body)
                        })();
                        if let Err(error) = sent {
                            eprintln!("地下城命令发送失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::FinishLoading => {
                        // 多人装载时间可能超过一次同步应答期限。保持频道和对等网络轮询到通知 30。
                        let sent =
                            LoadingValues::from_player(&client.player_data).and_then(|values| {
                                client.send(
                                    dungeon::FINISH_LOADING,
                                    &values.command(loading_mask).body(),
                                )
                            });
                        if let Err(error) = sent {
                            eprintln!("提交加载确认失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::CloseWorldMap => {
                        if let Err(error) = client.send(dnf_protocol::town::CITRIS_COMMAND_142, &[])
                        {
                            eprintln!("选图返回失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::SaveOptions(opcode, body) => {
                        if let Err(error) = client.send(opcode, &body) {
                            eprintln!("设置发送失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::Mentor(request) => {
                        if let Err(error) = client.mentor(&request) {
                            eprintln!("师徒命令发送失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::Chat(opcode, body) => {
                        if let Err(error) = client.send(opcode, &body) {
                            eprintln!("聊天发送失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::Disguise(cell, item) => {
                        let cost = dnf_protocol::inventory::Material { slot: cell.slot, id: cell.id, amount: 1 };
                        client.use_stackable(cell.slot, cell.id, &[cost], loading_mask).and_then(|ok| {
                            if ok {
                                // 58A326 在 47 成功后才发送，E0 的结果由普通身份通知交付。
                                let target = dnf_game::inventory::disguise_target(item);
                                client.send(dnf_protocol::town::DISGUISE_REQUEST, &target.body())?;
                            }
                            let frames = client.take_notifications();
                            Self::update_peers(&mut peers, &frames);
                            Ok(Response::Disguise(ok.then_some(item.seconds), frames))
                        })
                    }
                    Request::CancelDisguise => {
                        if client.send(dnf_protocol::town::DISGUISE_CANCEL, &[]).is_err() {
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::MoveTown(update) => {
                        if let Err(error) = client.move_town(&update) {
                            eprintln!("城镇移动同步失败：{error:#}");
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                        continue;
                    }
                    Request::Peer(packets) => {
                        for packet in packets {
                            // 50FF2E 的 06 在决斗房间直接广播。地下城 42、127 所需的登记只对副本生效。
                            let prepared = if peers.in_pvp_room() || peers.in_war_room() {
                                Ok(Some(packet))
                            } else {
                                client.prepare_peer(packet)
                            };
                            let packet = match prepared {
                                Ok(Some(p)) => p,
                                Ok(None) => continue,
                                Err(error) => {
                                    eprintln!("控制权登记失败：{error:#}");
                                    let _ = sender.send(Response::Disconnected(147));
                                    return;
                                }
                            };
                            if let Err(error) = peers.broadcast(&packet, now_ms) {
                                eprintln!("对等发送失败：{error:#}");
                            }
                        }
                        continue;
                    }
                    Request::Directory => client.channel_directory().map(Response::Directory),
                    Request::ChangeChannel(number) => {
                        client.change_channel(number).and_then(|roster| {
                            peers = connect_peers(&client)?;
                            connected = None;
                            Ok(Response::Connected(
                                roster,
                                client.options,
                                client.channel.clone(),
                            ))
                        })
                    }
                    Request::Return => client.return_to_roster().map(|roster| {
                        peers.select(None);
                        Response::Connected(roster, client.options, client.channel.clone())
                    }),
                };
                let response = match result {
                    Ok(value) => value,
                    // 411FAD..411FF9 对命令 12 的错误 19 只记日志。入房通知可能先于拒绝抵达。
                    Err(error) if matches!(error.downcast_ref::<dnf_protocol::Rejected>(),
                        Some(dnf_protocol::Rejected { opcode: dnf_protocol::party::SET_PARTY_INFO, code: 19 })
                    ) => {
                        eprintln!("角色请求失败：{error:#}");
                        let frames = client.take_notifications();
                        Self::update_peers(&mut peers, &frames);
                        Response::Party(None, frames)
                    }
                    Err(error) => {
                        eprintln!("角色请求失败：{error:#}");
                        if let Some(rejected) = error.downcast_ref::<dnf_protocol::Rejected>() {
                            if rejected.opcode == dnf_protocol::town::SET_USER_AREA
                                && matches!(rejected.code, 0xbb | 0xb2)
                            {
                                let _ = sender.send(Response::PowerGateDenied(rejected.code));
                                continue;
                            }
                            if rejected.opcode == dnf_protocol::DELETE {
                                let _ = sender.send(Response::DeleteRejected(deletion::failure(
                                    rejected.code,
                                )));
                                continue;
                            }
                            use dnf_protocol::party::*;
                            Response::Failed(match (rejected.opcode, rejected.code) {
                                (dnf_protocol::channel::CHANGE, 152) => 152,
                                (dnf_protocol::channel::CHANGE, _) => 2128,
                                (REQ_PEER, 3) => 698,
                                (REQ_PEER, 4) => 699,
                                (REQ_PEER, 18) => 701,
                                (REQ_PEER, _) => 704,
                                (RES_PEER, 3) => 707,
                                (RES_PEER, 4) => 708,
                                (RES_PEER, 18) => 710,
                                (RES_PEER, _) => 713,
                                (SET_PARTY_INFO, 4) => 699,
                                (LEAVE_PARTY, _) => 719,
                                (WALKOUT_PARTY, 4) => 720,
                                (WALKOUT_PARTY, 8) => 722,
                                (WALKOUT_PARTY, _) => 721,
                                (dnf_protocol::town::START_GAME, 14) => 725,
                                (dnf_protocol::town::START_GAME, 8) => 728,
                                (dnf_protocol::town::START_GAME, 0x15) => 6505,
                                _ => match rejected.code {
                                    18 => 683,
                                    19 if rejected.opcode == dnf_protocol::DELETE => 690,
                                    19 => 157,
                                    21 => 835,
                                    _ => 684,
                                },
                            })
                        } else {
                            let _ = sender.send(Response::Disconnected(147));
                            break;
                        }
                    }
                };
                if sender.send(response).is_err() {
                    break;
                }
            }
        });
        Self {
            ping: None,
            requests,
            responses,
            worker,
        }
    }
}

impl CharacterFlow {
    /// 只在副本的评分、经验展示和翻牌期间由结算接管界面输入。
    fn fullscreen_result(&self) -> bool {
        crate::global::stage::IsInBattle(self.state.page)
            && crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(DungeonScene::fullscreen_result)
    }

    /// 选图、组队编辑和确认窗口保留自己的物理键，不能提前吞掉改绑的物品键。
    fn item_keyboard(&self) -> bool {
        self.game_keyboard()
            && self.worldmap.is_none()
            && self.state.modal.is_none()
            && !self.party.blocked()
            && !self.game_ui.npc_active()
            && self.game_ui.manager.accepts_gameplay_input()
    }

    /// 游戏设置在编辑期间预览，键位只在确认之后替换。两条保存命令不等待应答。
    fn sync_options(&mut self, assets: &mut Assets, scene: &mut Scene) -> Result<()> {
        use dnf_protocol::options::{SAVE_GAME_OPTION_1, SAVE_GAME_OPTION_2};
        #[cfg(not(mobile_platform))]
        if let Some(percent) = self.game_ui.options.hud_scale.take_change()
            && let Err(error) = CNRDConfigFile::for_window(&assets.root).save_hud_percent(percent)
        {
            eprintln!("DNF.cfg: {error:#}");
        }
        if let Some(editor) = &mut self.game_ui.options.repeat_editor
            && std::mem::take(&mut editor.saving)
        {
            let character = self.state.selected.and_then(|i| self.state.characters.get(i))
                .context("selected character missing")?;
            let config = CNRDConfigFile::for_character(&assets.root, &self.account, character);
            match config.save_repeat(&editor.draft) {
                Ok(()) => {
                    self.game_ui.options.repeat = std::mem::take(&mut editor.draft);
                    self.game_ui.options.repeat_editor = None;
                }
                Err(error) => eprintln!("DNF.cfg: {error:#}"),
            }
            self.dirty = true;
        }
        let current = self.game_ui.options.current;
        if self.saved_options != current {
            let tx = &self.network.as_ref().context("missing channel")?.requests;
            let config = CNRDConfigFile::for_account(&assets.root, &self.account);
            if current.game != self.saved_options.game {
                if let Err(error) = config.save_game(current.game) {
                    eprintln!("DNF.cfg: {error:#}");
                }
                tx.send(Request::SaveOptions(
                    SAVE_GAME_OPTION_1,
                    current.game.command(),
                ))
                .context("network worker stopped")?;
            }
            if current.keys != self.saved_options.keys {
                if let Err(error) = config.save_keyboard(&self.account, current.keys) {
                    eprintln!("keyset: {error:#}");
                }
                tx.send(Request::SaveOptions(
                    SAVE_GAME_OPTION_2,
                    current.keys.command(),
                ))
                .context("network worker stopped")?;
            }
            self.saved_options = current;
        }
        // 95492F → 94F2F0 城镇及战斗共用昵称时钟，手动模式由第 40 项触发。
        let next = self.game_ui.options.preview();
        let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
        if matches!(self.state.page, Page::Town | Page::Dungeon)
            && next.game.0[10] == 0
            && now >= self.game_ui.options.next_label_ms
        {
            self.game_ui.options.level_label = !self.game_ui.options.level_label;
            self.game_ui.options.next_label_ms = now.saturating_add(5000);
        }
        let rank = !self.game_ui.options.level_label;
        self.dirty |= assets.show_rank != rank;
        assets.show_rank = rank;
        let prev = std::mem::replace(&mut assets.options, next);
        if prev.game.0[4..=5] != next.game.0[4..=5] {
            scene.audio.set_volume(crate::audio::Volume {
                effects: next.game.0[4] as u8,
                music: next.game.0[5] as u8,
            });
        }
        if prev.keys != next.keys || prev.game.0[14] != next.game.0[14] {
            self.repeat_keys.clear();
            self.dirty = true;
            self.game_ui.clear_item_keys();
            self.game_ui.update_extension();
            if let Some(town) = &mut self.town {
                town.apply_keys(&next.keys);
            }
            if let Some(active) = &mut self.active {
                active.player.skill_environment.bindings =
                    dnf_game::character::input::CharacterInputBindings::configured(
                        &next.keys,
                        self.game_ui.hud.extended_skill_slots,
                    );
            }
            if let Some(room) = &mut self.dungeon {
                room.focus(false);
                room.focus(scene.window_focused);
            }
        }
        if self.game_ui.options.captures_keys() {
            if let Some(town) = &mut self.town {
                town.clear_input();
            }
            if let Some(room) = &mut self.dungeon {
                room.focus(false);
                room.focus(scene.window_focused);
            }
        }
        Ok(())
    }

    /// 从本机原始中文词条和当前 PVF 创建页面，离线只用于确定性页面验证。
    pub fn new(assets: &mut Assets, font: &mut Font, connection: Option<dnf_protocol::tls::ChannelTarget>) -> Result<Self> {
        crate::cursor::CNRDCursor::mount(assets)?;
        assets.mount("character-resources.json")?;
        assets.mount("appearance-resources.json")?;
        assets.mount("job-resources.json")?;
        assets.mount("initial-skill-resources.json")?;
        assets.mount("gunner-skill-resources.json")?;
        assets.mount("gunner-spitfire-resources.json")?;
        assets.mount("gunner-ranger-shot-resources.json")?;
        assets.mount("gunner-ranger-awakening-resources.json")?;
        assets.mount("gunner_ranger_rapid-resources.json")?;
        assets.mount("at_spitfire-resources.json")?;
        assets.mount("gunner-mechanic-resources.json")?;
        assets.mount("at_mechanic-resources.json")?;
        assets.mount("gunner-ranger-hawk-resources.json")?;
        assets.mount("at_ranger_sonic-resources.json")?;
        assets.mount("priest_common-resources.json")?;
        assets.mount("priest_awakening-resources.json")?;
        // 光之复仇和落雷符使用同一组原落雷图像。
        assets.mount("passive-special-resources.json")?;
        assets.mount("priest-protection-resources.json")?;
        assets.mount("priest_monk-resources.json")?;
        assets.mount("priest_area-resources.json")?;
        assets.mount("at_ranger-resources.json")?;
        assets.mount("at_ranger_dance-resources.json")?;
        assets.mount("gunner-launcher-resources.json")?;
        assets.mount("at_launcher-resources.json")?;
        assets.mount("crusader-attacks-resources.json")?;
        assets.mount("crusader-blessings-resources.json")?;
        assets.mount("fighter-skill-resources.json")?;
        assets.mount("nen-skill-resources.json")?;
        assets.mount("striker-skill-resources.json")?;
        assets.mount("brawler-skill-resources.json")?;
        assets.mount("exorcist-resources.json")?;
        assets.mount("grappler-resources.json")?;
        assets.mount("grappler-storm-resources.json")?;
        assets.mount("dungeon-noirpera-apc-resources.json")?;
        assets.mount("mage-resources.json")?;
        assets.mount("elementalist-resources.json")?;
        assets.mount("witch-resources.json")?;
        assets.mount("battle-mage-resources.json")?;
        assets.mount("summoner-resources.json")?;
        assets.mount_swordman()?;
        assets.mount("throw-resources.json")?;
        assets.mount("common-skill-resources.json")?;
        assets.mount("character-dialog-resources.json")?;
        assets.mount("character-effects-resources.json")?;
        assets.load_chinese_numbered_strings()?;
        let strings = assets.chinese_strings("Strings/etc.txt")?;
        let jobs =
            dnf_pvf::appearance::job_descriptions(&assets.pvf.read("etc/jobexplanation.etc")?)?;

        let tables = dnf_pvf::appearance::numbered_paths(&assets.pvf.read("string.lst")?)?;
        let mut descriptions = Vec::new();
        for job in 0..job::JOBS.len() as u32 {
            let reference = jobs.get(&job).context("job description missing")?;
            ensure!(
                tables
                    .get(&reference.table)
                    .is_some_and(|path| path == "etc/etc.kor.str"),
                "job description string table unsupported"
            );
            let raw = strings
                .get(&reference.key)
                .context("job explanation missing")?;
            descriptions.push(layout::lines(font, raw, 269)?);
        }
        let names = dnf_pvf::names::NameRules::parse(
            &assets.pvf.read("etc/invalidname.etc")?,
            &assets.pvf.read("etc/slangname.etc")?,
        )?;
        Ok(Self {
            channels: channel::Selection::new(assets)?,
            state: Snapshot {
                channel: None,
                channels: Vec::new(),
                selected_channel: None,
                page: if connection.is_some() {
                    Page::Login
                } else {
                    Page::Select
                },
                modal: None,
                characters: Vec::new(),
                selected: None,
                connected: false,
                pending: false,
                character_session: None,
                scroll: 0,
                description_scroll: 0,
                creation_job: job::SWORDMAN as u8,
                close_requested: false,
            },
            network: None,
            equipment_types: std::sync::Arc::new(
                assets
                    .equipment()?
                    .0
                    .iter()
                    .map(|(&id, item)| (id, item.avatar.is_some()))
                    .collect(),
            ),
            account: String::new(),
            descriptions,
            delete_confirmation: deletion::confirmation(assets)?.to_owned(),
            dirty: true,
            error: None,
            connection: connection.map(|address| {
                (address, dnf_protocol::tls::PvfCheck::new(assets.pvf.raw_bytes()))
            }),
            names,
            town: None,
            party: Default::default(),
            pvp: Default::default(),
            war: Default::default(),
            repeat_keys: Default::default(),
            pad: Default::default(),
            pvp_channel: None,
            pvp_origin: None,
            town_assets_mounted: false,
            waiting_cursor: false,
            worldmap: None,
            eplp_action:None,
            retry:None,
            dungeon: None,
            practice: None,
            training_load: Default::default(),
            comic: None,
            maps: None,
            session_elapsed: 0,
            premium_banner: premium::Banner::default(),
            creature_feed_check: None,
            game_ui: Default::default(),
            saved_options: Default::default(),
            active: None,
        })
    }
    /// 构造空场景，以同一参数工厂注册页面中的所有公共控件。
    fn empty(assets: &mut Assets) -> Result<Scene> {
        Scene::from_document(
            "character/select",
            Document {
                encoding: "utf-8-bom",
                controls: Vec::new(),
            },
            assets,
        )
    }

    /// 添加原生滚动条组合，页面仅消费其数值变化。
    fn scroll(
        scene: &mut Scene,
        assets: &mut Assets,
        name: &str,
        rect: [i32; 4],
        maximum: u32,
        value: i32,
    ) -> Result<crate::scene::ControlId> {
        let button = |first| Button {
            path: layout::COMMON.into(),
            frames: [first, first + 1, first + 2, first + 3],
        };
        let id = scene.add_control(
            Control::new(
                name,
                [rect[0], rect[1]],
                P::VScroll(Scroll {
                    up: button(16),
                    down: button(22),
                    track: SpriteRef {
                        path: layout::COMMON.into(),
                        frame: 28,
                    },
                    thumb_frame: 20,
                    range_max: maximum,
                }),
            )?,
            assets,
        )?;
        scene.set_size(id, [rect[2], rect[3]])?;
        scene.set_value(id, value)?;
        scene.set_scroll_thumb_hover(id, 21, assets)?;
        scene.register_scroll_region(id, [0, 0, rect[2], rect[3]])?;
        Ok(id)
    }
    /// 按官方两行四列排列空槽和角色，滚动条显示剩余的两行槽位。
    fn selection(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        layout::page_background(
            scene,
            assets,
            "selection-background",
            SELECT_IMAGE,
            0,
            [0, 0],
        )?;
        layout::additive_image(
            scene,
            assets,
            "selection-light-1",
            "interface/selectcharactereffect.img",
            0,
            [270, 0],
        )?;
        layout::additive_image(
            scene,
            assets,
            "selection-light-2",
            "interface/selectcharactereffect.img",
            0,
            [290, 0],
        )?;
        scene.add_control(
            Control::new(
                "selection-effect",
                [255, 0],
                P::Animation {
                    path: "common/etc/animation/selectcharactereffect.ani".into(),
                },
            )?,
            assets,
        )?;
        layout::panel(
            scene,
            assets,
            "roster-frame",
            [45, 42, 550, 386],
            layout::COMMON,
            0,
        )?;
        layout::image(scene, assets, "selection-title", SELECT_IMAGE, 1, [0, 0])?;
        layout::additive_image(
            scene,
            assets,
            "selection-header-light",
            SELECT_IMAGE,
            2,
            [0, 0],
        )?;
        for index in 0..8 {
            let logical = self.state.scroll * 4 + index;
            let position = [
                59 + (index % 4) as i32 * 129,
                162 + (index / 4) as i32 * 184,
            ];
            layout::additive_image(
                scene,
                assets,
                &format!("slot-circle-{logical}"),
                SELECT_IMAGE,
                if self.state.selected == Some(logical) {
                    11
                } else {
                    12
                },
                [position[0], position[1]],
            )?;
            if let Some(character) = self.state.characters.get(logical) {
                let id = scene.add_control(
                    Control::new(
                        format!("character-{logical}"),
                        [position[0] - 3, position[1] - 109],
                        P::Button(Button {
                            path: SELECT_IMAGE.into(),
                            frames: [3; 4],
                        }),
                    )?,
                    assets,
                )?;
                scene.set_size(id, [125, 180])?;
                // 选中项确实改变后才由页面播放 SELECT_CHARACTER。
                scene.set_button_audio(id, "", None)?;
                scene.set_alpha(id, 0)?;
                if self.state.selected == Some(logical) {
                    layout::additive_image(
                        scene,
                        assets,
                        "selected-character-border",
                        SELECT_IMAGE,
                        3,
                        [position[0] - 3, position[1] - 109],
                    )?;
                }
                // 人物组合由公共外观消费者注册在同一 Scene 中，拥有各自播放实例。
                crate::appearance::add_preview(
                    scene,
                    assets,
                    character,
                    [position[0] + 59, position[1] + 23],
                    logical,
                )?;
                // B161A7/B161B0/B161B7：120 像素宽、居中、描边、单行。
                // B13E88/B13ED2 的 0xFF94B9D1 使用 COLORREF 通道顺序。
                let name_style = dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 120,
                    alignment: 1,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: [0xD1, 0xB9, 0x94, 0xFF],
                };
                layout::styled_text(
                    scene,
                    assets,
                    font,
                    &format!("character-name-{logical}"),
                    &format!("Lv.{} {}", character.level, character.name),
                    [position[0], position[1] + 40],
                    name_style,
                )?;
                let name = assets.job_title(character)?;
                layout::styled_text(
                    scene,
                    assets,
                    font,
                    &format!("character-level-{logical}"),
                    &name,
                    [position[0], position[1] + 53],
                    name_style,
                )?;
            }
        }
        Self::scroll(
            scene,
            assets,
            "roster-scroll",
            [575, 54, 9, 363],
            ROSTER_LAST_SCROLL as u32,
            self.state.scroll as i32,
        )?;
        let create = layout::numbered_button(
            scene,
            assets,
            font,
            "create-character",
            21285,
            [57, 438],
            90,
        )?;
        let delete = layout::numbered_button(
            scene,
            assets,
            font,
            "delete-character",
            21287,
            [135, 438],
            90,
        )?;
        SetEnableControl(
            scene,
            create,
            !(self.state.pending
                || (self.connection.is_some() && !self.state.connected)
                || self.state.characters.len() >= MAX_CHARACTERS
                || self.state.character_session.is_some()),
        )?;
        SetEnableControl(
            scene,
            delete,
            !(self.state.pending
                || (self.connection.is_some() && !self.state.connected)
                || self.state.selected.is_none()
                || self.state.character_session.is_some()))?;
        layout::numbered_button(scene, assets, font, "choose-channel", 21289, [429, 438], 90)?;
        SetEnableControl(
            scene,
            scene.find("choose-channel")?,
            !(self.state.pending
                || !self.state.connected
                || self.state.character_session.is_some()),
        )?;
        let quit = layout::numbered_button(scene, assets, font, "quit", 21288, [507, 438], 90)?;
        scene.set_button_audio(quit, "CLICK_BUTTON3", None)?;
        // B13360 始终绘制原提示框，B15160 按实际频道推荐资料决定是否填写文字。
        layout::image(scene, assets, "channel-tip", SELECT_IMAGE, 6, [391, 2])?;
        self.channel_tip(scene, assets, font)?;
        if self.state.selected.is_some() && self.state.character_session.is_none() {
            let id = scene.add_control(
                Control::new(
                    "enter-game",
                    [263, 428],
                    P::Button(Button {
                        path: SELECT_IMAGE.into(),
                        frames: [7, 8, 9, 10],
                    }),
                )?,
                assets,
            )?;
            scene.set_button_audio(id, "CLICK_BUTTON4", None)?;
            SetEnableControl(scene, id, !(self.state.pending || !self.state.connected))?;
        }
        Ok(())
    }
    /// 职业按钮按原页面顺序排列，图像和说明按实际职业号索引。
    fn creation(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        scene.path = "character/create".into();
        let job = i32::from(self.state.creation_job);
        let description = &self.descriptions[usize::from(self.state.creation_job)];
        layout::page_background(
            scene,
            assets,
            "creation-background",
            CREATE_IMAGE,
            0,
            [0, 0],
        )?;
        layout::image(scene, assets, "job-portrait", CREATE_IMAGE, 1 + job, [0, 0])?;
        layout::additive_image(scene, assets, "job-emblem", CREATE_IMAGE, 7 + job, [0, 0])?;
        layout::panel(
            scene,
            assets,
            "job-information-frame",
            [289, 97, 310, 269],
            layout::COMMON,
            0,
        )?;
        layout::image(
            scene,
            assets,
            "job-abilities",
            CREATE_IMAGE,
            37 + job,
            [303, 110],
        )?;
        layout::image(
            scene,
            assets,
            "job-description-background",
            CREATE_IMAGE,
            43,
            [299, 184],
        )?;
        for (index, line) in description
            .iter()
            .skip(self.state.description_scroll)
            .take(11)
            .enumerate()
        {
            layout::text(
                scene,
                assets,
                font,
                &format!("description-{index}"),
                line,
                [305, 187 + index as i32 * 12, 269, 12],
                YELLOW,
            )?;
        }
        let scroll = Self::scroll(
            scene,
            assets,
            "description-scroll",
            [575, 187, 9, 139],
            description.len().saturating_sub(11) as u32,
            self.state.description_scroll as i32,
        )?;
        scene.register_scroll_region(scroll, [-276, -3, 285, 142])?;
        let create =
            layout::numbered_button(scene, assets, font, "confirm-job", 21285, [350, 332], 66)?;
        SetEnableControl(
            scene,
            create,
            !(self.state.pending || self.state.characters.len() >= MAX_CHARACTERS),
        )?;
        let back = layout::numbered_button(scene, assets, font, "back", 21286, [447, 332], 66)?;
        scene.set_button_audio(back, "CLICK_BUTTON3", None)?;
        for (column, (job, first)) in [
            (job::SWORDMAN, 13), (job::FIGHTER, 17), (job::GUNNER, 21),
            (job::AT_GUNNER, 33), (job::MAGE, 25), (job::PRIEST, 29),
        ]
            .into_iter()
            .enumerate()
        {
            let frames = [first, first + 1, first + 2, first + 3];
            let id = scene.add_control(
                Control::new(
                    format!("job-{job}"),
                    [33 + column as i32 * 96, 390],
                    P::Button(Button {
                        path: CREATE_IMAGE.into(),
                        frames,
                    }),
                )?,
                assets,
            )?;
            SetEnableControl(scene, id, !(self.state.pending))?;
        }
        Ok(())
    }
    /// 使用原公共面板、按钮和 CNEdit 皮肤显示命名、删除确认与服务器错误。
    fn modal(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        let Some(modal) = &self.state.modal else {
            return Ok(());
        };
        // 94E360 以当前模态窗口限定输入接收者，不把底层按钮统一改为灰态。
        scene.begin_modal();
        if matches!(modal, Modal::Name) {
            // 4404E8/440506 的预载 0/1 分别为 SelectCharacter/CreateCharacter；B16783 使用预载 1 的 21 帧。
            // 第 21 帧韩文字形占 x=47..167、y=7..19。保留四周原像素，空白底色取自第 19..23 行。
            let path = "interface/createcharacter.img";
            let [width, height] = assets.sprite(path, 21)?.canvas;
            let origin = [221, 295];
            for (name, clip) in [
                ("name-dialog", [0, 19, width, height - 19]),
                ("name-dialog-top", [0, 0, width, 7]),
                ("name-dialog-left", [0, 7, 47, 12]),
                ("name-dialog-right", [167, 7, width - 167, 12]),
            ] {
                let part = layout::image(scene, assets, name, path, 21, origin)?;
                scene.set_image_clip(part, Some(clip))?;
            }
            for row in (7..19).step_by(4) {
                let strip = layout::image(
                    scene,
                    assets,
                    &format!("name-dialog-strip-{row}"),
                    path,
                    21,
                    [origin[0], origin[1] + row - 19],
                )?;
                scene.set_image_clip(strip, Some([47, 19, 167 - 47, 4]))?;
            }
            let prompt = assets.strings.getStr(142)?.to_owned();
            layout::styled_text(
                scene,
                assets,
                font,
                "name-prompt",
                &prompt,
                [origin[0], origin[1] + 7],
                dnf_pvf::ui::TextStyle {
                    string_id: 142,
                    width: width.try_into()?,
                    alignment: 1,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: YELLOW,
                },
            )?;
            let id = scene.add_control(
                Control::new(
                    "character-name",
                    [235, 322],
                    P::EditBox(EditBox {
                        background: None,
                        size: [183, 14],
                        max_units: 12,
                        text_width_limit: 183,
                        string_id: 0,
                    }),
                )?,
                assets,
            )?;
            scene.set_text(id, "", font)?;
            scene.focus(Some(id))?;
            let ok =
                layout::numbered_button(scene, assets, font, "dialog-ok", 21400, [263, 341], 12)?;
            let cancel = layout::numbered_button(
                scene,
                assets,
                font,
                "dialog-cancel",
                21401,
                [324, 341],
                12,
            )?;
            SetEnableControl(scene, ok, !(self.state.pending))?;
            SetEnableControl(scene, cancel, !(self.state.pending))?;
            return Ok(());
        }
        if matches!(modal, Modal::Lottery { .. } | Modal::LotteryResult { .. }) {
            return crate::game_ui::lottery::build(scene, assets, font, modal, self.session_elapsed);
        }
        if matches!(modal, Modal::Lethe | Modal::LetheItem { .. }) {
            let text = assets.strings.getStr(42101)?.to_owned();
            return crate::dialog::lethe_question(scene, assets, font, &text);
        }
        if let Modal::CountdownCoin { price, .. } = modal {
            // 使用原商城名称、价格和交易确认词条，避免将倒计时旧贴图上的面额作为实际报价。
            let coin = assets.strings.getStr(23058)?;
            let amount = assets.strings.getStr(248)?.replace("%d", &price.to_string());
            let text = assets.strings.getStr(60148)?.replace("%s", &format!("{coin}\n{amount}"));
            return crate::dialog::confirm_question(scene, assets, font, &text, 139);
        }
        if let Modal::Notice { message } = modal {
            return crate::dialog::message(scene, assets, font, message);
        }
        if let Modal::Delete {
            index,
            name,
            anchor,
        } = modal
        {
            deletion::build(
                scene,
                assets,
                font,
                *index,
                name,
                *anchor,
                self.state.pending,
            )?;
        }
        Ok(())
    }
    /// 重建页面时统一销毁旧焦点、输入法预编辑、命中和动画实例。
    pub fn rebuild(&mut self, assets: &mut Assets, font: &mut Font) -> Result<Scene> {
        // 全屏过场会提前返回，进入任何新场景前都要解除旧横幅控件，保留契约计时。
        self.premium_banner.clear_controls();
        if self.comic.is_some() || self.loading_tutorial() {
            let mut scene = Self::empty(assets)?;
            if let Some(comic) = &self.comic {
                scene.path = "character/comic".into();
                comic.draw(&mut scene, assets, font)?;
            } else if let Some(room) = &self.dungeon {
                scene.path = "character/tutorial-loading".into();
                scene.fullscreen_cutscene = true;
                room.install_cutscene(&mut scene, assets)?;
            }
            self.dirty = false;
            return Ok(scene);
        }
        self.game_ui.quest.in_dungeon=self.state.page==Page::Dungeon;
        self.game_ui.sync_navigation_windows()?;
        self.game_ui.sync_resident_windows()?;
        if std::mem::take(&mut self.game_ui.quest.tracking_changed)
            && let Some(character)=self.state.selected.and_then(|i|self.state.characters.get(i))
            && let Err(error)=CNRDConfigFile::for_character(&assets.root,&self.account,character)
                .save_quest_guide(&self.game_ui.quest.tracked)
        {
            eprintln!("DNF.cfg: {error}");
        }
        let fullscreen_result = self.fullscreen_result();
        let experience = self.game_ui.experience_percent(assets)?;
        let mut scene = if crate::global::stage::IsInBattle(self.state.page) {
            if let Some(room) = &mut self.dungeon {
                room.status_hud.experience = experience;
                room.status_hud.hidden = self.game_ui.options.hidden;
            }
            self.dungeon
                .as_ref()
                .context("missing dungeon scene")?
                .scene(
                    assets,
                    font,
                    crate::global::stage::GetMyMasterCharacter(&self.active).context("missing player")?,
                )?
        } else if self.state.page == Page::Town {
            let town = self.town.as_mut().context("town scene missing")?;
            let open = self.game_ui.data.guild.as_ref().is_some_and(|g| g.agit)
                && self.game_ui.data.guild_grade.is_some_and(|grade| grade != 0);
            if open && town.objects.iter().any(|o| o.id == 690) {
                assets.mount("town-agit-resources.json")?;
            }
            for object in &mut town.objects {
                object.sync_agit_gate(open)?;
            }
            if let Some(scene) = town.cutscene_scene(assets)? {
                self.game_ui.clear_info_input();
                self.dirty = false;
                return Ok(scene);
            }
            let character = self
                .state
                .selected
                .and_then(|index| self.state.characters.get(index))
                .context("selected town character missing")?;
            town.sync_ghosts(assets, character, &self.party.ghosts)?;
            let shops_visible = !self.pvp.waiting() && self.worldmap.is_none() && !self.game_ui.options.hidden;
            let mut scene = town.scene_with_stores(
                assets,
                font,
                character,
                self.game_ui.data.inventory.cargo_capacity,
                |actor| self.game_ui.disjoint.open_in(actor, &town.entry)
                    || self.game_ui.private_store.open_in(actor, &town.entry),
                shops_visible.then_some(&self.game_ui.private_store),
                Some(&self.game_ui.data.power_war),
            )?;
            if shops_visible {
                self.game_ui.draw_shops(&mut scene, assets, font, town)?;
                self.game_ui.draw_private_stalls(&mut scene, assets, font, town, character)?;
            }
            if self.worldmap.is_none() && !self.game_ui.options.hidden {
                crate::game_ui::ActiveStatusHud::town(&mut scene, assets, crate::global::stage::getMyCharacter(&self.active), experience)?;
            }
            if self.worldmap.is_none() {
                town.install_entering_title(&mut scene, assets)?;
            }
            scene
        } else {
            let mut scene = Self::empty(assets)?;
            // 入口各页共用游戏指针。A6BAA0 在非城镇入口持续刷新空闲计时。
            scene.set_cursor(crate::cursor::CNRDCursor::new(true));
            scene
        };
        match self.state.page {
            Page::Login | Page::Register => self.account_form(&mut scene, assets, font)?,
            Page::Channel => self.channel_list(&mut scene, assets, font)?,
            Page::Select => self.selection(&mut scene, assets, font)?,
            Page::Create => self.creation(&mut scene, assets, font)?,
            Page::Town | Page::Dungeon => {
                let character = self
                    .state
                    .selected
                    .and_then(|index| self.state.characters.get(index))
                    .context("selected town character missing")?;
                let status = crate::global::stage::getMyCharacter(&self.active).map(|active| active.status());
                // 房间目录和等待室的面板在稍后构建，状态区要先留出相同的横向空间。
                if scene.right_offset() > 0 && self.worldmap.is_none() && !self.game_ui.options.hidden {
                    scene.hud_right_reserve = self.pvp.panel_width();
                }
                if scene.touch_controls && self.war.joined() && !self.pad.editing() {
                    self.war.reserve_touch_space(&mut scene);
                }
                let mut extra_bar_height = 0;
                if self.worldmap.is_none()
                    && !self.game_ui.options.hidden
                    && let Some(local) = &status
                {
                    if let Some(battle) = crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).filter(|_| self.pvp.in_battle()) {
                        extra_bar_height = battle.draw_pvp_bars(
                            &mut scene,
                            assets,
                            font,
                            local,
                            &self.party.characters,
                            self.game_ui.data.pvp_record.as_ref(),
                            self.active
                                .as_ref()
                                .context("missing PVP player")?
                                .player
                                .runtime
                                .resources
                                .now_ms as u32 as u64,
                        )?;
                    } else {
                        self.party.build_hud(
                            &mut scene,
                            assets,
                            font,
                            local,
                            crate::global::stage::GetGlobaludpModuleStage(&self.dungeon),
                        )?;
                    }
                }
                self.game_ui.chatting.place_below_bars(extra_bar_height);
                if self.worldmap.is_none() && !self.game_ui.options.hidden {
                    if !self.pvp.in_battle() && !self.pvp.waiting() && !self.war.joined() {
                        self.location_title(&mut scene, assets, font)?;
                    }
                    if self.state.page == Page::Town && !self.party.blocked() {
                        self.game_ui.build_claim_button(&mut scene, assets, font)?;
                    }
                    if !self.pvp.in_battle() && let Some(room) = &self.dungeon {
                        let war_touch = scene.touch_controls && self.war.joined();
                        if !war_touch {
                            room.draw_monster_hp(&mut scene, assets, font)?;
                        }
                        if !self.war.joined() && let Some(active) = &self.active {
                            room.draw_score_with_pad(&mut scene, assets, font,
                                active.player.runtime.resources.now_ms, self.pad.enabled)?;
                        }
                        let buying_coin = matches!(self.state.modal, Some(Modal::CountdownCoin { .. }));
                        if self.state.page == Page::Dungeon
                            && (!war_touch || (!self.war.blocked() && (buying_coin || !self.war_covered())))
                            && let Some(mut hud) = room.revival_hud(&self.game_ui) {
                            // 问答框接管购买时隐藏底层同一商品的提示和触区，不暂停全灭计时。
                            if buying_coin {
                                hud.purchase = None;
                                if war_touch {
                                    hud.balance = 0;
                                }
                            }
                            let bottom = room.draw_revival_hud(&mut scene, assets, font, hud)?;
                            self.game_ui.chatting.place_below_revival(bottom);
                        }
                        // 触屏战场的队友复活条在窄屏可能换行。血条与聊天沿用实际下沿。
                        if war_touch && scene.find("revival-countdown").is_err() {
                            room.draw_monster_hp(&mut scene, assets, font)?;
                        }
                    }
                }
                if crate::global::stage::IsInBattle(self.state.page) {
                    self.game_ui.check_shop_owner(&scene)?;
                }
                if self.game_ui.dialog_player != character.name {
                    self.game_ui.dialog_player.clone_from(&character.name);
                }
                if self.game_ui.mentor_open() {
                    self.game_ui.guild_window.update_presence(&character.name, self.party.guild_presence());
                    self.game_ui.community_characters(self.party.characters.values().chain(std::iter::once(character)));
                } else if self.game_ui.guild_window.open || self.game_ui.friends_open() {
                    self.game_ui.guild_window.update_presence(&character.name, self.party.guild_presence());
                    self.game_ui.community_characters(
                        scene.town_bodies.iter().filter_map(|body| self.party.characters.get(&body.actor))
                            .chain(std::iter::once(character)),
                    );
                }
                self.pad.reserve_status_space(&mut scene);
                self.game_ui.build_with_dungeon(
                    &mut scene, assets, font, character, status.as_ref(), crate::global::stage::GetGlobaludpModuleStage(&self.dungeon),
                    |scene, assets, font| {
                        // 比赛时钟、出战提示和房间列表都在常驻层，不能压到物品栏或导航弹窗上。
                        if let Some(session)=&self.practice && let Some(room)=&self.dungeon {
                            session.ui.draw(scene,assets,font)?;
                            session.ui.draw_results(scene,assets,font,room.analysis,session.elapsed)?;
                        }
                        if self.war.joined() && !self.war.blocked() {
                            self.draw_war(scene, assets, font)?;
                        }
                        if (self.pvp.showing_panel() || self.pvp.in_battle()) && !self.pvp.blocked() {
                            self.draw_pvp(scene, assets, font)?;
                        }
                        Ok(())
                    },
                )?;
                if let Some(town) = &self.town {
                    self.game_ui.draw_town_map(&mut scene, assets, font, town)?;
                }
                if crate::global::stage::IsInBattle(self.state.page) && let Some(room) = &self.dungeon {
                    let available = !self.game_ui.options.modal()
                        && !self.game_ui.npc_modal()
                        && !self.game_ui.shop_open()
                        && self.game_ui.npc_dialog.is_none();
                    if fullscreen_result || available {
                        room.draw_reward(&mut scene, assets, font, character, &self.party.characters,
                            self.game_ui.data.inventory.currency(0).unwrap_or_default(), !self.party_follower())?;
                        if !fullscreen_result {
                            self.game_ui.draw_loot_choice(&mut scene, assets, font, room)?;
                        }
                    }
                }
                if let Some(active) = &mut self.active {
                    // 商城只挂载 42 号物品说明窗，不能以技能说明窗缺席判定物品输入被阻断。
                    if fullscreen_result || self.pvp.blocked() || self.war.blocked() || self.worldmap.is_some() || self.party.blocked() || !scene.has_info_window()
                    {
                        self.game_ui.clear_info_input();
                        scene.skill_info = None;
                        scene.disable_item_input();
                    }
                    scene.update_skill_slots(&mut active.player)?;
                }
                if self.worldmap.is_none()
                    && !self.pvp.blocked() && !self.war.blocked()
                    && (!self.game_ui.options.modal() && !self.game_ui.options.hidden
                        && self.game_ui.navigation.map.is_none()
                        || self.party.asking())
                    && (self.state.page == Page::Town || self.party.menu_open())
                    && let Some(active) = &self.active
                {
                    self.party
                        .build(&mut scene, assets, font, active.actor_id, crate::global::stage::IsInBattle(self.state.page),
                               self.town.as_ref().is_some_and(|t| t.entry.town == 7), &self.pvp, &self.game_ui)?;
                }
                if let Some(selection) = &mut self.worldmap {
                    selection.build(&mut scene, assets, font)?;
                    // 选图盖住城镇聊天控件，只在收到了选图消息时将正文画到前方。
                    if !selection.entry_notices.is_empty() && !self.game_ui.options.hidden {
                        self.game_ui.chatting.build_entry_notices(
                            &mut scene, assets, font, &selection.entry_notices,
                        )?;
                    }
                    if let Some(dungeon) = &self.dungeon {
                        dungeon.install_cutscene(&mut scene, assets)?;
                    }
                }
            }
        }
        if matches!(self.state.page, Page::Channel | Page::Select | Page::Create) {
            scene.audio.stage.push("M_CHARACTER_SELECT".into());
        }
        scene.windowed = cfg!(windows) && assets.options.game.0[18] == 0;
        scene.allow_window_drag = !crate::global::stage::IsInBattle(self.state.page);
        // 暂存被结算遮住的提示，翻牌结束再交还焦点。
        if self.pvp.blocked() {
            self.draw_pvp(&mut scene, assets, font)?;
            self.pvp.focus_new_form(&mut scene)?;
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon)
            && !scene.fullscreen_cutscene
            && !GetStateCashShop(&self.game_ui)
            && !self.game_ui.options.hidden
        {
            self.premium_banner.draw(&mut scene, assets)?;
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon)
            && !GetStateCashShop(&self.game_ui) && self.war.blocked() {
            self.draw_war(&mut scene, assets, font)?;
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon) {
            self.draw_revival(&mut scene, assets, font)?;
            self.game_ui.draw_power_result(&mut scene, assets)?;
        }
        if !fullscreen_result && !self.pvp.settling() {
            self.modal(&mut scene, assets, font)?;
        }
        if self.waiting_cursor {
            scene.cursor_action = crate::cursor::CursorAction::Waiting;
        }
        self.lights(&mut scene)?;
        scene.drain_events();
        self.dirty = false;
        Ok(scene)
    }
    /// 按 B11B00 的六秒往返周期同步两条原始光束，不为页面写入新的 ANI。
    fn lights(&mut self, scene: &mut Scene) -> Result<()> {
        if self.state.page == Page::Town {
            let town = self.town.as_ref().context("town scene missing")?;
            if self.worldmap.is_none() {
                town.update_cutscene(scene)?;
            }
            if !scene.fullscreen_cutscene {
                town.update_character(scene)?;
            }
            if let Some(selection) = &mut self.worldmap {
                selection.update(scene)?;
                if let Some(dungeon) = &self.dungeon {
                    dungeon.update_cutscene(scene)?;
                }
            }
        }
        if self.state.page == Page::Select {
            let phase = crate::animation::triangle_phase(scene.elapsed_ms, 3000)? as i32;
            for (name, x, dx, alpha, da) in [
                ("selection-light-1", 270, 13, 128, 54),
                ("selection-light-2", 290, -13, 182, 73),
            ] {
                let id = scene.find(name)?;
                scene.set_position(id, [(x * 3000 + dx * phase) / 3000, 0])?;
                scene.set_alpha(id, (alpha + da * phase / 3000) as u8)?;
            }
        }
        Ok(())
    }
    /// 风振训练和练习决斗共享本地战斗结算，等待室内仍按城镇处理。
    fn local_practice(&self) -> bool {
        self.practice.is_some() || self.pvp.practicing() && self.pvp.in_battle()
    }

    /// 仅由有效按下沿或已命中的复活控件发起。购买确认与使用已有余额不能在同一输入发生。
    fn request_revival(&mut self, seat: u8) {
        if self.state.page != Page::Dungeon || self.state.pending || self.state.modal.is_some()
            || (self.pad.enabled && self.war.joined() && (self.war.blocked() || self.war_covered()))
            || self.local_practice() || self.party.blocked() || self.game_ui.chatting.editing()
            || !self.game_ui.manager.accepts_gameplay_input()
        {
            return;
        }
        if let (Some(room), Some(active)) = (&mut self.dungeon, &self.active)
            && !self.game_ui.dungeon_input_blocked(room.tutorial()) && !room.choosing_loot()
            && room.request_coin(active, seat, self.game_ui.data.inventory.currency(1).unwrap_or_default())
        {
            self.offer_countdown_coin();
        }
    }

    /// 仅对频道已确认死亡且本次挑战仍可复活的本人报价，练习与旁观不动账号点券。
    fn countdown_offer(&self) -> Option<(u32, u32)> {
        if self.state.page != Page::Dungeon || self.local_practice()
            || !self.dungeon.as_ref()?.can_request_self_revival()
        {
            return None;
        }
        self.game_ui.countdown_offer()
    }

    /// 952A10、94E740 的本人复活按键和触屏共用一次确认，问答窗口期间不穿透至场景。
    pub(crate) fn offer_countdown_coin(&mut self) -> bool {
        if self.state.pending || self.state.modal.is_some() {
            return false;
        }
        let Some((goods, price)) = self.countdown_offer() else { return false };
        self.state.modal = Some(Modal::CountdownCoin { goods, price });
        self.dirty = true;
        true
    }

    /// 将确认输入交给同一服务端请求队列，等待期间禁止重复提交。
    fn submit(&mut self, scene: &Scene) -> Result<()> {
        if self.state.pending || scene.is_composing() {
            return Ok(());
        }
        if let Some(Modal::CountdownCoin { goods, price }) = self.state.modal {
            self.acknowledge();
            if self.countdown_offer() == Some((goods, price)) {
                self.send(Request::Cash(dnf_protocol::cash_shop::Purchase::countdown_coin(goods)))?;
            }
            return Ok(());
        }
        if matches!(self.state.modal, Some(Modal::LotteryResult { .. })) {
            self.state.modal = None;
            self.dirty = true;
            return Ok(());
        }
        if matches!(self.state.modal, Some(Modal::Lottery { .. })) {
            return Ok(());
        }
        if let Some(Modal::LetheItem { slot, item }) = self.state.modal {
            self.state.modal = None;
            return self.send(Request::IncreaseStatus(dnf_protocol::avatar::Cell { slot, id: item }, false));
        }
        if matches!(self.state.modal, Some(Modal::Lethe)) {
            self.state.modal = None;
            return self.send(Request::Lethe);
        }
        if let Some(Modal::Delete { index, name, .. }) = &self.state.modal {
            let confirmation = &scene
                .state(scene.find("delete-confirmation")?)?
                .editor
                .as_ref()
                .context("delete editor missing")?
                .text;
            if confirmation != &self.delete_confirmation {
                return Ok(());
            }
            if self
                .state
                .characters
                .get(*index)
                .is_none_or(|character| character.name != *name)
            {
                // 9A3324/9A3470：名册已变化则关闭旧确认，不为另一个角色发出删除。
                self.state.modal = None;
                self.dirty = true;
                return Ok(());
            }
            let request = Request::Delete(u8::try_from(*index)?, name.clone());
            self.send(request)?;
            // 9A3324/9A3470 在发送后关闭确认窗口，名册仍只接受服务端结果。
            self.state.modal = None;
            return Ok(());
        }
        let name = scene
            .state(scene.find("character-name")?)?
            .editor
            .as_ref()
            .context("name editor missing")?
            .text
            .clone();
        if dnf_protocol::name_bytes(&name).is_err() {
            self.error = Some(683);
            return Ok(());
        }
        if self.names.check(&name).is_err() {
            self.error = Some(683);
            return Ok(());
        }
        let request = match self.state.modal {
            Some(Modal::Name) => Request::Create(self.state.creation_job, name),
            _ => return Ok(()),
        };
        self.send(request)
    }
    /// 488080 使用角色释放时的位置，切图、死亡或待回执期间不发送副本落地。
    fn send_discard(&mut self, item: dnf_protocol::inventory::Material, kind: dnf_game::inventory::DiscardKind) -> Result<()> {
        // 练习没有频道房间，拖出背包不能生成地面物品或删除实际库存。
        if self.state.pending || self.local_practice() { return Ok(()) }
        let ground = if kind == dnf_game::inventory::DiscardKind::Drop {
            let Some(active) = &self.active else {return Ok(())};
            if active.player.runtime.hp.dead || !crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(DungeonScene::ready) {
                return Ok(())
            }
            let [x, y, _] = active.player.runtime.position();
            Some([x.try_into()?, y.try_into()?])
        } else { None };
        self.send(Request::Discard(dnf_protocol::inventory::Discard { item, ground }))
    }

    /// 读完或确认跳过后按角色会话顺序投递，无需阻塞下一次窗口输入。
    fn send_tutorial_flag(&mut self, assets: &mut Assets, now: u64) -> Result<()> {
        use dnf_protocol::town::{USE_SKILL_TUTORIAL, OPEN_SKILL_TUTORIAL};
        if let Some(flag) = self.game_ui.tutorial_flag.take() {
            self.network.as_ref().context("missing channel")?.requests
                .send(Request::ChangeTutorialFlag(flag)).context("network worker stopped")?;
            if crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(DungeonScene::tutorial) {
                if flag.module == 11 {
                    return self.send(Request::FinishTutorial);
                }
                if flag.request_reward && let Some(next) = opening::next_dialog(flag.module) {
                    self.dirty |= self.game_ui.open_tutorial(assets, next, now)?;
                }
            }
            // A7A389..A7A39A 清除箭头后尝试下一条教程，也经过已读检查。
            if flag.module == USE_SKILL_TUTORIAL {
                self.dirty |= self.game_ui.open_tutorial(assets, i32::from(OPEN_SKILL_TUTORIAL), now)?;
            }
        }
        Ok(())
    }

    /// 直接领取、装扮选项和数量框确认均只在当前城镇角色空闲时提交一次。
    fn send_claim(&mut self) -> Result<()> {
        if let Some(request) = self.game_ui.take_claim()
            && self.state.page == Page::Town
            && self.active.is_some()
            && !self.state.pending
        {
            self.send(Request::ClaimItem(request))?;
        }
        Ok(())
    }

    /// 535797 → 535250。控制端每隔 FD0504 毫秒查一次，低于或等于阈值才走正常的 47 请求。
    fn check_creature_feed(&mut self, assets: &Assets, now: u64) -> Result<()> {
        let Some(uid) = self.game_ui.data.active_creature_uid() else {
            self.creature_feed_check = None;
            return Ok(());
        };
        if self.creature_feed_check.is_some_and(|(last, next)| last == uid && now < next)
            || self.active.as_ref().is_none_or(|a| a.player.runtime.hp.dead)
        {
            return Ok(());
        }
        self.creature_feed_check = Some((uid, now.saturating_add(10_000)));
        if let Some(slot) = self.game_ui.creature_feed_slot(assets, now as i32)? {
            self.send(Request::Creature(dnf_protocol::creature::Command::UseStackable { slot }))?;
        }
        Ok(())
    }

    /// 请求只发送至认证会话，离线验证不会伪造创建成功。
    fn send(&mut self, request: Request) -> Result<()> {
        if let Some(network) = &self.network {
            // 49E577、49E6BA、9FA3E7、9FA48F、9FF995 与 982332..982438、983D11 进入 94E0E0。
            use dnf_protocol::{disjoint::Command, mail::Request as Mail};
            self.waiting_cursor = matches!(&request,
                Request::Disjoint(Command::Create { .. } | Command::Enter(_))
                | Request::Mail(Mail::Send(_) | Mail::Change(_, 0 | 3))
                | Request::PrivateStore(_)
            );
            network
                .requests
                .send(request)
                .context("network worker stopped")?;
            self.state.pending = true;
        } else {
            self.error = Some(147);
        }
        self.dirty = true;
        Ok(())
    }
    /// 确认仅关闭当前通知，不在按钮动作中发起连接或重新弹回相同错误。
    fn acknowledge(&mut self) {
        self.state.modal = None;
        self.dirty = true;
    }
    /// 首次进入和副本返回共用角色、装备与按键安装，返回时为新街道重建本机外观。
    fn install_town_player(&mut self, assets: &mut Assets, returning: bool) -> Result<()> {
        if !returning {
            self.creature_feed_check = None;
            self.premium_banner.select();
        }
        let character = self
            .state
            .selected
            .and_then(|index| self.state.characters.get_mut(index))
            .context("selected character missing")?;
        let town = self.town.as_mut().context("town scene missing")?;
        let data = &self.game_ui.data;
        let details = data.local_details().context("local details missing")?;
        let previous = character.grow_type();
        let changed = apply_equipment(character, details)?;
        let mut active = crate::active_character::ActiveCharacter::enter_session(
            assets,
            character,
            data,
            self.session_elapsed as i32,
        )?;
        // 选角列表之后收到的 USERINFO0 可能晚于详情，按合并后的成长和穿戴一起建模。
        if changed || returning || previous != character.grow_type() {
            town.prepare_player(assets, character)?;
        }
        let config = CNRDConfigFile::for_character(&assets.root, &self.account, character);
        config.restore(&mut active.player.runtime)?;
        if !returning {
            if self.pad.enabled {
                self.pad.settings = config.load_touch()?;
                self.pad.discard();
            }
            self.game_ui.restore_quest_guide(assets, config.load_quest_guide()?)?;
        }
        active.player.skill_environment.bindings =
            dnf_game::character::input::CharacterInputBindings::configured(
                &self.saved_options.keys,
                self.game_ui.hud.extended_skill_slots,
            );
        town.player.speed_multiplier = active.town_speed();
        town.local_level = character.level;
        town.local_growth = Some(character.growth);
        self.party
            .characters
            .insert(town.entry.actor_id, character.clone());
        self.active = Some(active);
        self.state.page = Page::Town;
        if self.game_ui.data.power_war.joined {
            self.sync_party_power_up(assets)?;
        }
        Ok(())
    }

    /// 45 放弃和 75 通关返回共用通知 24 后的城镇安装逻辑。
    fn restore_town(
        &mut self,
        assets: &mut Assets,
        scene: &Scene,
        entry: dnf_protocol::town::AreaState,
    ) -> Result<()> {
        self.repeat_keys.clear();
        // 444058 切回城镇场景时复位等级按钮，普通区域移动不重置手动切换。
        self.game_ui.hud.duel_level = false;
        // 24 确认区域后释放房间、战斗效果及死亡状态。保留本次选角和角色资料。
        let mut town = crate::town::TownScene::enter(assets, entry)?;
        town.apply_keys(&self.saved_options.keys);
        self.session_elapsed = self.session_elapsed.wrapping_add(scene.elapsed_ms);
        self.game_ui.close_dungeon_map()?;
        self.clear_inspection()?;
        self.game_ui.close_npc()?;
        if crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(DungeonScene::tutorial) {
            self.game_ui.completed_modules.extend([30, 31]);
            self.game_ui.tutorial_flag = None;
        }
        self.comic = None;
        self.dungeon = None;
        self.end_selection();
        self.party.keep = false;
        self.game_ui.disjoint=Default::default();
        self.game_ui.private_store = Default::default();
        self.party.change_title_area(assets, town.entry.actor_id, self.game_ui.personal.profile.clone());
        self.town = Some(town);
        self.game_ui.stackable_cool_times.reset(2);
        self.install_town_player(assets, true)?;
        Ok(())
    }

    /// 取消选图或完成切图时清空本次 28 号通知及队友的装载快照。首房对象持有各自的实时属性。
    fn end_selection(&mut self) {
        self.worldmap = None;
        self.party.info = None;
        let data = &mut self.game_ui.data;
        // 决斗开局仍在同一房间。ResetBattle 只发 44、43、42，回酒馆时要复用在房角色的穿戴详情。
        let room = self.pvp.current();
        data.details.retain(|row| {
            Some(row.actor_id) == data.actor_id
                || self.war.member(row.actor_id)
                || room.is_some_and(|room| room.seat(row.actor_id).is_some())
        });
        self.dirty = true;
    }

    /// B22660 停止选图并恢复当前地图；仍在同一扇门里时不再次发送 START_GAME。
    fn close_worldmap(&mut self) -> Result<()> {
        if let Some(network) = &self.network {
            network
                .requests
                .send(Request::CloseWorldMap)
                .context("town network worker stopped")?;
        }
        self.end_selection();
        Ok(())
    }
    /// 城镇传送门按通知 5 的通关记录检查，未解锁时使用原提示。
    fn use_gate(&mut self, assets: &mut Assets, gate: [i32; 6], now: u64) -> Result<()> {
        use dnf_game::town::{Destination, WorldMapGate, destination, worldmap_gate};
        let current = &self.town.as_ref().context("town scene missing")?.entry;
        let target = destination(&assets.pvf, current, gate, |id| {
            self.game_ui.data.cleared(id)
        })?;
        match target {
            Destination::Area(entry) => {
                // B1EAB0 收到成绩后本地尚无新余额，先让频道按已提交余额检查。
                let rules = assets.power_rules()?;
                let war = &self.game_ui.data.power_war;
                if [entry.town,entry.area] == rules.dungeon_area && war.result.is_none()
                    && let Some(code) = dnf_game::town::power_dungeon_error(
                        war.winner, self.game_ui.data.guild.as_ref().map_or(0,|g|g.power),
                        war.personal_points, rules.dungeon_points)
                {
                    let label = if code == 0xbb {21509} else {21607};
                    self.game_ui.chatting.system_notice(31, assets.strings.getStr(label)?.to_owned());
                    self.dirty = true;
                } else if entry.town == 7 && !dnf_game::town::power_war_gate(&assets.pvf, entry.area,
                        self.game_ui.data.guild.as_ref().map_or(0, |g| g.power))? {
                    self.state.modal = Some(Modal::Notice { message: assets.strings.getStr(19188)?.to_owned() });
                } else {
                    self.send(Request::ChangeArea(entry))?;
                }
            }
            Destination::WorldMap(id) => {
                if !self.party.can_select(current.actor_id) {
                    return Ok(());
                }
                // B20CAF 在尚未确认对等连接时留在城镇。
                if self.party.own.is_some_and(|p| p.actors().count() > 1) && !self.party.connected {
                    self.game_ui
                        .chatting
                        .party_notice(assets.strings.getStr(0x214)?.to_owned());
                    self.dirty = true;
                    return Ok(());
                }
                let level = self.selected_level()?;
                let map = dnf_pvf::town::WorldMap::load(&assets.pvf, id)?;
                let gate = worldmap_gate(&assets.pvf, &map, level, |id| {
                    Ok(self.game_ui.worldmap_quest(id))
                })?;
                match gate {
                    WorldMapGate::Open { .. } => self.send(Request::StartGame)?,
                    WorldMapGate::RequiresLevel(min) => {
                        let name = assets.script_text(&map.name)?;
                        let message = assets
                            .strings
                            .getStr(0x217)?
                            .replace("%s", &name)
                            .replace("%d", &min.to_string());
                        self.state.modal = Some(Modal::Notice { message });
                    }
                    WorldMapGate::RequiresQuest => self.error = Some(0x32e5),
                }
            }
            Destination::RequiresClear { town, .. } => {
                // B20F35 的返回值决定是否还需要通用提示，不能先按目标城镇名格式化。
                if self
                    .game_ui
                    .open_gate_tutorial(assets, town, self.selected_level()?, now)?
                {
                    self.game_ui.navigation.map = None;
                    self.town
                        .as_mut()
                        .context("town scene missing")?
                        .clear_input();
                    self.dirty = true;
                    return Ok(());
                }
                let target = dnf_pvf::town::Town::load(&assets.pvf, town)?;
                let name = target.localized_name()?;
                let message = assets
                    .strings
                    .getStr(0x216)?
                    .replace("%s", &assets.script_text(&name)?);
                self.state.modal = Some(Modal::Notice { message });
            }
            Destination::GuildAgit => {
                let stage = self.game_ui.data.guild_agit_stage
                    .filter(|_| self.game_ui.data.guild_grade.is_some_and(|grade| grade != 0));
                let origin = self.town.as_ref().and_then(|t| t.agit_origin);
                if let Some(entry) = dnf_game::town::agit_destination(&assets.pvf, current, stage, origin)? {
                    self.send(Request::ChangeArea(entry))?;
                }
            }
            Destination::MissingReturnGate => return Ok(()),
        }
        self.dirty = true;
        Ok(())
    }
    /// B26333…B26375 只在成功提交时发出 MAP_SELECT。空格也共用相同的输入门和选择记录。
    fn confirm_selection(&mut self, scene: &mut Scene) -> Result<()> {
        if self.state.pending
            || self.party_follower()
            || self.state.modal.is_some()
            || scene.is_composing()
            || scene.is_editing()
        {
            return Ok(());
        }
        if let Some(selection) = &mut self.worldmap
            && selection.accepts_input(scene)
            && let Some(request) = selection.request()
            && self.network.is_some()
        {
            selection.submitted = true;
            self.send(Request::SelectDungeon(request))?;
            scene.audio.play("MAP_SELECT");
        }
        Ok(())
    }

    /// 在同一个认证会话消费选图应答和首房通知，过渡期间保持输入冻结。
    fn load_room(
        &mut self,
        assets: &mut Assets,
        scene: &mut Scene,
        request: SelectDungeon,
        reply: Option<Frame>,
        frames: Vec<Frame>,
    ) -> Result<()> {
        self.game_ui.close_npc()?;
        self.game_ui.load_cash_rules(assets)?;
        let (notifications, other): (Vec<_>, Vec<_>) = frames
            .into_iter()
            .partition(|f| matches!(f.opcode, dungeon::DUNGEON_INFO | dungeon::START_MAP | dungeon::DEATHTOWER_INFO | dungeon::START_DEATHTOWER_MAP));
        self.channel_frames(assets, scene, other)?;
        // 队友断线可能先送达取消选图通知，随后才读到本次命令的拒绝应答。
        if self.worldmap.is_none()
            && let Some(frame) = reply.as_ref()
            && SelectDungeonReply::parse(&frame.body)?.is_rejected()
        {
            return Ok(());
        }
        let mut entry = if request == dungeon::TUTORIAL {
            DungeonEntry::tutorial(&assets.pvf, self.selected_level()?)?
        } else {
            let selection = self.worldmap.as_ref().context("missing dungeon selection")?;
            ensure!(selection.request().as_ref() == Some(&request), "selection changed");
            DungeonEntry::select(&assets.pvf, &selection.map, self.selected_level()?, request.clone())?
        };
        if let Some(frame) = reply
            && let refusal = entry.reply(&frame)?
            && refusal.is_rejected()
        {
            if let Some(selection) = &mut self.worldmap {
                selection.submitted = false;
            }
            self.dirty = true;
            // 深渊缺票明细由频道在命令应答前发送，41270B 解锁选图，不再重复提示。
            let SelectDungeonReply::Rejected { code, detail } = refusal else {
                return Ok(());
            };
            // 疲劳不足由随后的 START_GAME 携带席位并输出原消息。
            if code == 0x16 {
                return Ok(());
            }
            // 412344、412513、412593 都按原席位查角色。未组队时席位零就是当前选角。
            let member = match (self.party.own, detail) {
                (None, Some(0)) => self.state.selected.and_then(|i| self.state.characters.get(i)),
                (Some(_), Some(seat)) => self.party.actor_at(seat)
                    .and_then(|actor| self.party.characters.get(&actor)),
                _ => None,
            };
            // 412344..41244D 从拒绝席位、当前 DGN 和入场 STK 组成 2100 号系统消息。
            if code == 0x11 {
                let script = entry.script();
                if let (Some(who), Some([item, count, _]), Some(dungeon)) =
                    (member, script.required_item, &script.name)
                {
                    let key = dnf_pvf::town::Dungeon::entry_item_name(&assets.pvf, item)?;
                    let material = assets.script_text(&key)?;
                    let text = assets.strings.getStr(2100)?
                        .replacen("%s", &who.name, 1)
                        .replacen("%s", &material, 1)
                        .replacen("%d", &count.to_string(), 1)
                        .replacen("%s", &assets.script_text(dungeon)?, 1);
                    let mut notices = vec![text];
                    if item == 0x1057 {
                        notices.push(assets.strings.getStr(6663)?.replacen("%s", &material, 1));
                    }
                    for line in &notices {
                        self.game_ui.chatting.system_notice(31, line.clone());
                    }
                    if let Some(selection) = &mut self.worldmap {
                        selection.entry_notices = notices;
                    }
                    return Ok(());
                }
            }
            // 4124A5 只写 31 号系统消息，412513、412593 按失败席位打开提示窗口。
            if code == 0xaa {
                let message = assets.strings.getStr(27005)?.to_owned();
                self.game_ui.chatting.system_notice(31, message.clone());
                if let Some(selection) = &mut self.worldmap {
                    selection.entry_notices = vec![message];
                }
                return Ok(());
            }
            if matches!(code, 0xab | 0xac) {
                let label = if code == 0xab { 27006 } else { 27007 };
                let message = match member {
                    Some(who) => assets.strings.getStr(label)?.replacen("%s", &who.name, 1),
                    None if code == 0xab => assets.strings.getStr(6505)?.to_owned(),
                    None => return Ok(()),
                };
                self.state.modal = Some(Modal::Notice { message });
                return Ok(());
            }
            // 41263F 和 4126C0 只为有对应角色的席位发送系统提示。
            if matches!(code, 0xbb | 0xb2) {
                if let Some(who) = member {
                    let label = if code == 0xbb {21609} else {21608};
                    let message = assets.strings.getStr(label)?.replacen("%s", &who.name, 1);
                    self.game_ui.chatting.system_notice(31, message.clone());
                    if let Some(selection) = &mut self.worldmap {
                        selection.entry_notices = vec![message];
                    }
                }
                return Ok(());
            }
            // 4122D6、4122F3、412310 使用原语言表中的错误消息。
            self.error = Some(match code {
                0x15 => 0x2d6,
                8 => 0x2d8,
                _ => 0x2d7,
            });
            return Ok(());
        }
        if self.maps.is_none() {
            self.maps = Some(MapCatalog::load(&assets.pvf)?);
        }
        let maps = self.maps.as_ref().context("missing dungeon catalog")?;
        for frame in notifications {
            entry.notify(&assets.pvf, maps, &frame)?;
        }
        let mut character = self
            .state
            .selected
            .and_then(|i| self.state.characters.get(i))
            .context("missing dungeon character")?
            .clone();
        let active = self.active.as_mut().context("missing active character")?;
        // 多人房中所有装备、附属特效和被动对象都用 ActorId 区分，选角槽号可能和队友冲突。
        if self.party.own.is_some() {
            character.slot = active.actor_id;
        }
        // 教学从选角直接进入，角色时钟不包含此前的选角停留时间。
        let scene_time = if entry.is_tutorial() { 0 } else { scene.elapsed_ms };
        let elapsed = self.session_elapsed.wrapping_add(scene_time);
        // B22880 接收 START_MAP。加载时选图场景继续拥有绘制和时钟。
        if !entry.is_tutorial() {
            scene.audio.play("CLICK_BUTTON2");
        }
        let mut room = DungeonScene::load(
            assets,
            entry,
            maps,
            active,
            character,
            elapsed as i32,
            scene_time,
        )?;
        room.install_party(
            assets,
            self.party.dungeon_party(),
            active.actor_id,
            &self.party.characters,
            &self.game_ui.data,
            elapsed as i32,
        )?;
        room.set_lord_quest(self.game_ui.quest.active.contains_key(&20));
        room.consume_room_fatigue(&mut self.game_ui.data);
        self.dungeon = Some(room);
        self.sync_winner_buff(assets)?;
        Ok(())
    }

    /// B26068..B260BF 从本人 +20C、战果和活动 44 判断，属性只挂本机战斗角色。
    fn sync_winner_buff(&mut self, assets: &Assets) -> Result<()> {
        let Some(active) = self.active.as_mut() else { return Ok(()) };
        let Some(room) = self.dungeon.as_ref() else { return Ok(()) };
        if !room.allows_power_war_bonus() { return Ok(()) }
        let data = &self.game_ui.data;
        let side = data.guild.as_ref().map_or(0, |guild| guild.power);
        let buff = data.power_war.winner_buff(side);
        let rules = buff.map(|_| assets.power_rules()).transpose()?;
        self.dirty |= active.projection.sync_random_buff(
            &mut active.player, rules.as_deref().zip(buff),
        )?;
        Ok(())
    }

    /// 结束首房插图并交出城镇时钟。队伍已切到下一间时也只执行一次。
    fn enter_dungeon(&mut self, now: u64) -> Result<()> {
        self.game_ui.close_auction()?;
        self.repeat_keys.clear();
        // 首房预载时仍在城镇，直到交出场景时钟才让战斗角色开始累计恢复。
        self.dungeon
            .as_mut()
            .context("missing first room")?
            .start_actor_clocks(self.active.as_mut().context("missing actor")?, now as i32)?;
        // 443F94 分派到 44462B 时，只有场景 4 调用 A42450(1)。
        self.game_ui.hud.duel_level = self.pvp.in_battle();
        self.session_elapsed = now;
        self.state.page = Page::Dungeon;
        if self.game_ui.reopen_dungeon_map && let Some(room) = &self.dungeon {
            self.game_ui.open_dungeon_map(room)?;
        }
        self.town = None;
        self.end_selection();
        Ok(())
    }

    /// 装入首房、服务端确认和插图结束分别推进，不阻塞窗口或网络线程。
    fn advance_entry(&mut self, assets: &mut Assets, scene: &Scene) -> Result<()> {
        let Some(dungeon) = &mut self.dungeon else {
            return Ok(());
        };
        if !matches!(self.state.page, Page::Town | Page::Dungeon) || self.state.pending {
            return Ok(());
        }
        if let Some(frame) = dungeon.take_next_room(scene.elapsed_ms) {
            let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
            dungeon.change_room(
                assets,
                self.maps.as_ref().context("missing maps")?,
                &frame,
                self.active.as_mut().context("missing actor")?,
                &mut self.game_ui.data,
                now as i32,
            )?;
            dungeon.set_lord_quest(self.game_ui.quest.active.contains_key(&20));
            if self.state.page == Page::Town {
                self.enter_dungeon(now)?;
            } else if dungeon.world.map_path != scene.path {
                self.session_elapsed = now;
            }
            self.dirty = true;
        }
        let dungeon = self.dungeon.as_mut().context("missing dungeon")?;
        if dungeon.needs_confirmation(scene.elapsed_ms, crate::global::stage::IsInBattle(self.state.page)) {
            dungeon.await_finish()?;
            self.send(Request::FinishLoading)?;
        } else if self.state.page == Page::Town && dungeon.cutscene_finished(scene.elapsed_ms) {
            if dungeon.tutorial() {
                let job = self.game_ui.data.current.as_ref().context("missing job")?.job;
                self.comic = Some(opening::Comic::load(assets, job)?);
            }
            self.enter_dungeon(self.session_elapsed.wrapping_add(scene.elapsed_ms))?;
            self.dirty = true;
        }
        Ok(())
    }

    /// 取当前已选角色的服务端等级，不使用选角列表首行。
    fn selected_level(&self) -> Result<u8> {
        Ok(self
            .state
            .selected
            .and_then(|i| self.state.characters.get(i))
            .context("selected character missing")?
            .level)
    }
    /// 右键封印直接更新本地技能。左键换位等服务端确认后才改变管理器引用。
    fn skill_slot_events(
        &mut self,
        scene: &mut Scene,
        assets: &Assets,
        events: &[crate::scene::UiEvent],
    ) -> Result<()> {
        for event in events {
            if self.game_ui.hud.pending_skill_change.is_some() {
                break;
            }
            match event.kind {
                EventKind::SkillCommandToggled { slot, skill } => {
                    let Some(active) = &mut self.active else {
                        continue;
                    };
                    if !scene.toggle_skill_command(&mut active.player, slot, skill)? {
                        continue;
                    }
                    let runtime = &active.player.runtime;
                    self.dirty = true;
                    let character = self
                        .state
                        .selected
                        .and_then(|i| self.state.characters.get(i))
                        .context("selected character missing")?;
                    let config =
                        CNRDConfigFile::for_character(&assets.root, &self.account, character);
                    if let Err(error) = config.save(runtime) {
                        eprintln!("DNF.cfg: {error}");
                    }
                }
                EventKind::SkillSlotMoved { from, to } => {
                    let Some(active) = &self.active else { continue };
                    let Some(moves) = self.game_ui.skill_moves(&active.player, from, to) else {
                        continue;
                    };
                    let Some(network) = &self.network else {
                        continue;
                    };
                    network
                        .requests
                        .send(Request::ChangeSkillSlot(moves.clone()))
                        .context("skill slot worker stopped")?;
                    self.game_ui.hud.pending_skill_change = Some(moves);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// 手册、NPC 详情和对白共用任务提示，提示框关闭后回到原选择页。
    fn show_quest_notice(&mut self, assets: &Assets) -> Result<bool> {
        let Some(notice) = self.game_ui.quest.notice.take() else { return Ok(false) };
        let mut message = assets.strings.getStr(notice)?.to_owned();
        if notice == 42137 {
            message = message.replace("%d", &crate::game_ui::quest::TRACK_LIMIT.to_string());
        } else if notice == 40002 {
            message = message.replace("%d", &crate::game_ui::quest::ACTIVE_LIMIT.to_string());
        }
        self.state.modal = Some(Modal::Notice { message });
        self.dirty = true;
        Ok(true)
    }

    /// 投掷物只在出手时结算。练习使用临时角色，普通副本仍等待频道确认。
    fn use_dungeon_item(&mut self, assets: &Assets, cell: dnf_protocol::avatar::Cell, now: i32) -> Result<()> {
        if self.pvp.practicing() { return Ok(()); }
        let Some(active) = &mut self.active else { return Ok(()) };
        let stk = &active.catalog.1.stackables[&cell.id];
        if let Some(item) = stk.projectile.as_deref().filter(|p| CastingStyle::from_native(p.style) != CastingStyle::Normal) {
            if active.player.prepare_throw(&assets.pvf, cell, item)? {
                self.game_ui.stackable_cool_times.start(cell.id, stk.cool_time, now, true, false);
            }
        } else if self.practice.is_some() {
            if dnf_game::global::status::IsItemRecover(stk) || stk.projectile.is_some() || stk.consumable.is_some() {
                self.apply_dungeon_item(assets, cell.id, now)?;
            }
        } else if let Some(costs) = dnf_game::inventory::use_costs(&self.game_ui.data.inventory, cell.slot, stk) {
            self.send(Request::UseStackable(cell, costs, None))?;
        }
        Ok(())
    }

    /// 使用成功后共用同一个药效、冷却和投掷物生成入口。
    fn apply_dungeon_item(&mut self, assets: &Assets, id: u32, now: i32) -> Result<()> {
        if let (Some(room), Some(active)) = (&mut self.dungeon, &mut self.active) {
            room.used_stackable(active, &assets.pvf, id, now, &mut self.game_ui.stackable_cool_times)?;
            if let Some(duration) = active.catalog.1.stackables[&id].consumable.as_ref().and_then(|c| c.persistent_duration()) {
                self.game_ui.item_effects.insert(id, now.wrapping_add(duration));
            }
        }
        Ok(())
    }

    /// 在离屏与窗口模式共用的输入事件处理器中推进页面状态。
    fn events(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        events: Vec<crate::scene::UiEvent>,
    ) -> Result<()> {
        if let Some(comic) = &mut self.comic {
            for event in events {
                if matches!(event.kind, EventKind::Clicked) {
                    comic.action(&event.name, scene)?;
                    self.dirty = true;
                    break;
                }
            }
            return Ok(());
        }
        if self.training_events(assets, scene, &events)? {
            return Ok(());
        }
        if self.state.modal.is_none() && self.practice_options_events(&events, scene, assets)? {
            return Ok(());
        }
        if self.state.modal.is_none() && self.party_prompt_input(scene, None, &events)? {
            return Ok(());
        }
        if self.state.modal.is_none() && self.war_events(assets, &events)? {
            return Ok(());
        }
        if self.state.modal.is_none() && self.pvp_events(&events, scene, assets)? {
            return Ok(());
        }
        if self.state.page == Page::Dungeon && !self.touch_blocked(scene)
            && let Some(seat) = events.iter().find_map(|event| {
                if !matches!(event.kind, EventKind::Clicked) {
                    return None;
                }
                event.name.strip_prefix("revive:").or_else(|| event.name.strip_prefix("revive-face:"))?.parse::<u8>().ok()
            })
        {
            self.request_revival(seat);
            return Ok(());
        }
        // 结算与菜单同时存在时，卡牌事件不能被底层窗口的提前返回吞掉。
        if self.fullscreen_result() && let Some(room) = &mut self.dungeon {
            for event in events {
                if self.state.pending || !matches!(event.kind, EventKind::Clicked) {
                    continue;
                }
                if let Some(card) = event.name.strip_prefix("result-card-") {
                    room.select_card(card.parse()?);
                } else if let Some(card) = event.name.strip_prefix("result-paid-") {
                    room.select_paid_card(card.parse()?);
                }
            }
            return Ok(());
        }
        if let Some(room) = &mut self.dungeon && room.choosing_loot() {
            for event in &events {
                if matches!(event.kind,EventKind::Clicked) && room.loot_click(&event.name) {
                    self.dirty = true;
                    break;
                }
            }
            return Ok(());
        }
        if self.state.modal.is_none() && self.worldmap.is_none() && !self.party.asking()
            && self.game_ui.navigation.map.is_some()
        {
            self.dirty |= self.game_ui.town_map_events(scene, &events)?;
            return Ok(());
        }
        if self.state.modal.is_none() && !self.party.asking() && self.game_ui.mentor.modal() {
            if self.game_ui.mentor.expire(self.session_elapsed.wrapping_add(scene.elapsed_ms)) {
                self.dirty = true;
            } else {
                self.game_ui.mentor.events(&events);
                self.dirty |= !events.is_empty();
            }
            return Ok(());
        }
        if self.state.modal.is_none() && !self.party.asking() && self.game_ui.friends.modal() {
            self.dirty |= self.game_ui.friends_input(scene, &events);
            return Ok(());
        }
        if self.state.modal.is_none() && !self.party.asking() && self.game_ui.blacklist.modal() {
            self.game_ui.blacklist.events(&events);
            self.dirty |= !events.is_empty();
            return Ok(());
        }
        let quick_use = self.game_ui.inventory.quick_use.take().or_else(|| events.iter().find_map(|e| {
            if let EventKind::TouchQuickItem(a) = e.kind
                && self.game_ui.data.inventory.item(0, a.slot).is_some_and(|item| item.id == a.id)
            {
                Some(a.slot)
            } else {
                None
            }
        })).filter(|_| {
            scene.window_focused
                && !scene.is_editing()
                && scene.dragged_item().is_none()
                && !self.game_ui.chatting.editing()
                && !self.game_ui.options.captures_keys()
                && self.game_ui.manager.accepts_gameplay_input()
        });
        if matches!(self.state.page, Page::Town | Page::Dungeon)
            && self.state.modal.is_none()
            && self.worldmap.is_none()
            && !self.party.blocked()
            && !self.state.pending
        {
            self.dirty |= self.game_ui.cancel_cursor(scene)?;
            let before = self.game_ui.manager.visible().count();
            let menu = self.game_ui.options.menu;
            let modal = self.game_ui.options.modal();
            let dialog = self.game_ui.npc_dialog.is_some();
            if self.game_ui.quest.confirm_giveup.is_some() {
                if let Some(req) = self.game_ui.giveup_events(scene, &events) {
                    self.send(Request::Quest(req))?;
                }
                self.dirty |= !events.is_empty();
                return Ok(());
            }
            if self.game_ui.reward_events(&events)? {
                self.dirty |= !events.is_empty();
                return Ok(());
            }
            // 手册详情也能单独打开 105，须在底层任务列表处理事件之前分派。
            if (dialog || self.game_ui.repeating()) && !modal {
                let (handled,command)=self.game_ui.quest_dialog_events(&events)?;
                if handled {
                    self.dirty=true;
                    self.show_quest_notice(assets)?;
                    if let Some(req)=command {self.send(Request::Quest(req))?;}
                    return Ok(());
                }
            }
            let filter = self.game_ui.chatting.filter;
            let choosing = self.game_ui.choosing_avatar();
            if self.game_ui.setting_stack_number() {
                let (updated, command) = self.game_ui.stack_number_events(assets, scene, &events)?;
                self.game_ui.private_store.take_notice(assets, &mut self.state.modal)?;
                self.dirty |= updated;
                if let Some(request) = self.game_ui.take_auction_request() {
                    self.send(Request::Auction(request))?;
                }
                self.send_claim()?;
                match command {
                    Some(crate::game_ui::InventoryCommand::Move(cmd)) => self.send(Request::Avatar(cmd))?,
                    Some(crate::game_ui::InventoryCommand::GuildStorage(action)) =>
                        self.send(Request::Guild(dnf_protocol::guild::Command::Storage(action)))?,
                    Some(crate::game_ui::InventoryCommand::Exchange(cmd)) => self.send(Request::Exchange(cmd))?,
                    Some(crate::game_ui::InventoryCommand::Discard(item, kind)) => self.send_discard(item, kind)?,
                    _ => {}
                }
                return Ok(());
            }
            if self.state.page == Page::Town && !modal && !dialog
                && (self.game_ui.exchange.open() || self.game_ui.exchange.asking())
            {
                let weight = if self.game_ui.exchange.asking() {
                    crate::game_ui::exchange::remaining(self.active.as_ref().context("交易角色缺失")?, &self.game_ui)?
                } else { 0 };
                let (handled, request) = self.game_ui.exchange_events(assets, &events, scene, weight)?;
                if handled {
                    self.dirty |= !events.is_empty();
                    if let Some(request) = request {
                        self.send(Request::Exchange(request))?;
                    }
                    return Ok(());
                }
            }
            if !modal
                && !dialog
                && !choosing
                && !self.game_ui.options.hidden
                && let Some(active) = &self.active
            {
                // 954A74..954AA0 先分派 +68h 的命令菜单，再处理常驻窗。已消费的释放不能交给新窗。
                let (handled, command) = self.game_ui.popup_menu_events(assets, scene, &events, &mut self.state.modal)?;
                if handled {
                    if let Some(command) = command {
                        self.send(Request::Guild(command))?;
                    }
                    if let Some(town) = &mut self.town {
                        town.clear_input();
                    }
                    self.dirty = true;
                    return Ok(());
                }
                if self.state.page == Page::Town {
                    let actor = self.town.as_ref().context("missing town")?.entry.actor_id;
                    // 49E410 复用右键移动的镜头换算和通行修正，失败时继续选择。
                    let position = scene.store_position.take().and_then(|p| {
                        let world = &self.town.as_ref()?.world;
                        world.collision_map.town_movable_position(world.ground_position(p))
                    });
                    let town = self.town.as_ref().context("missing town")?;
                    let (handled, request) = self.game_ui.private_store_events(assets, scene, &events, town, position, active, &mut self.state.modal)?;
                    if handled {
                        if let Some(cmd) = request {
                            self.send(Request::PrivateStore(cmd))?;
                        }
                        self.dirty |= !events.is_empty() || position.is_some();
                        return Ok(());
                    }
                    let (handled,req)=self.game_ui.store_events(assets,&events,position,scene.elapsed_ms,&mut self.state.modal)?;
                    if handled{
                        if events.iter().any(|e|matches!(e.kind,EventKind::ItemPicked(_))){scene.cancel_item_drag();}
                        if let Some(cmd)=req{self.send(Request::Disjoint(cmd))?;}
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if GetStateCashShop(&self.game_ui) {
                        if let Some(req) =
                            self.game_ui
                                .cash_events(assets, &events, scene.elapsed_ms)?
                        {
                            self.send(Request::Cash(req))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.service_open(){
                        if let Some(req)=self.game_ui.service_events(assets,&events,&mut self.state.modal)?{self.send(Request::Guild(req))?;}
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    let (handled, command) = self.game_ui.guild_storage_events(assets, scene, &events, &mut self.state.modal)?;
                    if handled {
                        if let Some(command) = command { self.send(Request::Guild(command))?; }
                        self.dirty = true;
                        return Ok(());
                    }
                    if self.game_ui.event_message_open() {
                        if let Some(req)=self.game_ui.event_message_input(&events,&mut self.state.modal,assets)? {
                            self.send(Request::Guild(req))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.guild_window.open{
                        if let Some(req)=self.game_ui.guild_input(scene,&events,&mut self.state.modal,assets)?{self.send(Request::Guild(req))?;}
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.quest.owner.is_some(){
                        if let Some(req)=self.game_ui.npc_quest_events(&events,scene,assets)?{self.send(Request::Quest(req))?;}
                        self.show_quest_notice(assets)?;
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.drilling() {
                        if let Some(command) = self.game_ui.drill_events(assets, scene, &events, &mut self.state.modal)? {
                            self.send(Request::Avatar(command))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.convert.active {
                        if let Some(cell)=self.game_ui.convert_events(assets,scene,&events,&mut self.state.modal)?{
                            self.send(Request::Convert(cell))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.auction_events(assets, scene, &events, &mut self.state.modal,
                        self.state.selected.and_then(|index| self.state.characters.get(index)).map_or("", |c| &c.name))? {
                        if let Some(request) = self.game_ui.take_auction_request() {
                            self.send(Request::Auction(request))?;
                        }
                        self.dirty = true;
                        return Ok(());
                    }
                    let (handled,mail)=self.game_ui.mail_events(
                        assets,scene,&events,&mut self.state.modal,self.state.channel.as_ref(),
                    )?;
                    if handled {
                        if let Some(request)=mail {self.send(Request::Mail(request))?;}
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.vending_open(){
                        if let Some(request)=self.game_ui.vending_events(assets,scene,&events,&mut self.state.modal)?{
                            self.send(Request::Vending(request))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    let (handled,gift)=self.game_ui.gift_events(assets,scene,&events,&mut self.state.modal)?;
                    if handled {
                        if let Some(gift)=gift {self.send(Request::GiveGift(gift))?;}
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    let (travel, entry) = self.game_ui.travel_events(&events, actor)?;
                    if travel {
                        if let Some(entry) = entry {
                            self.send(Request::ChangeArea(entry))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    if self.game_ui.learning_open() {
                        let confirming = self.game_ui.learning_confirming();
                        let character=self.state.selected.and_then(|id|self.state.characters.get(id)).context("missing character")?;
                        if let Some(skill)=self.game_ui.learning_events(assets,scene,&events,character,&mut self.state.modal)?{
                            self.send(Request::BuySkill(skill))?;
                            self.dirty = true;
                            return Ok(());
                        }
                        self.dirty |= !events.is_empty();
                        // 学习栏与技能栏共用窗口焦点。按下时须让同批的窗口激活事件继续分发，
                        // 否则场景重建会丢失鼠标捕获。只有模态窗口独占输入。
                        if confirming || self.game_ui.learning_confirming() || self.state.modal.is_some() {
                            return Ok(());
                        }
                    }
                    let (handled, order) =
                        self.game_ui.production_events(assets, scene, &events)?;
                    if handled {
                        if let Some(order) = order {
                            self.send(Request::Produce(order))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                }
                if self.state.page == Page::Town && !self.game_ui.shop_open() {
                    let (handled, request) = self.game_ui.upgrade_events(
                        assets,
                        scene,
                        &events,
                        active,
                        &mut self.state.modal,
                    )?;
                    if handled {
                        if let Some(req) = request {
                            self.send(Request::Upgrade(req))?;
                        }
                        self.dirty |= !events.is_empty();
                        if let Some(town) = &mut self.town {
                            town.clear_input();
                        }
                        return Ok(());
                    }
                }
                if self.game_ui.shop_open() {
                    let (handled, order) =
                        self.game_ui
                            .trade_events(assets, scene, &events, &mut self.state.modal)?;
                    if handled {
                        if let Some(order) = order {
                            self.send(Request::Trade(order))?;
                        }
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                }
                let was_modal = self.game_ui.npc_modal();
                if !was_modal && self.state.page==Page::Town
                    && let Some(request)=self.game_ui.statue_click(scene,assets,&events,
                        self.state.selected.and_then(|i|self.state.characters.get(i)).map_or("",|c|&c.name),
                        &mut self.state.modal)? {
                    if let Some(command)=request {self.send(Request::Guild(command))?;}
                    self.dirty=true;
                    if let Some(town)=&mut self.town {town.clear_input();}
                    return Ok(());
                }
                let (handled, request) = self.game_ui.npc_events(
                    assets,
                    scene,
                    &events,
                    active,
                    &mut self.state.modal,
                )?;
                for visit in std::mem::take(&mut self.game_ui.quest.visits) {
                    self.send(Request::Quest(visit))?;
                }
                if let Some(q) = request {
                    self.send(Request::Repair(q))?;
                }
                if handled || was_modal {
                    self.dirty |= !events.is_empty();
                    if let Some(town) = &mut self.town {
                        town.clear_input();
                    }
                    return Ok(());
                }
            }
            if self.state.page == Page::Town
                && self.state.modal.is_none()
                && !self.state.pending
                && self.game_ui.data.premium_seconds(dnf_pvf::equipment::LETHE) > 0
                && events
                    .iter()
                    .any(|e| matches!(e.kind, EventKind::Clicked) && e.name == "skills:reset")
            {
                self.state.modal = Some(Modal::Lethe);
                self.dirty = true;
                return Ok(());
            }
            let storage_before = self.game_ui.storage_open();
            self.dirty |= self.game_ui.events(&events, scene, assets)?;
            self.resolve_friend_menu();
            if self.show_quest_notice(assets)? {
                return Ok(());
            }
            if let Some(request) = self.game_ui.quest.manual_request.take() {
                self.send(Request::Quest(request))?;
                return Ok(());
            }
            if !modal
                && !dialog
                && !choosing
                && self.state.page == Page::Town
                && !self.game_ui.options.hidden
                && events.iter().any(|e| {
                    e.name.starts_with("town:storage:") && matches!(e.kind, EventKind::Clicked)
                })
            {
                self.game_ui.open_storage()?;
                self.dirty = true;
            }
            self.game_ui.storage_sound(scene, storage_before);
            if !choosing && self.game_ui.choosing_avatar()
                && let Some(town) = &mut self.town
            {
                town.clear_input();
            }
            if modal || self.game_ui.options.modal() {
                if let Some(menu) = menu
                    && self.game_ui.options.menu == Some(menu)
                    && let Some(event) = events.iter().find(|e| matches!(e.kind, EventKind::Clicked))
                {
                    self.navigation_click(menu, event, scene, assets)?;
                }
                scene
                    .audio
                    .windows_changed(before, self.game_ui.manager.visible().count());
                return Ok(());
            }
            if filter != self.game_ui.chatting.filter
                && let Err(error) = CNRDConfigFile::for_account(&assets.root, &self.account)
                    .save_filter(&self.game_ui.chatting.filter)
            {
                eprintln!("DNF.cfg: {error}");
            }
            if !dialog {
                let town = self.state.page == Page::Town;
                self.send_claim()?;
                if town && !self.state.pending && self.active.is_some() {
                    if self.game_ui.stamina_events(assets, &events, scene.elapsed_ms, &mut self.state.modal)? {
                        self.dirty |= !events.is_empty();
                        return Ok(());
                    }
                    let (handled, request) = self.game_ui.item_attr_events(assets, scene, &events, &mut self.state.modal)?;
                    if handled {
                        self.dirty |= !events.is_empty();
                        if let Some(request) = request {
                            self.send(Request::ItemAttr(request))?;
                        }
                        return Ok(());
                    }
                }
                let (handled, request) = if !self.state.pending && self.active.is_some() {
                    self.game_ui.enchant_events(assets, &events, town)?
                } else { (false, None) };
                if handled {
                    self.dirty |= !events.is_empty();
                    if let Some(request) = request {
                        self.send(Request::Enchant(request))?;
                    }
                } else if (town || crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(DungeonScene::ready))
                    && !self.state.pending
                    && let Some(active) = &mut self.active
                    && !active.player.throw_pending()
                    && let Some(command) = self.game_ui.inventory_events(
                        assets,
                        &events,
                        scene,
                        &mut active.player,
                        &mut self.state.modal,
                        quick_use,
                        crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).map(|room| &room.equipment_cool_times),
                        self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32,
                    )?
                {
                    use crate::game_ui::InventoryCommand;
                    match command {
                        InventoryCommand::Creature(cmd) => self.send(Request::Creature(cmd))?,
                        InventoryCommand::Exchange(cmd) => self.send(Request::Exchange(cmd))?,
                        InventoryCommand::Move(cmd) if town || cmd.main_inventory() || cmd.creature_inventory() => self.send(Request::Avatar(cmd))?,
                        InventoryCommand::Discard(item, kind) => self.send_discard(item, kind)?,
                        InventoryCommand::IncreaseStatus(cell, town_potion) => self.send(Request::IncreaseStatus(cell, town_potion))?,
                        InventoryCommand::GuildStorage(action) if town =>
                            self.send(Request::Guild(dnf_protocol::guild::Command::Storage(action)))?,
                        InventoryCommand::GuildExperience(cell) => self.send(Request::GuildExperience(cell))?,
                        InventoryCommand::Megaphone(command) => {
                            if let Some(key) = self.channels.megaphone_restriction(self.state.channel.as_ref()) {
                                crate::global::window::AddMessage(&mut self.game_ui, assets, 23, key)?;
                            } else {
                                self.game_ui.chatting.start_megaphone(command);
                            }
                            self.dirty = true;
                        }
                        InventoryCommand::Lottery(cell, window, rule) if town => {
                            // 9F9D4B、A05762 分别设置 4000、5000 毫秒。到期前关闭不发送命令。
                            let delay = crate::game_ui::lottery::duration(window);
                            self.state.modal = Some(Modal::Lottery {
                                window, slot: cell.slot, item: cell.id, sent: false,
                                deadline: self.session_elapsed + scene.elapsed_ms + delay,
                                preview: crate::game_ui::LotteryPreview::new(assets, rule)?,
                            });
                            self.dirty = true;
                        }
                        InventoryCommand::Disguise(cell, item) if town && !self.pvp.waiting()
                            && self.town.as_ref().is_some_and(|scene| !scene.disguised()) => {
                            self.send(Request::Disguise(cell, item))?;
                        }
                        InventoryCommand::Booster(cell) if town => self.send(Request::Booster(cell))?,
                        InventoryCommand::Use(cell) if !town => {
                            self.use_dungeon_item(assets, cell, self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32)?;
                        }
                        _ => {}
                    }
                }
                self.skill_slot_events(scene, assets, &events)?;
                self.dirty |=
                    self.state.modal.is_some()
                        || self.game_ui.setting_stack_number()
                        || (self.game_ui.drilling() && !events.is_empty())
                        || before != self.game_ui.manager.visible().count();
                scene
                    .audio
                    .windows_changed(before, self.game_ui.manager.visible().count());
            }
        }
        for event in events {
            if event.name == "party-title" && self.state.modal.is_none() && !self.state.pending {
                match &event.kind {
                    EventKind::Focus(true) => self.party.focus_name(scene)?,
                    EventKind::TextChanged(text) => self.party.draft = Some(text.clone()),
                    EventKind::Submitted(_) => self.save_party(assets)?,
                    _ => {}
                }
                continue;
            }
            if let EventKind::ValueChanged(value) = event.kind {
                if event.name == "roster-scroll" {
                    self.state.scroll = value.max(0) as usize;
                    self.dirty = true;
                }
                if event.name == "description-scroll" {
                    self.state.description_scroll = value.max(0) as usize;
                    self.dirty = true;
                }
            }
            if matches!(event.kind, EventKind::Submitted(_)) && self.state.modal.is_some() {
                self.submit(scene)?;
            }
            if !matches!(event.kind, EventKind::Clicked) {
                continue;
            }
            if self.state.modal.is_some() {
                match event.name.as_str() {
                    "dialog-cancel" | "dialog-close" if !matches!(self.state.modal, Some(Modal::Lottery { sent: true, .. })) => {
                        self.state.modal = None;
                        self.dirty = true;
                    }
                    "dialog-ok" => {
                        if matches!(self.state.modal, Some(Modal::Notice { .. })) {
                            self.acknowledge();
                        } else {
                            self.submit(scene)?;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if self.state.pending {
                continue;
            }
            if event.name == "dungeon-map-toggle" && crate::global::stage::IsInBattle(self.state.page)
                && !self.game_ui.options.modal() && let Some(room) = &self.dungeon
            {
                self.game_ui.toggle_dungeon_map(room)?;
                self.dirty = true;
                continue;
            }
            if crate::global::stage::IsInBattle(self.state.page)
                && let Some(action) = event.name.strip_prefix("eplp-action-")
                && let Some(room) = &mut self.dungeon
            {
                room.eplp(Some(action.parse()?), true);
                self.dirty = true;
                continue;
            }
            if self.worldmap.is_none()
                && matches!(self.state.page, Page::Town | Page::Dungeon)
                && (event.name.starts_with("party-")
                    || event.name == "dialog-close" && self.party.asking())
            {
                if !self.party.accepts_menu_event(scene, &event) {
                    continue;
                }
                if let Some(seat) = event.name.strip_prefix("party-seat-")
                    && let Some(point) = scene.pointer
                {
                    self.member_menu(scene, seat.parse()?, point);
                } else if let Some((seat, actor)) = event
                    .name
                    .strip_prefix("party-bar-")
                    .and_then(|v| v.split_once("-name-"))
                    && let Some(point) = scene.pointer
                {
                    let seat = seat.parse::<usize>()?;
                    let actor = actor.parse::<u16>()?;
                    if self
                        .party
                        .own
                        .is_some_and(|p| p.members.get(seat) == Some(&Some(actor)))
                    {
                        self.member_menu(scene, seat, point);
                    }
                } else if event.name == "party-save" {
                    self.save_party(assets)?;
                } else if event.name == "party-trade" {
                    self.trade_from_menu(assets)?;
                } else {
                    self.party_click(&event.name)?;
                }
                continue;
            }
            if self.party_follower() && self.worldmap.is_some() {
                continue;
            }
            if let Some(selection) = &mut self.worldmap {
                if !selection.accepts_input(scene) {
                    continue;
                }
                if event.name == "worldmap-start" {
                    self.confirm_selection(scene)?;
                } else if event.name == "worldmap-hell" {
                    self.dirty |= selection.toggle_hell();
                } else if matches!(event.name.as_str(), "worldmap-prev" | "worldmap-next") {
                    self.dirty |= selection.change_difficulty(event.name == "worldmap-next");
                } else if event.name == "worldmap-back" {
                    self.close_worldmap()?;
                    scene.audio.play("MAP_DISAPPEAR");
                } else if let Some(index) = event
                    .name
                    .strip_prefix("worldmap-dungeon-")
                    .map(str::parse::<usize>)
                    .transpose()?
                    && index < selection.dungeons.len()
                {
                    if Some(index) == selection.selected {
                        self.confirm_selection(scene)?;
                    } else {
                        self.dirty |= selection.select(index);
                        scene.audio.play("MAP_MOUSEOVER");
                    }
                }
                continue;
            }
            match event.name.as_str() {
                "choose-channel" | "channel-refresh" => self.send(Request::Directory)?,
                "channel-connect" => self.connect_channel(scene)?,
                name if name.starts_with("channel-slot-") => {
                    self.choose_channel(scene, name["channel-slot-".len()..].parse()?)?;
                }
                "login" | "register" => self.submit_account(scene)?,
                "open-register" => self.switch_form(scene, Page::Register)?,
                "back-login" => self.switch_form(scene, Page::Login)?,
                "create-character" => {
                    self.state.page = Page::Create;
                    self.state.creation_job = job::SWORDMAN as u8;
                    self.state.description_scroll = 0;
                    self.dirty = true;
                }
                name if name.starts_with("job-") && self.state.page == Page::Create => {
                    let job = name[4..].parse::<u8>()?;
                    ensure!(job::playable(job), "invalid job button");
                    self.state.creation_job = job;
                    self.state.description_scroll = 0;
                    self.dirty = true;
                }
                "confirm-job" => {
                    self.state.modal = Some(Modal::Name);
                    self.dirty = true;
                }
                "back" => {
                    self.state.page = Page::Select;
                    self.dirty = true;
                }
                "delete-character" => {
                    if let Some(index) = self.state.selected
                        && let Some(character) = self.state.characters.get(index)
                    {
                        self.state.modal = Some(Modal::Delete {
                            index,
                            name: character.name.clone(),
                            anchor: scene.pointer.unwrap_or([640 / 2, 480 / 2]),
                        });
                        self.dirty = true;
                    }
                }
                "quit" => self.state.close_requested = true,
                "enter-game" => {
                    if let Some(index) = self.state.selected {
                        self.send(Request::Select(index as u8))?;
                    }
                }
                name if name.starts_with("character-") => {
                    let index = name[10..].parse::<usize>()?;
                    if index < self.state.characters.len() && self.state.selected != Some(index) {
                        scene.audio.play("SELECT_CHARACTER");
                        self.state.selected = Some(index);
                        self.dirty = true;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    /// 等待异步响应供 Python 回放使用，不操作任何桌面窗口。
    pub fn wait_pending(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let deadline = Instant::now() + replay_wait();
        while self.state.pending
            || self.training_load.entering
            || self.game_ui.hud.pending_skill_change.is_some()
            || crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(|d| d.materials.pending())
        {
            ensure!(Instant::now() < deadline, "character request timed out");
            self.update(scene, assets, font)?;
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
    /// 将页面状态及公共控件报告导出给独立 Python 验证。
    pub fn inspect(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<serde_json::Value> {
        let mut ui = serde_json::to_value(&self.game_ui)?;
        ui["hud"]["experience"] = serde_json::to_value(
            self.game_ui.hud.experience(assets, &self.game_ui.data),
        )?;
        // 血球可与角色实时数值不同，回放直接读取绘制器使用的裁剪矩形。
        if let Ok(id) = scene.find("hud:hp")
            && let Some(clip) = scene.visual_clips.get(&id.index())
        {
            ui["hud"]["hp_clip"] = serde_json::to_value(clip)?;
        }
        ui["hud"]["skill_slots"] =
            serde_json::to_value(scene.skill_slots.values().filter(|s| dnf_protocol::skill::QUICK_SLOTS.contains(&s.slot)).collect::<Vec<_>>())?;
        ui["skill_inventory"] = serde_json::to_value(scene.skill_slots.values()
            .filter(|s| !dnf_protocol::skill::QUICK_SLOTS.contains(&s.slot)).collect::<Vec<_>>())?;
        ui["status"] = serde_json::to_value(crate::global::stage::getMyCharacter(&self.active).map(|active| active.status()))?;
        let active = crate::global::stage::getMyCharacter(&self.active).map(|active| {
            serde_json::json!({
                "status":active.status(), "network_identity":active.player.runtime.network_identity,
                "movement_speed":active.player.runtime.resources.attributes.movement_speed,
                "attack_speed":active.player.runtime.resources.attributes.attack_speed,
                "cast_speed":active.player.runtime.resources.attributes.cast_speed,
            })
        });
        let dungeon = self
            .dungeon
            .as_ref()
            .zip(crate::global::stage::getMyCharacter(&self.active))
            .map(|(d, a)| d.inspect(a));
        Ok(
            serde_json::json!({"flow":self.state,"touch_pad":self.pad.inspect(),"comic":self.comic,"party":self.party,"invitation":self.party.invitation(),"screen_fade":scene.screen_fade,"dungeon":dungeon,"town":self.town,"town_disguise":self.town.as_ref().map(crate::town::TownScene::disguise),"worldmap":self.worldmap,"active_character":active,"game_ui":ui,"control_names":scene.document().controls.iter().map(|c|c.name.clone()).collect::<Vec<_>>(),"ui":scene.render(assets,font,canvas)?,"audio":scene.audio}),
        )
    }
    /// 自动化只等待真实网络资料达到指定数值，不通过测试事件修改活动角色。
    fn wait_status(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        expected: &serde_json::Value,
    ) -> Result<()> {
        let deadline = Instant::now() + replay_wait();
        loop {
            self.update(scene, assets, font)?;
            if let Some(active) = &self.active {
                let status = active.status();
                // 同一按钮可随网络通知换帧组。回放等到实际界面切换后再做下一次操作。
                let matched = expected["control"].as_str().is_none_or(|name| {
                    scene.find(name).is_ok_and(|id| {
                        expected["control_enabled"].as_bool().is_none_or(|on| on != scene.states[id.0].disabled)
                            && expected["control_text"].as_str().is_none_or(|text| scene.states[id.0].text.as_deref() == Some(text))
                            && expected["button_frame"].as_i64().is_none_or(|frame| {
                            matches!(&scene.specs[id.0], dnf_pvf::ui::Parameters::Button(b)
                                if i64::from(b.frames[0]) == frame)
                        })
                    })
                })
                    && expected["durability"].as_u64().is_none_or(|value| {
                    self.game_ui.data.local_details().is_some_and(|d| {
                        d.equipment
                            .iter()
                            .any(|item| item.slot == 9 && u64::from(item.durability) == value)
                    })
                }) && expected["hp"]
                    .as_i64()
                    .is_none_or(|value| i64::from(status.hp.value) == value)
                    && expected["mp"]
                        .as_i64()
                        .is_none_or(|value| i64::from(status.mp.value) == value)
                    && expected["level"]
                        .as_i64()
                        .is_none_or(|value| i64::from(status.attributes.level) == value)
                    && expected["stamina"]
                        .as_u64()
                        .is_none_or(|v| u64::from(status.attributes.stamina) == v)
                    && expected["used_fatigue"].as_u64().is_none_or(|v| {
                        self.game_ui
                            .data
                            .fatigue
                            .as_ref()
                            .is_some_and(|f| u64::from(f.used) == v)
                    })
                    && expected["grow_type"]
                        .as_u64()
                        .is_none_or(|value| u64::from(getGrowType(status.attributes)) == value)
                    && expected["stats_outdated"]
                        .as_bool()
                        .is_none_or(|value| self.game_ui.data.stats_outdated == value)
                    && expected["inspecting"]
                        .as_str()
                        .is_none_or(|name| self.game_ui.inspected_name() == Some(name))
                    && expected["invitation"]
                        .as_bool()
                        .is_none_or(|v| v == self.party.invitation().is_some())
                    && expected["chat_ready"]
                        .as_bool()
                        .is_none_or(|v| self.game_ui.chatting.input_ready() == v)
                    && expected["chat_last"]
                        .as_str()
                        .is_none_or(|line| self.game_ui.chatting.last_line() == Some(line))
                    && expected["party_count"]
                        .as_u64()
                        .is_none_or(|v| self.party.list.len() as u64 == v)
                    && expected["leader"].as_bool().is_none_or(|v| {
                        self.party
                            .own
                            .is_some_and(|p| (p.host() == active.actor_id) == v)
                    })
                    && expected["party_size"].as_u64().is_none_or(|v| {
                        v == self.party.own.map_or(0, |p| p.actors().count() as u64)
                    })
                    && (expected["town_disguise"].is_null() || self.town.as_ref().is_some_and(|town| {
                        serde_json::to_value(town.disguise()).is_ok_and(|value| value == expected["town_disguise"])
                    }))
                    && expected["worldmap"]
                        .as_bool()
                        .is_none_or(|v| v == self.worldmap.is_some())
                    && expected["connected"]
                        .as_bool()
                        .is_none_or(|v| v == self.party.connected)
                    && (![
                        "apc_status",
                        "member_state",
                        "member_status",
                        "member_durability",
                        "member_damage",
                        "member_status_object",
                        "member_hp",
                        "member_object",
                        "device_rows",
                        "controlled_monster",
                        "member_summon",
                        "member_skill",
                        "member_airborne",
                        "member_moving",
                    ]
                    .iter()
                    .any(|k| !expected[*k].is_null())
                        || self
                            .dungeon
                            .as_ref()
                            .is_some_and(|d| d.matches_members(expected)))
                    && expected["room"]
                        .as_bool()
                        .is_none_or(|v| v == self.dungeon.is_some())
                    && expected["room_ready"].as_bool().is_none_or(|ready| {
                        self.dungeon.as_ref().is_some_and(|d| d.ready() == ready)
                    })
                    && expected["tower_notification"].as_u64().is_none_or(|op| {
                        self.dungeon.as_ref().and_then(DungeonScene::tower_result_notification)
                            .is_some_and(|last| u64::from(last) >= op)
                    })
                    && expected["tower_floor"].as_u64().is_none_or(|floor| {
                        self.dungeon.as_ref().and_then(|d| d.tower_progress()).is_some_and(|(n, stage)| {
                            u64::from(n) == floor
                                && expected["tower_stage"].as_u64().is_none_or(|s| s == u64::from(stage))
                        })
                    })
                    && expected["town_players"].as_u64().is_none_or(|count| {
                        self.town
                            .as_ref()
                            .is_some_and(|town| town.players.len() as u64 == count)
                    })
                    && expected["town_player"].as_str().is_none_or(|name| {
                        self.town.as_ref().is_some_and(|town| {
                            town.players.values().any(|user| {
                                user.character.name == name
                                    && expected["town_level"].as_u64().is_none_or(|level| {
                                        u64::from(user.character.level) == level
                                    })
                                    && (expected["target"].is_null()
                                        || expected["target"]
                                            == serde_json::json!(user.player.target))
                            })
                        })
                    })
                    && match (expected["tag"].as_str(), expected["value"].as_i64()) {
                        (Some(tag), Some(value)) => {
                            i64::from(status.attributes.integer(tag)?) == value
                        }
                        _ => true,
                    };
                if matched {
                    return Ok(());
                }
            }
            ensure!(
                Instant::now() < deadline,
                "network player status timed out: {expected}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// 师徒与公会通知共用城镇的输入判定。等上层窗口释放焦点，避免弹出公会时关掉正在编辑的邮件。
    fn social_dialog_available(&self, scene: &Scene) -> bool {
        let ui = &self.game_ui;
        self.state.page == Page::Town
            && !self.state.pending
            && self.worldmap.is_none()
            && !scene.fullscreen_cutscene
            && !self.pad.editing()
            && !self.touch_blocked(scene)
            && !self.pvp.waiting()
            && !ui.options.hidden
            && !ui.exchange.asking()
            && !ui.exchange.open()
            && !ui.creature_modal()
            && !ui.setting_stack_number()
            && !ui.confirming_discard()
            && !ui.choosing_avatar()
    }

    /// 首次入城、过门、教学和异步轮询同序处理。好友和跨频道悄悄话不依赖当前地图上的角色。
    fn receive_social(&mut self, assets: &mut Assets, scene: &mut Scene, frame: &Frame) -> Result<bool> {
        // 勋章榜按频道发送，公开角色可以晚于榜单出现。换区保留，回选或切换频道清除。
        if frame.kind == 0 && frame.opcode == dnf_protocol::guild::insignia::GUILD_RANKS {
            let ranks = dnf_protocol::guild::insignia::GuildRanks::parse(&frame.body)?;
            self.dirty |= assets.title_overrides.replace_guild_ranks(ranks.0);
            return Ok(true);
        }
        if let Some(notice) = dnf_protocol::friends::parse_notice(frame)? {
            let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
            self.game_ui.friends_notice(assets, notice, now)?;
        } else if let Some(notice) = dnf_protocol::mentor::parse_notice(frame)? {
            let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
            self.game_ui.mentor_notice(assets, notice, now, &mut self.state.modal)?;
        } else if !self.game_ui.chatting.receive_whisper(frame, assets, &mut scene.audio)? {
            return Ok(false);
        }
        self.dirty = true;
        Ok(true)
    }

    /// 4272C9、A62850 在收到通知时查找当前角色。历史按过滤表入队，气泡独立于当前页签。
    fn receive_chat(&mut self, assets: &mut Assets, audio: &mut crate::audio::SceneAudio, frame: &dnf_protocol::Frame, local: u16) -> Result<()> {
        if frame.kind == 0 && matches!(frame.opcode, dnf_protocol::chat::CREATURE_MESSAGE | dnf_protocol::chat::CREATURE_SCRIPT_MESSAGE) {
            return self.receive_creature_message(assets, frame, local);
        }
        // 只接受频道系统通知。本房清理和本局分数都不能由玩家聊天触发或写入聊天历史。
        #[cfg(all(debug_assertions, not(feature = "packaged")))]
        if frame.kind==0 && frame.opcode==dnf_protocol::chat::CHAT
            && let Some(room)=&mut self.dungeon
            && room.pvp_room().is_none()
            && let Ok(chat)=dnf_protocol::chat::Chat::parse(&frame.body)
            && chat.kind==0 && chat.actor_id==0
        {
            if chat.text == dnf_protocol::chat::gm::ROOM_CLEARED {
                room.gm_clear_enemies()?;
                return Ok(());
            }
            if let Some((metric,n))=chat.text.strip_suffix(" (this dungeon)").and_then(|s|s.split_once(": "))
                && matches!(metric,"style"|"tech")
                && let Ok(value @ 0..=70)=n.parse::<u8>()
            {
                room.lock_score(metric=="style",value);
                return Ok(());
            }
        }
        // 入城同步与后续异步通知都要消费 4342E7 的新邮件提示。
        if frame.kind == 0 && frame.opcode == dnf_protocol::mail::MAILBOX_UNLOADED {
            self.game_ui.mail_notification(assets, &frame.body)?;
            self.dirty = true;
            return Ok(());
        }
        if let Some(chat) = self
            .game_ui
            .chatting
            .receive(frame, &self.party.characters, local, audio)
            && matches!(chat.kind, 2 | 3 | 5 | 11)
            && let Some((balloon, character)) = Self::chat_actor(
                &mut self.town, &mut self.dungeon, &self.state, local, chat.actor_id,
            )
        {
            balloon.show_chat(assets, audio, character, &chat.text)?;
        }
        Ok(())
    }

    /// A62850 只查当前场景对象。悄悄话的本机回显与普通聊天共用气泡和表情入口。
    fn chat_actor<'a>(
        town: &'a mut Option<crate::town::TownScene>,
        dungeon: &'a mut Option<DungeonScene>,
        state: &'a Snapshot,
        local: u16,
        id: u16,
    ) -> Option<(&'a mut crate::game_ui::MessageBalloon, &'a Character)> {
        if let Some(room) = dungeon {
            return room.chat_actor(local, id);
        }
        let town = town.as_mut()?;
        if id == local {
            Some((&mut town.balloon, state.characters.get(state.selected?)?))
        } else {
            let user = town.players.get_mut(&id)?;
            Some((&mut user.balloon, &user.character))
        }
    }

    /// 场景先按 ActorId 分派视野通知。本人属性变更仍只由 PlayerData 的本机判断触发。
    fn receive_frame(
        &mut self,
        assets: &mut Assets,
        scene: &mut Scene,
        frame: &dnf_protocol::Frame,
    ) -> Result<()> {
        // 4244F7 的子类型 3 只给 26 号窗口，不能覆盖 USERINFO1 或触发本人技能重装。
        if frame.kind == 0 && frame.opcode == dnf_protocol::USERINFO && frame.body.first() == Some(&3) {
            let info = dnf_protocol::player::CharacterInspection::parse(&frame.body)?;
            let id = info.details.actor_id;
            if let Some((_, name)) = self.party.inspecting.take_if(|(target, _)| *target == id)
                && let Some(character) = self.party.characters.get(&id)
                && character.name == name
                && self.worldmap.is_none()
                && (self.state.page == Page::Town || crate::global::stage::IsInBattle(self.state.page)
                    && self.party.own.is_some_and(|p| p.seat(id).is_some()))
            {
                let profile = self.party.profiles.get(&id).cloned().unwrap_or_default();
                self.game_ui.show_inspection(assets, character, profile, info)?;
                self.dirty = true;
            }
            return Ok(());
        }
        if let Some(active) = &mut self.active {
            let actor_id = active.actor_id;
            let target = if self.state.page == Page::Town {
                self.town.as_mut().map(|town| {
                    let now = if scene.path == town.map_path { scene.elapsed_ms } else { 0 };
                    party::PartyTarget::Town(town, now)
                })
            } else if crate::global::stage::IsInBattle(self.state.page) {
                Some(party::PartyTarget::Battle(&mut active.player))
            } else { None };
            self.dirty |= self.party.receive(
                assets,
                &self.pvp,
                actor_id,
                frame,
                &mut scene.audio,
                &mut self.game_ui,
                &mut self.state.modal,
                target,
            )?;
            self.receive_chat(assets, &mut scene.audio, frame, actor_id)?;
            if frame.kind == 0 && frame.opcode == dnf_protocol::party::PARTY_INFO
                && self.game_ui.data.power_war.joined {
                self.sync_party_power_up(assets)?;
            }
            if frame.kind == 0 && frame.opcode == dnf_protocol::town::CITRIS_NOTIFICATION_6 {
                self.prune_pvp_candidates();
            }
            if frame.kind == 0 && frame.opcode == dnf_protocol::upgrade::ITEM_NOTICE
                && let Some(notice) = dnf_protocol::upgrade::UpgradeNotice::read(&frame.body)?
                && let Some(actor) = self.party.characters.get(&notice.actor)
            {
                self.game_ui.upgrade_notice(assets, &actor.name, notice)?;
                self.dirty = true;
            }
        }
        if let Some(town) = &mut self.town {
            town.party = self.party.own;
            // 换区确认可能与身份更新同批抵达。新图从零计时，不能沿用屏幕上旧图的时钟。
            let now_ms = if scene.path == town.map_path {
                scene.elapsed_ms
            } else {
                0
            };
            self.dirty |= town.receive(assets, frame, now_ms)?;
        }
        if frame.kind == 0 && let Some(notice) =
            dnf_protocol::guild::power::Notice::parse(frame.opcode, &frame.body)?
        {
            let ended = matches!(&notice, dnf_protocol::guild::power::Notice::End { .. });
            let leave_war = ended || matches!(&notice, dnf_protocol::guild::power::Notice::Banned);
            if let dnf_protocol::guild::power::Notice::Ranking(rows) = &notice {
                self.game_ui.clear_event_message();
                if !rows.is_empty() { assets.mount("powerwar-statue-resources.json")?; }
            }
            self.game_ui.power_war_notice(assets, notice)?;
            if matches!(frame.opcode, dnf_protocol::guild::power::EVENT_INFO
                | dnf_protocol::guild::power::POWER_WAR_WINNER_SIDE) || ended {
                self.sync_winner_buff(assets)?;
            }
            if leave_war {
                self.sync_party_power_up(assets)?;
            }
            if frame.opcode == dnf_protocol::guild::power::POWER_WAR_RESULT {
                self.game_ui.open_power_result(assets)?;
                self.game_ui.personal.power_open = false;
            }
            if leave_war && let Some(town) = self.town.as_ref().filter(|t| t.entry.town == 7)
                && let Some(entry) = dnf_game::town::power_war_entry(town.entry.actor_id, 0) {
                self.send(Request::ChangeArea(entry))?;
            }
            self.dirty = true;
            return Ok(());
        }
        let before = if frame.opcode == dnf_protocol::inventory::PROGRESS {
            self.game_ui.data.progress.clone()
        } else {
            None
        };
        if frame.kind == 0 && frame.opcode == dnf_protocol::skill::LETHE_NOTICE {
            let key = match frame.body.as_slice() {
                [1] => 42100,
                [2] => 42130,
                _ => return Ok(()),
            };
            self.state.modal = Some(Modal::Notice {
                message: assets.strings.getStr(key)?.to_owned(),
            });
            self.dirty = true;
            return Ok(());
        }
        let previous_job=self.game_ui.data.current.as_ref().map_or(0,|c|c.expert_job);
        let previous_cargo = self.game_ui.data.inventory.cargo_capacity;
        let previous_guild = self.game_ui.data.guild.is_some();
        let previous_side = self.game_ui.data.guild.as_ref().map(|g| g.power);
        let local = self.game_ui.data.receive(frame.opcode, &frame.body)?;
        if previous_side != self.game_ui.data.guild.as_ref().map(|g| g.power) {
            self.sync_winner_buff(assets)?;
        }
        if local {
            self.dirty |= self.game_ui.refresh_guild_facilities(frame.opcode)?;
        }
        if local && matches!(frame.opcode, dnf_protocol::creature::CREATURE_STATE
            | dnf_protocol::creature::CREATURE_ITEM_LIST | dnf_protocol::creature::CREATURE_EXPERIENCE
            | dnf_protocol::creature::CREATURE_RENAMED | dnf_protocol::creature::CREATURE_DIE
            | dnf_protocol::creature::CREATURE_REVIVAL) {
            self.dirty = true;
        }
        if previous_cargo != self.game_ui.data.inventory.cargo_capacity {
            self.game_ui.refresh_cash_cargo(assets)?;
        }
        if frame.kind == 0 && frame.opcode == dnf_protocol::inventory::PREMIUM
            && let [2, 0, kind, ..] = frame.body[..]
        {
            self.dirty |= self.premium_banner.notify(kind, self.game_ui.data.premium_seconds(kind) > 0);
        }
        if matches!(frame.opcode, dnf_protocol::item_attr::ITEM_LOCK_LIST |
            dnf_protocol::inventory::ITEM_LIST | dnf_protocol::inventory::UPDATE_ITEM_LIST |
            dnf_protocol::USERINFO) {
            self.game_ui.quest.progress_dirty=true;
        }
        if frame.opcode==dnf_protocol::quest::ACCEPTABLE_QUEST_LIST {
            // 通知 21 重新开放的任务不能继续被旧选角完成位挡住。
            for key in &self.game_ui.data.acceptable_quests{
                self.game_ui.completed_quests.remove(key);
            }
            self.game_ui.update_quest_offers();
            self.dirty=true;
        }
        if previous_job!=0 && self.game_ui.data.current.as_ref().is_some_and(|c|c.expert_job==0)
            && let Some(table)=assets.equipped_catalog()?.1.expert_job(previous_job){
            for &id in &table.quests{
                self.game_ui.completed_quests.remove(&u16::try_from(id)?);
            }
        }
        // 437998 转 431A5F 打开提示，4379A3 只写入公会系统消息。
        if frame.opcode == dnf_protocol::guild::GUILD_AGIT_CREATED {
            self.state.modal = Some(Modal::Notice { message: assets.strings.getStr(21484)?.to_owned() });
            self.dirty = true;
        } else if frame.opcode == dnf_protocol::guild::GUILD_AGIT_INFO {
            if self.state.page == Page::Town
                && let Some(town) = &self.town
                && let Some(stage) = self.game_ui.data.guild_agit_stage
                && let Some(entry) = dnf_game::town::upgraded_agit_destination(
                    &assets.pvf, &town.entry, stage,
                )?
            {
                self.send(Request::ChangeArea(entry))?;
            }
            self.dirty = true;
        } else if frame.opcode == dnf_protocol::guild::GUILD_AGIT_DELETED
            || (previous_guild && self.game_ui.data.guild.is_none())
        {
            if frame.opcode == dnf_protocol::guild::GUILD_AGIT_DELETED {
                crate::global::window::AddMessage(&mut self.game_ui, assets, 31, 21488)?;
            }
            if let Some(town) = &self.town
                && let Some(entry) = dnf_game::town::deleted_agit_exit(
                    &assets.pvf, &town.entry, town.agit_origin,
                )?
            {
                self.send(Request::ChangeArea(entry))?;
            }
            self.dirty = true;
        }
        if frame.kind == 0 {
            let name = self.state.selected.and_then(|i| self.state.characters.get(i)).map_or("", |c| &c.name);
            self.dirty |= self.game_ui.guild_notice(assets, frame, name, previous_guild)?;
        }
        if frame.opcode == dnf_protocol::item_attr::ITEM_LOCK_LIST {
            self.dirty = true;
            return Ok(());
        }
        if frame.opcode == dnf_protocol::USERINFO && frame.body.first() == Some(&1) {
            // 酒馆的非外观部位也要触发待机角色重算，不能依赖 USERINFO0 变动。
            self.dirty |= self.pvp.waiting();
            if self.dungeon.is_some() || self.game_ui.inspected_name().is_some() {
                for details in dnf_protocol::player::CharacterDetails::parse(&frame.body)? {
                    self.dirty |= self.game_ui.refresh_inspected_equipment(assets, &details)?;
                    if let Some(room) = &mut self.dungeon {
                        self.dirty |= room.member_equipment_in_scene(assets, details, crate::global::stage::getMyCharacter(&self.active))?;
                    }
                }
            }
            if local {
                self.game_ui.refresh_quest_creature(assets)?;
            }
        }
        if !local {
            return Ok(());
        }
        if matches!(
            frame.opcode,
            dnf_protocol::inventory::ITEM_LIST | dnf_protocol::inventory::UPDATE_ITEM_LIST
        ) {
            self.game_ui.refresh_emblem(assets)?;
            self.dirty |= self.game_ui.refresh_upgrade_target()?;
        }
        if let (Some(old), Some(new)) = (before, &self.game_ui.data.progress) {
            self.game_ui.chatting.progress_notice(assets, &old, new)?;
            if new.skill_points > old.skill_points {
                self.game_ui
                    .hud
                    .gained_sp(self.session_elapsed.wrapping_add(scene.elapsed_ms));
                scene.audio.play("SP_GET");
            }
            // 类型二在 93FE8A 和 93FF00 保留本机接收。PeerNetwork 只发远端，本机在此消费一次。
            if new.level > old.level
                && let Some(character) = self
                    .state
                    .selected
                    .and_then(|i| self.state.characters.get(i))
            {
                self.game_ui
                    .chatting
                    .level_notice(assets, &character.name, new.level)?;
            }
            if old.level != new.level
                && self.party.own.is_some()
                && let Some(network) = &self.network
                && let Some(identity) = self
                    .active
                    .as_ref()
                    .and_then(|a| a.player.runtime.network_identity)
            {
                let packet = dnf_protocol::peer::LevelPacket {
                    identity,
                    previous: old.level,
                    level: new.level,
                };
                network
                    .requests
                    .send(Request::Peer(vec![packet.message()]))
                    .context("peer network worker stopped")?;
            }
        }
        self.dirty = true;
        let character = self
            .state
            .selected
            .and_then(|index| self.state.characters.get_mut(index))
            .context("selected character missing")?;
        let active = self.active.as_mut().context("active character missing")?;
        let data = &self.game_ui.data;
        match (frame.opcode, frame.body.first()) {
            (
                dnf_protocol::inventory::ITEM_LIST | dnf_protocol::inventory::UPDATE_ITEM_LIST,
                Some(0 | 2),
            ) => active.sync_inventory(data)?,
            (
                dnf_protocol::town::CITRIS_NOTIFICATION_33
                | dnf_protocol::town::CITRIS_NOTIFICATION_4,
                _,
            ) if self.state.page == Page::Town => {
                active.install_stamina(&assets.pvf, character, data)?;
            }
            (dnf_protocol::skill::SKILL_INFO | dnf_protocol::guild::GUILD_INFO | dnf_protocol::guild::GUILD_MEMBER_GRADE | dnf_protocol::guild::GUILD_MEMBER_GRADE_CHANGED | dnf_protocol::guild::GUILD_DISMISS, _) if data.skill_info.is_some() => {
                active.install_skill_info(
                    &assets.pvf,
                    data.skill_info.as_ref().context("missing SKILL_INFO")?,
                    character,
                    data,
                    self.dungeon.is_some(),
                )?;
                CNRDConfigFile::for_character(&assets.root, &self.account, character)
                    .restore(&mut active.player.runtime)?;
            }
            (dnf_protocol::USERINFO, Some(1)) => {
                let details = data.local_details().context("local details missing")?;
                if apply_equipment(character, details)? {
                    self.party
                        .characters
                        .insert(active.actor_id, character.clone());
                    if let Some(town) = &mut self.town {
                        town.prepare_player(assets, character)?;
                    }
                }
                active.install_session_details(
                    &assets.pvf,
                    character,
                    data,
                    crate::global::stage::IsInBattle(self.state.page),
                )?;
                active.sync_inventory(data)?;
                if let Some(room) = &mut self.dungeon {
                    room.refresh_appearance(assets, active, character)?;
                }
                if let Some(town) = &mut self.town {
                    town.player.speed_multiplier = active.town_speed();
                }
            }
            (dnf_protocol::USERINFO, Some(0)) | (dnf_protocol::inventory::PROGRESS, _) => {
                let previous = character.grow_type();
                active.sync_growth(&assets.pvf, character, data, frame.opcode)?;
                // 转职不一定改变穿戴，身份到达时就要替换动作。觉醒仍使用同一套转职层。
                if character.grow_type() != previous
                    && let Some(town) = &mut self.town
                {
                    town.prepare_player(assets, character)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Controller for CharacterFlow {
    /// 移动平台与离屏触摸回放使用相同的触点所有权。
    fn game_touch(&mut self, scene: &mut Scene, font: &mut Font, mouse_free: bool,
        id: u64, phase: crate::window::TouchPhase, point: Option<[i32; 2]>) -> Result<bool> {
        if !self.pad.enabled {
            return Ok(false);
        }
        // 一帧内其他触点也可能打开菜单或拖动窗口，必须按事件到达时的遮挡重新检查。
        self.sync_touch_layout(scene);
        let captured = self.pad.dispatch(scene, font, mouse_free, id, phase, point)?;
        if self.pad.take_request_fight() {
            self.request_fight(scene)?;
        }
        self.pad.feedback();
        Ok(captured)
    }
    /// 商城覆盖城镇期间隐藏帧率和网络延迟，退出后沿用之前的采样。
    fn show_metrics(&self) -> bool {
        !GetStateCashShop(&self.game_ui)
    }

    /// 登录页与进入游戏后的窗口共用本机位置。
    fn load_window_position(&self, assets: &Assets) -> Result<Option<[i32; 2]>> {
        CNRDConfigFile::for_window(&assets.root).load_position()
    }

    /// 退出时账号可能已注销，本机配置不依赖会话。
    fn save_window_position(&self, assets: &Assets, position: [i32; 2]) -> Result<()> {
        CNRDConfigFile::for_window(&assets.root).save_position(position)
    }

    /// 频道样本随 Network 一同释放，注销或换号后不复用旧延迟。
    fn ping(&self) -> Option<Duration> {
        if self.pvp.in_battle() && self.pvp.practicing() {
            return Some(Duration::from_millis(self.pvp.practice_options.delay_ms.into()));
        }
        let measured = self.network.as_ref()?.ping;
        // 调试延迟只在决斗中单向排队一次。显示时叠加，不写回频道采样值。
        #[cfg(debug_assertions)]
        if self.pvp.in_battle()
            && !self.pvp.settling()
            && let Some(ms) = pvp_delay::current().filter(|&ms| ms > 0)
        {
            return Some(measured.unwrap_or_default() + Duration::from_millis(ms.into()));
        }
        measured
    }

    /// 城镇和副本使用完整的按下和松开，选角页面继续消费单次命名键。
    fn key_state(&mut self, key: &str, down: bool) -> bool {
        if self.pvp.settling() {
            // 结果层覆盖窗口快捷键，但不吞掉角色绑定键及松键。
            if let (Some(room), Some(active)) = (&mut self.dungeon, &self.active)
                && (!down || self.state.modal.is_none() && !self.game_ui.chatting.editing())
            {
                return room.key_state(&active.player.skill_environment.bindings, key, down);
            }
            return false;
        }
        if down && self.war_key_state(key) { return true; }
        if self.pvp.blocked() && down { return false; }
        if key=="End" && (!down || (self.state.modal.is_none() && self.game_ui.manager.accepts_gameplay_input()))
            && self.dungeon.as_mut().is_some_and(|d|d.survival_key(down)) {
            return true;
        }
        if self.comic.is_some() || self.loading_tutorial() {
            return false;
        }
        if self.fullscreen_result()
            && let (Some(room), Some(active)) = (&mut self.dungeon, &self.active)
        {
            // 保留战斗按键和松键，不把按下沿转交被遮挡的快捷栏、改键框或菜单。
            if !down || (!self.state.pending && self.state.modal.is_none()
                && self.game_ui.manager.accepts_gameplay_input())
            {
                room.key_state(&active.player.skill_environment.bindings, key, down);
            }
            return true;
        }
        if down
            && (self.game_ui.choosing_avatar()
                || self.game_ui.exchange.asking()
                || self.game_ui.exchange.open()
                || self.game_ui.auction_dialog()
                || self.game_ui.setting_stack_number()
                || self.game_ui.confirming_discard())
        {
            return false;
        }
        if !down && self.game_ui.item_key(key, false) {
            return true;
        }
        if let Some(town) = &mut self.town
            && town.showing_cutscene()
        {
            // 全屏插图遮住窗口，仍把方向键的按下和松开交给城镇角色。
            town.key_state(key, down);
            return true;
        }
        if self.worldmap.is_none() && self.game_ui.options.captures_keys() && down {
            if self.game_ui.options.capture.is_some()
                && self.state.modal.is_none()
                && !self.party.asking()
            {
                self.dirty |= self.game_ui.options.capture_key(key);
                return true;
            }
            return false;
        }
        if matches!(key, "AltLeft" | "AltRight" | "Alt") && self.state.page == Page::Town {
            self.game_ui.inventory.alt[usize::from(key == "AltRight")] = down;
            if self.game_ui.inventory_visible() {
                return true;
            }
        }
        if matches!(key, "ShiftLeft" | "ShiftRight" | "Shift") && self.state.page == Page::Town {
            self.game_ui.inventory.shift[usize::from(key == "ShiftRight")] = down;
            return true;
        }
        if self.game_ui.chatting.editing() && down {
            return false;
        }
        if self.game_ui.navigation.map.is_some() {
            // 与普通城镇共用改键以及松键路径，队伍邀请和确认期间只允许松开。
            return (!down || (self.state.modal.is_none() && !self.party.blocked()
                && !self.game_ui.blocks_movement()))
                && self.town.as_mut().is_some_and(|town| town.key_state(key, down));
        }
        // 9DAC30 的说明按键属于当前悬停窗口。先交给说明窗，再拦截 NPC 交互期间的角色操作。
        // 确认框和对话不接收下层按下沿，松开仍需清除原窗口的按住状态。
        if self.game_keyboard()
            && (!down || (self.state.modal.is_none()
                && self.game_ui.npc_dialog.is_none()
                && !self.game_ui.npc_modal()))
            && self.game_ui.info_key(key, down)
        {
            return true;
        }
        if down && self.game_ui.npc_active() {
            // 实操时按下沿只交给角色绑定，不打开物品、地图等窗口。松键仍走下方公共路径。
            return !matches!(key, "Enter" | "Escape" | "Space" | " ")
                && !self.state.pending && self.state.modal.is_none()
                && self.game_ui.manager.accepts_gameplay_input()
                && self.dungeon.as_mut().zip(crate::global::stage::getMyCharacter(&self.active)).is_some_and(|(room, active)| {
                    !self.game_ui.dungeon_input_blocked(room.tutorial())
                        && room.key_state(&active.player.skill_environment.bindings, key, down)
                });
        }
        // 替补空格优先于可改绑的物品、技能键。按下交给页面申请，松开仍清理原按键。
        if down && key == "Space" && crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(DungeonScene::pvp_waiting) {
            return false;
        }
        // 练习只拦截已启用的召唤、清除按键，其余交给副本共用的物品、技能和窗口。
        if (!down || self.item_keyboard() && !self.state.pending)
            && self.practice.as_mut().is_some_and(|s| s.shortcut(key, down))
        {
            return true;
        }
        if down && let Some((room, active)) = self.dungeon.as_ref().zip(self.active.as_ref())
            && let Some(seat) = room.coin_key(active, key)
        {
            self.request_revival(seat);
            return true;
        }
        if down && self.item_keyboard() && self.game_ui.item_key(key, true) {
            return true;
        }
        if let Some(selection) = &mut self.worldmap {
            if key == "Space" && self.state.modal.is_none() {
                selection.space(down);
                return true;
            }
            if selection.submitted {
                return true;
            }
        }
        if let Some(dungeon) = &mut self.dungeon {
            if down
                && (self.state.pending
                    || self.state.modal.is_some()
                    || !self.game_ui.manager.accepts_gameplay_input())
            {
                return false;
            }
            return crate::global::stage::getMyCharacter(&self.active).is_some_and(|active| {
                dungeon.key_state(&active.player.skill_environment.bindings, key, down)
            });
        }
        if self.state.page != Page::Town {
            return false;
        }
        if (self.worldmap.is_some() || self.game_ui.npc_dialog.is_some() || self.party.blocked())
            && down
        {
            return false;
        }
        self.town
            .as_mut()
            .is_some_and(|town| town.key_state(key, down))
    }
    /// 登录与创建角色仍允许连续输入文字。
    fn game_keyboard(&self) -> bool {
        matches!(self.state.page, Page::Town | Page::Dungeon)
    }
    /// 按物理键位分派移动与动作，避免 NumLock 和布局变化改变扫描码。
    fn physical_key_state(&mut self, key: &str, down: bool) -> Option<bool> {
        if self.pad.editing() && down {
            if key == "Escape" { self.pad.back(); }
            return Some(true);
        }
        self.track_repeat_key(key, down);
        matches!(self.state.page, Page::Town | Page::Dungeon).then(|| self.key_state(key, down))
    }
    /// 失焦立即解除当前方向快照，恢复后等待实际键盘按下。
    fn window_focus(&mut self, focused: bool) {
        if !focused && let Some(session)=&mut self.practice {session.reset_keys();}
        if !focused {
            self.pad.layout(None);
            self.pad.discard();
            self.repeat_keys.clear();
            self.game_ui.inventory.shift = [false; 2];
            self.game_ui.clear_item_keys();
            self.dirty |= self.game_ui.options.capture.take().is_some();
            self.game_ui.clear_info_input();
        }
        if let Some(dungeon) = &mut self.dungeon {
            if !focused { dungeon.survival_key(false); }
            dungeon.focus(focused);
        }
        if !focused && let Some(selection) = &mut self.worldmap {
            selection.clear_keys();
        }
        if !focused && let Some(town) = &mut self.town {
            town.clear_input();
        }
    }
    /// 页面方向键、回车和返回键与离屏回放使用同一入口。
    fn key(&mut self, key: &str, scene: &mut Scene, font: &mut Font, assets: &mut Assets) -> Result<bool> {
        if self.pad.editing() {
            if key == "Escape" { self.pad.back(); }
            return Ok(true);
        }
        if let Some(comic) = &mut self.comic {
            comic.action(key, scene)?;
            self.dirty = true;
            return Ok(true);
        }
        // 等待房编辑聊天或命令参数时，空格只交给编辑框。
        if key == "Space" && !scene.is_editing() && self.request_fight(scene)? {
            return Ok(true);
        }
        if self.state.modal.is_none() && self.party_prompt_input(scene, Some(key), &[])? {
            return Ok(true);
        }
        if self.state.modal.is_none() && self.war_key(key)? { return Ok(true); }
        if self.pvp.blocked() && self.state.modal.is_none() {
            if key == "Escape" {
                if self.pvp.practice_expanded() {
                    self.pvp.collapse_practice();
                    self.dirty = true;
                } else {
                    self.pvp_action("close")?;
                }
                return Ok(true);
            }
            if key == "Enter" && self.pvp.confirming() { self.pvp_action("accept")?; return Ok(true); }
            return Ok(!self.pvp.editing());
        }
        if scene.fullscreen_cutscene || self.fullscreen_result() {
            return Ok(true);
        }
        if self.state.pending {
            return Ok(false);
        }
        if let Some(room) = &mut self.dungeon && room.choosing_loot() {
            if key == "Escape" {
                self.dirty |= room.loot_click("loot:cancel");
            }
            return Ok(true);
        }
        if self.game_ui.quest.confirm_giveup.is_some() && self.state.modal.is_none() && !self.party.asking() {
            if matches!(key, "Escape" | "Enter") {
                if let Some(req) = self.game_ui.answer_giveup(scene, key == "Enter") {
                    self.send(Request::Quest(req))?;
                }
                self.dirty = true;
            }
            return Ok(true);
        }
        if self.game_ui.navigation.map.is_some() && self.state.modal.is_none() && !self.party.asking() {
            if scene.is_composing() { return Ok(false); }
            if key=="Escape" || (!scene.is_editing() && crate::game_ui::options::index(key)
                .and_then(|k|self.game_ui.options.current.keys.action(k))==Some(16)) {
                self.game_ui.navigation.map=None;
                self.dirty=true;
                return Ok(true);
            }
            return Ok(!scene.is_editing());
        }
        if self.game_ui.creature_modal() && self.state.modal.is_none() && !self.party.asking() {
            if scene.is_composing() {
                return Ok(false);
            }
            if key == "Escape" {
                self.dirty |= self.game_ui.key(key)?;
                return Ok(true);
            }
            return Ok(!scene.is_editing());
        }
        if self.state.page == Page::Town && self.state.modal.is_none()
            && !self.party.asking() && !self.game_ui.setting_stack_number()
            && (self.game_ui.exchange_prompt_shown(scene)
                || self.game_ui.exchange.open() && !self.game_ui.exchange.asking()
                    && scene.modal_start == 0 && key == "Escape" && !scene.is_editing())
        {
            if !self.state.pending && matches!(key, "Enter" | "Escape") {
                let weight = crate::game_ui::exchange::remaining(self.active.as_ref().context("交易角色缺失")?, &self.game_ui)?;
                if let Some(cmd) = self.game_ui.exchange_answer(key == "Enter", weight)? {
                    self.send(Request::Exchange(cmd))?;
                }
                self.dirty = true;
            }
            return Ok(true);
        }
        if self.state.modal.is_none() && !self.party.asking() && !self.game_ui.setting_stack_number()
            && !scene.is_composing() && scene.open_combo.is_none()
            && self.game_ui.auction_key(key, scene)? {
            self.dirty = true;
            return Ok(true);
        }
        if self.game_ui.private_store.active() && self.state.modal.is_none()
            && !self.party.asking() && !self.game_ui.setting_stack_number() {
            if scene.is_composing() { return Ok(false); }
            // A6B502 在店主按下动作 57 时走公共窗口提示，输入店名或价格时仍由编辑框接收。
            if !scene.is_editing() && self.war_shortcut(key) && self.war_store_open() {
                self.game_ui.navigation.shortcut = crate::game_ui::navigation::Menu::shortcut(57);
                return Ok(true);
            }
            if key == "Escape" {
                if let Some(cmd) = self.game_ui.private_store.escape() {
                    self.send(Request::PrivateStore(cmd))?;
                }
                self.dirty = true;
                return Ok(true);
            }
            return Ok(!scene.is_editing());
        }
        if self.game_ui.mail_open() && self.state.modal.is_none() && !self.game_ui.setting_stack_number() {
            if scene.is_composing(){return Ok(false)}
            if key=="Escape"{
                if scene.open_combo.take().is_some() {
                    return Ok(true);
                }
                self.game_ui.mail_escape()?;
                self.dirty=true;
                return Ok(true)
            }
            return Ok(!scene.is_editing())
        }
        if (self.game_ui.friends.modal() || self.game_ui.blacklist.modal() || self.game_ui.mentor.modal())
            && self.state.modal.is_none() && !self.party.asking()
        {
            if scene.is_composing() {return Ok(false);}
            if matches!(key,"Escape"|"Enter") {
                if self.game_ui.mentor.modal() {
                    if !self.game_ui.mentor.expire(self.session_elapsed.wrapping_add(scene.elapsed_ms)) {
                        self.game_ui.mentor.key(key);
                    }
                } else if self.game_ui.friends.modal() {
                    self.game_ui.friends.key(key);
                } else {
                    self.game_ui.blacklist.key(key);
                }
                self.dirty=true;
                return Ok(true);
            }
            return Ok(!scene.is_editing());
        }
        if self.game_ui.npc_modal() && self.state.modal.is_none() && !self.party.asking() {
            if key=="Tab" && !scene.is_composing() && self.game_ui.cycle_store(scene)? {return Ok(true)}
            if self.game_ui.editing_npc() && (scene.is_composing() || (scene.is_editing() && key!="Escape")) {return Ok(false)}
            self.dirty |= self.game_ui.key(key)?;
            return Ok(true);
        }
        if self.game_ui.confirming_discard() && self.state.modal.is_none() {
            if key == "Escape" {
                self.game_ui.cancel_discard()?;
                self.dirty = true;
            }
            return Ok(true);
        }
        if self.game_ui.setting_stack_number() && self.state.modal.is_none() {
            if key == "Escape" {
                self.game_ui.cancel_stack_number();
                self.dirty = true;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.game_ui.choosing_avatar() && self.state.modal.is_none() {
            // 下拉框先处理方向键和收起操作，模态窗口拦截聊天及游戏热键。
            if key == "Escape" && scene.open_combo.is_none() {
                self.game_ui.cancel_avatar_ability()?;
                self.dirty = true;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.state.page == Page::Channel && self.state.modal.is_none() {
            return self.channel_key(key, scene);
        }
        if self.worldmap.is_none()
            && self.game_ui.options.captures_keys()
            && self.state.modal.is_none()
            && !self.party.asking()
        {
            self.dirty |= self.game_ui.option_key(key)?;
            return Ok(true);
        }
        if matches!(key, "Enter" | "Escape") && scene.is_composing() {
            return Ok(false);
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon)
            && !self.game_ui.options.hidden
            && self.state.modal.is_none()
            && self.worldmap.is_none()
            && self.game_ui.npc_dialog.is_none()
            && self
                .game_ui
                .manager
                .find(crate::game_ui::WindowKind::Popup(158))
                .is_none()
            && !self.party.blocked()
            && let Some(active) = &self.active
        {
            // 搜索框用回车结束编辑，Esc 关闭领取窗。预编辑期间由输入法先处理。
            if scene.focus.is_some_and(|id| {
                scene.document().controls[id.index()].name == "claim:search"
            })
                && matches!(key, "Enter" | "Escape")
            {
                scene.focus(None)?;
                if key == "Escape" {
                    self.game_ui.close_claim()?;
                    self.dirty = true;
                }
                return Ok(true);
            }
            let editing = self.game_ui.chatting.editing();
            // 输入法选词时 Tab 不切换发送范围，也不能让通用焦点导航移出聊天框。
            if editing && key == "Tab" && scene.is_composing() {
                return Ok(true);
            }
            if (editing && (matches!(key, "Enter" | "Escape" | "Tab")
                || key == "Backspace" && self.game_ui.chatting.clear_whisper_on_backspace(scene)))
                || (!editing && !scene.is_editing() && key == "Enter")
            {
                if !editing {
                    self.game_ui.clear_info_input();
                    if let Some(town) = &mut self.town {
                        town.clear_input();
                    }
                    if let Some(dungeon) = &mut self.dungeon {
                        dungeon.focus(false);
                dungeon.focus(true);
                        dungeon.focus(scene.window_focused);
                    }
                }
                let pet = self.game_ui.data.active_creature().filter(|p| p.alive())
                    .and_then(|p| creature_chat::pet(&mut self.town, &mut self.dungeon, active.actor_id)
                        .filter(|pet| pet.owns_shout(p.uid))
                        .map(|pet| (pet, p.level)));
                if let Some(body) =
                    self.game_ui
                        .chatting
                        .input_key(key, scene, font, active.actor_id, self.pvp.current().is_some(),
                            pet, &assets.strings, &self.party.characters)?
                    && let Some(network) = &self.network
                {
                    // A63713 的回显以发送者本人为气泡对象。通知 65 只有名字，接收端不生成同屏气泡。
                    let whisper = (body.first() == Some(&1))
                        .then(|| dnf_protocol::chat::Whisper::parse(&body).map(|m| m.text.into_owned()))
                        .transpose()?;
                    // 命令 17 没有应答包，不能把选择角色等同步请求的 pending 置位。
                    network
                        .requests
                        .send(Request::Chat(dnf_protocol::chat::CHAT_COMMAND, body))
                        .context("network worker stopped")?;
                    if let Some(text) = whisper
                        && let Some((balloon, character)) = Self::chat_actor(
                            &mut self.town, &mut self.dungeon, &self.state, active.actor_id, active.actor_id,
                        )
                    {
                        balloon.show_chat(assets, &mut scene.audio, character, &text)?;
                    }
                }
                #[cfg(all(debug_assertions, not(feature = "packaged")))]
                if let Some(items) = self.game_ui.chatting.take_rescue()
                    && let (Some(room), Some(actor)) = (&mut self.dungeon, &mut self.active)
                {
                    room.rescue(actor, items);
                }
                self.dirty = true;
                return Ok(true);
            }
            if editing {
                return Ok(false);
            }
        }
        if (self.state.page == Page::Town || crate::global::stage::IsInBattle(self.state.page) && self.party.menu_open())
            && self.state.modal.is_none()
            && self.worldmap.is_none()
            && ((self.game_ui.npc_dialog.is_none() && self.game_ui.navigation.map.is_none()) || self.party.asking())
            && self.party_key(key, scene.is_editing())?
        {
            return Ok(true);
        }
        if self.party.blocked() && self.state.modal.is_none() && scene.is_editing() {
            // 编辑框自己处理回车、选择、删改和输入法候选。
            return Ok(false);
        }
        if self.party_follower() && self.worldmap.is_some() && self.state.modal.is_none() {
            return Ok(true);
        }
        if let Some(selection) = &self.worldmap
            && self.state.modal.is_none()
        {
            if key == "Space" {
                self.confirm_selection(scene)?;
            } else if key == "Escape" && selection.accepts_input(scene) {
                self.close_worldmap()?;
                scene.audio.play("MAP_DISAPPEAR");
            }
            return Ok(true);
        }
        let storage_before = self.game_ui.storage_open();
        let before = self.game_ui.manager.visible().count();
        let dialog = self.game_ui.npc_dialog.is_some();
        // A49E1E 通过 CNKeyMapper 读取动作 16，按下沿和右上角按钮走同一个入口。
        if crate::global::stage::IsInBattle(self.state.page) && self.state.modal.is_none()
            && !scene.is_editing() && !dialog && !self.game_ui.options.modal()
            && !self.game_ui.options.hidden
            && crate::game_ui::options::index(key)
                .and_then(|k| self.game_ui.options.current.keys.action(k)) == Some(16)
            && let Some(room) = &self.dungeon
        {
            self.game_ui.toggle_dungeon_map(room)?;
            scene.audio.play("CLICK_BUTTON1");
            self.dirty = true;
            return Ok(true);
        }
        // 窗口构造需要 PVF，交给同帧 update 在场景重建前消费。
        if matches!(self.state.page, Page::Town | Page::Dungeon)
            && self.state.modal.is_none() && !scene.is_editing() && !self.party.blocked()
            && !self.game_ui.options.hidden && !self.game_ui.options.modal() && !self.game_ui.npc_active()
            && let Some((group, name)) = crate::game_ui::options::index(key)
                .and_then(|k| self.game_ui.options.current.keys.action(k))
                .and_then(crate::game_ui::navigation::Menu::shortcut)
            && group.enabled(name, &self.game_ui, crate::global::stage::IsInBattle(self.state.page))
        {
            self.game_ui.navigation.shortcut = Some((group, name));
            return Ok(true);
        }
        // 54F02C..54F063：动作 61 切换 DUNGEON PROCESS INFO，复用账号设置的保存流程。
        if crate::global::stage::IsInBattle(self.state.page) && self.state.modal.is_none()
            && !scene.is_editing() && !dialog && !self.game_ui.options.modal()
            && crate::game_ui::options::index(key)
                .and_then(|k| self.game_ui.options.current.keys.action(k)) == Some(61)
        {
            self.game_ui.options.current.game.0[12] ^= 1;
            self.dirty = true;
            return Ok(true);
        }
        // 组合框和叠在练习面板上的普通窗口优先处理 Esc，收起后仍可打开系统菜单。
        if self.item_keyboard() && !scene.is_editing() && !self.game_ui.options.hidden
            && let Some(session) = &mut self.practice
        {
            if key == "Escape" && scene.open_combo.take().is_some() {
                return Ok(true);
            }
            if key == "Escape" && !self.game_ui.manager.visible().any(|w|
                    w.kind != crate::game_ui::WindowKind::Popup(0))
                && session.escape()
            {
                self.dirty = true;
                return Ok(true);
            }
            if session.shortcut(key, true) {
                session.shortcut(key, false);
                return Ok(true);
            }
        }
        // 离屏单次命名键与平台按下、松开走同一设置与使用入口。
        if self.item_keyboard() && !scene.is_editing() && self.game_ui.item_key(key, true) {
            self.game_ui.item_key(key, false);
            return Ok(true);
        }
        if self.state.page==Page::Town && self.state.modal.is_none() && !scene.is_editing()
            && self.game_ui.expert_key(key)? {
            self.dirty=true;
            return Ok(true);
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon)
            && self.state.modal.is_none()
            && !scene.is_editing()
            && self.game_ui.key(key)?
        {
            self.game_ui.storage_sound(scene, storage_before);
            if !dialog {
                scene
                    .audio
                    .windows_changed(before, self.game_ui.manager.visible().count());
            }
            self.dirty = true;
            return Ok(true);
        }
        if key == "Escape" {
            if self.state.modal.is_some() {
                scene.audio.play("CLICK_BUTTON2");
                self.state.modal = None;
            } else if self.state.page == Page::Register {
                scene.audio.play("CLICK_BUTTON3");
                self.switch_form(scene, Page::Login)?;
            } else if self.state.page == Page::Select && self.state.connected {
                self.logout();
                self.account.clear();
            } else if self.state.page == Page::Create {
                scene.audio.play("CLICK_BUTTON3");
                self.state.page = Page::Select;
            } else {
                return Ok(false);
            }
            self.dirty = true;
            return Ok(true);
        }
        if key == "Enter" {
            if self.state.modal.is_some() {
                scene.audio.play("CLICK_BUTTON2");
                if matches!(self.state.modal, Some(Modal::Notice { .. })) {
                    self.acknowledge();
                } else {
                    self.submit(scene)?;
                }
            } else if matches!(self.state.page, Page::Login | Page::Register) {
                if !scene.is_editing() && scene.focus.is_some() {
                    return Ok(false);
                }
                // 原 AC33BE 的账号回车切到密码框，注册再经过确认密码框。
                if scene.focus == Some(scene.find("account")?)
                    || (self.state.page == Page::Register
                        && scene.focus == Some(scene.find("password")?))
                {
                    scene.tab(false);
                } else {
                    scene.audio.play("CLICK_BUTTON2");
                    self.submit_account(scene)?;
                }
            } else if self.state.page == Page::Select && self.state.character_session.is_none() {
                if let Some(index) = self.state.selected {
                    scene.audio.play("CLICK_BUTTON4");
                    self.send(Request::Select(index as u8))?;
                }
            } else if self.state.page == Page::Create {
                scene.audio.play("CLICK_BUTTON2");
                self.state.modal = Some(Modal::Name);
                self.dirty = true;
            }
            return Ok(true);
        }
        if self.state.page == Page::Select
            && self.state.modal.is_none()
            && !self.state.characters.is_empty()
        {
            let step = match key {
                "ArrowLeft" => -1,
                "ArrowRight" => 1,
                "ArrowUp" => -4,
                "ArrowDown" => 4,
                _ => return Ok(false),
            };
            let selected = (self.state.selected.unwrap_or(0) as i32 + step)
                .clamp(0, self.state.characters.len() as i32 - 1)
                as usize;
            if self.state.selected != Some(selected) {
                scene.audio.play("SELECT_CHARACTER");
            }
            self.state.selected = Some(selected);
            let row = selected / 4;
            if row < self.state.scroll {
                self.state.scroll = row;
            } else if row > self.state.scroll + 1 {
                self.state.scroll = row - 1;
            }
            self.dirty = true;
            return Ok(true);
        }
        Ok(false)
    }
    /// 页面重建不会丢掉仍在按住的触点，场景或模态切换则立即撤销。
    fn update(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<bool> {
        let close = self.update_page(scene, assets, font)?;
        if self.pad.enabled {
            self.sync_touch_layout(scene);
            scene.touch_pad = self.pad.overlay()?;
        }
        Ok(close)
    }
}

impl CharacterFlow {
    /// 合并服务端响应与当前帧输入，然后重建发生变化的页面。
    fn update_page(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<bool> {
        if let Some(room) = &mut self.dungeon {
            room.revival_time(self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32);
        }
        scene.tick_gesture(font)?;
        self.advance_repeat_keys(scene, font, assets)?;
        if let Some((group, name)) = self.game_ui.navigation.shortcut.take()
            && matches!(self.state.page, Page::Town | Page::Dungeon)
            && group.enabled(name, &self.game_ui, crate::global::stage::IsInBattle(self.state.page))
        {
            self.navigation_command(name, scene, assets)?;
        }
        if self.fullscreen_result() {
            self.game_ui.clear_item_keys();
        } else {
            self.dirty |= self.game_ui.auction_pointer(scene);
            self.dirty |= self.game_ui.npc_pointer(scene);
        }
        if self.game_ui.npc_active() {
            scene.town_destination = None;
            scene.town_click = None;
        }
        if let Some(selection) = &mut self.worldmap
            && self.state.modal.is_none()
        {
            selection.update_hover(scene);
        }
        if (self.state.page == Page::Town || crate::global::stage::IsInBattle(self.state.page) && self.party.menu_open())
            && !scene.fullscreen_cutscene
            && !self.game_ui.options.modal()
            && !self.game_ui.options.hidden
            && self.state.modal.is_none()
            && self.worldmap.is_none()
            && ((self.game_ui.npc_dialog.is_none() && self.game_ui.navigation.map.is_none()) || self.party.asking())
            && let Some(active) = &self.active
        {
            self.dirty |= self.pvp.dismiss_team_menu(scene);
            if !self.game_ui.exchange.asking() && !self.game_ui.exchange.open()
                && !self.game_ui.friends.modal() && !self.game_ui.blacklist.modal() && !self.game_ui.mentor.modal()
            {
                self.dirty |= self.party.pointer(scene, active.actor_id);
            }
            if self.party.blocked()
                && let Some(town) = &mut self.town
            {
                town.clear_input();
            }
        }
        let mut events = scene.drain_events();
        if self.pad.enabled {
            if self.pad.take_save()
                && let Some(character) = self.state.selected.and_then(|i| self.state.characters.get(i))
                && let Err(error) = CNRDConfigFile::for_character(&assets.root, &self.account, character)
                    .save_touch(&self.pad.settings)
            {
                eprintln!("DNF.cfg: {error:#}");
            }
            if events.iter().any(|e| e.name == "hud:touch-settings" && matches!(e.kind,EventKind::Clicked))
                && self.state.modal.is_none() && !self.game_ui.options.captures_keys()
            {
                self.pad.open_editor();
                self.game_ui.clear_item_keys();
                self.game_ui.clear_info_input();
                scene.pointer_move(None,font)?;
                scene.town_click = None;
                scene.town_destination = None;
                events.clear();
            }
        }
        if !scene.fullscreen_cutscene {
            self.dirty |= self.game_ui.follow_skill_drag(scene);
            self.events(scene, assets, events)?;
            self.dirty |= self.game_ui.process_quest_reward_close(assets, scene.elapsed_ms)?;
            if self.comic.as_ref().is_some_and(|c| c.finished) {
                self.comic = None;
                self.dirty = true;
                self.game_ui.open_tutorial(assets, 0, 0)?;
            }
            self.send_tutorial_flag(assets, scene.elapsed_ms)?;
            if matches!(self.state.page, Page::Town | Page::Dungeon) {
                self.sync_options(assets, scene)?;
            }
        } else {
            self.game_ui.clear_item_keys();
        }
        self.dirty |= self.party.expire();
        if !self.state.pending && self.state.modal.is_none() && !self.party.blocked()
            && let Some(command) = self.game_ui.chatting.take_player_command()
        {
            self.player_command(scene, assets, command)?;
            self.dirty = true;
        }
        self.dirty |= self.game_ui.exchange_tick(scene)?;
        if !self.state.pending && self.state.page == Page::Town && self.game_ui.exchange_detached() {
            self.send(Request::Exchange(dnf_protocol::exchange::Command::State(2)))?;
        }
        // 982E1B..982E2E 卖光后由店主发送 89。等待在途回执时保留收摊请求。
        if !self.state.pending && self.state.page == Page::Town && self.game_ui.private_store.take_sold_out() {
            self.send(Request::PrivateStore(dnf_protocol::private_store::Command::Close))?;
        }
        if self
            .worldmap
            .as_mut()
            .is_some_and(crate::worldmap::Selection::take_space)
        {
            self.confirm_selection(scene)?;
        }
        if !self.state.pending
            && self.state.modal.is_none()
            && !self.party_follower()
            && self.worldmap.as_ref().is_some_and(|s| s.expired(scene))
        {
            self.close_worldmap()?;
            scene.audio.play("MAP_DISAPPEAR");
        }
        // BDF010 只在网络收件前打开一次本机链。收包回调新投递的节点留到下一轮。
        if !self.pvp.practice_expanded()
            && let (Some(room), Some(active)) = (&mut self.dungeon, &mut self.active) {
            room.dispatch_local(active, &assets.pvf)?;
        }
        let responses: Vec<_> = self
            .network
            .as_ref()
            .map(|n| n.responses.try_iter().collect())
            .unwrap_or_default();
        let mut responses = responses.into_iter().peekable();
        while let Some(response) = responses.next() {
            if let Response::Connected(_, options, info) = &response {
                if self.state.page == Page::Channel {
                    self.save_channel(assets, info.number);
                }
                self.state.channel = Some(info.clone());
                assets.apply_channel_age(&self.account, info.group);
                self.saved_options = *options;
                assets.options = *options;
                scene.audio.set_volume(crate::audio::Volume {
                    effects: options.game.0[4] as u8,
                    music: options.game.0[5] as u8,
                });
            }
            let deleted = matches!(&response, Response::Roster(_, Some("CHARACTER_DELETED")));
            if let Response::Roster(_, Some(tag)) = &response {
                scene.audio.play(tag);
            }
            if !matches!(
                response,
                Response::Notified(..)
                    | Response::TutorialReward(..)
                    | Response::Peer(..)
                    | Response::PeerReady(..)
                    | Response::Ping(_)
                    | Response::UsedStackable(_, _, _, Some(_))
                    | Response::SkillSlotChanged(..)
            ) {
                self.state.pending = false;
                self.waiting_cursor = false;
            }
            // 物品、货币和接取回包可能直接携带槽位变化，无变动的渲染帧不重扫背包。
            if !matches!(response, Response::Peer(..) | Response::PeerReady(..) | Response::Ping(_) |
                Response::Notified(..) | Response::Quest(dnf_protocol::quest::Request::Trigger(..),..)) {
                self.game_ui.quest.progress_dirty=true;
            }
            match response {
                Response::AvatarChanged(command, reply, frames) => {
                    use dnf_protocol::avatar::{Command, Reply};
                    self.channel_frames(assets, scene, frames)?;
                    if let Some(next) = self
                        .game_ui
                        .finish_item_move(!matches!(reply, Reply::Rejected(_)))
                        && self.worldmap.is_none()
                        && crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_none_or(DungeonScene::ready)
                    {
                        self.send(Request::Avatar(next))?;
                    }
                    if let Reply::Rejected(error) = reply {
                        if matches!(command, Command::AddAvatarSocket { .. }) {
                            self.game_ui.drill_error(assets, error, &mut self.state.modal)?;
                        }
                        if matches!(command, Command::Inlay { .. }) && matches!(error, 17 | 4) {
                            let id = if error == 17 { 0xa454 } else { 0xa455 };
                            self.state.modal = Some(Modal::Notice {
                                message: assets.strings.getStr(id)?.to_owned(),
                            });
                            self.dirty = true;
                        }
                    } else {
                        reply.apply(&mut self.game_ui.data.inventory)?;
                        if let Command::AddAvatarSocket { avatar, .. } = &command {
                            self.game_ui.drill_result(*avatar)?;
                        }
                        if matches!(command, Command::Inlay { .. } | Command::AddAvatarSocket { .. })
                            && let Some(active) = &mut self.active
                        {
                            active.sync_inventory(&self.game_ui.data)?;
                        }
                        // 487849 先应用穿戴详情，再按新装备与当前生效技能计算冷却。卸下不启动。
                        if let Command::Equip { bag, equipped } = &command
                            && bag.id != 0
                            && let (Some(room), Some(active)) =
                                (&mut self.dungeon, &mut self.active)
                        {
                            let equ = assets.equipped_catalog()?.get(bag.id)?;
                            room.equipment_cool_times.start(
                                equipped.slot,
                                active.player.equipment_cool_time(equ),
                                self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32,
                            );
                        }
                        if matches!(command, Command::Inlay { .. }) {
                            self.game_ui.inventory.avatar_page = 0;
                        }
                        // 487221 先取第二端点（拖动来源）的 +40，空槽再取另一端。
                        let id = match command {
                            Command::Sort { .. } => continue,
                            Command::Inlay { .. } | Command::AddAvatarSocket { .. } => None,
                            Command::Swap { source, .. } | Command::Cargo { source, .. } => Some(source.id),
                            Command::Equip { bag, equipped } | Command::Move { bag, equipped } => {
                                Some(if bag.id == 0 { equipped.id } else { bag.id })
                            }
                        };
                        let tag = if let Some(id) = id {
                            assets.item_move_wav(id)?
                        } else {
                            Some("NAVATA_EMBLEM_OK".to_owned())
                        };
                        if let Some(tag) = tag {
                            scene.audio.play(&tag);
                        }
                    }
                }
                Response::Lottery(row, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    if let Some(Modal::Lottery { window, item: source, sent: true, .. }) = self.state.modal {
                        let catalog = assets.equipped_catalog()?;
                        if let Some(reward) = &row {
                            // 9F9D77、A0588C 均以实得物品的稀有度分派结果音。
                            let fields = catalog.item_info(&assets.pvf, reward.id)?;
                            scene.audio.play(if fields.number("[rarity]").unwrap_or_default() >= 2 {
                                "GAMBLE_RESULT_GOOD"
                            } else {
                                "GAMBLE_RESULT_COMMON"
                            });
                        }
                        self.state.modal = row.map(|item| Modal::LotteryResult {
                            window, source, item: item.id, attribute: item.attribute,
                            // 4158C2、4158D6 仅堆叠物品显示实际落位数量，装备附加值是品质种子。
                            count: if catalog.0.contains_key(&item.id) { 1 } else { item.additional },
                            started: self.session_elapsed.wrapping_add(scene.elapsed_ms),
                        });
                    }
                    self.dirty = true;
                }
                Response::Booster(rewards, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    if !rewards.is_empty() {
                        self.game_ui.open_trade_result(rewards)?;
                    }
                    self.dirty = true;
                }
                Response::Claimed(reply, frames) => {
                    use dnf_protocol::inventory::ClaimResult;
                    self.channel_frames(assets, scene, frames)?;
                    if reply != ClaimResult::Granted {
                        let id = if reply == ClaimResult::Full { 746 } else { 60119 };
                        self.state.modal = Some(Modal::Notice {
                            message: assets.strings.getStr(id)?.to_owned(),
                        });
                    }
                    self.dirty = true;
                }
                Response::StaminaRecovered(result, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    let id = match result {
                        Ok(balance) => {
                            self.game_ui.data.inventory.set_gold(balance)?;
                            695
                        }
                        Err(18) => 696,
                        Err(22) => 697,
                        Err(_) => 6559,
                    };
                    crate::global::window::AddMessage(&mut self.game_ui, assets, 31, id)?;
                    self.dirty = true;
                }
                Response::ItemAttr(request, error, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    self.game_ui.item_attr_reply(assets, request, error)?;
                    self.dirty = true;
                }
                Response::Enchanted(reply, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    self.game_ui.enchant_reply(assets, reply)?;
                    self.dirty = true;
                }
                Response::UsedStackable(cell, ok, frames, thrown) => {
                    self.channel_frames(assets, scene, frames)?;
                    let accepted = match thrown {
                        Some(at) => self.active.as_mut().is_some_and(|a| a.player.finish_throw(cell, at, ok)),
                        None => ok,
                    };
                    if accepted {
                        let now = thrown.unwrap_or_else(|| self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32);
                        self.apply_dungeon_item(assets, cell.id, now)?;
                    }
                    self.dirty = true;
                }
                Response::Disguise(seconds, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    if let (Some(seconds), Some(town)) = (seconds, &mut self.town) {
                        town.start_disguise_timer(self.session_elapsed + scene.elapsed_ms, seconds);
                    }
                    self.dirty = true;
                }
                Response::CreatureChanged(frames) => {
                    let trial = self.game_ui.data.active_creature().filter(|p| p.trial()).map(|p| p.uid);
                    self.channel_frames(assets, scene, frames)?;
                    // A8F455、A8F57C 的归属成功提示。须收到同一实例的新 105，不能按点击先行显示。
                    if let Some(uid) = trial
                        && self.game_ui.data.active_creature().is_some_and(|p| p.uid == uid && !p.trial())
                    {
                        self.game_ui.chatting.system_notice_color(
                            30, assets.strings.getStr(3611)?.to_owned(), Some(0xff9bc8e6_u32.to_le_bytes()),
                        );
                    }
                    self.dirty = true;
                }
                Response::Discarded(frames) | Response::IncreasedStatus(frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    self.dirty = true;
                }
                Response::Consumed(ok, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    if let (Some(dungeon), Some(active)) = (&mut self.dungeon, &mut self.active) {
                        dungeon.material_result(active, &assets.pvf, ok)?;
                    }
                }
                Response::Lethe(result, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    let message = match result {
                        Ok(()) => {
                            let seconds =
                                self.game_ui.data.premium_seconds(dnf_pvf::equipment::LETHE);
                            assets
                                .strings
                                .getStr(42102)?
                                .replace("%s", &premium_duration(assets, seconds)?)
                        }
                        Err(code) => assets
                            .strings
                            .getStr(if code == 3 { 42105 } else { 42132 })?
                            .to_owned(),
                    };
                    self.state.modal = Some(Modal::Notice { message });
                    self.dirty = true;
                }
                Response::SkillBought(id,result,frames)=>{
                    self.channel_frames(assets,scene,frames)?;
                    match result{
                        Ok(learned)=>{
                            let data=&mut self.game_ui.data;
                            learned.install(data)?;
                            let character=self.state.selected.and_then(|id|self.state.characters.get(id)).context("missing character")?;
                            self.active.as_mut().context("missing actor")?.install_skill_info(
                                &assets.pvf,data.skill_info.as_ref().context("missing skill info")?,character,data,false)?;
                            self.game_ui.update_extension();
                            self.game_ui.refresh_learning()?;
                            self.game_ui.open_tutorial(assets, i32::from(dnf_protocol::town::USE_SKILL_TUTORIAL), scene.elapsed_ms)?;
                        }
                        // 415D9B..415DF8 对达到上限和技能不存在只写日志，金币和公会等级各有提示。
                        Err(0x12 | 0x15) if dnf_protocol::skill::is_guild_skill(id) => {}
                        Err(code) => {
                            let key = match code {
                                0x16 => 770,
                                0x5b => 6426,
                                0x5c => 6427,
                                _ => 1250,
                            };
                            self.state.modal = Some(Modal::Notice { message: assets.strings.getStr(key)?.to_owned() });
                        }
                    }
                    self.dirty=true;
                }
                Response::VendingResult(result,frames) => {
                    self.channel_frames(assets,scene,frames)?;
                    self.game_ui.vending_result(assets,scene,result,&mut self.state.modal)?;
                    self.dirty=true;
                }
                Response::Converted(result,frames) => {
                    self.game_ui.convert_reply(assets,result,&mut self.state.modal)?;
                    self.channel_frames(assets,scene,frames)?;
                    self.dirty=true;
                }
                Response::ExchangeResult(cmd, reply, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    self.game_ui.exchange_reply(cmd, &reply, assets)?;
                    self.dirty = true;
                }
                Response::PrivateStoreResult(cmd, reply, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    // 4B1810 仅将位置写给驴子的店铺，店主脚点仍以原城镇运动同步为准。
                    let beginner = self.channels.beginner(self.state.channel.as_ref());
                    self.game_ui.private_store_reply(cmd, &reply, assets, &mut self.state.modal, beginner)?;
                    self.dirty = true;
                }
                Response::AuctionResult(request, reply, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    if let Some(next) = self.game_ui.auction_reply(assets, request, reply, &mut self.state.modal)? {
                        self.send(Request::Auction(next))?;
                    }
                    self.dirty = true;
                }
                Response::MailResult(request,result,frames) => {
                    let sent = result.is_ok() && matches!(request, dnf_protocol::mail::Request::Send(_));
                    self.game_ui.mail_result(assets,request,result,&frames,&mut self.state.modal)?;
                    if sent && let Err(error) = CNRDConfigFile::for_account(&assets.root, &self.account)
                        .save_recipients(&self.game_ui.mail.recipients) {
                        eprintln!("DNF.cfg: {error}");
                    }
                    self.channel_frames(assets,scene,frames)?;
                    self.dirty=true;
                }
                Response::GiftResult(request,result,frames) => {
                    self.channel_frames(assets,scene,frames)?;
                    self.game_ui.gift_result(assets,scene,request,result,&mut self.state.modal)?;
                    self.dirty=true;
                }
                Response::Disjoint(cmd,result,frames)=>{
                    self.channel_frames(assets,scene,frames)?;
                    // 953B2E → 4B1752 与右键共用城镇移动目标，摆摊不播放 CLICK_MOVE。
                    if let dnf_protocol::disjoint::Command::Create { position, .. } = &cmd
                        && result.is_ok()
                        && let Some(town) = &mut self.town
                    {
                        town.player.move_to(position.map(i32::from))?;
                    }
                    self.game_ui.store_result(assets,cmd,result,&mut self.state.modal)?;
                    self.dirty=true;
                }
                Response::Blacklist(request,reply,frames)=>{
                    self.channel_frames(assets,scene,frames)?;
                    self.game_ui.blacklist_result(assets,&request,reply,&mut self.state.modal)?;
                    self.dirty = true;
                }
                Response::Friends(request, reply, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    self.game_ui.friends_result(assets, &request, reply, &mut self.state.modal)?;
                    self.dirty = true;
                }
                Response::PowerWarInfo(personal, schedule, guild, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    let data = &mut self.game_ui.data;
                    data.power_war.personal_points = personal;
                    data.power_war.schedule = schedule;
                    if let Some((id, points)) = guild && id == data.guild_id && let Some(g) = &mut data.guild {
                        g.points = points;
                    }
                    self.dirty = true;
                }
                Response::Guild(cmd,error,frames)=>{
                    let storage_before = self.game_ui.storage_open();
                    self.channel_frames(assets,scene,frames)?;
                    self.game_ui.guild_result(assets,&cmd,error,&mut self.state.modal)?;
                    self.game_ui.storage_sound(scene,storage_before);
                    if error.is_none() && let dnf_protocol::guild::Command::JoinPowerWar(join) = &cmd
                        && let Some(town) = self.town.as_ref() {
                        let side = if *join {
                            self.game_ui.data.guild.as_ref().map_or(0, |g| g.power)
                        } else { 0 };
                        if let Some(entry) = dnf_game::town::power_war_entry(town.entry.actor_id, side)
                            && (!*join || side != 0) {
                            self.send(Request::ChangeArea(entry))?;
                        }
                    }
                    if error.is_none() && matches!(cmd,dnf_protocol::guild::Command::Create(..)|dnf_protocol::guild::Command::SubmitRegistration|dnf_protocol::guild::Command::ChangeGrade(..)|dnf_protocol::guild::Command::Remove(..)|dnf_protocol::guild::Command::Delegate(..)) && self.game_ui.guild_window.open {
                        self.game_ui.guild_window.pending=true;
                        self.send(Request::Guild(dnf_protocol::guild::Command::List(self.game_ui.guild_window.offline)))?;
                    }
                    self.dirty=true;
                }
                Response::Quest(request,reply,frames)=>{
                    use dnf_protocol::quest::Reply;
                    self.channel_frames(assets,scene,frames)?;
                    // 416BD0 和 416D0D 按成功回包分派。35 的两种请求共用零剩余量判定。
                    use dnf_protocol::quest::Request as QuestRequest;
                    match (&request, &reply) {
                        (_, Reply::Error(_)) => {}
                        (QuestRequest::Accept(_), _) => scene.audio.play("QUEST_ACCEPT"),
                        (QuestRequest::Trigger(_, true), Reply::Done)
                        | (QuestRequest::Building(..), Reply::Progress(0)) => scene.audio.play("QUEST_COMPLETE1"),
                        (QuestRequest::Finish(..), _) => scene.audio.play("QUEST_COMPLETE2"),
                        _ => {}
                    }
                    if let dnf_protocol::quest::Request::Building(id,_) = request {
                        if let Reply::Progress(remaining)=reply && let Some(current)=self.game_ui.quest.active.get_mut(&id) {
                            *current=remaining;
                        }
                    } else if let dnf_protocol::quest::Request::Trigger(id,ready)=request {
                        if matches!(reply,Reply::Done) {
                            let allow_dialog = self.state.modal.is_none() && !self.party.blocked()
                                && !self.game_ui.options.modal() && self.worldmap.is_none();
                            self.game_ui.quest_progress_reply(assets, id, ready, scene.elapsed_ms, allow_dialog)?;
                        }
                    } else {
                        let ok=!matches!(reply,Reply::Error(_));
                        self.game_ui.quest_result(request,ok);
                        if ok && matches!(request, QuestRequest::Accept(_)) {
                            self.game_ui.load_quest_faces(assets)?;
                        }
                        if ok && matches!(request,dnf_protocol::quest::Request::Finish(..)|dnf_protocol::quest::Request::GiveUp(_)){
                            self.game_ui.close_resolved_detail(request.id())?;
                        }
                    }
                    if let Reply::Reward(reward)=reply {
                        assets.play_reward_item(scene, &reward.items)?;
                        self.game_ui.open_quest_reward(request.id(),reward)?;
                    } else if matches!(reply,Reply::Error(0x17)){
                        self.game_ui.quest.notice = Some(40002);
                        self.show_quest_notice(assets)?;
                    }
                    self.dirty=true;
                }
                Response::Produced(request, result, frames) => {
                    // 28 返回的是各堆交付后的数量。在应用 14 的库存变化前计算本次实际取得量。
                    if let Production::Disjoint { .. } = request {
                        self.game_ui.disjoint_result(assets, scene, &result, &mut self.state.modal)?;
                    }
                    self.channel_frames(assets, scene, frames)?;
                    if let Ok(ProductionReply::Expert([ok,bad])) = result {
                        self.state.modal=Some(Modal::Notice{message:assets.strings.getStr(44096)?.replacen("%d",&ok.to_string(),1).replace("%d",&bad.to_string())});
                    }
                    if let Err(code) = result && !matches!(request, Production::Disjoint { .. }) {
                        // 频道用 4 表示产物无法入包，10 表示金币不足。普通合成使用对应的原版词条。
                        // 副职业制作在 41BE0F 单独处理空间不足，不能回落到 9BB7FB 的缺料提示。
                        let text = match code {
                            4 if matches!(request, Production::Expert { .. }) => 44077,
                            4 => 758,
                            10 => 750,
                            23 => 1657,
                            _ => 929,
                        };
                        self.state.modal = Some(Modal::Notice {
                            message: assets.strings.getStr(text)?.to_owned(),
                        });
                    }
                    self.dirty = true;
                }
                Response::Traded(trade, error, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    if let Some(code) = error {
                        let text = match code {
                            10 => 751,
                            23 => 402,
                            _ => 1657,
                        };
                        self.state.modal = Some(Modal::Notice {
                            message: assets.strings.getStr(text)?.to_owned(),
                        });
                    } else if matches!(trade, dnf_protocol::commerce::Trade::Sell { .. }) {
                        // 413BEF..413C04 取背包金币实例的声音。48AD61 以零初始化，改余额不重选。
                        scene.audio.play(crate::assets::gold_field(0).1);
                    }
                    self.dirty = true;
                }
                Response::Purchased(result,frames) => {
                    self.channel_frames(assets,scene,frames)?;
                    let notice=self.state.modal.take();
                    self.game_ui.cash_result(assets,&result,&mut self.state.modal)?;
                    if notice.is_some(){self.state.modal=notice;}
                    self.dirty=true;
                }
                Response::Upgraded(operation, reply, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    self.game_ui.upgrade_result(
                        assets,
                        scene,
                        operation,
                        reply,
                        &mut self.state.modal,
                    )?;
                    self.dirty = true;
                }
                Response::Repaired(quote, reply, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    match reply {
                        Ok(balance) => {
                            self.game_ui.data.apply_repair(&quote.changes, balance)?;
                            if quote
                                .changes
                                .iter()
                                .any(|c| c.target.space == 3 && c.before == 0)
                            {
                                let active =
                                    self.active.as_mut().context("missing repair actor")?;
                                let details = self
                                    .game_ui
                                    .data
                                    .local_details()
                                    .context("missing repair details")?;
                                let character = self
                                    .state
                                    .selected
                                    .and_then(|id| self.state.characters.get(id))
                                    .context("missing repair character")?;
                                active.install_details(
                                    &assets.pvf,
                                    character,
                                    details,
                                    crate::global::stage::IsInBattle(self.state.page),
                                )?;
                                active.sync_inventory(&self.game_ui.data)?;
                            }
                            scene.audio.play("ITEM_REPAIR");
                        }
                        Err(code) => {
                            self.state.modal = Some(Modal::Notice {
                                message: assets
                                    .strings
                                    .getStr(if code == 10 { 751 } else { 1106 })?
                                    .to_owned(),
                            })
                        }
                    }
                    self.dirty = true;
                }
                Response::Worn(slot, changed, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    if changed {
                        let broken = self
                            .game_ui
                            .data
                            .decrease_durability(slot)
                            .context("unexpected durability response")?;
                        let active = self.active.as_mut().context("missing durability actor")?;
                        if broken {
                            let details = self
                                .game_ui
                                .data
                                .local_details()
                                .context("missing wear details")?;
                            let character = self
                                .state
                                .selected
                                .and_then(|id| self.state.characters.get(id))
                                .context("missing equipped character")?;
                            active.install_details(
                                &assets.pvf,
                                character,
                                details,
                                crate::global::stage::IsInBattle(self.state.page),
                            )?;
                            active.sync_inventory(&self.game_ui.data)?;
                            active.player.runtime.resources.play("ITEM_BREAK");
                        }
                        if let Some(room) = &mut self.dungeon {
                            let identity = active
                                .player
                                .runtime
                                .network_identity
                                .context("missing wear identity")?;
                            room.outgoing.push(
                                dnf_protocol::peer::DurabilityPacket { identity, slot }.message(),
                            );
                        }
                        self.dirty = true;
                    }
                    continue;
                }
                Response::SkillSlotChanged(moved, frames) => {
                    self.channel_frames(assets, scene, frames)?;
                    let moves = self.game_ui.hud.pending_skill_change.take()
                        .context("unexpected skill slot reply")?;
                    ensure!(moved <= moves.len(), "invalid skill slot reply count");
                    for slots in moves.into_iter().take(moved) {
                        let active = self
                            .active
                            .as_mut()
                            .context("skill slot change without player")?;
                        self.game_ui.move_skill_slot(&mut active.player, slots)?;
                    }
                    self.dirty = true;
                    continue;
                }
                Response::Ping(ping) => {
                    if let Some(network) = &mut self.network {
                        network.ping = ping;
                    }
                    continue;
                }
                // 新建与重名都保留账号并清空口令，必须再次登录才能进入选角。
                Response::RegistrationProcessed => self.logout(),
                Response::AccountError(message) => {
                    self.network = None;
                    self.state.modal = Some(Modal::Notice {
                        message: message.into(),
                    });
                }
                Response::Directory(directory) => self.apply_directory(assets, directory)?,
                Response::Connected(roster, _, _) | Response::Roster(roster, _) => {
                    let selected_name = self
                        .state
                        .selected
                        .and_then(|index| self.state.characters.get(index))
                        .map(|c| c.name.clone());
                    self.state.characters = roster;
                    self.state.connected = true;
                    self.state.page = Page::Select;
                    self.state.modal = if deleted {
                        Some(Modal::Notice {
                            message: assets
                                .strings
                                .get(&688)
                                .context("delete success missing")?
                                .clone(),
                        })
                    } else {
                        None
                    };
                    self.state.selected = selected_name
                        .and_then(|name| self.state.characters.iter().position(|c| c.name == name))
                        .or_else(|| (!self.state.characters.is_empty()).then_some(0));
                    self.state.scroll = self.state.selected.unwrap_or(0) / 4;
                    self.state.scroll = self.state.scroll.min(ROSTER_LAST_SCROLL);
                    self.clear_character_session();
                    assets.title_overrides.clear();
                    assets.title_overrides.on_air = self.channels.on_air(self.state.channel.as_ref());
                    if let Some(number) = self.pvp_channel.take() {
                        if self.state.channel.as_ref().is_some_and(|c| c.number == number) {
                            if let Some(index) = self.state.selected {
                                self.send(Request::Select(index as u8))?;
                            }
                        } else {
                            self.pvp_channel = Some(number);
                            self.send(Request::ChangeChannel(number))?;
                        }
                    } else if std::mem::take(&mut self.channels.open_after_roster) {
                        self.state.page = Page::Channel;
                        self.send(Request::Directory)?;
                    }
                }
                Response::Selected(body, tutorial) => {
                    // 185 和 188 可能在进城回复前由 Notified 交付，只在确认选角时清空上一角色的记录。
                    self.game_ui.item_effects.clear();
                    self.game_ui.stackable_cool_times = Default::default();
                    let selection = dnf_protocol::town::Selection::parse(&body)?;
                    self.game_ui.completed_modules = selection.completed_modules.clone();
                    self.game_ui.quest.active=selection.active_quests.clone();
                    self.game_ui.quest.order=selection.quest_order;
                    self.game_ui.completed_quests = dnf_game::town::travel::read_completed(
                        &assets.pvf, &selection.quest_bits,
                    )?;
                    let account = CNRDConfigFile::for_account(&assets.root, &self.account);
                    match account.load_recipients() {
                        Ok(names) => self.game_ui.mail.recipients = names,
                        Err(error) => eprintln!("DNF.cfg: {error}"),
                    }
                    match account.load_filter() {
                        Ok(Some(filter)) => self.game_ui.chatting.filter = filter,
                        Ok(None) => {}
                        Err(error) => eprintln!("DNF.cfg: {error}"),
                    }
                    if !self.town_assets_mounted {
                        assets.mount("town-resources.json")?;
                        // 右上角频道栏从私人房间开始使用 Community[206]，不等第一次过门。
                        assets.mount("town-area-resources.json")?;
                        assets.mount("town-object-resources.json")?;
                        crate::game_ui::GameUi::mount(assets)?;
                        self.town_assets_mounted = true;
                    }
                    self.game_ui.options.install(assets)?;
                    #[cfg(not(mobile_platform))]
                    {
                        self.game_ui.options.hud_scale = CNRDConfigFile::for_window(&assets.root)
                            .load_hud_scale()
                            .unwrap_or_else(|error| {
                                eprintln!("DNF.cfg: {error:#}");
                                Default::default()
                            });
                    }
                    assets.show_rank = !self.game_ui.options.level_label;
                    let mut town =
                        crate::town::TownScene::load(assets, selection.town, selection.actor_id)?;
                    let character = self
                        .state
                        .selected
                        .and_then(|index| self.state.characters.get(index))
                        .context("selected character missing")?;
                    self.game_ui.quest.pvp_grade=character.pvp_grade;
                    self.repeat_keys.clear();
                    self.game_ui.options.repeat =
                        CNRDConfigFile::for_character(&assets.root, &self.account, character)
                            .load_repeat().unwrap_or_else(|error| {
                                eprintln!("DNF.cfg: {error:#}");
                                Default::default()
                            });
                    town.prepare_player(assets, character)?;
                    town.apply_keys(&self.saved_options.keys);
                    let entry = town.entry.clone();
                    self.town = Some(town);
                    self.state.character_session = Some(body);
                    self.state.modal = None;
                    if let Some((data, frames)) = tutorial {
                        self.session_elapsed = 0;
                        self.game_ui.bind(data);
                        self.game_ui.guild_announcement(assets)?;
                        self.game_ui.completed_modules.insert(30);
                        self.game_ui.install_quest_offers(assets)?;
                        self.install_town_player(assets, false)?;
                        for frame in &frames {
                            if self.receive_social(assets, scene, frame)? { continue; }
                            if self.war_frame(assets, scene, frame)? { continue; }
                            self.game_ui.restore_item_cool_times(assets, frame, 0)?;
                            if party::PartyUi::title_notification(frame) {
                                self.party.receive(assets, &self.pvp, selection.actor_id, frame,
                                    &mut scene.audio, &mut self.game_ui, &mut self.state.modal, None)?;
                            }
                        }
                        let room = frames.into_iter().filter(|f| matches!(f.opcode, dungeon::DUNGEON_INFO | dungeon::START_MAP)).collect();
                        self.load_room(assets, scene, dungeon::TUTORIAL, None, room)?;
                    } else {
                        self.send(Request::EnterTown(entry))?;
                    }
                }
                Response::Returned(entry, frames) => {
                    // 放弃与队友过门并发时，旧房间的加载通知不能再次建房。
                    let frames = frames
                        .into_iter()
                        .filter(|f| {
                            !matches!(
                                f.opcode,
                                dungeon::START_MAP | dungeon::START_DEATHTOWER_MAP | dungeon::FINISH_LOADING_NOTIFICATION
                            )
                        })
                        .collect();
                    self.restore_town(assets,scene,entry)?;
                    self.channel_frames(assets, scene, frames)?;
                }
                Response::ChangedArea(entry, frames) => {
                    self.clear_inspection()?;
                    let town = self.town.as_mut().context("town scene missing")?;
                    self.game_ui.close_storage()?;
                    let map = self.game_ui.navigation.map.take();
                    self.game_ui.close_npc()?;
                    town.change_area(assets, entry)?;
                    self.party.change_title_area(assets, town.entry.actor_id, self.game_ui.personal.profile.clone());
                    self.game_ui.navigation.map = map;
                    self.channel_frames(assets, scene, frames)?;
                    // 新地图 ANI 重新计时，城镇移动与界面仍用连续会话时钟。
                    self.session_elapsed = self.session_elapsed.wrapping_add(scene.elapsed_ms);
                }
                Response::StartRoom(request, reply, frames) => {
                    self.load_room(assets, scene, request, reply, frames)?;
                }
                Response::Party(invite, frames) => {
                    if let Some(key) = invite {
                        self.game_ui
                            .chatting
                            .party_notice(assets.strings.getStr(key)?.to_owned());
                    }
                    self.channel_frames(assets, scene, frames)?;
                }
                Response::OpenWorldMap(frames) => self.channel_frames(assets, scene, frames)?,
                Response::Entered(entry, data, frames) => {
                    self.session_elapsed = 0;
                    ensure!(
                        self.town.as_ref().is_some_and(|town| town.entry == entry),
                        "unexpected town entry"
                    );
                    self.game_ui.bind(data);
                    self.game_ui.guild_announcement(assets)?;
                    self.game_ui.install_quest_offers(assets)?;
                    self.install_town_player(assets, false)?;
                    // 首次区域确认前的名册与请求不属于 PlayerData，单独交给队伍窗口。
                    for frame in frames {
                        if self.receive_social(assets, scene, &frame)? { continue; }
                        if frame.opcode == dnf_protocol::skill::LETHE_NOTICE {
                            self.receive_frame(assets, scene, &frame)?;
                            continue;
                        }
                        if self.war_frame(assets, scene, &frame)? || self.pvp_frame(assets, scene, &frame)? { continue; }
                        self.game_ui.restore_item_cool_times(assets, &frame, 0)?;
                        self.party.receive(
                            assets,
                            &self.pvp,
                            entry.actor_id,
                            &frame,
                            &mut scene.audio,
                            &mut self.game_ui,
                            &mut self.state.modal,
                            self.town.as_mut().map(|town| party::PartyTarget::Town(town, 0)),
                        )?;
                        self.receive_chat(assets, &mut scene.audio, &frame, entry.actor_id)?;
                    }
                    self.town.as_mut().unwrap().party = self.party.own;
                }
                Response::TutorialReward(rows, frames) => {
                    if matches!(self.state.page, Page::Town | Page::Dungeon) {
                        self.channel_frames(assets, scene, frames)?;
                        if !rows.is_empty() {
                            assets.play_reward_item(scene, &rows)?;
                            self.game_ui.open_tutorial_reward(rows)?;
                            self.dirty = true;
                        }
                    }
                }
                Response::Notified(frames) => {
                    if matches!(self.state.page, Page::Town | Page::Dungeon) {
                        self.channel_frames(assets, scene, frames)?;
                    } else if let Some(town) = &self.town {
                        // 选角成功到 AREA_USERS 之间，空闲轮询也可能先取出 CHAT。
                        let local = town.entry.actor_id;
                        for frame in frames {
                            if self.receive_social(assets, scene, &frame)? { continue; }
                            if self.war_frame(assets, scene, &frame)? { continue; }
                            self.game_ui.restore_item_cool_times(assets, &frame, 0)?;
                            if party::PartyUi::title_notification(&frame) {
                                self.dirty |= self.party.receive(assets, &self.pvp, local, &frame,
                                    &mut scene.audio, &mut self.game_ui, &mut self.state.modal, None)?;
                            }
                            self.receive_chat(assets, &mut scene.audio, &frame, local)?;
                        }
                    }
                    continue;
                }
                Response::PeerReady(ready) => {
                    if ready && let Some(room) = &mut self.dungeon {
                        room.refresh_peer_state();
                    }
                    self.party.connected = ready;
                    continue;
                }
                Response::Peer(mut packets) => {
                    // 频道换房、席位变更是边界，不能把新房间的包并入上一轮。
                    while let Some(Response::Peer(next)) = responses.next_if(|r| matches!(r, Response::Peer(_))) {
                        packets.append(next);
                    }
                    for (sender, packet) in packets.ordered() {
                        if (packet.kind, packet.opcode) == (2, dnf_protocol::peer::SET_LEVEL) {
                            if let Ok(change) =
                                dnf_protocol::peer::LevelPacket::decode_body(&packet.body)
                                && change.identity == [0x111, sender]
                                && crate::global::stage::getMyCharacter(&self.active).is_some_and(|a| a.actor_id != sender)
                            {
                                // 地下城中 0F 更新对方的战斗实例。城镇仍需身份通知配对。
                                if let Some(room) = &mut self.dungeon {
                                    if room.member_level(assets, change)?
                                        && let Some(user) = self.party.characters.get_mut(&sender)
                                    {
                                        user.level = change.level;
                                        self.game_ui.chatting.level_notice(
                                            assets,
                                            &user.name,
                                            change.level,
                                        )?;
                                        self.dirty = true;
                                    }
                                    continue;
                                }
                                self.dirty |= self.party.level_change(
                                    assets,
                                    &mut self.game_ui,
                                    sender,
                                    change.previous,
                                    change.level,
                                    true,
                                )?;
                            }
                            continue;
                        }
                        let result = if let Some(room) = &mut self.dungeon {
                            room.receive(
                                sender,
                                packet,
                                self.active.as_mut().context("missing party actor")?,
                                &assets.pvf,
                            )
                        } else if self.pvp.waiting() && let Some(town) = &mut self.town {
                            town.receive_waiting(sender, &packet)
                        } else if self.party.own.is_none()
                            && packet.kind == 1
                            && let Some(active) = &mut self.active
                        {
                            // 普通会话按完整目标身份分派。城镇队友只控制各自角色，不能用对等包改写本机数值。
                            active.receive(packet.opcode, &packet.body)
                        } else {
                            continue;
                        };
                        match result {
                            Ok(changed) => self.dirty |= changed,
                            Err(error) => eprintln!("对等角色通知无效：{error:#}"),
                        }
                    }
                    continue;
                }
                Response::DeleteRejected(id) => {
                    self.state.modal = id
                        .map(|id| {
                            assets
                                .strings
                                .get(&id)
                                .context("delete failure missing")
                                .map(|message| Modal::Notice {
                                    message: message.clone(),
                                })
                        })
                        .transpose()?;
                }
                Response::PowerGateDenied(code) => {
                    // 417524、417542 只写系统消息，不要让角色进入新地图。
                    let label = if code == 0xbb {21509} else {21607};
                    self.game_ui.chatting.system_notice(31, assets.strings.getStr(label)?.to_owned());
                    self.dirty = true;
                }
                Response::Failed(id) => {
                    self.state.modal = Some(Modal::Notice {
                        message: assets
                            .strings
                            .get(&id)
                            .context("failure string missing")?
                            .clone(),
                    })
                }
                Response::Disconnected(id) => {
                    let registering = self.state.page == Page::Register;
                    self.logout();
                    assets.title_overrides.clear();
                    if registering {
                        self.state.page = Page::Register;
                    }
                    self.state.modal = Some(Modal::Notice {
                        message: assets
                            .strings
                            .get(&id)
                            .context("connection string missing")?
                            .clone(),
                    });
                }
            }
            self.dirty = true;
        }
        if let Some(id) = self.error.take() {
            self.state.modal = Some(Modal::Notice {
                message: assets
                    .strings
                    .get(&id)
                    .context("validation string missing")?
                    .clone(),
            });
            self.dirty = true;
        }
        if let Some(comic) = &mut self.comic {
            self.dirty |= comic.update(scene)?;
        }
        self.advance_entry(assets, scene)?;
        if self.comic.is_some() || self.loading_tutorial() {
            if self.dirty {
                let mut next = self.rebuild(assets, font)?;
                if next.path == scene.path {
                    next.inherit_animations(scene)?;
                    next.inherit_window_input(scene);
                } else {
                    // 从选角经加载画面进入漫画时，即使鼠标没有移动也保留位置与焦点。
                    next.inherit_pointer_input(scene);
                }
                next.audio.inherit(&mut scene.audio);
                *scene = next;
            }
            if let Some(comic) = &self.comic {
                comic.animate(scene)?;
            } else if let Some(room) = &self.dungeon {
                room.update_cutscene(scene)?;
            }
            return Ok(false);
        }
        // 9F9B80、A05260 到期后按原编号重新检查首堆，旧格被替换时不打开别的罐子。
        if !self.state.pending && self.state.page == Page::Town
            && let Some(Modal::Lottery { slot, item, deadline, sent, .. }) = &mut self.state.modal
            && !*sent && self.session_elapsed + scene.elapsed_ms >= *deadline
        {
            let cell = dnf_protocol::avatar::Cell { slot: *slot, id: *item };
            *sent = true;
            if self.game_ui.data.inventory.first_stack(cell.id).is_some_and(|v| v.slot == cell.slot) {
                self.send(Request::Lottery(cell))?;
            } else {
                self.state.modal = None;
                self.dirty = true;
            }
        }
        // 556590 只在城镇可处理物品变更时提交，交付请求本身不能代发进度。
        if self.state.page == Page::Town && self.network.is_some() && !self.state.pending
            && self.worldmap.is_none() && self.active.is_some()
            && let Some(req)=self.game_ui.check_quest_progress()
        {
            self.send(Request::Quest(req))?;
        }
        if self.pad.enabled {
            self.sample_touch(scene);
        }
        if self.network.is_some() && !self.state.pending && !self.local_practice()
            && crate::global::stage::IsInBattle(self.state.page)
            && self.dungeon.as_ref().is_some_and(|room|room.ready())
        {
            self.check_creature_feed(assets, self.session_elapsed.wrapping_add(scene.elapsed_ms))?;
        }
        // A97620 展开菜单时暂停战斗。窗口和网络时钟照常推进，关闭后从原战斗时刻继续。
        if let Some(dungeon) = &mut self.dungeon {
            let wall = self.session_elapsed.wrapping_add(scene.elapsed_ms);
            dungeon.practice_pause(wall, self.pvp.practice_expanded());
        }
        // 4A8B75 的 +194 在城镇走虚拟角色 4B6FF0，战斗状态帧仅由房间更新驱动。
        if crate::global::stage::IsInBattle(self.state.page)
            && let (Some(dungeon), Some(active)) = (&mut self.dungeon, &mut self.active)
            && dungeon.ready()
            && scene.path == dungeon.world.map_path
            && !self.pvp.practice_expanded()
            && !self.state.pending
        {
            let input = self.state.modal.is_none() && !self.war.blocked()
                && !self.game_ui.dungeon_input_blocked(dungeon.tutorial())
                && !scene.is_editing()
                && !self.game_ui.options.captures_keys()
                && self.game_ui.manager.accepts_gameplay_input();
            if self.network.is_some() && !self.pvp.practicing() {
                dungeon.materials.refresh(
                    &self.game_ui.data.inventory,
                    &mut active.player.skill_environment.inventory,
                );
            }
            let wall = dungeon.practice_clock(self.session_elapsed.wrapping_add(scene.elapsed_ms)) as i32;
            if let Some(session) = &self.practice {
                dungeon.training_character(&assets.pvf, active, &session.ui, wall)?;
            }
            dungeon.begin_application_dispatch();
            dungeon.update(
                assets,
                active,
                wall,
                dungeon.practice_clock(scene.elapsed_ms),
                input,
                &mut scene.audio,
                &mut self.game_ui,
            )?;
            dungeon.advance_skill_cutscene(
                assets,
                active,
                wall,
                self.channels.on_air(self.state.channel.as_ref()),
            )?;
            if dungeon.tutorial_clear() && self.state.modal.is_none()
                && !self.game_ui.npc_active() && !self.game_ui.options.modal() {
                self.game_ui.open_tutorial(assets, 11, scene.elapsed_ms)?;
            }
            self.dirty = true;
        }
        if crate::global::stage::IsInBattle(self.state.page)
            && let Some(active) = &mut self.active
            && let Some(id) = active.player.take_repeated_cooldown()
        {
            let now = self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32;
            self.game_ui.stackable_cool_times.start(id, active.catalog.1.stackables[&id].cool_time, now, true, false);
        }
        if crate::global::stage::IsInBattle(self.state.page) && !self.state.pending
            && !self.pvp.practicing() && (self.practice.is_some() || self.network.is_some())
            && let Some(active)=&mut self.active
            && let Some(cell)=active.player.release_throw()
            && self.game_ui.data.inventory.item(0,cell.slot).is_some_and(|m|m.id==cell.id)
        {
            let at = self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32;
            if self.practice.is_some() {
                active.player.sent_throw(cell, at);
                if active.player.finish_throw(cell, at, true) {
                    self.apply_dungeon_item(assets, cell.id, at)?;
                }
            } else if let Some(network) = &self.network
                && let Some(costs) = dnf_game::inventory::use_costs(&self.game_ui.data.inventory, cell.slot, &active.catalog.1.stackables[&cell.id])
            {
                // 4E8D69 允许状态十内再次出手。频道工作线程仍依次应用 14，再按更新后的快照计算下一笔校验。
                network.requests.send(Request::UseStackable(cell, costs, Some(at)))
                    .context("network worker stopped")?;
                active.player.sent_throw(cell, at);
            }
        }
        // 9F9D64、A057C7 以无对象组 4、8 登记。取消、提交和离开城镇都撤销，重绘时不重播。
        let opening = match self.state.modal {
            Some(Modal::Lottery { window, sent: false, .. }) if self.state.page == Page::Town => Some(window),
            _ => None,
        };
        scene.audio.interface_loop(4, (opening == Some(51)).then_some("GAMBLE_OPEN_LOOP"));
        scene.audio.interface_loop(8, (opening == Some(106)).then_some("DANJIN_GAMBLE_JAR"));
        let rolling = crate::global::stage::IsInBattle(self.state.page)
            && crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).is_some_and(|d| d.rolling_score());
        scene
            .audio
            .interface_loop(0x821f, rolling.then_some("RESULT_SCORE_UP_LOOP"));
        if self.local_practice() {
            if !self.pvp.practice_expanded() && let (Some(room), Some(actor)) = (&mut self.dungeon, &mut self.active) {
                room.finish_training_frame(actor, &assets.pvf)?;
                if room.practice_defeated(actor) {
                    self.reset_practice_positions(assets, scene)?;
                }
            }
        } else if let Some(active) = &mut self.active {
            if self.pvp.assault && self.game_ui.data.power_war.joined
                && let Some(room) = &mut self.dungeon
            {
                // 生命周期与 0C 共用同一批赋值输出，先取本机扣血记录再排空对等通知。
                self.party.assault_hp.observe(room, active, self.session_elapsed.wrapping_add(scene.elapsed_ms))?;
            }
            let mut packets = active.drain_notifications();
            if let Some(dungeon) = &mut self.dungeon {
                packets.append(&mut dungeon.outgoing);
                if let Some(network) = &self.network
                    && let Some(rows) = dungeon.materials.take_request()
                {
                    network
                        .requests
                        .send(Request::Consume(rows))
                        .context("material worker stopped")?;
                }
                let states = &mut active.player.runtime.resources.statuses;
                for shake in states.outgoing_shakes.drain(..) {
                    packets.push(shake.message());
                }
                for request in states.outgoing.drain(..) {
                    packets.push(request.message()?);
                }
                if !states.durability_requests.is_empty()
                    && let Some(details) = self.game_ui.data.local_details()
                    && let Some(network) = &self.network
                {
                    let catalog = assets.equipment()?;
                    for slot in states.durability_requests.drain(..) {
                        if details.equipment.iter().any(|e| {
                            e.slot == slot
                                && e.durability > 0
                                && catalog
                                    .0
                                    .get(&e.id)
                                    .is_some_and(|v| v.max_durability.unwrap_or_default() > 0)
                        }) {
                            network
                                .requests
                                .send(Request::Wear(slot))
                                .context("durability worker stopped")?;
                        }
                    }
                }
            }
            if let Some(room) = &mut self.dungeon {
                room.submit_frame(active, &mut packets)?;
            }
            // 4FAF50 的对象接触先于死亡报告。先交付本帧对等通知，避免本机发送队列让 42 抢在 13 之前。
            if !packets.is_empty()
                && let Some(network) = &self.network
            {
                network
                    .requests
                    .send(Request::Peer(packets))
                    .context("peer network worker stopped")?;
            }
            if let Some(dungeon) = &mut self.dungeon {
                let network = self.network.as_ref().context("missing channel")?;
                if !self.game_ui.options.modal()
                    && !self.game_ui.shop_open()
                    && !self.game_ui.npc_modal()
                    && self
                        .active
                        .as_ref()
                        .is_some_and(|a| self.party.can_select(a.actor_id))
                {
                    dungeon.eplp_pointer(scene.pointer);
                }
                if let Some((index,difficulty,objects))=dungeon.destroyed_buildings() {
                    for request in self.game_ui.quest.building_requests(assets,index,difficulty,&objects)? {
                        network.requests.send(Request::Quest(request)).context("quest worker stopped")?;
                    }
                }
                for (opcode, body) in dungeon.commands.drain(..) {
                    // 4DEAAF 由阵亡角色上报击杀者的席号。普通决斗使用角色编号。
                    let (opcode,body)=if self.pvp.assault && self.game_ui.data.power_war.joined && opcode==58
                        && let Some(room)=self.pvp.current() {
                        let actor=u16::from_le_bytes(body.as_slice().try_into()?);
                        let seat=room.seat(actor).filter(|_|actor!=u16::MAX).map_or(u8::MAX,|n|n as u8);
                        (dnf_protocol::guild::power::DIE_ASSAULT_PLAYER,vec![seat])
                    }else{(opcode,body)};
                    network
                        .requests
                        .send(Request::Battle(opcode, body))
                        .context("battle network worker stopped")?;
                }
            }
        }
        self.finish_pvp_transition(assets, scene)?;
        self.war_clock(scene);
        // 必须在采样指令前安装新地图。入房已经累加旧图时间，不能再把旧图 elapsed_ms 加一次。
        if self.dirty && self.pvp.waiting() && let Some(town) = &mut self.town {
            let panel_width = self.pvp.panel_width();
            let (room, normalized) = self.pvp.waiting_members()?;
            let local = self.state.selected.and_then(|i| self.state.characters.get(i))
                .context("missing PVP selection")?;
            let data = &self.game_ui.data;
            self.active.as_mut().context("missing waiting character")?.install_pvp(
                &assets.pvf, local, data.local_details().context("missing waiting details")?, data.stats_outdated)?;
            town.prepare_pvp(assets, room, local, &self.party.characters, data)?;
            town.reserve_waiting_panel(assets, panel_width)?;
            let age = if scene.path == town.map_path { scene.elapsed_ms } else { 0 };
            town.prepare_waiting(assets, room, local, &self.game_ui.data, self.session_elapsed.wrapping_add(age) as i32, normalized)?;
        }
        let mut gate = None;
        // 本帧未获地图输入权的释放事件直接丢弃，不能在关闭窗口或切换区域后补走。
        let destination = scene.town_destination.take();
        let ghost = self.tick_revival(scene)?;
        if self.state.page == Page::Town
            && let Some(town) = &mut self.town
        {
            if scene.path == town.map_path {
                self.dirty |= town.advance_players(scene)?;
                self.dirty |= town.advance_creatures(assets, &self.game_ui.data, scene)?;
                if !self.pvp.waiting() {
                    self.dirty |= self.game_ui.tick_private_donkeys(assets, town, &self.party.profiles, scene.elapsed_ms)?;
                }
                // 4B778F、9ED600 先开结果窗，转职时把 SP 重置通知置于其上。
                if self.state.modal.is_none()
                    && !self.state.pending
                    && self.worldmap.is_none()
                    && self.game_ui.npc_dialog.is_none()
                    && !self.party.blocked()
                    && !self.game_ui.options.captures_keys()
                    && let Some((job, growth)) = town.take_class_change(scene.elapsed_ms)
                {
                    self.game_ui.open_class_change(assets, job, growth)?;
                    if growth & 0x70 == 0 {
                        self.state.modal = Some(Modal::Notice {
                            message: assets.strings.getStr(3136)?.to_owned(),
                        });
                    }
                    self.dirty = true;
                }
                self.dirty |= town.advance_destination_mark(scene.elapsed_ms)?;
                self.dirty |= town.advance_cutscene(scene.elapsed_ms);
            }
            if !self.state.pending
                && self.worldmap.is_none()
                && self.game_ui.npc_dialog.is_none()
                && !self.party.blocked()
            {
                let accepts_input = !ghost && !self.war.blocked() && !self.pvp.blocked() && self.state.modal.is_none()
                    && !self.game_ui.blocks_movement()
                    && !scene.is_editing()
                    && !self.game_ui.options.captures_keys()
                    && self.game_ui.manager.accepts_gameplay_input();
                let changed_map = scene.path != town.map_path;
                let now = if changed_map { 0 } else { scene.elapsed_ms };
                let session_ms = self.session_elapsed.wrapping_add(now);
                if ghost { town.pause(now); town.clear_input(); }
                if self.pvp.waiting() {
                    let mut packets = Vec::new();
                    town.advance_waiting(assets, now, session_ms as i32, accepts_input, &mut scene.audio, &mut packets, &mut self.game_ui)?;
                    if !packets.is_empty() && let Some(network) = &self.network {
                        network.requests.send(Request::Peer(packets)).context("waiting room peer worker stopped")?;
                    }
                    self.dirty = true;
                } else if changed_map {
                    // 只在换图时重置积分起点，插图与街景共用新地图的时钟。
                    town.resume_movement(now, session_ms, accepts_input)?;
                } else {
                    if !scene.fullscreen_cutscene {
                        self.dirty |= town.advance_particles(assets, now)?;
                        if accepts_input
                            && self.game_ui.navigation.map.is_none()
                            && let Some(point) = destination
                            && town.move_to_screen_point(point, assets, now)?
                        {
                            scene.audio.play("CLICK_MOVE");
                            self.dirty = true;
                        }
                    }
                    // 过场中照常推进碰撞、镜头和位置上报，无需为角色位移重建插图。
                    let moved = town.advance_player(now, session_ms, accepts_input)?;
                    self.dirty |= moved && !scene.fullscreen_cutscene;
                    if !ghost && !self.war.blocked() && !self.pvp.waiting() && self.state.modal.is_none() && !town.showing_cutscene() {
                        gate = town.entered_gate();
                    }
                }
            } else if scene.path == town.map_path {
                self.dirty |= town.motion.moving;
                town.pause(scene.elapsed_ms);
            }
            if scene.path == town.map_path && let Some(network) = &self.network
                && town.cancel_disguise(
                    assets, scene.elapsed_ms, self.session_elapsed + scene.elapsed_ms,
                )?
            {
                network.requests.send(Request::CancelDisguise).context("town network worker stopped")?;
                self.dirty = true;
            }
            if !self.state.pending
                && self.worldmap.is_none()
                && !self.pvp.waiting()
                && !self.war.blocked()
                && let Some(update) = town.pending_position()?
                && let Some(network) = &self.network
            {
                network
                    .requests
                    .send(Request::MoveTown(update))
                    .context("town network worker stopped")?;
                town.position_submitted();
            }
        }
        if let Some(gate) = gate {
            self.use_gate(assets, gate, scene.elapsed_ms)?;
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon) {
            // 换图时旧场景的时间已计入 session_elapsed，首次入场也不带入选角时钟。
            let same_map = self
                .town
                .as_ref()
                .is_some_and(|town| town.map_path == scene.path)
                || self
                    .dungeon
                    .as_ref()
                    .is_some_and(|room| room.world.map_path == scene.path);
            let now = if same_map {
                self.session_elapsed.wrapping_add(scene.elapsed_ms)
            } else {
                self.session_elapsed
            };
            if let Some(active) = &self.active
                && !self.game_ui.options.hidden
                && !scene.fullscreen_cutscene
            {
                // 56D570 只接受城镇活动 0、7。5、6 仍可见，但与突袭战内一样使用角色实时 HP。
                self.dirty |= self.game_ui.hud.set_assault_hp(
                    &self.game_ui.data.power_war,
                    active.actor_id,
                    self.state.page == Page::Town && !self.party.away.contains(&active.actor_id),
                );
                self.dirty |= self.game_ui.hud.update_gauges(
                    now as i32,
                    active.status().gauges()?,
                    (!self.dirty).then_some(&mut *scene),
                )?;
            }
            self.dirty |= self.premium_banner.update(now, &mut self.game_ui, assets, scene)?;
            self.game_ui.hud.update_sp(
                now,
                (!self.dirty && !scene.fullscreen_cutscene && !self.game_ui.options.hidden)
                    .then_some(scene),
            )?;
            if let Some(room) = &mut self.dungeon {
                self.dirty |= room.update_balloons(now);
            } else if let Some(town) = &mut self.town {
                self.dirty |= town.balloon.update(now);
                for user in town.players.values_mut() {
                    self.dirty |= user.balloon.update(now);
                }
            }
            // 47E3D9 到期时删除效果并重绘，换图只换时钟原点。
            self.game_ui.item_effects.retain(|_, end| {
                let active = end.wrapping_sub(now as i32) > 0;
                self.dirty |= !active;
                active
            });
            if let Some(active) = &mut self.active {
                let r = &mut active.player.runtime;
                let dungeon = self.dungeon.is_some();
                if active.projection.restore_stats(
                    &mut r.attributes, &active.catalog, &self.game_ui.item_effects,
                    now as i32, r.resources.now_ms, dungeon,
                )? {
                    active.player.on_attributes_changed(dungeon, false)?;
                    self.dirty = true;
                }
            }
            self.dirty |= self.game_ui.tick_power_result(now, &mut scene.audio);
            self.dirty |= self.game_ui.update_mission_alarm(now,self.state.page==Page::Dungeon)?;
            self.update_creature_message(assets, now)?;
            self.game_ui.blacklist.tick(now, self.state.page == Page::Town);
            self.dirty |= self.game_ui.chatting.set_guild(self.game_ui.data.guild.is_some());
            self.dirty |= self.game_ui.chatting.update(
                font,
                now,
                crate::global::stage::IsInBattle(self.state.page) && !self.pvp.in_battle(),
                self.pvp.current().map_or(self.party.own.is_some(), |room| {
                    crate::global::stage::getMyCharacter(&self.active).and_then(|a| room.chat_team(a.actor_id)).is_some()
                }),
            )?;
            let enabled = self.state.modal.is_none()
                && !self.pvp.blocked()
                && !self.fullscreen_result()
                && !self.game_ui.options.modal()
                && !self.game_ui.options.hidden
                && !scene.fullscreen_cutscene
                && !self.game_ui.npc_modal()
                && self.game_ui.npc_dialog.is_none()
                && self.worldmap.is_none()
                && !self.party.blocked();
            // 9E3D8A 只在城镇弹出邀请。计时和回包不借用同步命令的 pending 位。
            let available = self.social_dialog_available(scene);
            self.dirty |= self.game_ui.mentor.tick(now, self.state.page == Page::Town, available);
            if let Some(network) = &self.network
                && let Some(request) = self.game_ui.mentor_request(assets, &mut self.state.modal, now)?
            {
                network.requests.send(Request::Mentor(request)).context("mentor worker stopped")?;
                self.dirty = true;
            }
            let enabled = enabled && !self.game_ui.mentor.modal() && self.state.modal.is_none();
            self.dirty |= self.game_ui.chatting.sync_input(scene, font, enabled, &assets.strings)?;
            self.dirty |= crate::global::window::GetGlobalChatControl(&mut self.game_ui).pointer(scene, enabled);
        }
        // 同一帧先弹出的师徒邀请也必须占用这里的输入。
        if self.social_dialog_available(scene) {
            self.dirty |= self.game_ui.show_guild_notice(&mut self.state.modal)?;
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon) {
            if self.network.is_some() && !self.state.pending && self.game_ui.request_power_profile() {
                self.send(Request::PowerWarInfo)?;
            }
            if self.network.is_some() && !self.state.pending
                && let Some(req)=self.game_ui.blacklist_request(assets,&mut self.state.modal)? {
                self.send(Request::Blacklist(req))?;
            }
            if self.network.is_some() && !self.state.pending
                && let Some(request) = self.game_ui.friends_request(assets, &mut self.state.modal)?
            {
                self.send(Request::Friends(request))?;
            }
        }
        if self.state.page==Page::Town && self.game_ui.guild_window.open && self.game_ui.guild_window.refresh && !self.game_ui.guild_window.pending {
            self.game_ui.guild_window.refresh=false;
            self.game_ui.guild_window.pending=true;
            self.send(Request::Guild(dnf_protocol::guild::Command::List(self.game_ui.guild_window.offline)))?;
        }
        if self.state.page == Page::Town {
            self.dirty |= self.game_ui.tick_store(scene.elapsed_ms);
            if self.game_ui.tick_class_change_video(scene) {
                self.dirty = true;
                self.show_quest_notice(assets)?;
            }
            if let Some(order) = self.game_ui.tick_disjoint(
                assets, scene, !self.state.pending && self.state.modal.is_none() && self.worldmap.is_none(),
                &mut self.state.modal, &mut self.dirty,
            )? {
                self.send(Request::Produce(order))?;
            }
            if let Some(cmd) = self.game_ui.submit_store(assets, scene.elapsed_ms, &mut self.state.modal, &mut self.dirty)? {
                self.send(Request::Disjoint(cmd))?;
            }
        }
        if self.state.page == Page::Town
            && let Some(order)=self.game_ui.tick_expert(scene.elapsed_ms,&mut self.dirty)?{
            self.send(Request::Produce(order))?;
        }
        if self.state.page == Page::Town
            && self.game_ui.vending_open() {
            self.dirty |= self.game_ui.tick_vending(scene.elapsed_ms);
        }
        if self.state.page == Page::Town
            && let Some(request) = self.game_ui.tick_upgrade(
                scene,
                !self.state.pending && self.state.modal.is_none() && self.worldmap.is_none(),
                &mut self.dirty,
            )
        {
            self.send(Request::Upgrade(request))?;
        }
        if self.game_ui.tick_stamina(scene.elapsed_ms,
            self.state.page == Page::Town && self.worldmap.is_none(),
            !self.state.pending && self.state.modal.is_none(), &mut self.dirty,
        )? {
            self.send(Request::RecoverStamina)?;
        }
        if let Some(request) = self.game_ui.tick_item_box(
            scene.elapsed_ms, self.state.page == Page::Town && self.worldmap.is_none(),
            !self.state.pending && self.state.modal.is_none(), &mut self.dirty,
        )? {
            self.send(Request::ItemAttr(request))?;
        }
        // 在重建前撤掉失效的付费询问，避免队友先救活、清场或回城后仍截获输入。
        if let Some(Modal::CountdownCoin { goods, price }) = self.state.modal
            && self.countdown_offer() != Some((goods, price))
        {
            self.acknowledge();
        }
        if GetStateCashShop(&self.game_ui) {
            self.dirty |= self.game_ui.cash_tick(scene, || {
                let character = self.state.selected.and_then(|i| self.state.characters.get(i))
                    .context("selected character missing")?;
                Ok(CNRDConfigFile::for_character(&assets.root, &self.account, character))
            })?;
            self.dirty |= self.game_ui.cash_hover(scene);
        }
        if self.dirty {
            let mut next = self.rebuild(assets, font)?;
            // 地图切换创建新对象，不能沿用选角预览或上一次入场的 Rest 播放进度。
            if next.path == scene.path && scene.fullscreen_cutscene != next.fullscreen_cutscene {
                // 493230 重启标题 ANI，保留同一张地图的会话时钟和远端位置。
                next.elapsed_ms = scene.elapsed_ms;
            } else if next.path == scene.path {
                next.inherit_animations(scene)?;
            }
            if next.path == scene.path || matches!(self.state.page, Page::Town | Page::Dungeon) {
                next.inherit_window_input(scene);
            } else {
                next.inherit_pointer_input(scene);
            }
            next.audio.inherit(&mut scene.audio);
            if crate::global::stage::IsInBattle(self.state.page)
                && let Some(active) = &mut self.active
            {
                next.audio.actor(active.actor_id.into(), &mut active.player);
                if let Some(room) = &mut self.dungeon {
                    room.member_audio(&mut next.audio);
                }
            }
            *scene = next;
        } else if let Some(active) = &self.active {
            // 暂停或技能等级改变时，即使没有重建窗口也要更新物品资格。
            scene.items.bind_actor(&active.player);
        }
        // 不重建拖动控件，鼠标静止时按下、松开 Alt 也要立即切换光标。
        scene.items.lock_selection = self.state.page == Page::Town
            && !self.state.pending && self.state.modal.is_none()
            && self.worldmap.is_none() && !self.party.blocked()
            && self.game_ui.selecting_item_lock();
        self.game_ui.stamina_fade(scene);
        self.lights(scene)?;
        if self.state.page == Page::Channel {
            self.channel_highlights(scene)?;
        }
        if matches!(self.state.page, Page::Town | Page::Dungeon) {
            scene.items.bind_item_cool_times(
                crate::global::stage::GetGlobaludpModuleStage(&self.dungeon).map(|room| &room.equipment_cool_times),
                &self.game_ui.stackable_cool_times,
                self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32,
            );
        }
        // 继承同地图的动画时钟后再取当前帧。加载期间只处理仍在绘制的场景。
        match self.state.page {
            Page::Town => {
                if let Some(town) = &mut self.town {
                    town.update_object_alpha(scene, assets)?;
                }
            }
            Page::Dungeon => {
                if let Some(dungeon) = &mut self.dungeon {
                    dungeon.world.update_object_alpha(scene, assets)?;
                    dungeon.update_room_fade(scene);
                }
            }
            _ => {}
        }
        if matches!(self.state.modal, Some(Modal::Delete { .. })) {
            deletion::sync(scene, &self.delete_confirmation, self.state.pending)?;
        }
        self.game_ui.options.update_labels(scene);
        self.game_ui.update_dialog(scene, font)?;
        Ok(self.state.close_requested)
    }
}

/// 离屏动作和状态等待保持相同的截止时间，普通运行沿用十二秒。
fn replay_wait() -> Duration {
    let wait = Duration::from_secs(12);
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    let wait = dnf_protocol::replay_wait(wait);
    wait
}

/// 分派角色窗口与确定性自动化入口，显式指定账号和口令环境变量时允许自动化直连。
pub fn run_cli(args: &[String]) -> Result<()> {
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    let mut root = PathBuf::from("dnf-client");
    let mut server = None;
    #[cfg(debug_assertions)]
    let mut pvp_delay = None;
    let mut account = String::new();
    let mut password_env = "DNF_PASSWORD".to_owned();
    let mut offline = false;
    let mut create = false;
    let mut screenshot = None;
    let mut events = None;
    let mut inspect = false;
    let mut smoke = false;
    let mut touch_pad = cfg!(mobile_platform);
    let mut at = 0;
    while at < args.len() {
        match args[at].as_str() {
            "--characters" => {}
            #[cfg(debug_assertions)]
            "--pvp-delay-ms" => {
                at += 1;
                let value = args.get(at).context("missing --pvp-delay-ms value")?;
                pvp_delay = Some(pvp_delay::parse(value)?);
            }
            "--offline" => offline = true,
            "--inspect" => inspect = true,
            "--window-smoke" => smoke = true,
            "--touch-pad" => touch_pad = true,
            "--assets" | "--server" | "--account" | "--password-env" | "--character-page"
            | "--screenshot" | "--events" => {
                let value = args.get(at + 1).context("missing character option value")?;
                match args[at].as_str() {
                    "--assets" => root = value.into(),
                    "--server" => server = Some(value.clone()),
                    "--account" => account = value.clone(),
                    "--password-env" => password_env = value.clone(),
                    "--character-page" => {
                        ensure!(
                            matches!(value.as_str(), "select" | "create"),
                            "unknown character page"
                        );
                        create = value == "create";
                    }
                    "--screenshot" => screenshot = Some(PathBuf::from(value)),
                    _ => events = Some(PathBuf::from(value)),
                }
                at += 1;
            }
            "--help" => {
                #[cfg(debug_assertions)]
                println!("--pvp-delay-ms <ms>  开发版决斗场入站延迟，窗口运行时可在终端输入毫秒数");
                println!(
                    "dnf-client --characters [--gpu] [--server {}] [--account NAME] [--password-env DNF_PASSWORD] [--offline] [--character-page select|create] [--events file.json] [--screenshot new.png | --inspect | --window-smoke]",
                    dnf_protocol::DEFAULT_SERVER
                );
                return Ok(());
            }
            value => anyhow::bail!("unknown character option {value}"),
        }
        at += 1;
    }
    ensure!(
        usize::from(inspect) + usize::from(smoke) + usize::from(screenshot.is_some()) <= 1,
        "choose one output mode"
    );
    #[cfg(debug_assertions)]
    if let Some(ms) = pvp_delay {
        ensure!(!offline, "--pvp-delay-ms 需要联机客户端");
        // 仅脚本回放的 stream_inputs 会占用标准输入，避免两个线程争读。
        pvp_delay::enable(ms, events.is_none())?;
    }
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    if events.is_some() && (inspect || screenshot.is_some())
        && let Ok(value) = std::env::var("DNF_TEST_PEER_TIMEOUT")
    {
        let timeout = Duration::try_from_secs_f64(value.parse()?)?;
        ensure!(Instant::now().checked_add(timeout).is_some(), "invalid replay timeout");
        dnf_protocol::set_replay_wait(timeout);
    }
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = touch_pad;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let target = (!offline)
        .then(|| dnf_protocol::tls::ChannelTarget::load(&root, server))
        .transpose()?;
    let mut flow = CharacterFlow::new(&mut assets, &mut font, target)?;
    #[cfg(mobile_install)]
    // 回收映射页需要独占访问；若后台加载已持有归档，则让系统自行回收只读页。
    if let Some(pvf) = std::sync::Arc::get_mut(&mut assets.pvf) {
        pvf.release_scanned_pages();
    }
    // 仅在真机部署时显式开启。使用随包证书和当前 PVF，不阻塞 UIKit 本地网络授权。
    #[cfg(target_os = "ios")]
    if std::env::var_os("DNF_CHECK_CHANNEL").is_some()
        && let Some((target, pvf)) = flow.connection.clone()
    {
        std::thread::spawn(move || match Client::check_channel(&target, &pvf) {
            Ok(()) => eprintln!("DNF_CHANNEL TLS/PVF OK"),
            Err(error) => eprintln!("DNF_CHANNEL {error:#}"),
        });
    }
    flow.pad.enabled = touch_pad;
    let mut touch_mouse = None;
    if !offline && !account.is_empty() {
        if let Ok(password) = std::env::var(password_env) {
            flow.network = Some(Network::start(
                flow.connection.clone().context("server address missing")?,
                account.clone(),
                password,
                false,
                flow.equipment_types.clone(),
            ));
            flow.state.pending = true;
        }
        flow.account = account;
    }
    if create && offline {
        flow.state.page = Page::Create;
    }
    let mut scene = flow.rebuild(&mut assets, &mut font)?;
    let mut checkpoints = BTreeMap::new();
    if let Some(path) = events {
        let commands: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(path)?)?;
        // 对应窗口 redraw 的外层帧。回放时钟跨地图连续，网络轮询和额外截图不计帧。
        let mut frame_ms = 0_u32;
        let monitor = std::mem::replace(
            &mut assets.effect_monitor,
            dnf_game::particle_quality::EffectMonitor::new(frame_ms),
        );
        let mut advance = |scene: &mut Scene, assets: &mut Assets, ms: u64| {
            frame_ms = frame_ms.wrapping_add(ms as u32);
            assets.effect_monitor.update(
                assets.options.game.0[3],
                || frame_ms,
                || frame_ms,
            );
            scene.advance(ms);
        };
        for command in commands {
            scene.render(&mut assets, &mut font, &mut canvas)?;
            match command["type"]
                .as_str()
                .context("character event type missing")?
            {
                "touch" => {
                    ensure!(touch_pad, "touch replay requires --touch-pad");
                    touch::replay(&mut flow, &mut touch_mouse, &mut scene, &mut font, &command)?;
                }
                "tick" => advance(&mut scene, &mut assets,
                    command["milliseconds"].as_u64().context("event milliseconds missing")?),
                #[cfg(all(feature = "probe", not(feature = "packaged")))]
                "probe_attacks" => flow.dungeon.as_mut().context("missing probe dungeon")?.probe_attacks(
                    serde_json::from_value(command["index"].clone())?,
                    serde_json::from_value(command["slot"].clone())?,
                    flow.session_elapsed.wrapping_add(scene.elapsed_ms) as i32,
                )?,
                #[cfg(test)]
                kind if apply_fixture(kind, &command, &mut flow, &mut assets, &mut scene, &mut font, &mut advance)? => {}
                "stream_inputs" => {
                    // 离屏回放可逐帧根据上一帧结果决定下一次键盘或触点输入，不接受任何角色或地图写入。
                    use std::io::{BufRead, Write};
                    let render_frames = command["render_frames"] == true;
                    for line in std::io::stdin().lock().lines() {
                        let event: serde_json::Value = serde_json::from_str(&line?)?;
                        if event.is_null() {
                            break;
                        }
                        // 和普通 click 一样通过真实命中矩形派发按下和释放，避免回放直接调用业务逻辑。
                        if let Some(point) = event.get("click") {
                            let point: [i32; 2] = serde_json::from_value(point.clone())?;
                            scene.render(&mut assets, &mut font, &mut canvas)?;
                            scene.pointer_move(Some(point), &mut font)?;
                            if let Some(down) = event["down"].as_bool() {
                                // 跨帧按压要经历正常的场景重绘和输入继承。
                                scene.mouse(down, &mut font)?;
                            } else {
                                scene.mouse(true, &mut font)?;
                                scene.mouse(false, &mut font)?;
                            }
                        }
                        // 同一帧可同时变更多个触点。沿用 --events 的真实触控捕获和撤销路径。
                        if let Some(events) = event.get("touches") {
                            ensure!(touch_pad, "touch replay requires --touch-pad");
                            for point in events.as_array().context("expected touch events")? {
                                touch::replay(&mut flow, &mut touch_mouse, &mut scene, &mut font, point)?;
                            }
                        }
                        if let Some(keys) = event["keys"].as_object() {
                            for (key, down) in keys {
                                flow.physical_key_state(
                                    key,
                                    down.as_bool().context("expected key state")?,
                                );
                            }
                        }
                        advance(&mut scene, &mut assets, event["ms"].as_u64().context("expected tick")?);
                        flow.update(&mut scene, &mut assets, &mut font)?;
                        // 连续重绘沿用软件窗口的帧边界和声音消费，不让回放本身积压历史命令。
                        if render_frames {
                            scene.audio.drain();
                            canvas.begin_frame();
                            assets.begin_frame();
                            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
                            scene.audio.drain();
                            canvas.finish_frame();
                            assets.finish_frame();
                        }
                        if let Some(path) = event["screenshot"].as_str() {
                            if !render_frames {
                                scene.render(&mut assets, &mut font, &mut canvas)?;
                            }
                            canvas.save(Path::new(path))?;
                        }
                        let state =
                            flow.dungeon
                                .as_ref()
                                .zip(flow.active.as_ref())
                                .map(|(d, a)| {
                                    let mut state = d.inspect(a);
                                    state["screen_fade"] = scene.screen_fade.into();
                                    if render_frames {
                                        state["render"] = serde_json::json!({
                                            "controls": scene.states.len(),
                                            "hits": scene.hits.len(),
                                            "hit_draws": scene.hit_draws.len(),
                                            "chat_last": flow.game_ui.chatting.last_line(),
                                        });
                                    }
                                    if event["inspect_touch_pad"] == true {
                                        state["touch_pad"] = flow.pad.inspect().unwrap_or_default();
                                    }
                                    if event["inspect_steps"] == true {
                                        state["steps"] = serde_json::json!(scene.audio.inspect_steps());
                                    }
                                    if event["inspect_hud"] == true {
                                        // 队员提示在窄画布可能换行，触点回放读取当前面板的真实命中区。
                                        state["revival_controls"] = serde_json::json!(scene.document().controls
                                            .iter().enumerate().filter(|(_, c)| c.name.starts_with("reviv"))
                                            .map(|(i, c)| (&c.name, &scene.states[i].text,
                                                scene.hits.iter().find(|hit| hit.control == i).map(|hit| hit.rect)))
                                            .collect::<Vec<_>>());
                                        // 读取实际在场的导航控件及其模态输入边界，不改变选中窗口。
                                        state["navigation"] = serde_json::json!(scene.document().controls
                                            .iter().enumerate().filter(|(_, c)| c.name.starts_with("hud:navigation:"))
                                            .map(|(i, c)| (&c.name, i < scene.modal_start)).collect::<Vec<_>>());
                                    }
                                    #[cfg(debug_assertions)]
                                    if event["inspect_ping"] == true {
                                        // 与窗口每帧查询同一 Controller，单独保留未叠加的频道样本。
                                        let channel = flow.network.as_ref().and_then(|net| net.ping);
                                        state["channel_us"] = channel.map(|t| t.as_micros() as u64).into();
                                        state["display_us"] = flow.ping().map(|t| t.as_micros() as u64).into();
                                    }
                                    if event["passable"] == true {
                                        let map = d.world.collision_map();
                                        let [width, depth] = a.player.runtime.footprint;
                                        // 每半格取一次样本，只提供键盘回放的寻路依据。
                                        let rows = (0..map.rows() * 2)
                                            .map(|y| {
                                                (0..map.columns() * 2)
                                                    .map(|x| {
                                                        let actor =
                                                            dnf_game::world::CollisionFootprint {
                                                                position: [
                                                                    (x * 8) as i32,
                                                                    (y * 6) as i32,
                                                                    0,
                                                                ],
                                                                width,
                                                                depth,
                                                                team: 0,
                                                                bounded_by_map: true,
                                                            };
                                                        if IsMovablePosCollisionObject(
                                                            map,
                                                            &actor,
                                                            0,
                                                            &[],
                                                        ) {
                                                            '1'
                                                        } else {
                                                            '0'
                                                        }
                                                    })
                                                    .collect::<String>()
                                            })
                                            .collect::<Vec<_>>();
                                        state["passable"] =
                                            serde_json::to_value(rows).expect("grid strings");
                                    }
                                    state
                                });
                        // 可选观察酒馆内双方的实测坐标与窗口，不提供写入战斗状态的接口。
                        let state = if event["inspect_waiting"] == true {
                            let ready_frame = scene.find("pvp:ready").ok().and_then(|id| {
                                match &scene.specs[id.0] {
                                    dnf_pvf::ui::Parameters::Button(b) => Some(b.frames[0]),
                                    _ => None,
                                }
                            });
                            Some(serde_json::json!({"town":flow.town,
                                "room_mode":flow.pvp.current().map(|room|room.state.mode),
                                "room_map":flow.pvp.current().map(|room|room.state.map),
                                "room_host":flow.pvp.current().map(|room|room.state.host),
                                "chat_last":flow.game_ui.chatting.last_line(),
                                "known_players":flow.party.characters.len(),
                                "ready_frame":ready_frame,
                                "controls":scene.document().controls.iter().map(|c|&c.name).collect::<Vec<_>>(),
                                "stage":scene.audio.stage}))
                        } else { state };
                        serde_json::to_writer(std::io::stdout(), &state)?;
                        println!();
                        std::io::stdout().flush()?;
                    }
                }
                "wait_server" => flow.wait_pending(&mut scene, &mut assets, &mut font)?,
                "wait_status" => flow.wait_status(&mut scene, &mut assets, &mut font, &command)?,
                "click" => {
                    let id = scene.find(
                        command["control"]
                            .as_str()
                            .context("click control missing")?,
                    )?;
                    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
                    if let Some(hit) = report.hits.iter().find(|hit| hit.control == id.index()) {
                        scene.pointer_move(
                            Some([hit.rect[0] + hit.rect[2] / 2, hit.rect[1] + hit.rect[3] / 2]),
                            &mut font,
                        )?;
                        scene.mouse(true, &mut font)?;
                        scene.mouse(false, &mut font)?;
                    }
                }
                "key" => {
                    let key = command["key"].as_str().context("key missing")?;
                    if !flow.key(key, &mut scene, &mut font, &mut assets)? {
                        crate::replay::execute(
                            &mut scene,
                            &mut assets,
                            &mut font,
                            &mut canvas,
                            &[command],
                        )?;
                    }
                }
                "key_state" => {
                    flow.key_state(
                        command["key"].as_str().context("key missing")?,
                        command["down"].as_bool().context("key down missing")?,
                    );
                }
                "physical_key_state" => {
                    let key = command["key"].as_str().context("physical key missing")?;
                    let down = command["down"]
                        .as_bool()
                        .context("physical key down missing")?;
                    // 与窗口相同，角色未消费的物理按下沿继续交给快捷键。
                    if flow.physical_key_state(key, down) == Some(false)
                        && down
                        && !scene.is_editing()
                    {
                        flow.key(key, &mut scene, &mut font, &mut assets)?;
                    }
                }
                "window_focus" => {
                    let focused = command["value"].as_bool().context("focus value missing")?;
                    flow.window_focus(focused);
                    if !focused { touch_mouse = None; }
                    scene.window_focus(focused);
                }
                "checkpoint" => {
                    checkpoints.insert(
                        command["name"]
                            .as_str()
                            .context("checkpoint name missing")?
                            .to_owned(),
                        flow.inspect(&mut scene, &mut assets, &mut font, &mut canvas)?,
                    );
                    if let Some(path) = command["screenshot"].as_str() {
                        canvas.save(Path::new(path))?;
                    }
                }
                _ => {
                    crate::replay::execute(
                        &mut scene,
                        &mut assets,
                        &mut font,
                        &mut canvas,
                        &[command],
                    )?;
                }
            }
            flow.update(&mut scene, &mut assets, &mut font)?;
        }
        // 带回放启动窗口时恢复系统时钟，避免把虚拟时间带入后续实时采样。
        assets.effect_monitor = monitor;
    }
    if inspect || screenshot.is_some() {
        let mut report = flow.inspect(&mut scene, &mut assets, &mut font, &mut canvas)?;
        report["checkpoints"] = serde_json::to_value(checkpoints)?;
        if let Some(path) = screenshot {
            canvas.save(Path::new(&path))?;
        }
        serde_json::to_writer_pretty(std::io::stdout(), &report)?;
        return Ok(());
    }
    crate::window::open_controlled(
        assets,
        font,
        scene,
        canvas,
        smoke,
        None,
        Some(Box::new(flow)),
    )?;
    Ok(())
}

/// 47D6F0 按整分钟显示剩余期，满一天后舍去不足一小时的部分。
fn premium_duration(assets: &Assets, seconds: u32) -> Result<String> {
    let m = seconds / 60;
    let (key, first, second) = match m {
        0..60 => (42038, m, 0),
        60..1440 if m % 60 == 0 => (42040, m / 60, 0),
        60..1440 => (42037, m / 60, m % 60),
        _ if m / 60 % 24 == 0 => (42041, m / 1440, 0),
        _ => (42039, m / 1440, m / 60 % 24),
    };
    Ok(assets
        .strings
        .getStr(key)?
        .replacen("%d", &first.to_string(), 1)
        .replace("%d", &second.to_string()))
}

#[cfg(test)]
include!("characters_test.rs");
